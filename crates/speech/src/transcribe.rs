//! Turns the speech in a file into timed words.

use crate::audio::{decode, explain, watch, Decoder, Length, Pieces};
use crate::endpoint::Endpoint;
use crate::engines::{engines, has_whisper_filter, whisper_cpp};
use crate::models::{extras, folder, Entry, GGML, VOSK, WHISPER};
use crate::process::{command, cores, Running, Temp};
use crate::python::{python, CLOSED};
use crate::subtitles::json_words;
use crate::words::{only_punctuation, space_between, tidy};
use arcx_core::project::Word;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Stdio};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// An id from [`engines`]. Empty picks one that is ready, never the online service.
    pub engine: String,
    /// An id from that engine. Empty picks an installed one, else the suggested one.
    pub model: String,
    /// Two letters, such as `en`. `None` lets the model decide.
    pub language: Option<String>,
    /// The person has agreed to fetch the model if it is missing.
    pub allow_download: bool,
    /// Names and spellings to expect. Vosk and FFmpeg Whisper have no use for it.
    pub prompt: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Transcript {
    /// Two letters where known, otherwise empty.
    pub language: String,
    pub words: Vec<Word>,
}

/// Transcribes the sound of any audio or video file. `progress` receives a share
/// from 0 to 1 and what is happening.
pub fn transcribe(audio: &Path, o: &Options, progress: &mut dyn FnMut(f32, &str)) -> Result<Transcript, String> {
    if !audio.is_file() { return Err(format!("{} was not found.", audio.display())); }
    let mut o = o.clone();
    o.language = o.language.map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty() && l != "auto");
    if let Some(l) = &o.language {
        // Also keeps anything else out of FFmpeg's filter text.
        if l.len() > 12 || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { return Err(format!("\"{l}\" is not a language code. Use two letters such as en or hi, or leave it out.")); }
    }
    if o.engine.is_empty() { o.engine = pick_engine()?; }
    let mut result = match o.engine.as_str() {
        "endpoint" => Endpoint::current().transcribe(audio, &o, progress)?,
        "faster-whisper" | "vosk" => with_python(audio, &o, progress)?,
        "ffmpeg" => with_ffmpeg(audio, &o, progress)?,
        "whisper.cpp" => with_whisper_cpp(audio, &o, progress)?,
        other => return Err(format!("\"{other}\" is not a speech engine. Use faster-whisper, vosk, ffmpeg, whisper.cpp or endpoint.")),
    };
    result.words = tidy(&result.words);
    // Milliseconds are finer than any recogniser, and keep project files short.
    for w in &mut result.words { (w.t, w.d) = ((w.t * 1000.0).round() / 1000.0, (w.d * 1000.0).round() / 1000.0); }
    if result.words.is_empty() { return Err("No speech was recognised. Check that the file has clear speech, or try a larger model.".into()); }
    progress(1.0, "Done");
    Ok(result)
}

fn pick_engine() -> Result<String, String> {
    let all: Vec<_> = engines().into_iter().filter(|e| e.installed && e.offline).collect();
    all.iter().find(|e| e.models.iter().any(|m| m.installed)).or(all.first()).map(|e| e.id.clone())
        .ok_or_else(|| "No speech engine is installed. The easiest is: python -m pip install faster-whisper".into())
}

