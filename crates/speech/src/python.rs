//! The person's own Python: what it has installed, and running the helper in it.

use crate::process::{command, cores, on_path, Running};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

const HELPER: &str = include_str!("helper.py");

/// `-I` keeps the current folder and PYTHON* variables from slipping other code in,
/// but also hides packages installed with `pip install --user`, so those are added back.
const USER_PACKAGES: &str = "import sys,site;site.addsitedir(site.getusersitepackages());";

/// Reports packages whose files and own requirements are all present. Importing
/// them would be surer but takes seconds.
const PROBE: &str = r#"
import json
from importlib.util import find_spec
def has(*names): return all(find_spec(n) for n in names)
print(json.dumps({
    "python": True,
    "faster-whisper": has("faster_whisper", "ctranslate2", "tokenizers", "onnxruntime", "av", "numpy", "huggingface_hub", "tqdm"),
    "vosk": has("vosk", "cffi", "srt", "requests", "tqdm"),
    "piper": has("piper", "onnxruntime", "numpy"),
}))"#;

#[derive(Clone, Debug)]
pub struct Python {
    pub program: PathBuf,
    /// Chosen launcher options, such as `-3` for `py`.
    first: Vec<&'static str>,
    pub whisper: bool,
    pub vosk: bool,
    pub piper: bool,
}

static FOUND: Mutex<Option<Option<Arc<Python>>>> = Mutex::new(None);

/// The Python with the most speech packages. Looked up once per run of ArcX.
pub fn python() -> Option<Arc<Python>> {
    // Holding the lock makes simultaneous callers wait for one search instead of each starting their own.
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    found.get_or_insert_with(search).clone()
}

