//! Finished frames in, a finished file out.

use crate::process::{self, Args, Job};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// H.264 and AAC, ready for streaming.
    #[default]
    Mp4,
    /// VP9 and Opus.
    Webm,
    /// ProRes 4444 with transparency, and uncompressed sound.
    Mov,
    /// A looping picture without sound.
    Gif,
    /// A folder of numbered pictures with transparency.
    Png,
    /// A folder with a playlist and short pieces, for streaming from a website.
    Hls,
}

pub const FORMATS: &[&str] = &["mp4", "webm", "mov", "gif", "png", "hls"];

impl Format {
    pub fn parse(name: &str) -> Result<Format, String> {
        match name.to_ascii_lowercase().as_str() {
            "mp4" => Ok(Format::Mp4),
            "webm" => Ok(Format::Webm),
            "mov" => Ok(Format::Mov),
            "gif" => Ok(Format::Gif),
            "png" => Ok(Format::Png),
            "hls" => Ok(Format::Hls),
            _ => Err(format!("Unknown export format \"{name}\". Use one of: {}.", FORMATS.join(", "))),
        }
    }
    pub fn extension(self) -> &'static str {
        match self { Format::Mp4 => "mp4", Format::Webm => "webm", Format::Mov => "mov", Format::Gif => "gif", Format::Png => "png", Format::Hls => "hls" }
    }
    /// Whether `Encoder::write` wants RGBA (straight alpha) instead of YUV 4:2:0.
    pub fn takes_rgba(self) -> bool { matches!(self, Format::Mov | Format::Gif | Format::Png) }
    pub fn has_sound(self) -> bool { !matches!(self, Format::Gif | Format::Png) }
    /// The export is a folder of files instead of one file.
    pub fn is_folder(self) -> bool { matches!(self, Format::Png | Format::Hls) }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    /// Fastest, for a quick look.
    Draft,
    #[default]
    Standard,
    /// Slower, for a master copy.
    High,
}