/// Finds the model's files, downloading them only with permission.
fn model(list: &[Entry], o: &Options, progress: &mut dyn FnMut(f32, &str)) -> Result<(PathBuf, String), String> {
    let language = o.language.as_deref().map(|l| l.split('-').next().unwrap_or(l));
    let suits = |m: &Entry| m.language().is_empty() || language.is_none_or(|l| l == m.language());
    let own = extras(&o.engine);
    let entry = if o.model.is_empty() {
        let fits = || list.iter().filter(|m| suits(m));
        // A specific language given for Vosk decides the model; the first listed is the small one.
        let ready = fits().find(|m| m.recommended && m.locate().is_some()).or_else(|| fits().find(|m| m.locate().is_some()));
        ready.or_else(|| fits().find(|m| m.recommended)).or_else(|| fits().next())
            .ok_or_else(|| format!("{} has no model for the language \"{}\". Choose another engine.", o.engine, language.unwrap_or("")))?
    } else if let Some((_, path)) = own.iter().find(|m| m.0 == o.model) {
        return Ok((path.clone(), String::new()));
    } else {
        list.iter().find(|m| m.id == o.model).ok_or_else(|| {
            let ids: Vec<&str> = list.iter().take(16).map(|m| m.id).collect();
            format!("{} has no model called \"{}\". Some it has: {}.", o.engine, o.model, ids.join(", "))
        })?
    };
    if !suits(entry) {
        return Err(format!("{} only understands \"{}\", not \"{}\". Choose another model.", entry.name, entry.language(), language.unwrap_or("")));
    }
    if let Some(path) = entry.locate() { return Ok((path, entry.language().into())); }
    if !o.allow_download {
        let ready: Vec<&str> = list.iter().filter(|m| m.locate().is_some()).map(|m| m.id).collect();
        let instead = if ready.is_empty() { String::new() } else { format!(" Or use one that is already here: {}.", ready.join(", ")) };
        return Err(format!("The model {} ({}) is not on this computer. It is a {} MB download from {}. Allow the download to save it in {}.{instead}",
            entry.id, entry.name, entry.megabytes, entry.source(), folder().display()));
    }
    let path = entry.download(python().as_deref(), progress)?;
    Ok((path, entry.language().into()))
}

fn share(at: f64, length: &Length) -> f32 { length.get().map_or(0.0, |d| (at / d).clamp(0.0, 0.99) as f32) }

/// Sends the sound to a helper as length-prefixed blocks.
fn send(mut pieces: Pieces, to: &mut ChildStdin) -> Result<(), String> {
    while let Some(piece) = pieces.next()? {
        let bytes: Vec<u8> = piece.samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        to.write_all(&(bytes.len() as u32).to_le_bytes()).and_then(|()| to.write_all(&bytes)).map_err(|_| CLOSED)?;
    }
    to.write_all(&0u32.to_le_bytes()).and_then(|()| to.flush()).map_err(|_| CLOSED.into())
}

/// Gathers a helper's answers. Text without a space in front continues the word before it.
struct Listener<'a> {
    words: Vec<Word>,
    language: String,
    status: String,
    at: f64,
    length: Length,
    progress: &'a mut dyn FnMut(f32, &str),
}

impl Listener<'_> {
    fn hear(&mut self, v: &Value) {
        if let Some(l) = v["language"].as_str() { self.language = l.into(); }
        if let (Some(a), Some(b), Some(text)) = (v["word"][0].as_f64(), v["word"][1].as_f64(), v["word"][2].as_str()) {
            let trimmed = text.trim();
            match self.words.last_mut() {
                Some(last) if !text.starts_with(' ') && (space_between(&last.w, trimmed) || only_punctuation(trimmed)) => { last.w.push_str(trimmed); last.d = (b - last.t).max(last.d); }
                _ => self.words.push(Word { t: a, d: (b - a).max(0.0), w: trimmed.into() }),
            }
        }
        if let Some(s) = v["status"].as_str() { self.status = s.into(); }
        if let Some(t) = v["seconds"].as_f64() { self.at = t; }
        if v["seconds"].is_number() || v["status"].is_string() { (self.progress)(share(self.at, &self.length), &self.status); }
    }
}

fn with_python(audio: &Path, o: &Options, progress: &mut dyn FnMut(f32, &str)) -> Result<Transcript, String> {
    let whisper = o.engine == "faster-whisper";
    let python = python().filter(|p| if whisper { p.whisper } else { p.vosk })
        .ok_or_else(|| format!("{0} is not installed. Install Python 3 if needed, then run: python -m pip install {0}", o.engine))?;
    let (path, only) = model(if whisper { WHISPER } else { VOSK }, o, progress)?;
    let language = o.language.clone().or(Some(only).filter(|l| !l.is_empty()));
    let decoder = Decoder::open(audio)?;
    let mut listener = Listener { words: Vec::new(), language: language.clone().unwrap_or_default(), status: String::new(), at: 0.0, length: decoder.length.clone(), progress };
    let pieces = Pieces::new(decoder, if whisper { 300 } else { 30 });
    let request = json!({"task": o.engine, "model": path, "language": language, "prompt": o.prompt});
    python.run(request, move |to| send(pieces, to), &mut |v| listener.hear(v))?;
    Ok(Transcript { language: listener.language, words: listener.words })
}

