//! Video frames for the drawing engine. Every clip on screen has a decoder of
//! its own that runs a little ahead, so drawing threads rarely wait and never
//! hold each other up.

use arcx_av::{Info, ReadOptions, Reader};
use arcx_draw::Footage;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tiny_skia::{IntSize, Pixmap};

/// Decoders open at once; past this the one unused for longest is closed.
const STREAMS: usize = 16;
/// A decoder nobody asked for this long belongs to a clip that is over.
const IDLE: Duration = Duration::from_secs(4);
/// Frames decoded before anyone asks for them.
const AHEAD: u64 = 2;
/// Reading this far ahead is quicker than starting the decoder again.
const SKIP_SECONDS: f64 = 2.0;

#[derive(Default)]
struct State {
    /// Index of the next frame the decoder will give.
    next: u64,
    /// The furthest frame asked for.
    wanted: u64,
    recent: VecDeque<(u64, Arc<Pixmap>)>,
    window: usize,
    ended: bool,
    failed: Option<String>,
    closed: bool,
}

struct Stream { clip: String, src: String, size: (u32, u32), fps: f64, state: Mutex<State>, changed: Condvar }

/// Closes the decoder when the last user lets go of it.
struct Open { stream: Arc<Stream>, used: Instant }
impl Drop for Open {
    fn drop(&mut self) { self.stream.lock().closed = true; self.stream.changed.notify_all(); }
}

pub struct Clips {
    base: PathBuf,
    /// Frames kept per clip, so a drawing thread may lag a little. It grows
    /// when threads turn out to need frames that are already gone.
    window: AtomicUsize,
    /// Frames a second worth decoding: no more than the project shows.
    pace: AtomicU32,
    /// Drawing threads that may ask for frames in any order.
    threads: u64,
    infos: Mutex<HashMap<String, Arc<OnceLock<Result<Info, String>>>>>,
    open: Mutex<Vec<Open>>,
}

impl Clips {
    pub fn new(base: PathBuf, threads: usize) -> Clips {
        Clips { base, window: AtomicUsize::new(threads + AHEAD as usize), pace: AtomicU32::new(60), threads: threads as u64, infos: Mutex::default(), open: Mutex::default() }
    }

    pub fn pace(&self, fps: f64) { self.pace.store(fps.ceil().clamp(1.0, 240.0) as u32, Ordering::Relaxed); }

    pub fn info(&self, src: &str) -> Result<Info, String> {
        let known = self.infos.lock().expect("clip info").entry(src.into()).or_default().clone();
        // Threads that ask at the same moment wait for one look at the file.
        known.get_or_init(|| arcx_av::probe(&self.base.join(src)).map_err(|e| format!("{src}: {e}"))).clone()
    }

    pub fn forget(&self, src: &str) {
        self.infos.lock().expect("clip info").remove(src);
        self.open.lock().expect("streams").retain(|o| o.stream.src != src);
    }

    /// The decoder that has frame `n` or will soon, started if there is none.
    fn stream(&self, clip: &str, src: &str, size: (u32, u32), fps: f64, n: u64) -> Result<Arc<Stream>, String> {
        let mut open = self.open.lock().expect("streams");
        let now = Instant::now();
        let mine = |o: &Open| o.stream.clip == clip && o.stream.src == src && o.stream.size == size && o.stream.fps == fps;
        if let Some(at) = open.iter().position(mine) {
            let mut state = open[at].stream.lock();
            if state.has(n) || n >= state.next && (n - state.next) as f64 <= SKIP_SECONDS * fps || state.ended && n >= state.next {
                state.wanted = state.wanted.max(n);
                drop(state);
                open[at].used = now;
                open[at].stream.changed.notify_all();
                return Ok(open[at].stream.clone());
            }
            if n < state.next && (state.next - n) as f64 <= fps {
                let _ = self.window.try_update(Ordering::Relaxed, Ordering::Relaxed, |w| Some((w + w / 2).min(24)));
            }
            drop(state);
            open.remove(at);
        }
        open.retain(|o| now.duration_since(o.used) < IDLE);
        if open.len() >= STREAMS {
            if let Some(oldest) = (0..open.len()).min_by_key(|i| open[*i].used) { open.remove(oldest); }
        }
        // The first to ask is not always the one that needs the earliest frame.
        let first = n.saturating_sub(self.threads);
        let options = ReadOptions { start: first as f64 / fps, fps, width: size.0, height: size.1, ..Default::default() };
        let reader = Reader::open(&self.base.join(src), &options)?;
        let state = State { next: first, wanted: n, window: self.window.load(Ordering::Relaxed), ..Default::default() };
        let stream = Arc::new(Stream { clip: clip.into(), src: src.into(), size, fps, state: Mutex::new(state), changed: Condvar::new() });
        let decoder = stream.clone();
        std::thread::spawn(move || decoder.decode(reader));
        open.push(Open { stream: stream.clone(), used: now });
        Ok(stream)
    }
}

