//! Renders a project to a file. Frames are drawn on several threads and encoded
//! in order; a frame that looks like the one before it is never drawn at all.

use arcx_av::{EncodeOptions, Encoder, Format, Preset};
use arcx_core::project::{Clip, Project};
use arcx_draw::{resolve, Canvas, Engine};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub out: PathBuf,
    /// One of `arcx_av::FORMATS`, or wav for the sound alone.
    pub format: String,
    /// draft, standard or high.
    pub preset: String,
    /// Output size relative to the project.
    pub scale: f64,
    /// Drawing threads; 0 picks a number that suits the PC.
    pub threads: usize,
    /// Seconds from and to, for a part of the project.
    pub range: Option<(f64, f64)>,
    /// Compress on the graphics chip if there is one that can.
    pub hardware: bool,
}

impl Options {
    pub fn new(out: PathBuf, format: &str) -> Options {
        Options { out, format: format.into(), preset: "standard".into(), scale: 1.0, ..Default::default() }
    }
    /// The part to export, kept inside the project.
    pub fn part(&self, project: &Project) -> Result<(f64, f64), String> {
        let (from, to) = self.range.unwrap_or((0.0, f64::INFINITY));
        let (from, to) = (from.max(0.0), to.min(project.length()));
        if to - from < 0.5 / project.fps { return Err(format!("nothing to export from {from} to {to} s; the project is {:.2} s long", project.length())); }
        Ok((from, to))
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Report {
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub frames: u64,
    /// Frames that had to be drawn; the others repeat the one before.
    pub drawn: u64,
    pub bytes: u64,
    pub seconds: f64,
    pub warnings: BTreeSet<String>,
}

pub fn threads(asked: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    // The encoder needs its share, and each extra thread holds a frame or two.
    if asked > 0 { asked.min(32) } else { (cores / 2).clamp(1, 6) }
}

pub fn output_size(project: &Project, scale: f64) -> (u32, u32) {
    let even = |v: u32| ((v as f64 * scale / 2.0).round() as u32 * 2).max(16);
    (even(project.width), even(project.height))
}

/// Seconds of film before a clip appears at which its file is opened.
const EARLY: f64 = 1.5;

/// Clips from files that appear between two moments, with their track, in order.
fn entrances(project: &Project, from: f64, to: f64) -> Vec<(usize, &Clip)> {
    let mut found: Vec<_> = project.tracks.iter().enumerate().filter(|(_, t)| !t.hidden)
        .flat_map(|(n, t)| t.clips.iter().map(move |c| (n, c)))
        .filter(|(_, c)| matches!(c.kind.as_str(), "video" | "image") && c.start > from && c.start < to).collect();
    found.sort_by(|a, b| a.1.start.total_cmp(&b.1.start));
    found
}

/// Finished frames waiting for their turn.
struct Queue { ready: Mutex<(HashMap<usize, Vec<u8>>, Vec<Vec<u8>>, usize)>, changed: Condvar }

pub fn export(
    engine: &Engine, project: &Project, base: &Path, o: &Options, scratch: &Path,
    cancel: &AtomicBool, progress: &mut dyn FnMut(f32, &str),
) -> Result<Report, String> {
    let began = Instant::now();
    if project.frames() == 0 { return Err("the project is empty; add a clip first".into()); }
    let (from, to) = o.part(project)?;
    let frames = if o.range.is_some() { ((to - from) * project.fps).round().max(1.0) as u64 } else { project.frames() };
    let time = |n: u64| from + n as f64 / project.fps;
    if o.format == "wav" {
        progress(0.1, "Mixing sound");
        arcx_av::mix(project, base, &o.out, Some((from, to)))?;
        return Ok(Report {
            file: o.out.to_string_lossy().into_owned(), width: 0, height: 0, frames: 0, drawn: 0, bytes: size_of(&o.out),
            seconds: (began.elapsed().as_secs_f64() * 100.0).round() / 100.0, warnings: BTreeSet::new(),
        });
    }
    let (width, height) = output_size(project, o.scale);
    let format = Format::parse(&o.format)?;
    let preset = Preset::parse(&o.preset)?;
    let alpha = format.takes_rgba();

    progress(0.0, "Mixing sound");
    std::fs::create_dir_all(scratch).map_err(|e| format!("cannot write to {}: {e}", scratch.display()))?;
    let wav = scratch.join(format!("mix-{}.wav", std::process::id()));
    let _clean = Cleanup(&wav);
    let audio = if !format.has_sound() { None } else { arcx_av::mix(project, base, &wav, o.range.map(|_| (from, to)))?; Some(wav.clone()) };

    // Which frame each output frame shows. Runs of equal frames share one drawing.
    let mut unique: Vec<u64> = Vec::new();
    let mut fresh = Vec::with_capacity(frames as usize);
    let mut last = None;
    for n in 0..frames {
        let print = resolve::fingerprint(project, time(n));
        fresh.push(last != Some(print));
        if last != Some(print) { unique.push(n); last = Some(print); }
    }

    let count = threads(o.threads).min(unique.len());
    let window = count + 2;
    let queue = Queue { ready: Mutex::default(), changed: Condvar::new() };
    let (next, failed) = (AtomicUsize::new(0), AtomicBool::new(false));
    let warnings = Mutex::new(BTreeSet::new());
    let stop = || cancel.load(Ordering::Relaxed) || failed.load(Ordering::Relaxed);

    let mut encoder = Encoder::start(&EncodeOptions {
        path: o.out.clone(), width, height, fps: project.fps, format, preset, audio, threads: o.threads as u32, hardware: o.hardware,
    })?;

    let result = std::thread::scope(|scope| -> Result<(), String> {
        for _ in 0..count {
            scope.spawn(|| {
                let Some(mut canvas) = Canvas::new(width, height) else { failed.store(true, Ordering::Relaxed); queue.changed.notify_all(); return };
                loop {
                    let turn = next.fetch_add(1, Ordering::Relaxed);
                    if turn >= unique.len() || stop() { break; }
                    // Stay close to the encoder so finished frames do not pile up.
                    let mut buffer = {
                        let mut state = queue.ready.lock().expect("frame queue");
                        while turn >= state.2 + window && !stop() {
                            state = queue.changed.wait_timeout(state, std::time::Duration::from_millis(200)).expect("frame queue").0;
                        }
                        state.1.pop().unwrap_or_default()
                    };
                    if stop() { break; }
                    engine.draw(project, 0, time(unique[turn]), &mut canvas);
                    if alpha { straight(canvas.pixmap.data(), &mut buffer); }
                    else { arcx_av::rgba_to_yuv420(canvas.pixmap.data(), width as usize, height as usize, &mut buffer); }
                    queue.ready.lock().expect("frame queue").0.insert(turn, buffer);
                    queue.changed.notify_all();
                }
                warnings.lock().expect("warnings").append(&mut canvas.warnings);
            });
        }

        // Opening a file takes far longer than reading a frame, so one more
        // thread draws each clip's first frame ahead of time and drops it.
        if count > 1 {
            scope.spawn(|| {
                let clips = entrances(project, from, to);
                if clips.is_empty() { return; }
                let mut only = project.clone();
                for t in &mut only.tracks { t.clips.clear(); }
                let Some(mut canvas) = Canvas::new(width, height) else { return };
                for together in clips.chunk_by(|a, b| a.1.start == b.1.start) {
                    let start = together[0].1.start;
                    let mut state = queue.ready.lock().expect("frame queue");
                    while unique.get(state.2).is_some_and(|n| time(*n) < start - EARLY) && !stop() {
                        state = queue.changed.wait_timeout(state, std::time::Duration::from_millis(200)).expect("frame queue").0;
                    }
                    drop(state);
                    if stop() { return; }
                    for (track, clip) in together { only.tracks[*track].clips.push((*clip).clone()); }
                    engine.draw(&only, 0, time(((start - from) * project.fps - 1e-6).ceil() as u64), &mut canvas);
                    for (track, _) in together { only.tracks[*track].clips.clear(); }
                }
            });
        }

        let mut write = || -> Result<(), String> {
            let mut turn = 0;
            for (n, is_new) in fresh.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()); }
                if *is_new {
                    let frame = {
                        let mut state = queue.ready.lock().expect("frame queue");
                        loop {
                            if let Some(f) = state.0.remove(&turn) { break f; }
                            if stop() { return Err(if cancel.load(Ordering::Relaxed) { "cancelled".into() } else { "not enough memory for a frame this size".into() }); }
                            state = queue.changed.wait_timeout(state, std::time::Duration::from_millis(200)).expect("frame queue").0;
                        }
                    };
                    encoder.write(&frame)?;
                    turn += 1;
                    let mut state = queue.ready.lock().expect("frame queue");
                    state.1.push(frame);
                    state.2 = turn;
                    drop(state);
                    queue.changed.notify_all();
                } else { encoder.repeat()?; }
                if n % 5 == 0 { progress(0.02 + 0.95 * n as f32 / frames as f32, "Rendering"); }
            }
            Ok(())
        };
        let done = write();
        if done.is_err() { failed.store(true, Ordering::Relaxed); queue.changed.notify_all(); }
        done
    });
    // Dropping the encoder stops it and removes the unfinished file.
    result?;
    progress(0.98, "Finishing the file");
    encoder.finish()?;
    let bytes = size_of(&o.out);
    Ok(Report {
        file: o.out.to_string_lossy().into_owned(), width, height, frames, drawn: unique.len() as u64, bytes,
        seconds: (began.elapsed().as_secs_f64() * 100.0).round() / 100.0, warnings: warnings.into_inner().expect("warnings"),
    })
}

