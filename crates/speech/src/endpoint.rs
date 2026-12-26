//! An online or self-hosted service that speaks OpenAI's audio protocol. Used only
//! when the person picks it, because it sends their sound or text elsewhere.

use crate::align::align;
use crate::audio::{voiced, Decoder, Piece, Pieces, RATE};
use crate::engines::{Engine, Model};
use crate::process::{command, curl, ffmpeg, Running, Temp};
use crate::subtitles::json_words;
use crate::transcribe::{Options, Transcript};
use crate::words::{spread, units};
use arcx_core::project::Word;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;

const OPENAI: &str = "https://api.openai.com/v1";

/// Where the service is and what to ask it for. Empty fields fall back to defaults.
#[derive(Clone, Default, PartialEq)]
pub struct Endpoint {
    /// Base address, such as `https://api.groq.com/openai/v1` or `http://localhost:8000/v1`.
    pub url: String,
    pub key: String,
    /// Model for speech to text.
    pub model: String,
    /// Model for text to speech; voices are only offered when this is set or the service is OpenAI.
    pub voice_model: String,
    pub voices: Vec<String>,
}

/// The key stays out of logs and error reports.
impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint").field("url", &self.url).field("key", &if self.key.is_empty() { "none" } else { "set" })
            .field("model", &self.model).field("voice_model", &self.voice_model).field("voices", &self.voices).finish()
    }
}

static CHOSEN: Mutex<Option<Endpoint>> = Mutex::new(None);

/// Uses these settings instead of the environment; `None` goes back to it.
pub fn configure(endpoint: Option<Endpoint>) {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = endpoint;
}

impl Endpoint {
    pub fn current() -> Endpoint {
        CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(Endpoint::from_env)
    }

    /// ARCX_SPEECH_URL, ARCX_SPEECH_KEY, ARCX_SPEECH_MODEL, ARCX_VOICE_MODEL and
    /// ARCX_VOICES (separated by commas), else OPENAI_BASE_URL and OPENAI_API_KEY.
    pub fn from_env() -> Endpoint {
        Endpoint::from_lookup(|name| std::env::var(name).unwrap_or_default().trim().to_string())
    }

    fn from_lookup(get: impl Fn(&str) -> String) -> Endpoint {
        let mut e = Endpoint { url: get("ARCX_SPEECH_URL"), key: get("ARCX_SPEECH_KEY"), model: get("ARCX_SPEECH_MODEL"), voice_model: get("ARCX_VOICE_MODEL"),
            voices: get("ARCX_VOICES").split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect() };
        // An OpenAI key must never be sent to some other address.
        if e.url.is_empty() {
            e.url = get("OPENAI_BASE_URL");
            if e.key.is_empty() { e.key = get("OPENAI_API_KEY"); }
        }
        e
    }

    fn base(&self) -> &str { if self.url.is_empty() { OPENAI } else { self.url.trim_end_matches('/') } }

    fn host(&self) -> &str {
        let rest = self.base().split_once("://").map_or("", |p| p.1);
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = authority.rsplit('@').next().unwrap_or("");
        if host.starts_with('[') { host.split_inclusive(']').next().unwrap_or("") } else { host.split(':').next().unwrap_or("") }
    }

    fn is_local(&self) -> bool { matches!(self.host(), "localhost" | "127.0.0.1" | "[::1]") }

    pub fn ready(&self) -> bool { !self.key.is_empty() || (self.is_local() && self.check().is_ok()) }

    fn check(&self) -> Result<(), String> {
        let base = self.base();
        if base.chars().any(|c| c.is_control() || c.is_whitespace()) || self.key.chars().any(char::is_control) {
            return Err("The address or key of the speech service contains a space or line break. Enter it again.".into());
        }
        // Over plain http anyone on the way could read the key and the recording.
        if !base.starts_with("https://") && !(self.is_local() && base.starts_with("http://")) {
            return Err(format!("{base} is not a secure address. Use one that starts with https://, or a server on this computer."));
        }
        if self.key.is_empty() && !self.is_local() {
            return Err(format!("{} needs a key. Set ARCX_SPEECH_KEY, or OPENAI_API_KEY for OpenAI.", self.host()));
        }
        Ok(())
    }