impl Preset {
    pub fn parse(name: &str) -> Result<Preset, String> {
        match name.to_ascii_lowercase().as_str() {
            "draft" => Ok(Preset::Draft),
            "standard" => Ok(Preset::Standard),
            "high" => Ok(Preset::High),
            _ => Err(format!("Unknown quality \"{name}\". Use draft, standard or high.")),
        }
    }
    fn pick<T>(self, draft: T, standard: T, high: T) -> T {
        match self { Preset::Draft => draft, Preset::Standard => standard, Preset::High => high }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct EncodeOptions {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub format: Format,
    pub preset: Preset,
    /// The mix, as made by `mix`. Not used for gif.
    pub audio: Option<PathBuf>,
    /// Most threads the encoder may use; 0 means one per core, up to eight.
    pub threads: u32,
    /// Let the graphics chip compress mp4 and hls. Files come out larger for
    /// the same quality, and the processor is left free to draw.
    pub hardware: bool,
}

/// The one buffered frame, shared with the thread that feeds FFmpeg.
#[derive(Default)]
struct Slot {
    frame: Vec<u8>,
    /// How many more times `frame` has to be sent.
    owed: u64,
    closing: bool,
    failed: bool,
}

#[derive(Default)]
struct Desk {
    slot: Mutex<Slot>,
    change: Condvar,
}

/// Takes frames and writes the file under a temporary name; only `finish`
/// puts it in place. Dropped before that, it stops FFmpeg and removes the
/// partial file, leaving any earlier export as it was.
pub struct Encoder {
    o: EncodeOptions,
    frame_size: usize,
    partial: PathBuf,
    desk: Arc<Desk>,
    job: Option<Job>,
    feeder: Option<JoinHandle<()>>,
    started: bool,
}

impl Encoder {
    pub fn start(o: &EncodeOptions) -> Result<Encoder, String> {
        let (w, h) = (o.width as usize, o.height as usize);
        if w < 2 || h < 2 || w % 2 != 0 || h % 2 != 0 {
            return Err(format!("Video size {w}x{h} will not work: both sides must be even numbers."));
        }
        if !(o.fps > 0.0 && o.fps <= 240.0) { return Err(format!("{} frames per second will not work. Use 1 to 240.", o.fps)); }
        if let Some(a) = &o.audio { process::must_exist(a)?; }
        if let Some(dir) = process::full(&o.path).parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Could not create the folder {}: {e}", dir.display()))?;
        }
        let partial = process::beside(&o.path, "part");
        if o.format.is_folder() {
            let used = std::fs::read_dir(&o.path).is_ok_and(|mut d| d.next().is_some()) || o.path.is_file();
            if used { return Err(format!("{} already has files in it. Choose a new folder.", o.path.display())); }
            std::fs::create_dir_all(&partial).map_err(|e| format!("Could not create the folder {}: {e}", partial.display()))?;
        }
        let mut job = Job::start(encode_args(o, &partial), Stdio::piped(), Stdio::null(), process::nothing)?;
        let pipe = job.stdin();
        let desk = Arc::new(Desk::default());
        let shared = desk.clone();
        let feeder = std::thread::spawn(move || feed(&shared, pipe));
        let frame_size = if o.format.takes_rgba() { w * h * 4 } else { w * h * 3 / 2 };
        Ok(Encoder { o: o.clone(), frame_size, partial, desk, job: Some(job), feeder: Some(feeder), started: false })
    }

    /// Adds a frame: YUV 4:2:0 from `rgba_to_yuv420`, or RGBA for formats
    /// where `Format::takes_rgba` is true. Waits only while the frame before
    /// it is still being handed over.
    pub fn write(&mut self, frame: &[u8]) -> Result<(), String> {
        if frame.len() != self.frame_size {
            return Err(format!("This export takes frames of {} bytes, not {}.", self.frame_size, frame.len()));
        }
        let mut slot = self.desk.slot.lock().unwrap();
        while slot.owed > 0 && !slot.failed { slot = self.desk.change.wait(slot).unwrap(); }
        if slot.failed {
            drop(slot);
            return Err(self.failure());
        }
        slot.frame.clear();
        slot.frame.extend_from_slice(frame);
        slot.owed = 1;
        self.desk.change.notify_all();
        self.started = true;
        Ok(())
    }

    /// Adds the last frame again, without drawing, converting or copying it.
    pub fn repeat(&mut self) -> Result<(), String> {
        if !self.started { return Err("There is no frame to repeat yet.".into()); }
        let mut slot = self.desk.slot.lock().unwrap();
        if slot.failed {
            drop(slot);
            return Err(self.failure());
        }
        slot.owed += 1;
        self.desk.change.notify_all();
        Ok(())
    }

    /// Completes the file and moves it to its final name.
    pub fn finish(mut self) -> Result<(), String> {
        if !self.started { return Err("Nothing to export: the project has no frames.".into()); }
        self.desk.slot.lock().unwrap().closing = true;
        self.desk.change.notify_all();
        if let Some(f) = self.feeder.take() { let _ = f.join(); }
        let job = self.job.take().expect("the encoder runs until it is finished");
        job.finish().map_err(|why| self.explain(&why))?;
        if self.o.format == Format::Gif { self.make_gif()?; }
        let done = if self.o.format.is_folder() {
            let _ = std::fs::remove_dir(&self.o.path);
            std::fs::rename(&self.partial, &self.o.path).map_err(|e| format!("The export is in {} because it could not be renamed: {e}", self.partial.display()))
        } else { process::put_in_place(&self.partial, &self.o.path) };
        // A complete export that could not be moved is kept, not deleted.
        self.partial.clear();
        done
    }

    /// A good palette needs all frames, and FFmpeg would keep every one of
    /// them in memory. Reading a lossless file twice avoids that.
    fn make_gif(&mut self) -> Result<(), String> {
        let palette = process::beside(&self.o.path, "palette");
        let gif = process::beside(&self.o.path, "part");
        // Gif times are in 1/100 s, and viewers slow anything above 50 down.
        let limit = if self.o.fps > 50.0 { "fps=50," } else { "" };
        let dither = self.o.preset.pick("bayer:bayer_scale=4", "sierra2_4a", "sierra2_4a");
        let find = process::quiet().input(&self.partial)
            .add(&["-vf", &format!("{limit}palettegen=stats_mode=diff"), "-frames:v", "1", "-c:v", "png", "-f", "image2pipe"]).path(&palette);
        let apply = process::quiet().input(&self.partial).input(&palette)
            .add(&["-filter_complex", &format!("[0:v]{limit}null[v];[v][1:v]paletteuse=dither={dither}:diff_mode=rectangle"), "-f", "gif"]).path(&gif);
        let made = process::run(find, process::nothing).and_then(|_| process::run(apply, process::nothing));
        let _ = std::fs::remove_file(&palette);
        let _ = std::fs::remove_file(&self.partial);
        self.partial = gif;
        made.map(|_| ()).map_err(|why| self.explain(&why))
    }

    fn failure(&mut self) -> String {
        match self.job.take() {
            Some(job) => { let why = job.abort(); self.explain(&why) }
            None => "This export has already failed.".into(),
        }
    }

    fn explain(&self, why: &str) -> String {
        let advice = if why.contains("No space left") || why.contains("not enough space") {
            " Free some disk space or choose another drive."
        } else if why.contains("Unknown encoder") {
            " This copy of FFmpeg cannot write the format; install a full build."
        } else { "" };
        format!("Could not write {}: {why}.{advice}", self.o.path.display())
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // Stopping FFmpeg first frees the feeder if it waits on the pipe.
        drop(self.job.take());
        {
            let mut slot = match self.desk.slot.lock() { Ok(s) => s, Err(e) => e.into_inner() };
            slot.failed = true;
            slot.owed = 0;
            slot.closing = true;
        }
        self.desk.change.notify_all();
        if let Some(f) = self.feeder.take() { let _ = f.join(); }
        if !self.partial.as_os_str().is_empty() {
            let _ = if self.o.format.is_folder() { std::fs::remove_dir_all(&self.partial) } else { std::fs::remove_file(&self.partial) };
        }
    }
}

fn feed(desk: &Desk, mut pipe: ChildStdin) {
    let mut slot = desk.slot.lock().unwrap();
    loop {
        while slot.owed == 0 && !slot.closing { slot = desk.change.wait(slot).unwrap(); }
        if slot.owed == 0 || slot.failed { return; }
        // The frame is taken out while it is sent, so `repeat` never waits.
        let frame = std::mem::take(&mut slot.frame);
        drop(slot);
        let sent = pipe.write_all(&frame);
        slot = desk.slot.lock().unwrap();
        slot.frame = frame;
        slot.owed = slot.owed.saturating_sub(1);
        if sent.is_err() { slot.failed = true; }
        desk.change.notify_all();
        if slot.failed { return; }
    }
}

const BT709: [&str; 8] = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"];

/// H.264 on the graphics chip: the encoder's name and settings that look about
/// like the software presets.
const CHIPS: &[(&str, &[&str])] = &[
    ("h264_nvenc", &["-preset", "p4", "-rc", "vbr", "-cq", "21", "-b:v", "0"]),
    ("h264_qsv", &["-preset", "veryfast", "-global_quality", "21"]),
    ("h264_amf", &["-quality", "speed", "-rc", "cqp", "-qp_i", "20", "-qp_p", "22"]),
    ("h264_videotoolbox", &["-q:v", "65"]),
];

/// The first graphics-chip encoder that really works here. FFmpeg lists all it
/// was built with, so each has to be tried on a few empty frames.
fn chip() -> Option<&'static (&'static str, &'static [&'static str])> {
    static FOUND: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| CHIPS.iter().position(|(name, _)| {
        let try_it = process::quiet().add(&["-f", "lavfi", "-i", "color=s=640x360:r=30:d=0.2", "-pix_fmt", "nv12", "-c:v", name, "-f", "null", "-"]);
        process::run(try_it, process::nothing).is_ok()
    })).map(|n| &CHIPS[n])
}