pub fn forget() {
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn search() -> Option<Arc<Python>> {
    let mut candidates: Vec<(PathBuf, Vec<&'static str>)> = Vec::new();
    if let Some(p) = std::env::var_os("ARCX_PYTHON").filter(|p| !p.is_empty()) {
        candidates.push((p.into(), vec![]));
    } else {
        for (name, first) in [("python", vec![]), ("python3", vec![]), ("py", vec!["-3"])] {
            for path in on_path(&format!("{name}{}", std::env::consts::EXE_SUFFIX)) {
                if !candidates.iter().any(|c| c.0 == path) { candidates.push((path, first.clone())); }
            }
        }
    }
    // Without a Store Python, the Store's aliases start its installer page instead, so they are tried last.
    let (store, real): (Vec<_>, Vec<_>) = candidates.into_iter().partition(|c| c.0.components().any(|p| p.as_os_str().eq_ignore_ascii_case("WindowsApps")));
    best(real).filter(|p| p.whisper || p.vosk || p.piper).or_else(|| best(store))
}

fn best(candidates: Vec<(PathBuf, Vec<&'static str>)>) -> Option<Arc<Python>> {
    let probes: Vec<_> = candidates.into_iter().map(|(p, first)| std::thread::spawn(move || probe(p, first))).collect();
    let found: Vec<Python> = probes.into_iter().filter_map(|t| t.join().ok()?).collect();
    // The first wins a tie, which is the one the person gets when typing "python".
    let score = |p: &Python| u8::from(p.whisper) + u8::from(p.vosk) + u8::from(p.piper);
    let most = found.iter().map(score).max()?;
    found.into_iter().find(|p| score(p) == most).map(Arc::new)
}

fn probe(program: PathBuf, first: Vec<&'static str>) -> Option<Python> {
    let out = command(&program).args(&first).args(["-I", "-c", &format!("{USER_PACKAGES}{PROBE}")])
        .stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    let has = |k: &str| v[k] == true;
    if !has("python") { return None; }
    Some(Python { program, first, whisper: has("faster-whisper"), vosk: has("vosk"), piper: has("piper") })
}

impl Python {
    fn start(&self) -> Command {
        // The helper arrives on stdin after the request, so it needs no file on disk.
        let boot = format!("{USER_PACKAGES}import json;request=json.loads(sys.stdin.buffer.readline());exec(compile(sys.stdin.buffer.read(request['script']),'arcx-helper','exec'))");
        let threads = cores().to_string();
        let mut c = command(&self.program);
        c.args(&self.first).args(["-I", "-u", "-c", &boot])
            .env("HF_HUB_OFFLINE", "1").env("TRANSFORMERS_OFFLINE", "1").env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("OMP_NUM_THREADS", &threads).env("OPENBLAS_NUM_THREADS", &threads);
        c
    }

    /// Runs one helper task. `feed` writes the sound, and `each` receives every answer.
    pub fn run<F>(&self, mut request: Value, feed: F, each: &mut dyn FnMut(&Value)) -> Result<(), String>
    where F: FnOnce(&mut ChildStdin) -> Result<(), String> + Send + 'static {
        request["script"] = json!(HELPER.len());
        request["threads"] = json!(cores());
        converse(self.start(), move |to| {
            to.write_all(format!("{request}\n{HELPER}").as_bytes()).map_err(|_| CLOSED)?;
            feed(to)
        }, each)
    }
}

/// What a feeder answers when the engine has gone. The engine's own message says why.
pub const CLOSED: &str = "The speech engine closed early.";

/// Talks to a helper: `feed` on its own thread, answers on this one, so neither side
/// can block the other.
pub fn converse<F>(mut program: Command, feed: F, each: &mut dyn FnMut(&Value)) -> Result<(), String>
where F: FnOnce(&mut ChildStdin) -> Result<(), String> + Send + 'static {
    let child = program.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("Could not start {}: {e}", Path::new(program.get_program()).display()))?;
    let mut child = Running(child);
    let mut stdin = child.0.stdin.take().expect("piped");
    let feeder = std::thread::spawn(move || feed(&mut stdin));
    let mut stderr = child.0.stderr.take().expect("piped");
    let complaints = std::thread::spawn(move || {
        let mut all = Vec::new();
        // Only the end matters, but the pipe has to be emptied or the engine stalls.
        let mut part = [0; 4096];
        while let Ok(n @ 1..) = stderr.read(&mut part) {
            all.extend_from_slice(&part[..n]);
            if all.len() > 16_384 { all.drain(..8192); }
        }
        String::from_utf8_lossy(&all).trim().lines().last().unwrap_or("").to_string()
    });
    let (mut done, mut failure) = (false, None);
    for line in BufReader::new(child.0.stdout.take().expect("piped")).split(b'\n').map_while(Result::ok) {
        let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
        if let Some(e) = v["error"].as_str() { failure = Some(e.to_string()); }
        done |= v["done"] == true;
        each(&v);
    }
    let status = child.0.wait().map_err(|e| format!("The speech engine did not finish: {e}"))?;
    let fed = feeder.join().unwrap_or_else(|_| Err("Sending sound to the speech engine failed.".into()));
    let complaint = complaints.join().unwrap_or_default();
    // Unreadable sound also makes the engine complain, but it is not the engine's fault.
    if let Err(e) = &fed { if e != CLOSED { return fed; } }
    if let Some(e) = failure { return Err(format!("The speech engine failed: {e}")); }
    if !done {
        let why = if complaint.is_empty() { format!("{status}. The computer may be out of memory; try a smaller model") } else { complaint };
        return Err(format!("The speech engine stopped before it finished: {why}"));
    }
    fed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::Temp;

    #[test]
    fn python_is_found_once_and_the_helper_runs() {
        crate::tests::setup();
        let Some(p) = python() else { return println!("no Python here") };
        println!("{p:?}, {} cores", cores());
        assert!(Arc::ptr_eq(&p, &python().unwrap()));
        let e = p.run(json!({"task": "nonsense"}), |_| Ok(()), &mut |_| {}).unwrap_err();
        assert!(e.contains("KeyError"), "the helper itself parsed and answered: {e}");
    }

    #[test]
    fn engines_report_an_unusable_model_folder() {
        crate::tests::setup();
        let Some(p) = python() else { return };
        for (task, here) in [("faster-whisper", p.whisper), ("vosk", p.vosk)] {
            if !here { continue; }
            let e = p.run(json!({"task": task, "model": "no-such-folder", "language": null, "prompt": null}), |_| Ok(()), &mut |_| {}).unwrap_err();
            println!("{task}: {e}");
            assert!(e.starts_with("The speech engine failed"), "{e}");
        }
    }

    #[test]
    fn unpacks_a_checked_archive() {
        crate::tests::setup();
        let Some(p) = python() else { return };
        let zip = Temp::new("zip").unwrap();
        let make = "import sys,zipfile,hashlib\nz=zipfile.ZipFile(sys.argv[1],'w'); z.writestr('other-name/am/final.mdl','x'); z.close()\nprint(hashlib.md5(open(sys.argv[1],'rb').read()).hexdigest())";
        let out = command(&p.program).args(["-I", "-c", make]).arg(&zip.0).output().unwrap();
        let md5 = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let target = zip.0.with_extension("model");
        let e = crate::models::unpack(&p, &zip.0, &target, &"0".repeat(32)).unwrap_err();
        assert!(e.contains("damaged") && !target.exists(), "{e}");
        crate::models::unpack(&p, &zip.0, &target, &md5).unwrap();
        assert!(crate::models::is_vosk(&target));
        std::fs::remove_dir_all(&target).unwrap();
    }
}
