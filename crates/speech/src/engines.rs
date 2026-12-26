//! What can turn speech into text on this computer.

use crate::endpoint::Endpoint;
use crate::models::{extras, Entry, GGML, VOSK, WHISPER};
use crate::process::{command, ffmpeg, find};
use crate::python::{forget, python};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Engine {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The program is here and can run. It still needs a model: see `Model::installed`.
    pub installed: bool,
    /// Sound never leaves the computer.
    pub offline: bool,
    pub models: Vec<Model>,
    /// What to do when it is not installed; empty when nothing is needed.
    pub setup: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    pub about: String,
    /// Download size; 0 for an online service.
    pub megabytes: u32,
    /// The files are on this computer, or the online service is set up.
    pub installed: bool,
    /// Every word is timed by the model. Otherwise times are shared out by length.
    pub words: bool,
    pub languages: String,
    /// The one to suggest first, chosen for low-end computers.
    pub recommended: bool,
}

/// Every engine ArcX can use, with what is really present. Programs are looked up
/// once per run (see [`rescan`]); models are checked on disk each time.
pub fn engines() -> Vec<Engine> {
    let (python, filter) = std::thread::scope(|s| {
        let python = s.spawn(python);
        let filter = s.spawn(has_whisper_filter);
        (python.join().unwrap_or(None), filter.join().unwrap_or(false))
    });
    let need = |package: &str| match &python {
        Some(p) => format!("Run: \"{}\" -m pip install {package}", p.program.display()),
        None => format!("Install Python 3 from python.org, then run: python -m pip install {package}"),
    };
    let whisper = python.as_ref().is_some_and(|p| p.whisper);
    let vosk = python.as_ref().is_some_and(|p| p.vosk);
    let cpp = whisper_cpp().is_some();
    let setup = |ready: bool, text: String| if ready { String::new() } else { text };
    vec![
        Engine {
            id: "faster-whisper".into(), name: "faster-whisper".into(), installed: whisper, offline: true,
            about: "Whisper tuned for ordinary processors. Best mix of accuracy, punctuation and word timing. Runs in your Python.".into(),
            models: list(WHISPER, "faster-whisper", true), setup: setup(whisper, need("faster-whisper")),
        },
        Engine {
            id: "vosk".into(), name: "Vosk".into(), installed: vosk, offline: true,
            about: "The lightest engine, with one small model per language. Good on very old PCs; no punctuation. Runs in your Python.".into(),
            models: list(VOSK, "vosk", true), setup: setup(vosk, need("vosk")),
        },
        Engine {
            id: "ffmpeg".into(), name: "FFmpeg Whisper".into(), installed: filter, offline: true,
            about: "Whisper inside FFmpeg, with nothing else to install. Times whole phrases, so word times are estimates, and a word can be lost every 30 seconds.".into(),
            models: list(GGML, "ffmpeg", false), setup: setup(filter, "Install FFmpeg 8 or later in a \"full\" build that includes whisper, or set ARCX_FFMPEG to one.".into()),
        },
        Engine {
            id: "whisper.cpp".into(), name: "whisper.cpp".into(), installed: cpp, offline: true,
            about: "Whisper as one small program, without Python. Shares its models with FFmpeg Whisper and times words.".into(),
            models: list(GGML, "whisper.cpp", true), setup: setup(cpp, "Get whisper-cli from github.com/ggml-org/whisper.cpp/releases and put it on PATH, or set ARCX_WHISPER_CPP to it.".into()),
        },
        Endpoint::current().engine(),
    ]
}

/// Looks for programs again, after the person has installed something.
pub fn rescan() {
    forget();
    *FILTER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn whisper_cpp() -> Option<PathBuf> { find("ARCX_WHISPER_CPP", "whisper-cli") }

static FILTER: Mutex<Option<bool>> = Mutex::new(None);

pub fn has_whisper_filter() -> bool {
    let mut known = FILTER.lock().unwrap_or_else(|e| e.into_inner());
    *known.get_or_insert_with(|| {
        let Ok(program) = ffmpeg() else { return false };
        let out = command(&program).args(["-hide_banner", "-h", "filter=whisper"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("whisper.cpp model"))
    })
}

fn list(entries: &[Entry], engine: &str, words: bool) -> Vec<Model> {
    let known = entries.iter().map(|m| Model {
        id: m.id.into(), name: m.name.into(), about: m.about.into(), megabytes: m.megabytes, installed: m.locate().is_some(), words,
        languages: match m.language() { "" => "About 100 languages, detected automatically".into(), code => language_name(code).into() },
        recommended: m.recommended,
    });
    let own = extras(engine).into_iter().map(|(id, _)| Model {
        name: id.clone(), id, about: "Found in your models folder".into(), megabytes: 0, installed: true, words, languages: "Unknown".into(), recommended: false,
    });
    known.chain(own).collect()
}

fn language_name(code: &str) -> &str {
    match code {
        "en" => "English", "hi" => "Hindi", "gu" => "Gujarati", "te" => "Telugu", "es" => "Spanish", "fr" => "French", "de" => "German",
        "pt" => "Portuguese", "it" => "Italian", "nl" => "Dutch", "ru" => "Russian", "uk" => "Ukrainian", "pl" => "Polish", "cs" => "Czech",
        "sv" => "Swedish", "ca" => "Catalan", "el" => "Greek", "tr" => "Turkish", "ar" => "Arabic", "fa" => "Persian", "zh" => "Chinese",
        "ja" => "Japanese", "ko" => "Korean", "vi" => "Vietnamese", "kk" => "Kazakh", "uz" => "Uzbek", "ky" => "Kyrgyz", "tg" => "Tajik",
        "ka" => "Georgian", "eo" => "Esperanto", "br" => "Breton", other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_engines_quickly_and_honestly() {
        crate::tests::setup();
        let start = std::time::Instant::now();
        let first = engines();
        let cold = start.elapsed();
        let again = std::time::Instant::now();
        assert_eq!(engines(), first);
        println!("cold {cold:?}, then {:?}", again.elapsed());
        assert!(again.elapsed().as_secs_f64() < 0.3);
        assert_eq!(first.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["faster-whisper", "vosk", "ffmpeg", "whisper.cpp", "endpoint"]);
        for e in &first {
            assert_eq!(e.installed, e.setup.is_empty(), "{}", e.id);
            for m in &e.models { assert!(!m.languages.is_empty() && !m.name.is_empty(), "{}", m.id); }
        }
        assert!(first[2].models.iter().all(|m| !m.words), "FFmpeg does not time words");
        assert!(!first[4].offline && first[4].about.contains("leaves this computer"));
        for e in &first { println!("{} installed={} models here: {:?}", e.id, e.installed, e.models.iter().filter(|m| m.installed).map(|m| &m.id).collect::<Vec<_>>()); }
    }

    #[test]
    fn a_half_downloaded_model_is_not_installed() {
        crate::tests::setup();
        let dir = crate::models::folder().join("ggml");
        std::fs::create_dir_all(&dir).unwrap();
        let file = crate::process::Temp(dir.join("ggml-large-v2-q5_0.bin"));
        std::fs::write(&file.0, b"x").unwrap();
        assert!(extras("ffmpeg").iter().any(|m| m.0 == "large-v2-q5_0"), "a model of the person's own is listed");
        let part = crate::process::Temp(dir.join("ggml-tiny-q5_1.bin"));
        std::fs::write(&part.0, b"x").unwrap();
        assert!(!list(GGML, "ffmpeg", false).iter().any(|m| m.id == "tiny-q5_1" && m.installed));
    }
}