    fn models(&self) -> Vec<(String, &'static str, bool)> {
        let mut known: Vec<(&str, &'static str, bool)> = match self.host() {
            "api.openai.com" => vec![
                ("whisper-1", "The only OpenAI model that times words. OpenAI retires it on 26 February 2027", true),
                ("gpt-transcribe", "OpenAI's current model. Gives no times, so ArcX estimates them from short stretches", false),
            ],
            "api.groq.com" => vec![
                ("whisper-large-v3-turbo", "Fast and inexpensive, with word times", true),
                ("whisper-large-v3", "Most accurate on Groq, with word times", true),
            ],
            _ => vec![],
        };
        known.retain(|m| m.0 != self.model);
        let own = (!self.model.is_empty()).then(|| (self.model.clone(), "Chosen in your settings", timed(&self.model)));
        own.into_iter().chain(known.into_iter().map(|(id, about, words)| (id.to_string(), about, words))).collect()
    }

    pub fn engine(&self) -> Engine {
        let ready = self.ready() && curl().is_ok();
        let local = self.is_local();
        let place = if local { "a server you run on this computer".to_string() } else { self.host().to_string() };
        Engine {
            id: "endpoint".into(), name: if local { "Local speech server".into() } else { "Online service (OpenAI-compatible)".into() },
            about: if local { format!("Sends the sound to {place} ({}). Whether it leaves this computer depends on that server.", self.base()) }
                else { format!("The sound leaves this computer: it is uploaded to {place} under your own key, and the service may charge for it. Needs no processing power here.") },
            installed: ready, offline: false,
            models: self.models().into_iter().enumerate().map(|(i, (id, about, words))| Model {
                name: id.clone(), id, about: about.into(), megabytes: 0, installed: ready, words, languages: "Depends on the service".into(), recommended: i == 0,
            }).collect(),
            setup: if ready { String::new() } else { self.check().err().unwrap_or_else(|| "Install curl.".into()) },
        }
    }

    pub fn transcribe(&self, path: &Path, o: &Options, progress: &mut dyn FnMut(f32, &str)) -> Result<Transcript, String> {
        self.check()?;
        let model = if o.model.is_empty() { self.models().first().map(|m| m.0.clone()).unwrap_or_default() } else { o.model.clone() };
        if model.is_empty() { return Err(format!("Choose a model that {} offers, or set ARCX_SPEECH_MODEL.", self.host())); }
        let rich = timed(&model);
        let decoder = Decoder::open(path)?;
        let length = decoder.length.clone();
        // Services accept 25 MB, which ten minutes stays under even uncompressed.
        // Without times in the answer, short stretches keep the estimates close.
        let mut pieces = Pieces::new(decoder, if rich { 600 } else { 25 });
        let mut out = Transcript { language: o.language.clone().unwrap_or_default(), words: Vec::new() };
        while let Some(piece) = pieces.next()? {
            let share = |t: f64| length.get().map_or(0.0, |d| (t / d).clamp(0.0, 0.99) as f32);
            progress(share(piece.start), &format!("Sending sound to {}", self.host()));
            let Some(speech) = voiced(&piece.samples) else { continue };
            let file = flac(&piece)?;
            let mut form = vec![("model", model.clone()), ("response_format", if rich { "verbose_json" } else { "json" }.into())];
            if rich { form.extend([("timestamp_granularities[]", "word".into()), ("timestamp_granularities[]", "segment".into())]); }
            if let Some(l) = &o.language { form.push((if model.starts_with("gpt-transcribe") { "languages[]" } else { "language" }, l.clone())); }
            if let Some(p) = o.prompt.as_ref().filter(|p| !p.trim().is_empty()) { form.push(("prompt", p.clone())); }
            let answer = self.send_file(&file.0, &form)?;
            if out.language.is_empty() {
                out.language = answer["language"].as_str().or(answer["languages"][0]["code"].as_str()).unwrap_or("").into();
            }
            out.words.extend(words_in(&answer, speech).into_iter().map(|w| Word { t: w.t + piece.start, ..w }));
        }
        out.language = language_code(&out.language);
        Ok(out)
    }

