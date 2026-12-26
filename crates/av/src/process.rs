//! Finding FFmpeg and running it without ever blocking on a full pipe.

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

/// The FFmpeg program: `ARCX_FFMPEG`, then beside ArcX itself, then the PATH.
pub fn ffmpeg() -> Result<PathBuf, String> {
    if let Some(set) = std::env::var_os("ARCX_FFMPEG").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(set);
        return if path.is_file() { Ok(path) } else {
            Err(format!("ARCX_FFMPEG points to {}, which does not exist. Correct it or remove it.", path.display()))
        };
    }
    let name = exe("ffmpeg");
    beside_arcx(&name).or_else(|| on_path(&name)).ok_or_else(|| {
        "FFmpeg was not found. Install it (on Windows: winget install ffmpeg), or set ARCX_FFMPEG to its full path.".into()
    })
}

/// `ffprobe` is optional: some FFmpeg downloads leave it out.
pub(crate) fn ffprobe() -> Option<PathBuf> {
    let name = exe("ffprobe");
    let beside = ffmpeg().ok()?.with_file_name(&name);
    if beside.is_file() { Some(beside) } else { on_path(&name) }
}

fn exe(name: &str) -> String { format!("{name}{}", std::env::consts::EXE_SUFFIX) }

fn beside_arcx(name: &str) -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [dir.join(name), dir.join("ffmpeg").join(name)].into_iter().find(|p| p.is_file())
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// The major version, or `None` for development builds, which are numbered differently.
fn major_version() -> Option<u32> {
    static FOUND: OnceLock<Option<u32>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let out = command(&ffmpeg().ok()?).arg("-version").stdin(Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.split_whitespace().nth(2)?.trim_start_matches('n').split('.').next()?.parse().ok()
    })
}

pub(crate) fn has_filter(name: &str) -> bool {
    static LIST: OnceLock<String> = OnceLock::new();
    let list = LIST.get_or_init(|| {
        let Ok(ffmpeg) = ffmpeg() else { return String::new() };
        let out = command(&ffmpeg).args(["-hide_banner", "-filters"]).stdin(Stdio::null()).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    });
    list.lines().any(|l| l.split_whitespace().nth(1) == Some(name))
}

pub(crate) fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// An argument list. Paths go through `input` and `path`, which make them
/// absolute, so a file called `-y.mp4` can never be read as an option.
#[derive(Default, Clone)]
pub(crate) struct Args(pub Vec<OsString>);

impl Args {
    pub fn new() -> Args { Args::default() }
    pub fn add(mut self, parts: &[&str]) -> Args {
        self.0.extend(parts.iter().map(OsString::from));
        self
    }
    pub fn join(mut self, other: Args) -> Args {
        self.0.extend(other.0);
        self
    }
    pub fn path(mut self, path: &Path) -> Args {
        self.0.push(full(path).into_os_string());
        self
    }
    pub fn input(self, path: &Path) -> Args {
        // FFmpeg reads "%03d" in the name of a picture as a numbered sequence.
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let picture = path.extension().and_then(OsStr::to_str).is_some_and(|e| {
            ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"].contains(&e.to_lowercase().as_str())
        });
        let args = if picture && name.contains('%') { self.add(&["-f", "image2", "-pattern_type", "none"]) } else { self };
        args.add(&["-i"]).path(path)
    }
    /// A filter graph from a file, which has no length limit and needs no quoting.
    pub fn graph(self, file: &Path) -> Args {
        // Version 7 brought `-/option file`; the older spelling is due to be removed.
        let old = major_version().is_some_and(|v| v < 7);
        self.add(&[if old { "-filter_complex_script" } else { "-/filter_complex" }]).path(file)
    }
}

pub(crate) fn full(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn must_exist(path: &Path) -> Result<(), String> {
    if path.is_file() { return Ok(()); }
    Err(format!("The file {} was not found. Check the name, or add it to the project again.", path.display()))
}

#[derive(Default)]
struct Log {
    tail: VecDeque<String>,
    kept: Vec<String>,
}

/// A running FFmpeg. Its messages are read on a thread the whole time, because
/// a program blocks once nobody empties its stderr. Dropping a job kills it.
pub(crate) struct Job {
    child: Child,
    log: Arc<Mutex<Log>>,
    listener: Option<JoinHandle<()>>,
    ended: bool,
}

const TAIL: usize = 30;

impl Job {
    /// Starts FFmpeg. Log lines for which `keep` is true are returned by `finish`.
    pub fn start(args: Args, stdin: Stdio, stdout: Stdio, keep: fn(&str) -> bool) -> Result<Job, String> {
        Job::start_program(&ffmpeg()?, args, stdin, stdout, keep)
    }

    pub fn start_program(program: &Path, args: Args, stdin: Stdio, stdout: Stdio, keep: fn(&str) -> bool) -> Result<Job, String> {
        let mut child = command(program).args(args.0).stdin(stdin).stdout(stdout).stderr(Stdio::piped()).spawn()
            .map_err(|e| format!("Could not start {}: {e}. Check that FFmpeg is installed correctly.", program.display()))?;
        let stderr = child.stderr.take().expect("stderr is piped");
        let log = Arc::new(Mutex::new(Log::default()));
        let sink = log.clone();
        let listener = std::thread::spawn(move || {
            let mut from = BufReader::new(stderr);
            let mut line = Vec::new();
            while from.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                let text = String::from_utf8_lossy(&line).trim_end().to_string();
                line.clear();
                let mut log = sink.lock().unwrap();
                if keep(&text) { log.kept.push(text.clone()); }
                if log.tail.len() == TAIL { log.tail.pop_front(); }
                log.tail.push_back(text);
            }
        });
        Ok(Job { child, log, listener: Some(listener), ended: false })
    }

    pub fn stdin(&mut self) -> ChildStdin { self.child.stdin.take().expect("stdin is piped") }
    pub fn stdout(&mut self) -> ChildStdout { self.child.stdout.take().expect("stdout is piped") }

    /// Waits for a normal end and returns the kept log lines.
    pub fn finish(mut self) -> Result<Vec<String>, String> {
        let status = self.child.wait().map_err(|e| format!("Lost track of FFmpeg: {e}"))?;
        self.settle();
        if status.success() { Ok(std::mem::take(&mut self.log.lock().unwrap().kept)) } else { Err(self.reason()) }
    }

    /// Stops the program now and says what it complained about, if anything.
    pub fn abort(mut self) -> String {
        self.kill();
        self.reason()
    }

    fn kill(&mut self) {
        if self.ended { return; }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.settle();
    }

    fn settle(&mut self) {
        self.ended = true;
        if let Some(l) = self.listener.take() { let _ = l.join(); }
    }

    fn reason(&self) -> String {
        let log = self.log.lock().unwrap();
        let mut lines: Vec<&str> = log.tail.iter().map(|l| without_prefix(l)).filter(|l| !l.is_empty()).collect();
        lines.dedup();
        let from = lines.len().saturating_sub(4);
        let text = lines[from..].join(" / ");
        if text.is_empty() { "FFmpeg stopped without giving a reason".into() } else { text }
    }
}

