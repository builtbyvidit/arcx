//! Reading text aloud.

use crate::endpoint::Endpoint;
use crate::models::{extras, Entry, PIPER};
use crate::process::{command, ffmpeg, Running, Temp};
use crate::python::python;
use crate::words::ends_sentence;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    /// Pass this to [`speak`], such as `windows:Microsoft Zira Desktop`.
    pub id: String,
    pub name: String,
    /// Such as `en-US`; empty when unknown.
    pub language: String,
    /// `windows`, `piper` or `endpoint`.
    pub engine: String,
    pub about: String,
    /// The text never leaves this computer.
    pub offline: bool,
    /// Ready to use. Otherwise [`download_voice`] fetches it.
    pub installed: bool,
    /// Download size of a voice that is not here yet; otherwise 0.
    pub megabytes: u32,
}

/// Every voice, ready ones first. Windows is asked once per run.
pub fn voices() -> Vec<Voice> {
    let (windows, piper) = std::thread::scope(|s| {
        let windows = s.spawn(windows_voices);
        let piper = python().is_some_and(|p| p.piper);
        (windows.join().unwrap_or_default(), piper)
    });
    let mut all = windows;
    if piper {
        all.extend(PIPER.iter().map(|m| {
            let installed = m.locate().is_some();
            Voice { id: format!("piper:{}", m.id), name: m.name.into(), language: m.language().into(), engine: "piper".into(), about: m.about.into(), offline: true, installed, megabytes: if installed { 0 } else { m.megabytes } }
        }));
        all.extend(extras("piper").into_iter().map(|(id, _)| Voice {
            id: format!("piper:{id}"), language: id.split('-').next().unwrap_or("").replace('_', "-"), name: id, engine: "piper".into(), about: "Found in your models folder. Check its licence before publishing".into(), offline: true, installed: true, megabytes: 0,
        }));
    }
    let endpoint = Endpoint::current();
    all.extend(endpoint.offered_voices().into_iter().map(|name| Voice {
        id: format!("endpoint:{name}"), name, language: String::new(), engine: "endpoint".into(), about: endpoint.voice_note(), offline: false, installed: true, megabytes: 0,
    }));
    all.sort_by_key(|v| !v.installed);
    all
}

/// Speaks `text` into a 48 kHz mono WAV file. `rate` is 1 for the voice's normal pace.
pub fn speak(text: &str, voice: &str, rate: f32, out: &Path) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() { return Err("There is no text to speak.".into()); }
    if !(0.25..=4.0).contains(&rate) { return Err(format!("The speaking rate {rate} is out of range. Use 0.25 to 4, where 1 is normal.")); }
    // With no voice named, the first one that is ready, preferring one that stays on this computer.
    let first;
    let voice = if voice.is_empty() {
        let ready: Vec<Voice> = voices().into_iter().filter(|v| v.installed).collect();
        first = ready.iter().find(|v| v.offline).or(ready.first()).ok_or("No voice is installed on this computer.")?.id.clone();
        first.as_str()
    } else { voice };
    let (engine, name) = voice.split_once(':').ok_or_else(|| format!("\"{voice}\" is not a voice. Use an id from the list of voices, such as windows:Microsoft Zira Desktop."))?;
    let raw = Temp::new("wav")?;
    match engine {
        "windows" => {
            // Windows counts from -10 to 10, where 10 is three times as fast.
            let step = (10.0 * rate.ln() / 3f32.ln()).round().clamp(-10.0, 10.0) as i32;
            let answer = powershell(&json!({"text": text, "voice": name, "rate": step, "out": raw.0}))?;
            if !answer.iter().any(|v| v["done"] == true) { return Err(format!("Windows did not finish speaking with the voice {name}.")); }
            finish(&[raw], 1.0, out)
        }
        "piper" => {
            let python = python().filter(|p| p.piper).ok_or("Piper is not installed. Run: python -m pip install piper-tts")?;
            let model = match piper_entry(name) {
                Some(m) => m.locate().ok_or_else(|| format!("The voice {} is not on this computer. It is a {} MB download from {}. Download it first, or choose another voice.", m.id, m.megabytes, m.source()))?,
                None => extras("piper").into_iter().find(|m| m.0 == name).map(|m| m.1).ok_or_else(|| format!("There is no Piper voice called \"{name}\"."))?,
            };
            python.run(json!({"task": "speak", "model": model, "text": text, "rate": rate, "out": raw.0}), |_| Ok(()), &mut |_| {})?;
            finish(&[raw], 1.0, out)
        }
        "endpoint" => {
            let endpoint = Endpoint::current();
            // The service takes 4096 characters at a time, and newer models fewer.
            let parts = paragraphs(text, 1800).iter().map(|part| {
                let file = Temp::new("wav")?;
                endpoint.speak(part, name, &file.0).map(|()| file)
            }).collect::<Result<Vec<_>, String>>()?;
            finish(&parts, rate, out)
        }
        other => Err(format!("\"{other}\" is not a kind of voice. Use windows, piper or endpoint.")),
    }
}