/// Bytes in a file, or in all files of an exported folder.
fn size_of(path: &Path) -> u64 {
    match std::fs::read_dir(path) {
        Ok(files) => files.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum(),
        Err(_) => std::fs::metadata(path).map_or(0, |m| m.len()),
    }
}

/// The canvas holds colours multiplied by their opacity; video files do not.
fn straight(rgba: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(rgba);
    for px in out.chunks_exact_mut(4).filter(|px| px[3] > 0 && px[3] < 255) {
        let a = px[3] as u32;
        for v in &mut px[..3] { *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8; }
    }
}

struct Cleanup<'a>(&'a Path);
impl Drop for Cleanup<'_> { fn drop(&mut self) { let _ = std::fs::remove_file(self.0); } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_clips_from_files_that_come_in_later_are_opened_early() {
        let clip = |id: &str, kind: &str, start: f64| {
            let (what, value) = if kind == "text" { ("text", "Hello") } else { ("src", "a.mp4") };
            serde_json::json!({"id": id, "type": kind, "start": start, "duration": 1, what: value})
        };
        let project: Project = Project::parse(&serde_json::json!({"arcx": 1, "width": 640, "height": 360, "fps": 30, "tracks": [
            {"id": "a", "clips": [clip("first", "video", 0.0), clip("late", "video", 3.0), clip("past", "video", 9.0)]},
            {"id": "b", "clips": [clip("words", "text", 2.0), clip("still", "image", 1.0)]},
            {"id": "c", "hidden": true, "clips": [clip("unseen", "video", 2.0)]}]}).to_string()).unwrap();
        let found: Vec<_> = entrances(&project, 0.0, 9.0).into_iter().map(|(track, c)| (track, c.id.as_str())).collect();
        assert_eq!(found, [(1, "still"), (0, "late")]);
    }
}
