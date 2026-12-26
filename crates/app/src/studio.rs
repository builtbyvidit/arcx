//! An open project: the file, its history, the drawing engine and the jobs that
//! are running. The command line, the editor and the agent interface all work
//! through this, so a change made by one is seen by the others.

use crate::export::{self, Options};
use crate::footage::Clips;
use crate::journal::Journal;
use arcx_core::ops;
use arcx_core::project::{Credit, Issue, Project};
use arcx_draw::{Canvas, Engine, Footage};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

pub struct Studio {
    pub path: PathBuf,
    /// Folder that `src` paths are relative to.
    pub base: PathBuf,
    pub engine: Engine,
    clips: Arc<Clips>,
    state: Mutex<State>,
    listeners: Mutex<Vec<SyncSender<String>>>,
    jobs: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    next_job: AtomicU64,
    /// Preview canvases by size, so a thread can reuse the last frame's layers.
    canvases: Mutex<VecDeque<Canvas>>,
    mix: Mutex<Option<u64>>,
}

struct State {
    project: Project,
    /// Counts up with every change seen by this program.
    rev: u64,
    journal: Journal,
    saved: Option<SystemTime>,
    /// The drag that made the last change, so its later steps join the same undo step.
    gesture: Option<String>,
}

/// What went wrong, with the individual problems when there are any.
#[derive(Debug, Clone, Default)]
pub struct Failure { pub message: String, pub issues: Vec<Issue> }

impl From<String> for Failure { fn from(message: String) -> Failure { Failure { message, issues: Vec::new() } } }
impl From<&str> for Failure { fn from(message: &str) -> Failure { message.to_string().into() } }
impl From<Vec<Issue>> for Failure {
    fn from(issues: Vec<Issue>) -> Failure {
        Failure { message: format!("{} problem{} in the project", issues.len(), if issues.len() == 1 { "" } else { "s" }), issues }
    }
}
impl Failure {
    pub fn json(&self) -> Value { json!({"error": self.message, "issues": self.issues}) }
    pub fn text(&self) -> String {
        let mut out = self.message.clone();
        for i in &self.issues {
            out += &format!("\n  {}: {}", i.path, i.problem);
            if !i.fix.is_empty() { out += &format!(" ({})", i.fix); }
        }
        out
    }
}

struct Shared(Arc<Clips>);
impl Footage for Shared {
    fn size(&self, src: &str) -> Result<(u32, u32), String> { self.0.size(src) }
    fn duration(&self, src: &str) -> Result<f64, String> { self.0.duration(src) }
    fn frame(&self, clip: &str, src: &str, t: f64, w: u32, h: u32) -> Result<Arc<tiny_skia::Pixmap>, String> { self.0.frame(clip, src, t, w, h) }
}

/// Decoded pictures kept in memory. `ARCX_MEMORY_MB` overrides it.
fn picture_budget() -> usize {
    std::env::var("ARCX_MEMORY_MB").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(96).clamp(16, 4096) << 20
}

pub fn load(path: &Path) -> Result<Project, Failure> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    Ok(Project::parse(text.trim_start_matches('\u{feff}'))?)
}

/// Writes beside the target and renames, so a crash never leaves half a project.
pub fn save(path: &Path, project: &Project) -> Result<(), String> {
    let part = path.with_extension("json.part");
    std::fs::write(&part, project.to_json() + "\n").and_then(|_| std::fs::rename(&part, path))
        .map_err(|e| format!("cannot save {}: {e}", path.display()))
}

impl Studio {
    pub fn open(path: &Path) -> Result<Studio, Failure> {
        let project = load(path)?;
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let base = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let clips = Arc::new(Clips::new(base.clone(), export::threads(0)));
        let fonts = Some(base.join("fonts")).filter(|p| p.is_dir());
        let saved = modified(&path);
        let journal = Journal::of(&path);
        Ok(Studio {
            engine: Engine::new(base.clone(), fonts, picture_budget(), Box::new(Shared(clips.clone()))),
            path, base, clips,
            state: Mutex::new(State { project, rev: 1, journal, saved, gesture: None }),
            listeners: Mutex::default(), jobs: Mutex::default(), next_job: AtomicU64::new(1),
            canvases: Mutex::default(), mix: Mutex::default(),
        })
    }