/// Fetches a Piper voice into the models folder. Call it only once the person has agreed.
pub fn download_voice(id: &str, progress: &mut dyn FnMut(f32, &str)) -> Result<(), String> {
    let name = id.strip_prefix("piper:").unwrap_or(id);
    let entry = piper_entry(name).ok_or_else(|| format!("\"{id}\" is not a voice ArcX can download."))?;
    if entry.locate().is_some() { return Ok(()); }
    entry.download(None, progress).map(drop)
}

fn piper_entry(name: &str) -> Option<&'static Entry> { PIPER.iter().find(|m| m.id == name) }

/// Joins the parts, sets the pace and writes the final format. The file only
/// appears under its own name once it is complete.
fn finish(parts: &[Temp], rate: f32, out: &Path) -> Result<(), String> {
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    let mut name = out.as_os_str().to_owned();
    name.push(".part");
    let work = Temp(name.into());
    let mut c = command(&ffmpeg()?);
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    for p in parts { c.arg("-i").arg(&p.0); }
    let mut graph: String = (0..parts.len()).map(|i| format!("[{i}:a]aresample=48000,aformat=channel_layouts=mono[p{i}];")).collect();
    graph += &(0..parts.len()).map(|i| format!("[p{i}]")).collect::<String>();
    graph += &format!("concat=n={}:v=0:a=1", parts.len());
    if (rate - 1.0).abs() > 0.01 {
        // Each step stays between half and double, where the result sounds cleanest.
        graph += &format!(",atempo={0:.4},atempo={0:.4}", rate.sqrt());
    }
    let run = c.args(["-filter_complex", &format!("{graph}[out]"), "-map", "[out]", "-c:a", "pcm_s16le", "-ar", "48000", "-f", "wav"]).arg(&work.0)
        .output().map_err(|e| format!("Could not start FFmpeg: {e}"))?;
    if !run.status.success() {
        return Err(format!("The speech could not be saved to {}: {}", out.display(), String::from_utf8_lossy(&run.stderr).trim().lines().last().unwrap_or("")));
    }
    std::fs::rename(&work.0, out).map_err(|e| format!("Could not save {}: {e}. Is it open in another program?", out.display()))
}