    fn send_file(&self, file: &Path, form: &[(&str, String)]) -> Result<Value, String> {
        let mut config = self.config("audio/transcriptions");
        config += &format!("form = {}\n", quote(&format!("file=@\"{}\";filename=audio.flac;type=audio/flac", file.display().to_string().replace('\\', "/"))));
        for (name, value) in form { config += &format!("form-string = {}\n", quote(&format!("{name}={value}"))); }
        let body = self.request(&config, None)?;
        serde_json::from_slice(&body).map_err(|_| format!("{} did not answer with JSON. Check the address; it usually ends in /v1.", self.host()))
    }

    /// Speech for `text` as sound in whatever format the service chose for WAV.
    pub fn speak(&self, text: &str, voice: &str, out: &Path) -> Result<(), String> {
        self.check()?;
        let model = if self.voice_model.is_empty() { "gpt-4o-mini-tts" } else { &self.voice_model };
        let body = json!({"model": model, "input": text, "voice": voice, "response_format": "wav"}).to_string();
        let config = self.config("audio/speech") + "header = \"Content-Type: application/json\"\n" + &format!("data-raw = {}\n", quote(&body));
        self.request(&config, Some(out)).map(drop)
    }

    pub fn offered_voices(&self) -> Vec<String> {
        if !self.ready() { return Vec::new(); }
        if !self.voices.is_empty() { return self.voices.clone(); }
        if self.host() != "api.openai.com" { return Vec::new(); }
        ["alloy", "ash", "coral", "echo", "fable", "nova", "onyx", "sage", "shimmer"].map(String::from).into()
    }

    pub fn voice_note(&self) -> String {
        let end = if self.host() == "api.openai.com" { " OpenAI switches this off on 6 January 2027." } else { "" };
        format!("The text leaves this computer: it is sent to {} under your own key. Tell your audience the voice is made by AI.{end}", self.host())
    }

    fn config(&self, path: &str) -> String {
        let mut c = format!("url = {}\n", quote(&format!("{}/{path}", self.base())));
        if !self.key.is_empty() { c += &format!("header = {}\n", quote(&format!("Authorization: Bearer {}", self.key))); }
        c
    }