fn with_ffmpeg(audio: &Path, o: &Options, progress: &mut dyn FnMut(f32, &str)) -> Result<Transcript, String> {
    if !has_whisper_filter() { return Err("This FFmpeg was built without Whisper. Install a \"full\" build of FFmpeg 8 or later, or choose another engine.".into()); }
    let (path, only) = model(GGML, o, progress)?;
    let language = o.language.clone().unwrap_or(only);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name.contains([':', '\\', '\'', ',', ';', '[', ']', '=']) { return Err(format!("Rename {name}: FFmpeg cannot open a model with punctuation in its name.")); }
    let code = if language.is_empty() { "auto" } else { &language };
    // Whisper hears 30 seconds at a time, so shorter buffers would only cut more words.
    let filter = format!(",whisper=model={name}:language={code}:queue=30:use_gpu=false:format=json:destination=-");
    let threads = cores().to_string();
    let mut c = decode(audio, &filter)?;
    // FFmpeg's option syntax cannot hold "D:\..." safely, so it is started where the model is.
    c.current_dir(path.parent().unwrap_or(Path::new("."))).args(["-filter_threads", &threads, "-f", "null", if cfg!(windows) { "NUL" } else { "/dev/null" }]);
    let mut child = Running(c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Could not start FFmpeg: {e}"))?);
    let length = Length::default();
    let messages = watch(child.0.stderr.take().expect("piped"), length.clone(), |_| {});
    progress(0.0, "Transcribing");
    let mut words = Vec::new();
    for line in BufReader::new(child.0.stdout.take().expect("piped")).split(b'\n').map_while(Result::ok) {
        if let Some(segment) = filter_line(&String::from_utf8_lossy(&line)) {
            words.extend(json_words(&segment));
            progress(share(segment["end"].as_f64().unwrap_or(0.0), &length), "Transcribing");
        }
    }
    let status = child.0.wait().map_err(|e| format!("FFmpeg did not finish: {e}"))?;
    let tail = messages.join().unwrap_or_default();
    if !status.success() {
        if tail.iter().any(|l| l.contains("whisper context") || l.contains("Failed to process audio")) { return Err(format!("FFmpeg could not use the model {name}. It may be damaged, or too large for this computer's memory.")); }
        return Err(explain(audio, &tail));
    }
    Ok(Transcript { language, words })
}

/// FFmpeg writes one object per line but does not escape quotes in the text, so
/// the line is taken apart by position rather than parsed.
fn filter_line(line: &str) -> Option<Value> {
    let rest = line.trim().strip_prefix("{\"start\":")?;
    let (start, rest) = rest.split_once(",\"end\":")?;
    let (end, text) = rest.split_once(",\"text\":\"")?;
    let ms = |s: &str| s.trim().parse::<f64>().ok().map(|v| v / 1000.0);
    Some(json!({"start": ms(start)?, "end": ms(end)?, "text": text.strip_suffix("\"}")?}))
}

fn with_whisper_cpp(audio: &Path, o: &Options, progress: &mut dyn FnMut(f32, &str)) -> Result<Transcript, String> {
    let program = whisper_cpp().ok_or("whisper.cpp was not found. Get whisper-cli from github.com/ggml-org/whisper.cpp/releases and put it on PATH, or set ARCX_WHISPER_CPP to it.")?;
    let (path, only) = model(GGML, o, progress)?;
    let language = o.language.clone().unwrap_or(only);
    progress(0.0, "Preparing the sound");
    let sound = Temp::new("wav")?;
    let made = decode(audio, "")?.args(["-c:a", "pcm_s16le", "-y"]).arg(&sound.0).stdin(Stdio::null()).stdout(Stdio::null()).output().map_err(|e| format!("Could not start FFmpeg: {e}"))?;
    if !made.status.success() {
        let tail: Vec<String> = String::from_utf8_lossy(&made.stderr).lines().map(String::from).collect();
        return Err(explain(audio, &tail));
    }
    let answer = Temp(sound.0.with_extension("json"));
    let mut c = command(&program);
    c.arg("-m").arg(&path).arg("-f").arg(&sound.0).arg("-of").arg(sound.0.with_extension(""))
        .args(["-ojf", "-pp", "-t", &cores().to_string(), "-l", if language.is_empty() { "auto" } else { &language }]);
    if let Some(p) = o.prompt.as_ref().filter(|p| !p.trim().is_empty()) { c.args(["--prompt", p]); }
    let mut child = Running(c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Could not start whisper.cpp: {e}"))?);
    let mut last = String::new();
    for line in BufReader::new(child.0.stderr.take().expect("piped")).split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line).trim().to_string();
        if let Some(p) = line.split_once("progress =").and_then(|p| p.1.trim().trim_end_matches('%').parse::<f32>().ok()) { progress((p / 100.0).min(0.99), "Transcribing"); }
        if !line.is_empty() { last = line; }
    }
    let status = child.0.wait().map_err(|e| format!("whisper.cpp did not finish: {e}"))?;
    let json = std::fs::read(&answer.0).ok().filter(|_| status.success()).ok_or_else(|| format!("whisper.cpp failed: {last}"))?;
    let v: Value = serde_json::from_str(&String::from_utf8_lossy(&json)).map_err(|e| format!("whisper.cpp gave an answer ArcX cannot read: {e}"))?;
    Ok(Transcript { language: v["result"]["language"].as_str().unwrap_or(&language).into(), words: token_words(&v) })
}