impl State {
    fn has(&self, n: u64) -> bool { self.recent.iter().any(|(k, _)| *k == n) }
}

impl Stream {
    fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }

    fn decode(&self, mut reader: Reader) {
        loop {
            let spare = {
                let mut state = self.lock();
                while !state.closed && state.next > state.wanted + AHEAD {
                    state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
                }
                if state.closed { return; }
                // Take back a buffer nobody is drawing from any more.
                if state.recent.len() >= state.window { state.recent.pop_front().and_then(|(_, p)| Arc::try_unwrap(p).ok()) } else { None }
            };
            let mut data = spare.map_or_else(|| vec![0; self.size.0 as usize * self.size.1 as usize * 4], Pixmap::take);
            let read = reader.next(&mut data);
            for px in data.chunks_exact_mut(4) {
                let a = px[3] as u32;
                if a < 255 { for v in &mut px[..3] { *v = (*v as u32 * a / 255) as u8; } }
            }
            let picture = IntSize::from_wh(self.size.0, self.size.1).and_then(|size| Pixmap::from_vec(data, size));
            let mut state = self.lock();
            match (read, picture) {
                // At the end the reader gives the last frame once more.
                (Ok(more), Some(p)) => { let n = state.next; state.recent.push_back((n, Arc::new(p))); state.next += 1; state.ended = !more; }
                (Err(e), _) => state.failed = Some(e),
                (_, None) => state.failed = Some(format!("{}: the picture has no size", self.src)),
            }
            let over = state.ended || state.failed.is_some();
            drop(state);
            self.changed.notify_all();
            if over { return; }
        }
    }

    /// Waits for frame `n`. Nothing if it has already been let go.
    fn take(&self, n: u64) -> Option<Result<Arc<Pixmap>, String>> {
        let mut state = self.lock();
        loop {
            if let Some((_, p)) = state.recent.iter().find(|(k, _)| *k == n) { return Some(Ok(p.clone())); }
            if let Some(e) = &state.failed { return Some(Err(e.clone())); }
            // Past the end the last frame stays up.
            if state.ended && n >= state.next { return state.recent.back().map(|(_, p)| Ok(p.clone())); }
            if n < state.next || state.closed { return None; }
            state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Footage for Clips {
    fn size(&self, src: &str) -> Result<(u32, u32), String> { self.info(src).map(|i| (i.width, i.height)) }
    fn duration(&self, src: &str) -> Result<f64, String> { self.info(src).map(|i| i.duration) }

    fn frame(&self, clip: &str, src: &str, t: f64, w: u32, h: u32) -> Result<Arc<Pixmap>, String> {
        let info = self.info(src)?;
        let fps = if info.fps > 0.0 { info.fps } else { 30.0 }.min(self.pace.load(Ordering::Relaxed) as f64);
        // Decode at the file's size or a few fixed fractions of it, so a slow
        // zoom does not restart the decoder on every frame.
        let need = (w as f32 / info.width.max(1) as f32).max(h as f32 / info.height.max(1) as f32);
        let share = [0.125, 0.25, 0.375, 0.5, 0.75].into_iter().find(|s| need <= *s).unwrap_or(1.0);
        let even = |v: u32| (((v as f32 * share / 2.0).round() as u32) * 2).max(2);
        let size = if share == 1.0 { (info.width, info.height) } else { (even(info.width), even(info.height)) };
        let last = ((info.duration * fps).floor() as u64).saturating_sub(1);
        let n = ((t.max(0.0) * fps + 1e-4).floor() as u64).min(last);
        for _ in 0..8 {
            if let Some(got) = self.stream(clip, src, size, fps, n)?.take(n) { return got; }
        }
        Err(format!("{src}: no picture at {t:.2} s"))
    }
}