    /// Runs curl with its settings on stdin, where the process list cannot show the key.
    /// Redirects are not followed, so the key only ever reaches the chosen address.
    fn request(&self, config: &str, save: Option<&Path>) -> Result<Vec<u8>, String> {
        let answer = match save { Some(_) => None, None => Some(Temp::new("json")?) };
        let target = save.unwrap_or_else(|| &answer.as_ref().expect("made when there is nowhere to save").0);
        let mut child = Running(command(&curl()?)
            .args(["-q", "-sS", "-K", "-", "-A", "ArcX/0.1", "--proto", "=http,https", "--connect-timeout", "20", "--max-time", "1800", "-w", "%{http_code}", "-o"]).arg(target)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Could not start curl: {e}"))?);
        child.0.stdin.take().expect("piped").write_all(config.as_bytes()).map_err(|e| format!("Could not pass the request to curl: {e}"))?;
        let read = |s: Option<&mut dyn std::io::Read>| { let mut t = String::new(); if let Some(s) = s { let _ = s.read_to_string(&mut t); } t };
        let code = read(child.0.stdout.as_mut().map(|s| s as _));
        let error = read(child.0.stderr.as_mut().map(|s| s as _));
        let done = child.0.wait().map_err(|e| format!("curl did not finish: {e}"))?;
        if !done.success() {
            return Err(format!("Could not reach {}: {}", self.host(), error.trim().trim_start_matches("curl: ")));
        }
        if code.trim() != "200" {
            let body = std::fs::read(target).unwrap_or_default();
            if save.is_some() { let _ = std::fs::remove_file(target); }
            return Err(self.refusal(code.trim(), &body));
        }
        if save.is_some() { return Ok(Vec::new()); }
        std::fs::read(target).map_err(|e| format!("Could not read the answer from {}: {e}", self.host()))
    }

    fn refusal(&self, code: &str, body: &[u8]) -> String {
        let v: Value = serde_json::from_slice(body).unwrap_or_default();
        let said = v["error"]["message"].as_str().or(v["error"].as_str()).or(v["detail"].as_str()).or(v["message"].as_str()).unwrap_or("");
        let advice = match code {
            "401" | "403" => "The key was not accepted. Check it in the settings.",
            "404" => "The address or model does not exist. Check both; the address usually ends in /v1.",
            "413" => "The sound is too large for this service.",
            "429" => "The service is busy or your credit has run out. Try again later or check your account.",
            _ => "Try again, or choose an engine that runs on this computer.",
        };
        // Some services repeat part of the key in their message.
        let said: String = if !self.key.is_empty() { said.replace(&self.key, "(key)") } else { said.into() }.chars().take(300).collect();
        format!("{} answered with error {code}. {advice}{}", self.host(), if said.is_empty() { String::new() } else { format!(" It said: {said}") })
    }
}

/// OpenAI's newer models refuse to give times; everything Whisper-based has them.
fn timed(model: &str) -> bool { !model.starts_with("gpt-") }

/// Words from a service's answer, as closely timed as it allows.
fn words_in(answer: &Value, speech: (f64, f64)) -> Vec<Word> {
    let text = answer["text"].as_str().unwrap_or("");
    let listed = |key: &str| answer[key].as_array().map(|l| l.iter().flat_map(json_words).collect::<Vec<_>>()).unwrap_or_default();
    let words = listed("words");
    if !words.is_empty() {
        // Timed words come without punctuation, which the running text still has.
        return if text.is_empty() { words } else { align(text, &words) };
    }
    let segments = listed("segments");
    if segments.is_empty() { spread(&units(text), speech.0, speech.1) } else { segments }
}

/// Whisper services answer "english" where others answer "en".
fn language_code(name: &str) -> String {
    let name = name.to_lowercase();
    match name.as_str() {
        "english" => "en", "hindi" => "hi", "spanish" => "es", "french" => "fr", "german" => "de", "portuguese" => "pt", "italian" => "it", "dutch" => "nl",
        "russian" => "ru", "ukrainian" => "uk", "polish" => "pl", "turkish" => "tr", "arabic" => "ar", "persian" => "fa", "chinese" => "zh", "japanese" => "ja",
        "korean" => "ko", "vietnamese" => "vi", "indonesian" => "id", "bengali" => "bn", "tamil" => "ta", "telugu" => "te", "urdu" => "ur", "gujarati" => "gu", "marathi" => "mr",
        other => other,
    }.into()
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t"))
}

fn flac(piece: &Piece) -> Result<Temp, String> {
    let file = Temp::new("flac")?;
    let rate = RATE.to_string();
    let mut child = Running(command(&ffmpeg()?).args(["-loglevel", "error", "-y", "-f", "s16le", "-ar", &rate, "-ac", "1", "-i", "-"]).arg(&file.0)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("Could not start FFmpeg: {e}"))?);
    let bytes: Vec<u8> = piece.samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let sent = child.0.stdin.take().expect("piped").write_all(&bytes);
    let status = child.0.wait().map_err(|e| format!("FFmpeg did not finish: {e}"))?;
    if sent.is_err() || !status.success() { return Err("Could not prepare the sound for upload. The disk may be full.".into()); }
    Ok(file)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::tests::make;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::mpsc::{channel, Receiver};