/// whisper.cpp times pieces of words. A piece that starts with a space starts a word.
fn token_words(v: &Value) -> Vec<Word> {
    let mut quiet = |_: f32, _: &str| {};
    let mut all = Listener { words: Vec::new(), language: String::new(), status: String::new(), at: 0.0, length: Length::default(), progress: &mut quiet };
    for segment in v["transcription"].as_array().into_iter().flatten() {
        let mut first = true;
        for token in segment["tokens"].as_array().into_iter().flatten() {
            let text = token["text"].as_str().unwrap_or("");
            // Control tokens such as [_BEG_] and <|en|>.
            if text.trim().is_empty() || text.starts_with("[_") || text.starts_with("<|") { continue; }
            let time = |k: &str| token["offsets"][k].as_f64().or(segment["offsets"][k].as_f64()).unwrap_or(0.0) / 1000.0;
            let text = if std::mem::take(&mut first) { format!(" {}", text.trim_start()) } else { text.to_string() };
            all.hear(&json!({"word": [time("from"), time("to"), text]}));
        }
    }
    all.words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::on_path;
    use crate::python::converse;
    use crate::tests::{make, setup};

    fn wants(engine: &str, model: &str) -> Options { Options { engine: engine.into(), model: model.into(), ..Options::default() } }

    /// Runs a stand-in for the helper that speaks the same protocol.
    fn fake(script: &str, audio: &Path) -> (Result<(), String>, Vec<Word>, Vec<(f32, String)>) {
        let python = on_path(&format!("python{}", std::env::consts::EXE_SUFFIX)).remove(0);
        let mut c = command(&python);
        c.args(["-I", "-u", "-c", script]);
        let decoder = Decoder::open(audio).unwrap();
        let mut seen = Vec::new();
        let mut progress = |p: f32, s: &str| seen.push((p, s.to_string()));
        let mut l = Listener { words: vec![], language: String::new(), status: String::new(), at: 0.0, length: decoder.length.clone(), progress: &mut progress };
        let pieces = Pieces::new(decoder, 4);
        let result = converse(c, move |to| send(pieces, to), &mut |v| l.hear(v));
        let words = std::mem::take(&mut l.words);
        (result, words, seen)
    }

    const FAKE: &str = r#"
import sys, json, struct
say = lambda **k: print(json.dumps(k), flush=True)
say(status="Loading the model")
print("a library printing noise")
total = 0
while True:
    size = struct.unpack("<I", sys.stdin.buffer.read(4))[0]
    if size == 0: break
    assert len(sys.stdin.buffer.read(size)) == size
    say(word=[total / 32000, total / 32000 + 0.5, " piece"])
    total += size
    say(seconds=total / 32000)
say(word=[9.0, 9.3, " twenty"]); say(word=[9.3, 9.6, "-one"]); say(word=[9.6, 9.8, "%"])
say(language="en"); say(done=True)
"#;

    #[test]
    fn helper_protocol_carries_sound_words_and_progress() {
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=10"]);
        let (result, words, seen) = fake(FAKE, &sound.0);
        result.unwrap();
        assert!(words.len() >= 4);
        let last = words.last().unwrap();
        assert_eq!((last.w.as_str(), last.t), ("twenty-one%", 9.0));
        assert!((last.d - 0.8).abs() < 1e-9);
        assert!(seen.windows(2).all(|p| p[0].0 <= p[1].0) && seen.last().unwrap().0 > 0.9, "{seen:?}");
    }

    #[test]
    fn a_failing_helper_is_explained() {
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=10"]);
        let (r, ..) = fake("print('{\"error\": \"this computer ran out of memory\"}')", &sound.0);
        assert!(r.unwrap_err().contains("out of memory"));
        let (r, ..) = fake("import sys; sys.stderr.write('dll missing'); sys.exit(3)", &sound.0);
        assert!(r.unwrap_err().contains("dll missing"));
        let silent = make("mp4", &["-f", "lavfi", "-i", "color=s=32x32:r=10:d=0.5"]);
        let (r, ..) = fake(FAKE, &silent.0);
        assert!(r.unwrap_err().contains("no sound"), "the sound's own problem is the one reported");
    }

    #[test]
    fn a_missing_model_is_named_with_its_size_and_source() {
        setup();
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=1"]);
        for (engine, id, size, source) in [("vosk", "vosk-model-small-hi-0.22", "44 MB", "alphacephei.com"), ("ffmpeg", "tiny.en", "78 MB", "ggerganov/whisper.cpp"), ("faster-whisper", "medium.en", "1531 MB", "Systran/faster-whisper-medium.en")] {
            if !engines().iter().any(|e| e.id == engine && e.installed) { continue; }
            let e = transcribe(&sound.0, &wants(engine, id), &mut |_, _| {}).unwrap_err();
            for part in [id, size, source] { assert!(e.contains(part), "{part}: {e}"); }
        }
    }

    #[test]
    fn bad_choices_are_explained() {
        setup();
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=1"]);
        let run = |o: Options| transcribe(&sound.0, &o, &mut |_, _| {}).unwrap_err();
        assert!(run(wants("siri", "")).contains("faster-whisper"));
        assert!(run(Options { language: Some("en:x=1".into()), ..wants("ffmpeg", "") }).contains("language code"));
        let mut quiet = |_: f32, _: &str| {};
        assert!(model(VOSK, &wants("vosk", "huge"), &mut quiet).unwrap_err().contains("vosk-model-small-en-us"));
        let hindi = |m: &str| Options { language: Some("hi".into()), ..wants("vosk", m) };
        assert!(model(VOSK, &hindi("vosk-model-small-en-us-0.15"), &mut quiet).unwrap_err().contains("only understands"));
        assert!(model(VOSK, &hindi(""), &mut quiet).unwrap_err().contains("vosk-model-small-hi-0.22"), "the language picks the model");
    }

    /// Proves that FFmpeg accepts the filter as written and finds the model file.
    #[test]
    fn ffmpeg_reports_a_damaged_model() {
        setup();
        if !has_whisper_filter() { return; }
        let dir = folder().join("ggml");
        std::fs::create_dir_all(&dir).unwrap();
        let junk = Temp(dir.join("ggml-damaged.bin"));
        std::fs::write(&junk.0, [7u8; 4096]).unwrap();
        let sound = make("wav", &["-f", "lavfi", "-i", "sine=d=1"]);
        let e = transcribe(&sound.0, &wants("ffmpeg", "damaged"), &mut |_, _| {}).unwrap_err();
        assert!(e.contains("could not use the model ggml-damaged.bin"), "{e}");
    }

    #[test]
    fn reads_filter_lines_with_bare_quotes() {
        let v = filter_line("{\"start\":1200,\"end\":2400,\"text\":\"She said \"go\", twice\"}\r").unwrap();
        let w = json_words(&v);
        assert_eq!(w.iter().map(|w| w.w.as_str()).collect::<Vec<_>>(), ["She", "said", "\"go\",", "twice"]);
        assert!((w[0].t - 1.2).abs() < 1e-9 && (w[3].t + w[3].d - 2.4).abs() < 1e-9);
        assert!(filter_line("size=N/A").is_none());
    }

    #[test]
    fn joins_whisper_cpp_tokens_into_words() {
        let t = |a: u32, b: u32, s: &str| json!({"text": s, "offsets": {"from": a, "to": b}});
        let v = json!({"transcription": [{"offsets": {"from": 0, "to": 900}, "tokens": [t(0, 0, "[_BEG_]"), t(0, 300, " Arc"), t(300, 500, "X"), t(500, 500, ","), t(600, 900, " hi"), t(900, 900, "[_TT_45]")]},
            {"offsets": {"from": 900, "to": 1500}, "tokens": [t(900, 1200, "你"), t(1200, 1500, "好"), t(1500, 1500, "。")]}]});
        assert_eq!(token_words(&v).iter().map(|w| w.w.as_str()).collect::<Vec<_>>(), ["ArcX,", "hi", "你", "好。"]);
    }

    /// Says a sentence with a Windows voice and recognises it with every engine and
    /// model already here. Downloads nothing.
    #[test]
    #[ignore = "needs a speech model on this computer"]
    fn recognises_real_speech() {
        setup();
        let voice = crate::voices().into_iter().find(|v| v.engine == "windows").expect("a Windows voice");
        let speech = Temp::new("wav").unwrap();
        let script = "The quick brown fox jumps over the lazy dog. Every morning, she walks along the river and counts the boats.";
        crate::speak(script, &voice.id, 1.0, &speech.0).unwrap();
        let mut tried = 0;
        for e in engines().iter().filter(|e| e.installed && e.offline) {
            for m in e.models.iter().filter(|m| m.installed) {
                let start = std::time::Instant::now();
                let mut steps = 0;
                let t = transcribe(&speech.0, &wants(&e.id, &m.id), &mut |_, _| steps += 1).unwrap();
                println!("{} {} {:?} {} steps, {}: {}", e.id, m.id, start.elapsed(), steps, t.language, crate::join(&t.words));
                println!("{:?}", &t.words[..5]);
                let said: Vec<String> = t.words.iter().map(|w| crate::words::plain(&w.w)).collect();
                let hits = script.split(' ').filter(|w| said.contains(&crate::words::plain(w))).count();
                assert!(hits >= 17, "{hits} of 20 words");
                assert!(t.words.windows(2).all(|p| p[0].t <= p[1].t));
                tried += 1;
            }
        }
        assert!(tried > 0, "no model is installed");
        // The same sound in two-second pieces must keep its place in time.
        let Some((python, path)) = python().zip(WHISPER.iter().find_map(Entry::locate)) else { return };
        let mut quiet = |_: f32, _: &str| {};
        let mut l = Listener { words: vec![], language: String::new(), status: String::new(), at: 0.0, length: Length::default(), progress: &mut quiet };
        let pieces = Pieces::new(Decoder::open(&speech.0).unwrap(), 3);
        python.run(json!({"task": "faster-whisper", "model": path, "language": "en", "prompt": null}), move |to| send(pieces, to), &mut |v| l.hear(v)).unwrap();
        let whole = transcribe(&speech.0, &Options { language: Some("en".into()), ..wants("faster-whisper", "") }, &mut |_, _| {}).unwrap();
        let river = |words: &[Word]| words.iter().find(|w| w.w.starts_with("river")).unwrap_or_else(|| panic!("{words:?}")).t;
        assert!((river(&l.words) - river(&whole.words)).abs() < 0.3, "{} {}", river(&l.words), river(&whole.words));
    }
}
