//! Frames out of a video, in order, at the size and rate of the project.

use crate::probe::{source, Kind, Source};
use crate::process::{self, Args, Job};
use std::path::{Path, PathBuf};
use std::process::{ChildStdout, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct ReadOptions {
    /// Seconds into the file of the first frame wanted.
    pub start: f64,
    /// Frames per second to deliver.
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub speed: f64,
    pub looped: bool,
    /// Where a loop goes back to: the clip's `trim`, so that the part cut off
    /// the front stays off every time round. Only used when `looped`.
    pub loop_from: f64,
}

impl Default for ReadOptions {
    fn default() -> Self {
        ReadOptions { start: 0.0, fps: 30.0, width: 0, height: 0, speed: 1.0, looped: false, loop_from: 0.0 }
    }
}

/// One run of FFmpeg from a given place to the end of the file.
struct Pass {
    job: Job,
    pipe: ChildStdout,
    /// Frames until the loop point; `u64::MAX` when not looping.
    left: u64,
}

pub struct Reader {
    path: PathBuf,
    source: Source,
    o: ReadOptions,
    pass: Option<Pass>,
    /// The next time round, started early so the loop point causes no wait.
    ahead: Option<Pass>,
    /// Frames delivered so far.
    count: u64,
    /// Copy of the last frame, taken only near the end of the file.
    last: Vec<u8>,
    ended: bool,
}

/// How long before the end of the file frames start being remembered.
const KEEP: f64 = 0.5;

impl Reader {
    pub fn open(path: &Path, o: &ReadOptions) -> Result<Reader, String> {
        check_size(o.width, o.height)?;
        if !(o.fps > 0.0 && o.speed > 0.0 && o.fps.is_finite() && o.speed.is_finite()) {
            return Err("Frame rate and speed must be above 0.".into());
        }
        let source = picture_source(path)?;
        let mut o = o.clone();
        o.start = o.start.max(0.0);
        o.loop_from = o.loop_from.max(0.0);
        // Less than a frame to repeat is a still picture.
        o.looped &= source.info.kind == Kind::Video && source.info.duration - o.loop_from > o.speed / o.fps;
        let mut r = Reader { path: path.into(), source, o, pass: None, ahead: None, count: 0, last: Vec::new(), ended: false };
        r.pass = Some(r.begin(0)?);
        Ok(r)
    }

    /// Fills `buf` (width * height * 4 bytes, RGBA) with the next frame. `false`
    /// means the file has ended and `buf` holds its last frame once more, so
    /// nothing changes from here on. There is always a picture, never a gap.
    pub fn next(&mut self, buf: &mut [u8]) -> Result<bool, String> {
        let size = self.o.width as usize * self.o.height as usize * 4;
        if buf.len() != size { return Err(format!("A frame needs {size} bytes, not {}.", buf.len())); }
        if self.pass.as_ref().is_some_and(|p| p.left == 0) {
            self.pass = Some(match self.ahead.take() { Some(p) => p, None => self.begin(self.count)? });
            self.ended = false;
        }
        if !self.ended && !self.read(buf)? { self.ended = true; }
        if self.ended { self.hold(buf)?; }
        self.count += 1;
        let upcoming = match &mut self.pass {
            Some(p) if self.o.looped => { p.left -= 1; p.left }
            _ => u64::MAX,
        };
        if self.ahead.is_none() && upcoming > 0 && upcoming <= 6 {
            self.ahead = Some(self.begin(self.count + upcoming)?);
        }
        Ok(!self.ended || self.o.looped)
    }

    /// Reads from the running pass; `false` at its end.
    fn read(&mut self, buf: &mut [u8]) -> Result<bool, String> {
        let Some(pass) = &mut self.pass else { return Ok(false) };
        let n = process::fill(&mut pass.pipe, buf).map_err(|e| format!("Reading {} failed: {e}", self.path.display()))?;
        if n == buf.len() {
            let near_end = self.place(self.count) > self.source.info.duration - KEEP * self.o.speed.max(1.0);
            if near_end {
                self.last.resize(n, 0);
                self.last.copy_from_slice(buf);
            }
            return Ok(true);
        }
        // Damage further into a file is no reason to stop an export, but a
        // file that gives no picture at all is.
        if self.count == 0 && self.place(0) < self.source.info.duration {
            let job = self.pass.take().expect("a pass was running").job;
            if let Err(why) = job.finish() {
                return Err(format!("Could not decode {}: {why}", self.path.display()));
            }
        }
        if !self.o.looped { self.pass = None; }
        Ok(false)
    }

    fn hold(&mut self, buf: &mut [u8]) -> Result<(), String> {
        if self.last.is_empty() {
            let t = self.place(self.count.saturating_sub(1)).min(self.source.info.duration);
            self.last = frame_at(&self.path, t, self.o.width, self.o.height)?;
        }
        buf.copy_from_slice(&self.last);
        Ok(())
    }

    /// Seconds into the file of output frame `n`.
    fn place(&self, n: u64) -> f64 {
        let t = self.o.start + n as f64 * self.o.speed / self.o.fps;
        let end = self.source.info.duration;
        if !self.o.looped || t < end - 1e-6 { return t; }
        self.o.loop_from + (t - end + 1e-6) % (end - self.o.loop_from)
    }

    fn begin(&self, n: u64) -> Result<Pass, String> {
        let from = self.place(n);
        let still = self.source.info.kind == Kind::Image;
        let left = if self.o.looped {
            (((self.source.info.duration - from) * self.o.fps / self.o.speed - 1e-6).ceil() as u64).max(1)
        } else { u64::MAX };
        let speed = if self.o.speed == 1.0 { String::new() } else { format!("setpts=PTS/{},", self.o.speed) };
        // Frames before `from` arrive with negative times, so `fps` can show
        // the one that was already on screen at that moment.
        let filter = format!("{speed}fps=fps={}:start_time=0,{}", process::rate(self.o.fps), look(&self.source, self.o.width, self.o.height));
        let args = decoder(&self.source, &self.path, if still { 0.0 } else { from })
            .add(&["-map", "0:v:0", "-vf", &filter, "-f", "rawvideo", "pipe:1"]);
        let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing)?;
        let pipe = job.stdout();
        Ok(Pass { job, pipe, left })
    }
}