    pub fn project(&self) -> (Project, u64) {
        let s = self.state.lock().expect("project");
        (s.project.clone(), s.rev)
    }

    /// The project as it is drawn and heard: with the blanks in its texts filled.
    pub fn filled(&self) -> Result<(Project, u64), Failure> {
        let (project, rev) = self.project();
        Ok((project.filled(&serde_json::Map::new())?, rev))
    }

    /// Exports at another frame rate without changing the file.
    pub fn pace(&self, fps: f64) -> Result<(), Failure> {
        let mut s = self.state.lock().expect("project");
        let next = Project { fps, ..s.project.clone() };
        s.project = Project::parse(&next.to_json())?;
        Ok(())
    }

    pub fn summary(&self) -> Value {
        let s = self.state.lock().expect("project");
        json!({"project": s.project, "rev": s.rev, "path": self.path, "length": s.project.length(), "canUndo": s.journal.can_undo(), "canRedo": s.journal.can_redo()})
    }

    /// Applies one undoable batch, saves it and tells everyone who is watching.
    pub fn edit(&self, label: &str, by: &str, list: &[Value]) -> Result<(), Failure> { self.drag(label, by, list, None) }

    /// Like `edit`, but calls in a row with the same `gesture` make one undo step.
    pub fn drag(&self, label: &str, by: &str, list: &[Value], gesture: Option<&str>) -> Result<(), Failure> {
        self.change(by, |s| {
            let next = ops::apply(&s.project, list)?;
            if next == s.project { return Ok(None); }
            if gesture.is_none() || s.gesture.as_deref() != gesture { s.journal.record(label, &s.project)?; }
            s.gesture = gesture.map(String::from);
            Ok(Some((label.to_string(), next)))
        })
    }

    /// Swaps in a project worked out elsewhere, as one undoable step.
    pub fn replace(&self, label: &str, by: &str, next: Project) -> Result<(), Failure> {
        let next = Project::parse(&next.to_json())?;
        self.change(by, |s| {
            if next == s.project { return Ok(None); }
            s.journal.record(label, &s.project)?;
            s.gesture = None;
            Ok(Some((label.to_string(), next)))
        })
    }

    pub fn undo(&self, by: &str) -> Result<String, Failure> { self.step(by, true) }
    pub fn redo(&self, by: &str) -> Result<String, Failure> { self.step(by, false) }

    fn step(&self, by: &str, back: bool) -> Result<String, Failure> {
        let mut said = String::new();
        self.change(by, |s| {
            let (label, next) = if back { s.journal.undo(&s.project)? } else { s.journal.redo(&s.project)? };
            s.gesture = None;
            said = format!("{} {}", if back { "Undo" } else { "Redo" }, label.to_lowercase());
            Ok(Some((said.clone(), next)))
        })?;
        Ok(said)
    }

    fn change(&self, by: &str, act: impl FnOnce(&mut State) -> Result<Option<(String, Project)>, Failure>) -> Result<(), Failure> {
        let mut s = self.state.lock().expect("project");
        if let Some(news) = self.catch_up(&mut s)? { self.tell("project", news); }
        let Some((label, next)) = act(&mut s)? else { return Ok(()) };
        save(&self.path, &next)?;
        s.project = next;
        s.rev += 1;
        s.saved = modified(&self.path);
        // Lets an editor in another window say who made this change.
        let _ = self.scratch().map(|d| std::fs::write(d.join("last-edit.json"), json!({"by": by, "label": label}).to_string()));
        let rev = s.rev;
        drop(s);
        self.tell("project", json!({"rev": rev, "by": by, "label": label}));
        Ok(())
    }