impl Drop for Job {
    fn drop(&mut self) { self.kill(); }
}

/// Drops the "[mov,mp4 @ 000001d2...] " that starts many FFmpeg messages.
fn without_prefix(line: &str) -> &str {
    let mut rest = line.trim();
    while rest.starts_with('[') {
        match rest.split_once("] ") {
            Some((head, tail)) if head.contains(" @ ") => rest = tail.trim(),
            _ => break,
        }
    }
    rest
}

/// Runs FFmpeg to the end with nothing on its pipes.
pub(crate) fn run(args: Args, keep: fn(&str) -> bool) -> Result<Vec<String>, String> {
    Job::start(args, Stdio::null(), Stdio::null(), keep)?.finish()
}

/// A frame rate as FFmpeg should see it: 29.97 means 30000/1001.
pub(crate) fn rate(fps: f64) -> String {
    let whole = fps.ceil();
    if whole != fps && (whole * 1000.0 / 1001.0 - fps).abs() < 0.006 { format!("{whole}000/1001") } else { format!("{fps}") }
}

/// Reads until `buf` is full or the stream ends, and says how much arrived.
pub(crate) fn fill(from: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut have = 0;
    while have < buf.len() {
        match from.read(&mut buf[have..]) {
            Ok(0) => break,
            Ok(n) => have += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(have)
}

/// Passes 32-bit float samples to `each` in blocks, never a whole file at once.
pub(crate) fn samples(from: &mut impl Read, mut each: impl FnMut(&[f32]) -> Result<(), String>) -> Result<(), String> {
    let mut bytes = vec![0u8; 1 << 16];
    let mut block = Vec::with_capacity(bytes.len() / 4);
    loop {
        let n = fill(from, &mut bytes).map_err(|e| format!("Reading sound failed: {e}"))?;
        block.clear();
        block.extend(bytes[..n].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
        if !block.is_empty() { each(&block)?; }
        if n < bytes.len() { return Ok(()); }
    }
}

pub(crate) fn nothing(_: &str) -> bool { false }

/// Options every job starts with.
pub(crate) fn quiet() -> Args { Args::new().add(&["-hide_banner", "-nostdin", "-nostats", "-y", "-v", "error"]) }

/// A name beside `target` that no other job uses.
pub(crate) fn beside(target: &Path, suffix: &str) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{n}.{suffix}", std::process::id()));
    full(target).with_file_name(name)
}

/// A folder for work files that goes away with the value.
pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(target: &Path) -> Result<Scratch, String> {
        let dir = beside(target, "work");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Could not write in {}: {e}. Choose another folder.", dir.parent().unwrap_or(&dir).display()))?;
        Ok(Scratch(dir))
    }
    pub fn file(&self, name: &str) -> PathBuf { self.0.join(name) }
}

impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// Puts a finished file in its place, replacing an older one in a single step.
pub(crate) fn put_in_place(finished: &Path, target: &Path) -> Result<(), String> {
    // A virus scanner or a player often holds a file for a moment.
    let mut last = None;
    for _ in 0..15 {
        match std::fs::rename(finished, target) {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let why = last.map(|e| e.to_string()).unwrap_or_default();
    Err(format!("Could not replace {}: {why}. Close any program that has it open. The finished file is at {}.",
        target.display(), finished.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_are_removed_but_brackets_in_messages_stay() {
        assert_eq!(without_prefix("[mov,mp4 @ 000001] [x @ 2] moov atom not found"), "moov atom not found");
        assert_eq!(without_prefix("[hello] there"), "[hello] there");
    }

    #[test]
    fn rates() {
        assert_eq!(rate(30.0), "30");
        assert_eq!(rate(12.5), "12.5");
        assert_eq!(rate(29.97), "30000/1001");
        assert_eq!(rate(24000.0 / 1001.0), "24000/1001");
    }

    #[test]
    fn known_and_unknown_filters() {
        assert!(has_filter("amix"));
        assert!(!has_filter("no_such_filter"));
    }
}