    /// Answers each request in turn and hands back what it received.
    pub fn server(answers: Vec<(u16, Vec<u8>)>) -> (String, Receiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || for (code, body) in answers {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut part = [0; 65536];
            loop {
                let n = s.read(&mut part).unwrap();
                got.extend_from_slice(&part[..n]);
                let Some(head) = got.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let text = String::from_utf8_lossy(&got[..head]).to_lowercase();
                if text.contains("expect: 100-continue") && got.len() == head + 4 { s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap(); }
                let length: usize = text.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |l| l.trim().parse().unwrap());
                if got.len() >= head + 4 + length { break; }
            }
            write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            s.write_all(&body).unwrap();
            tx.send(got).unwrap();
        });
        (url, rx)
    }

    fn options(model: &str) -> Options { Options { engine: "endpoint".into(), model: model.into(), language: Some("en".into()), prompt: Some("ArcX \"studio\"\nnotes".into()), ..Options::default() } }

    #[test]
    fn sends_sound_and_reads_word_times() {
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=3"]);
        let answer = json!({"language": "english", "text": "Hello, world.", "words": [{"word": "Hello", "start": 0.5, "end": 0.9}, {"word": "world", "start": 1.0, "end": 1.5}], "segments": []});
        let (url, got) = server(vec![(200, answer.to_string().into())]);
        let e = Endpoint { url, key: "secret-key".into(), ..Endpoint::default() };
        let t = e.transcribe(&sound.0, &options("whisper-1"), &mut |_, _| {}).unwrap();
        assert_eq!(t.words, vec![Word { t: 0.5, d: 0.4, w: "Hello,".into() }, Word { t: 1.0, d: 0.5, w: "world.".into() }]);
        let sent = got.recv().unwrap();
        let sent = String::from_utf8_lossy(&sent);
        for part in ["POST /v1/audio/transcriptions", "Authorization: Bearer secret-key", "User-Agent: ArcX/0.1", "verbose_json", "timestamp_granularities[]", "filename=\"audio.flac\"", "fLaC", "ArcX \"studio\"\nnotes"] {
            assert!(sent.contains(part), "{part}");
        }
        assert!(!sent.contains("arcx-"), "no local file names are sent");
    }

    #[test]
    fn estimates_times_when_the_service_gives_none() {
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=2", "-af", "adelay=1000"]);
        let (url, got) = server(vec![(200, json!({"text": "one two three", "languages": [{"code": "en"}]}).to_string().into())]);
        let e = Endpoint { url, ..Endpoint::default() };
        let t = e.transcribe(&sound.0, &options("gpt-transcribe"), &mut |_, _| {}).unwrap();
        assert_eq!(t.words.len(), 3);
        assert!((t.words[0].t - 1.0).abs() < 0.1 && t.words[2].t + t.words[2].d < 3.1, "{t:?}");
        assert!(String::from_utf8_lossy(&got.recv().unwrap()).contains("languages[]"));
    }

    #[test]
    fn refusals_say_what_to_do_and_hide_the_key() {
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=1"]);
        let (url, _got) = server(vec![(401, br#"{"error":{"message":"bad key abc123"}}"#.to_vec())]);
        let e = Endpoint { url, key: "abc123".into(), ..Endpoint::default() };
        let error = e.transcribe(&sound.0, &options("whisper-1"), &mut |_, _| {}).unwrap_err();
        assert!(error.contains("401") && error.contains("Check it") && !error.contains("abc123"), "{error}");
        assert!(!format!("{e:?}").contains("abc123"));
    }

    #[test]
    fn keys_only_go_to_safe_and_intended_addresses() {
        let at = |url: &str| Endpoint { url: url.into(), key: "k".into(), ..Endpoint::default() };
        assert!(at("http://example.com/v1").check().is_err());
        assert!(at("http://localhost@example.com/v1").check().is_err());
        assert!(at("http://localhost.example.com/v1").check().is_err());
        assert!(at("http://localhost:8000/v1").check().is_ok() && at("https://api.groq.com/openai/v1").check().is_ok());
        assert!(Endpoint::default().check().unwrap_err().contains("ARCX_SPEECH_KEY"));
        assert!(!Endpoint::default().ready());
        let env = |pairs: &'static [(&str, &str)]| Endpoint::from_lookup(move |k| pairs.iter().find(|p| p.0 == k).map_or("", |p| p.1).into());
        assert_eq!(env(&[("OPENAI_API_KEY", "o")]).key, "o");
        assert_eq!(env(&[("OPENAI_API_KEY", "o"), ("ARCX_SPEECH_URL", "https://other.example/v1")]).key, "");
    }
}