fn encode_args(o: &EncodeOptions, partial: &Path) -> Args {
    let pixels = if o.format.takes_rgba() { "rgba" } else { "yuv420p" };
    let rate = process::rate(o.fps);
    let mut a = process::quiet().add(&["-f", "rawvideo", "-pix_fmt", pixels, "-s", &format!("{}x{}", o.width, o.height), "-r", &rate]);
    if pixels == "yuv420p" { a = a.add(&BT709); }
    // Frames are large, so FFmpeg should not queue many of them.
    a = a.add(&["-thread_queue_size", "2", "-i", "pipe:0"]);
    let audio = o.audio.as_deref().filter(|_| o.format.has_sound());
    if let Some(file) = audio { a = a.input(file); }
    a = a.add(&["-map", "0:v:0"]);
    if audio.is_some() { a = a.add(&["-map", "1:a:0"]); }
    // Each x264 thread holds frames of its own; past eight they cost far more
    // memory than they save time.
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8) as u32;
    let threads = if o.threads > 0 { o.threads } else { cores }.to_string();
    a = a.add(&["-threads", &threads, "-filter_threads", &threads]);
    let p = o.preset;
    let h264 = |a: Args| match o.hardware.then(chip).flatten() {
        Some((name, settings)) => a.add(&["-c:v", name]).add(settings).add(&["-pix_fmt", "nv12"]),
        None => a.add(&["-c:v", "libx264", "-preset", p.pick("ultrafast", "veryfast", "medium"), "-crf", p.pick("27", "20", "16"), "-pix_fmt", "yuv420p"]),
    }.add(&BT709);
    a = match o.format {
        Format::Hls => return h264(a)
            // Players can only jump to the start of a piece, so each begins with a whole picture.
            .add(&["-force_key_frames", "expr:gte(t,n_forced*4)", "-c:a", "aac", "-b:a", p.pick("128k", "192k", "256k")])
            .add(&["-f", "hls", "-hls_time", "4", "-hls_playlist_type", "vod", "-hls_segment_filename"]).path(&partial.join("part%04d.ts")).path(&partial.join("index.m3u8")),
        Format::Png => return a.add(&["-c:v", "png", "-pred", "up", "-f", "image2"]).path(&partial.join("%05d.png")),
        Format::Mp4 => h264(a)
            .add(&["-c:a", "aac", "-b:a", p.pick("128k", "192k", "256k"), "-movflags", "+faststart", "-f", "mp4"]),
        Format::Webm => a
            .add(&["-c:v", "libvpx-vp9", "-b:v", "0", "-crf", p.pick("38", "31", "23"), "-deadline", p.pick("realtime", "realtime", "good")])
            .add(&["-cpu-used", p.pick("8", "6", "4"), "-row-mt", "1", "-tile-columns", "2", "-pix_fmt", "yuv420p"])
            .add(&BT709)
            .add(&["-c:a", "libopus", "-b:a", p.pick("96k", "160k", "192k"), "-f", "webm"]),
        Format::Mov => a
            .add(&["-vf", "scale=out_color_matrix=bt709:out_range=tv:flags=bicubic+accurate_rnd+full_chroma_int,format=yuva444p10le,setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709"])
            .add(&["-c:v", "prores_ks", "-profile:v", "4444", "-vendor", "apl0", "-alpha_bits", p.pick("8", "16", "16"), "-q:v", p.pick("16", "9", "4")])
            .add(&BT709)
            .add(&["-c:a", "pcm_s16le", "-f", "mov"]),
        Format::Gif => a.add(&["-c:v", "ffv1", "-level", "3", "-slices", "4", "-g", "1", "-pix_fmt", "bgra", "-f", "matroska"]),
    };
    a.path(partial)
}