    /// Picks up a project file that an agent or a text editor wrote directly.
    pub fn reload_if_touched(&self) -> Result<bool, Failure> {
        let told = self.catch_up(&mut self.state.lock().expect("project"))?;
        if let Some(news) = &told { self.tell("project", news.clone()); }
        Ok(told.is_some())
    }

    /// Reads the file again if it changed, and gives the news to pass on. The
    /// caller holds the project all the while: an edit between looking at the
    /// file and taking it over would be undone.
    fn catch_up(&self, s: &mut State) -> Result<Option<Value>, Failure> {
        let now = modified(&self.path);
        if now.is_none() || s.saved == now { return Ok(None); }
        let project = load(&self.path)?;
        s.saved = now;
        if project == s.project { return Ok(None); }
        let (by, label) = self.last_edit(now).unwrap_or_else(|| ("file".into(), "File change".into()));
        // Another ArcX has already recorded its own step.
        if by == "file" { s.journal.record(&label, &s.project)?; }
        s.project = project;
        s.gesture = None;
        s.rev += 1;
        Ok(Some(json!({"rev": s.rev, "by": by, "label": label})))
    }

    /// Who last wrote the project file, if it was another ArcX.
    fn last_edit(&self, saved: Option<SystemTime>) -> Option<(String, String)> {
        let file = arcx_core::project::own_folder(&self.base).join("last-edit.json");
        let (a, b) = (saved?, modified(&file)?);
        if a.duration_since(b).or_else(|_| b.duration_since(a)).map_or(true, |d| d.as_secs() >= 3) { return None; }
        let note: Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
        Some((note["by"].as_str()?.into(), note["label"].as_str()?.into()))
    }

    /// The frame at `t`, `width` pixels wide.
    pub fn frame(&self, t: f64, width: u32) -> Result<(tiny_skia::Pixmap, u64, Vec<String>), Failure> {
        let (project, rev) = self.filled()?;
        self.clips.pace(project.fps);
        let width = width.clamp(16, 3840) & !1;
        let height = ((width as f64 * project.height as f64 / project.width as f64 / 2.0).round() as u32 * 2).max(2);
        let mut canvas = {
            let mut pool = self.canvases.lock().expect("canvases");
            let at = pool.iter().position(|c| c.pixmap.width() == width && c.pixmap.height() == height);
            at.and_then(|i| pool.remove(i)).or_else(|| Canvas::new(width, height)).ok_or("not enough memory for the preview")?
        };
        self.engine.draw(&project, rev, t.max(0.0), &mut canvas);
        let (picture, warnings) = (canvas.pixmap.clone(), std::mem::take(&mut canvas.warnings).into_iter().collect());
        let mut pool = self.canvases.lock().expect("canvases");
        pool.push_front(canvas);
        pool.truncate(2);
        Ok((picture, rev, warnings))
    }

    /// The project's sound as a WAV file, mixed again only after a change.
    pub fn sound(&self) -> Result<PathBuf, Failure> {
        let mut mixed = self.mix.lock().expect("mix");
        let (project, rev) = self.filled()?;
        let file = self.scratch()?.join("preview.wav");
        if *mixed != Some(rev) || !file.exists() {
            arcx_av::mix(&project, &self.base, &file, None)?;
            *mixed = Some(rev);
        }
        Ok(file)
    }

    pub fn scratch(&self) -> Result<PathBuf, Failure> {
        let dir = arcx_core::project::own_folder(&self.base);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
        Ok(dir)
    }

    pub fn export(&self, o: &Options, cancel: &AtomicBool, progress: &mut dyn FnMut(f32, &str)) -> Result<Value, Failure> {
        self.export_as(&self.filled()?.0, o, cancel, progress)
    }