/// Splits at sentence ends where possible, so that joins fall in pauses.
fn paragraphs(text: &str, most: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut sentence = String::new();
    let add = |sentence: &mut String, out: &mut Vec<String>| {
        let last = out.last_mut().expect("never empty");
        if !last.is_empty() && last.chars().count() + sentence.chars().count() > most { out.push(sentence.trim_start().to_string()); } else { last.push_str(sentence); }
        sentence.clear();
    };
    for piece in text.split_inclusive(|c: char| c.is_whitespace() || "。！？".contains(c)) {
        // Text without any break still has to be cut somewhere.
        for chunk in piece.chars().collect::<Vec<_>>().chunks(most) {
            if sentence.chars().count() + chunk.len() > most { add(&mut sentence, &mut out); }
            sentence.extend(chunk);
        }
        if ends_sentence(piece.trim_end()) || piece.ends_with('\n') { add(&mut sentence, &mut out); }
    }
    add(&mut sentence, &mut out);
    out.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

fn windows_voices() -> Vec<Voice> {
    static KNOWN: Mutex<Option<Vec<Voice>>> = Mutex::new(None);
    if !cfg!(windows) { return Vec::new(); }
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(list) = known.as_ref() { return list.clone(); }
    let Ok(found) = powershell(&json!({"list": true})) else { return Vec::new() };
    let list: Vec<Voice> = found.iter().filter_map(|v| {
        let name = v["name"].as_str()?;
        Some(Voice {
            id: format!("windows:{name}"), name: name.trim_start_matches("Microsoft ").trim_end_matches(" Desktop").into(), language: v["language"].as_str().unwrap_or("").into(), engine: "windows".into(),
            about: match v["gender"].as_str() { Some("Male") => "Built into Windows, man. Instant, but sounds synthetic", Some("Female") => "Built into Windows, woman. Instant, but sounds synthetic", _ => "Built into Windows. Instant, but sounds synthetic" }.into(),
            offline: true, installed: true, megabytes: 0,
        })
    }).collect();
    known.insert(list).clone()
}

/// Runs the fixed script with `request` on stdin, so no text ever becomes part of a command.
fn powershell(request: &Value) -> Result<Vec<Value>, String> {
    const SCRIPT: &str = include_str!("windows_voice.ps1");
    if !cfg!(windows) { return Err("Windows voices only exist on Windows.".into()); }
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let program = Path::new(&root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut child = Running(command(&program).args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("Could not start Windows PowerShell: {e}"))?);
    child.0.stdin.take().expect("piped").write_all(request.to_string().as_bytes()).map_err(|e| format!("Could not send the text to Windows: {e}"))?;
    let mut text = String::new();
    child.0.stdout.take().expect("piped").read_to_string(&mut text).map_err(|e| format!("Windows gave an unreadable answer: {e}"))?;
    let answers: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l.trim()).ok()).collect();
    match answers.iter().find_map(|v| v["error"].as_str()) {
        Some(e) => Err(format!("The Windows voice failed: {e}")),
        None => Ok(answers),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{voiced, Decoder, Pieces};
    use crate::endpoint::{configure, tests::server};
    use crate::tests::{make, setup};

    /// Start and end of the sound in a file, and its format as FFmpeg sees it.
    fn heard(path: &Path) -> (f64, f64) {
        let p = Pieces::new(Decoder::open(path).unwrap(), 60).next().unwrap().unwrap();
        voiced(&p.samples).expect("the file is not silent")
    }

    #[test]
    #[cfg(windows)]
    fn windows_voices_speak_at_the_asked_pace() {
        setup();
        let all = voices();
        let voice = &all.iter().find(|v| v.engine == "windows").expect("Windows has a voice").id;
        // Quotes and symbols that would break a command line, and letters outside ASCII.
        let text = "Prices rose \"5%\" & fell; $(Get-Date) '` café — naïve.";
        let (slow, fast) = (Temp::new("wav").unwrap(), Temp::new("wav").unwrap());
        speak(text, voice, 1.0, &slow.0).unwrap();
        speak(text, voice, 2.0, &fast.0).unwrap();
        let length = |f: &Temp| { let (a, b) = heard(&f.0); b - a };
        assert!(length(&slow) > 2.0, "{}", length(&slow));
        assert!(length(&fast) < length(&slow) * 0.75, "{} {}", length(&fast), length(&slow));
        let head = std::fs::read(&slow.0).unwrap();
        assert_eq!(u32::from_le_bytes(head[24..28].try_into().unwrap()), 48_000);
        assert!(speak("Hi", "windows:Nobody", 1.0, &slow.0).unwrap_err().contains("Windows voice failed"));
    }

    #[test]
    fn mistakes_are_explained() {
        setup();
        let out = Temp::new("wav").unwrap();
        assert!(speak(" ", "windows:x", 1.0, &out.0).unwrap_err().contains("no text"));
        assert!(speak("a", "windows:x", 9.0, &out.0).unwrap_err().contains("0.25"));
        assert!(speak("a", "zira", 1.0, &out.0).unwrap_err().contains("not a voice"));
        if python().is_some_and(|p| p.piper) {
            let e = speak("a", "piper:de_DE-thorsten-medium", 1.0, &out.0).unwrap_err();
            assert!(e.contains("63 MB") && e.contains("huggingface.co"), "{e}");
        }
    }

    #[test]
    fn online_voices_are_joined_and_paced() {
        let tone = make("wav", &["-f", "lavfi", "-i", "sine=d=2:r=24000"]);
        let wav = std::fs::read(&tone.0).unwrap();
        let (url, got) = server(vec![(200, wav.clone()), (200, wav)]);
        configure(Some(Endpoint { url, voice_model: "tts".into(), voices: vec!["nova".into()], ..Endpoint::default() }));
        let listed = voices().into_iter().any(|v| v.id == "endpoint:nova" && !v.offline);
        let out = Temp::new("wav").unwrap();
        let result = speak(&"A sentence of some length, said twice. ".repeat(60), "endpoint:nova", 2.0, &out.0);
        configure(None);
        result.unwrap();
        assert!(listed);
        let (a, b) = heard(&out.0);
        assert!((b - a - 2.0).abs() < 0.15, "two parts of 2 s at double pace: {a} {b}");
        assert!(String::from_utf8_lossy(&got.recv().unwrap()).contains("\"voice\":\"nova\""));
    }

    #[test]
    fn long_text_is_cut_between_sentences() {
        let text = "One two three. Four five six! Seven".to_string();
        assert_eq!(paragraphs(&text, 16), ["One two three.", "Four five six!", "Seven"]);
        assert_eq!(paragraphs(&"字".repeat(25), 10).iter().map(|p| p.chars().count()).collect::<Vec<_>>(), [10, 10, 5]);
    }
}