/// The picture at `t` seconds, as RGBA. Past the end it is the last frame.
pub fn frame_at(path: &Path, t: f64, width: u32, height: u32) -> Result<Vec<u8>, String> {
    check_size(width, height)?;
    let source = picture_source(path)?;
    let look = look(&source, width, height);
    let (t, filter) = if source.info.kind == Kind::Image { (0.0, look) } else {
        // `tpad` carries the last frame on to `t` when the video stops earlier.
        let rate = process::rate(source.info.fps.max(1.0));
        (t.clamp(0.0, source.info.duration), format!("fps={rate},tpad=stop=-1:stop_mode=clone,trim=start=0,{look}"))
    };
    let args = decoder(&source, path, t)
        .add(&["-map", "0:v:0", "-vf", &filter, "-frames:v", "1", "-f", "rawvideo", "pipe:1"]);
    let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing)?;
    let mut frame = vec![0; width as usize * height as usize * 4];
    let n = process::fill(&mut job.stdout(), &mut frame).unwrap_or(0);
    if n == frame.len() { return Ok(frame); }
    let why = job.finish().err().unwrap_or_else(|| "no picture there".into());
    Err(format!("Could not get a picture from {} at {t:.2} s: {why}", path.display()))
}

fn check_size(width: u32, height: u32) -> Result<(), String> {
    if (1..=16384).contains(&width) && (1..=16384).contains(&height) { return Ok(()); }
    Err(format!("{width}x{height} is not a usable picture size."))
}

fn picture_source(path: &Path) -> Result<Source, String> {
    let source = source(path)?;
    if source.info.kind == Kind::Audio { return Err(format!("{} is a sound file; it has no picture.", path.display())); }
    Ok(source)
}

/// Input options for decoding from `t`, starting at the key frame before it.
pub(crate) fn decoder(source: &Source, path: &Path, t: f64) -> Args {
    // Each extra decoding thread holds a few more frames, and several clips
    // may be open at once, so more than four is not worth the memory.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(4).to_string();
    let mut args = process::quiet().add(&["-threads", &threads]);
    if let Some(d) = source.decoder { args = args.add(&["-c:v", d]); }
    if t > 0.0 { args = args.add(&["-noaccurate_seek", "-ss", &format!("{t:.6}")]); }
    args.input(path).add(&["-an", "-sn", "-dn"])
}

/// Filters that give the asked size in ordinary sRGB with straight alpha.
fn look(source: &Source, width: u32, height: u32) -> String {
    // FFmpeg takes untagged video for BT.601, which is wrong for HD.
    let matrix = if source.tagged || source.info.height.min(source.info.width) < 720 || source.info.codec == "gif" { "" } else { ":in_color_matrix=bt709" };
    if source.hdr && process::has_filter("zscale") && process::has_filter("tonemap") {
        // Scaling first keeps the costly floating-point part small.
        return format!("scale={width}:{height}:flags=bicubic,zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,\
            tonemap=mobius:desat=0,zscale=t=bt709:m=gbr:r=pc,format=rgba");
    }
    // Resizing and changing to RGB in one step is either slow or tints white.
    // FFmpeg has a fast and correct path when the size stays the same.
    let first = if source.halved && !source.alpha { format!("scale={width}:{height}:flags=bicubic,format=yuv420p,") } else { String::new() };
    format!("{first}scale={width}:{height}:flags=bicubic+full_chroma_int{matrix},format=rgba")
}