    /// Exports a variation of the project, such as one row of a batch.
    pub fn export_as(&self, project: &Project, o: &Options, cancel: &AtomicBool, progress: &mut dyn FnMut(f32, &str)) -> Result<Value, Failure> {
        self.clips.pace(project.fps);
        let (from, to) = o.part(project)?;
        let report = export::export(&self.engine, project, &self.base, o, &self.scratch()?, cancel, progress)?;
        progress(0.99, "Checking the result");
        let film = if o.format == "hls" { o.out.join("index.m3u8") } else { o.out.clone() };
        let findings = if matches!(o.format.as_str(), "png" | "wav") { Vec::new() } else {
            arcx_av::check(&film, &arcx_av::Expect {
                width: report.width, height: report.height, fps: project.fps, duration: to - from, audio: o.format != "gif" && arcx_av::has_sound(project, &self.base),
            })?
        };
        let mut out = serde_json::to_value(&report).map_err(|e| e.to_string())?;
        out["findings"] = serde_json::to_value(findings).map_err(|e| e.to_string())?;
        Ok(out)
    }

    /// Resolves a `src` and makes sure it stays inside the project folder.
    pub fn inside(&self, src: &str) -> Result<PathBuf, Failure> {
        let ok = !src.is_empty() && Path::new(src).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        let full = self.base.join(src);
        let real = ok.then(|| full.canonicalize().ok()).flatten().filter(|p| self.base.canonicalize().is_ok_and(|b| p.starts_with(b)));
        if real.is_some() { Ok(full) } else { Err(format!("there is no file \"{src}\" in the project folder").into()) }
    }

    pub fn media(&self) -> Vec<Value> {
        let credits = self.project().0.credits;
        let mut found = Vec::new();
        walk(&self.base, &self.base, 0, &mut found);
        found.sort();
        found.iter().filter_map(|src| self.entry(src, credits.get(src)).ok()).collect()
    }

    pub fn entry(&self, src: &str, credit: Option<&Credit>) -> Result<Value, Failure> {
        let path = self.inside(src)?;
        let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
        let mut out = match media_kind(&path) {
            Some("image") => { let (w, h) = self.engine.picture_size(src)?; json!({"kind": "image", "duration": 0, "width": w, "height": h}) }
            Some(_) => {
                let i = self.clips.info(src)?;
                let kind = if matches!(i.kind, arcx_av::Kind::Audio) { "audio" } else { "video" };
                json!({"kind": kind, "duration": i.duration, "width": i.width, "height": i.height, "fps": i.fps, "hasAudio": i.has_audio})
            }
            None => return Err(format!("{src} is not a picture, video or sound").into()),
        };
        out["src"] = json!(src);
        out["bytes"] = json!(bytes);
        if let Some(c) = credit { out["credit"] = json!(c); }
        Ok(out)
    }

    /// Notes where a stock file came from, without adding an undo step of its own.
    pub fn credit(&self, src: &str, credit: Credit, by: &str) -> Result<(), Failure> {
        let mut credits = self.project().0.credits;
        credits.insert(src.into(), credit);
        self.edit("Add stock media", by, &[json!({"op": "setProject", "props": {"credits": credits}})])
    }

    /// A small JPEG-ready picture of a media file.
    pub fn thumb(&self, src: &str, t: f64, height: u32) -> Result<Arc<tiny_skia::Pixmap>, Failure> {
        let path = self.inside(src)?;
        let height = height.clamp(16, 720);
        if media_kind(&path) == Some("image") {
            let (w, h) = self.engine.picture_size(src)?;
            return Ok(self.engine.picture(src, height as f32 * w as f32 / h.max(1) as f32, height as f32)?);
        }
        let info = self.clips.info(src)?;
        let width = ((info.width as f64 / info.height.max(1) as f64 * height as f64 / 2.0).round() as u32 * 2).max(2);
        let height = height & !1;
        let data = arcx_av::frame_at(&path, t.clamp(0.0, (info.duration - 0.05).max(0.0)), width, height)?;
        let size = tiny_skia::IntSize::from_wh(width, height).ok_or("no picture")?;
        Ok(Arc::new(tiny_skia::Pixmap::from_vec(data, size).ok_or("no picture")?))
    }

    pub fn forget(&self, src: &str) { self.clips.forget(src); self.engine.forget(src); }

    pub fn listen(&self) -> Receiver<String> {
        let (tx, rx) = std::sync::mpsc::sync_channel(256);
        self.listeners.lock().expect("listeners").push(tx);
        rx
    }

    pub fn tell(&self, event: &str, data: Value) {
        let line = format!("event: {event}\ndata: {data}\n\n");
        // A window that stopped reading is dropped rather than waited for.
        self.listeners.lock().expect("listeners").retain(|l| !matches!(l.try_send(line.clone()), Err(TrySendError::Disconnected(_) | TrySendError::Full(_))));
    }

    /// Runs `work` in the background and reports on it as `job` events.
    pub fn job<F>(self: &Arc<Self>, kind: &'static str, work: F) -> u64
    where F: FnOnce(&Studio, &AtomicBool, &mut dyn FnMut(f32, &str)) -> Result<Value, Failure> + Send + 'static {
        let id = self.next_job.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.lock().expect("jobs").insert(id, cancel.clone());
        let studio = self.clone();
        std::thread::spawn(move || {
            let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
            let mut stage = String::new();
            let mut progress = |p: f32, message: &str| {
                if last.elapsed().as_millis() < 120 && stage == message { return; }
                last = std::time::Instant::now();
                stage = message.into();
                studio.tell("job", json!({"id": id, "kind": kind, "state": "running", "progress": p, "message": message}));
            };
            progress(0.0, "Starting");
            let done = work(&studio, &cancel, &mut progress);
            studio.jobs.lock().expect("jobs").remove(&id);
            studio.tell("job", match done {
                Ok(result) => json!({"id": id, "kind": kind, "state": "done", "progress": 1, "result": result}),
                Err(f) => json!({"id": id, "kind": kind, "state": "failed", "message": f.text()}),
            });
        });
        id
    }

    pub fn cancel(&self, id: u64) -> bool {
        self.jobs.lock().expect("jobs").get(&id).map(|c| c.store(true, Ordering::Relaxed)).is_some()
    }
}

fn modified(path: &Path) -> Option<SystemTime> { std::fs::metadata(path).and_then(|m| m.modified()).ok() }

pub fn media_kind(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => "image",
        "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" | "ogv" | "mpg" | "mpeg" => "video",
        "mp3" | "wav" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "flac" => "audio",
        _ => return None,
    })
}

fn walk(base: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        // Skip hidden folders, exports, and anything that is a link to elsewhere.
        if name.starts_with('.') || out.len() >= 5000 { continue; }
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() && depth < 4 && !matches!(name.as_str(), "exports" | "node_modules" | "target") { walk(base, &path, depth + 1, out); }
        else if kind.is_file() && media_kind(&path).is_some() {
            if let Ok(rel) = path.strip_prefix(base) { out.push(rel.to_string_lossy().replace('\\', "/")); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_at_the_file_never_takes_an_edit_back() {
        let dir = std::env::temp_dir().join(format!("arcx-studio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("film.json");
        std::fs::write(&file, r#"{"arcx":1,"width":320,"height":180,"fps":25,"tracks":[{"clips":[{"id":"a","type":"text","text":"x","size":10,"start":0,"duration":1}]}]}"#).unwrap();
        let studio = Studio::open(&file).unwrap();
        let busy = AtomicBool::new(true);
        std::thread::scope(|scope| {
            for _ in 0..3 { scope.spawn(|| while busy.load(Ordering::Relaxed) { let _ = studio.reload_if_touched(); }); }
            for size in 11..90 {
                studio.drag("Resize", "test", &[json!({"op": "set", "id": "a", "props": {"size": size}})], Some("one drag")).unwrap();
                assert!(studio.project().0.to_json().contains(&format!("\"size\": {size}")), "edit {size} was taken back");
            }
            busy.store(false, Ordering::Relaxed);
        });
        studio.undo("test").unwrap();
        assert!(studio.project().0.to_json().contains("\"size\": 10"), "a drag is one step");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
