//! What is in a media file: kind, length, size, frame rate, sound.

use crate::process::{self, Args, Job};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    #[default]
    Image,
    Video,
    Audio,
}

/// Facts about a file. `width` and `height` are as shown on screen, after
/// rotation and non-square pixels are applied.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub kind: Kind,
    /// Seconds; 0 for a picture.
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    /// Average rate; 0 for sound and pictures.
    pub fps: f64,
    pub has_audio: bool,
    pub codec: String,
}

/// `Info` plus what only the decoder and the mixer need to know.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Source {
    pub info: Info,
    pub alpha: bool,
    /// PQ or HLG, which need tone mapping to look right on an ordinary screen.
    pub hdr: bool,
    /// The file says which YUV matrix it uses.
    pub tagged: bool,
    /// Set where FFmpeg's default decoder would lose the transparency.
    pub decoder: Option<&'static str>,
    pub channels: u32,
    /// Colour is stored at half size (4:2:0), as in nearly all video.
    pub halved: bool,
}

impl Source {
    /// Puts mono on both sides at full level; FFmpeg's own step takes off 3 dB.
    pub fn spread(&self) -> &'static str { if self.channels == 1 { "pan=stereo|c0=c0|c1=c0," } else { "" } }
}

pub fn probe(path: &Path) -> Result<Info, String> { source(path).map(|s| s.info) }

type Stamp = (u64, Option<SystemTime>);

/// Probes a file, remembering the answer until the file changes.
pub(crate) fn source(path: &Path) -> Result<Source, String> {
    static SEEN: OnceLock<Mutex<HashMap<PathBuf, (Stamp, Source)>>> = OnceLock::new();
    process::must_exist(path)?;
    let key = process::full(path);
    let meta = std::fs::metadata(&key).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let stamp = (meta.len(), meta.modified().ok());
    let seen = SEEN.get_or_init(Default::default);
    if let Some((s, found)) = seen.lock().unwrap().get(&key) {
        if *s == stamp { return Ok(found.clone()); }
    }
    let found = examine(&key, process::ffprobe().as_deref())?;
    let mut seen = seen.lock().unwrap();
    if seen.len() > 500 { seen.clear(); }
    seen.insert(key, (stamp, found.clone()));
    Ok(found)
}

fn examine(path: &Path, ffprobe: Option<&Path>) -> Result<Source, String> {
    let bad = |why: String| format!("{} could not be read as a picture, video or sound: {why}. The file may be damaged or unfinished.", path.display());
    let mut found = match ffprobe {
        Some(program) => from_json(&ask_ffprobe(program, path).map_err(bad)?, path),
        None => from_text(&ask_ffmpeg(path)?, path),
    }.ok_or_else(|| bad("it has no picture and no sound".into()))?;
    if found.info.kind != Kind::Image && found.info.duration <= 0.0 {
        // Browser recordings often leave the length out of the header.
        let (seconds, frames) = measure(path).map_err(bad)?;
        found.info.duration = seconds;
        if found.info.kind == Kind::Video && seconds > 0.0 && frames > 1.0 { found.info.fps = frames / seconds; }
    }
    Ok(found)
}

fn ask_ffprobe(program: &Path, path: &Path) -> Result<Value, String> {
    let args = Args::new().add(&["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).input(path);
    let mut job = Job::start_program(program, args, Stdio::null(), Stdio::piped(), process::nothing)?;
    let mut text = String::new();
    let read = job.stdout().read_to_string(&mut text);
    job.finish()?;
    read.map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// `ffmpeg -i` always ends in an error because no output is named; the
/// description it prints on the way is what we want.
fn ask_ffmpeg(path: &Path) -> Result<String, String> {
    let args = Args::new().add(&["-hide_banner", "-nostdin"]).input(path);
    let out = process::command(&process::ffmpeg()?).args(args.0).stdin(Stdio::null()).output()
        .map_err(|e| format!("Could not start FFmpeg: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Seconds and video frames, counted by reading through the file.
fn measure(path: &Path) -> Result<(f64, f64), String> {
    let args = process::quiet().add(&["-progress", "pipe:1"]).input(path)
        .add(&["-map", "0:v:0?", "-map", "0:a:0?", "-c", "copy", "-f", "null", "-"]);
    let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing)?;
    let mut text = String::new();
    let _ = job.stdout().read_to_string(&mut text);
    job.finish()?;
    let last = |key: &str| text.lines().rev().find_map(|l| l.strip_prefix(key)?.trim().parse::<f64>().ok()).unwrap_or(0.0);
    Ok((last("out_time_us=") / 1e6, last("frame=")))
}

const STILLS: &[&str] = &["avif", "heic", "heif", "jpg", "jpeg", "png", "bmp", "tif", "tiff", "webp"];

fn is_still(path: &Path, format: &str, duration: f64, fps: f64) -> bool {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let one_frame = duration <= 0.0 || duration * fps < 1.5;
    format.ends_with("_pipe") || format == "image2" || (one_frame && (STILLS.contains(&extension.as_str()) || format == "gif"))
}

fn from_json(v: &Value, path: &Path) -> Option<Source> {
    let streams = v["streams"].as_array()?;
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let seconds = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).filter(|d| d.is_finite()).unwrap_or(0.0);
    let audio = streams.iter().find(|s| s["codec_type"] == "audio");
    let video = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let mut found = Source::default();
    let info = &mut found.info;
    info.has_audio = audio.is_some();
    found.channels = audio.and_then(|a| a["channels"].as_u64()).unwrap_or(0) as u32;
    info.duration = seconds(&v["format"]["duration"]);
    if info.duration <= 0.0 { info.duration = streams.iter().map(|s| seconds(&s["duration"])).fold(0.0, f64::max); }
    let Some(s) = video else {
        info.kind = Kind::Audio;
        info.codec = text(&audio?["codec_name"]);
        return Some(found);
    };
    info.codec = text(&s["codec_name"]);
    info.fps = plausible_rate(ratio(&text(&s["avg_frame_rate"]), '/'), ratio(&text(&s["r_frame_rate"]), '/'));
    let sar = ratio(&text(&s["sample_aspect_ratio"]), ':');
    let turn = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_f64()).unwrap_or(0.0);
    let size = |key: &str| s[key].as_u64().unwrap_or(0) as u32;
    (info.width, info.height) = as_shown(size("width"), size("height"), sar, turn);
    let alpha_mode = s["tags"].as_object().into_iter().flatten().any(|(k, v)| k.eq_ignore_ascii_case("alpha_mode") && v == "1");
    describe_picture(&mut found, &text(&s["pix_fmt"]), alpha_mode,
        &text(&s["color_space"]), &text(&s["color_transfer"]));
    finish_kind(&mut found, path, v["format"]["format_name"].as_str().unwrap_or(""));
    Some(found)
}

fn describe_picture(found: &mut Source, pixels: &str, alpha_mode: bool, matrix: &str, transfer: &str) {
    found.alpha = alpha_mode || ["yuva", "rgba", "bgra", "argb", "abgr", "gbrap", "ya", "pal8"].iter().any(|p| pixels.starts_with(p));
    found.halved = pixels.contains("420") || ["nv12", "nv21", "p010"].iter().any(|p| pixels.starts_with(p));
    found.hdr = ["smpte2084", "arib-std-b67"].contains(&transfer);
    found.tagged = !["", "unknown", "reserved"].contains(&matrix);
    found.decoder = match found.info.codec.as_str() {
        "vp9" if alpha_mode => Some("libvpx-vp9"),
        "vp8" if alpha_mode => Some("libvpx"),
        _ => None,
    };
}

fn finish_kind(found: &mut Source, path: &Path, format: &str) {
    let info = &mut found.info;
    info.kind = Kind::Video;
    if !info.has_audio && is_still(path, format, info.duration, info.fps) {
        info.kind = Kind::Image;
        info.duration = 0.0;
        info.fps = 0.0;
    }
}

fn ratio(s: &str, separator: char) -> f64 {
    let Some((a, b)) = s.split_once(separator) else { return 0.0 };
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) if b != 0.0 => a / b,
        _ => 0.0,
    }
}

/// Files without a real frame rate report their clock instead, such as 1000 or 90000.
fn plausible_rate(average: f64, base: f64) -> f64 {
    [average, base].into_iter().find(|r| *r > 0.0 && *r <= 300.0).unwrap_or(30.0)
}

fn as_shown(width: u32, height: u32, sar: f64, turn: f64) -> (u32, u32) {
    let width = if sar > 0.0 && (sar - 1.0).abs() > 1e-3 { (width as f64 * sar).round() as u32 } else { width };
    let quarter_turns = (turn / 90.0).round() as i64;
    if quarter_turns % 2 != 0 { (height, width) } else { (width, height) }
}

/// Reads the description printed by `ffmpeg -i`.
fn from_text(log: &str, path: &Path) -> Option<Source> {
    let mut found = Source::default();
    let mut format = String::new();
    let mut video: Option<String> = None;
    let mut audio: Option<String> = None;
    let (mut turn, mut alpha_mode, mut on_video) = (0.0, false, false);
    for line in log.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Input #0, ") {
            format = rest.split(", from").next().unwrap_or("").to_string();
        } else if let Some(rest) = line.strip_prefix("Duration: ") {
            found.info.duration = clock(rest.split(',').next().unwrap_or(""));
        } else if line.starts_with("Stream #0:") {
            on_video = false;
            if let Some((_, d)) = line.split_once(": Video: ") {
                if video.is_none() && !d.contains("(attached pic)") { video = Some(d.into()); on_video = true; }
            } else if let Some((_, d)) = line.split_once(": Audio: ") {
                if audio.is_none() { audio = Some(d.into()); }
            }
        } else if on_video {
            if let Some((_, r)) = line.split_once("rotation of ") {
                turn = r.split(' ').next().unwrap_or("").parse().unwrap_or(0.0);
            }
            let mut words = line.split_whitespace();
            if words.next().is_some_and(|w| w.eq_ignore_ascii_case("alpha_mode")) { alpha_mode = words.last() == Some("1"); }
        }
    }
    let codec = |d: &str| d.split([' ', ',']).next().unwrap_or("").to_string();
    found.info.has_audio = audio.is_some();
    if let Some(d) = &audio {
        found.channels = match d.split(", ").nth(2).unwrap_or("") {
            "mono" => 1,
            l if l.starts_with("stereo") => 2,
            l if l.starts_with("5.1") => 6,
            l if l.starts_with("7.1") => 8,
            l => l.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(2),
        };
    }
    let Some(d) = video else {
        found.info.kind = Kind::Audio;
        found.info.codec = codec(&audio?);
        return Some(found);
    };
    found.info.codec = codec(&d);
    let fields = top_level(&d);
    let size = fields.iter().find_map(|f| {
        let (w, h) = f.split(' ').next()?.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    })?;
    let sar = d.split_once("SAR ").and_then(|(_, r)| r.split(' ').next()).map_or(0.0, |r| ratio(r, ':'));
    (found.info.width, found.info.height) = as_shown(size.0, size.1, sar, turn);
    let rate = |unit: &str| fields.iter().find_map(|f| exact_rate(f.strip_suffix(unit)?.trim())).unwrap_or(0.0);
    found.info.fps = plausible_rate(rate(" fps"), rate(" tbr"));
    let pixels = fields.get(1).copied().unwrap_or("");
    let colours = pixels.split_once('(').map_or("", |(_, c)| c.trim_end_matches(')'));
    let tags = colours.split(", ").find(|c| c.contains("bt") || c.contains("smpte") || c.contains('/')).unwrap_or("");
    let mut tags3 = tags.split('/');
    let matrix = tags3.next().unwrap_or("");
    let transfer = tags3.nth(1).unwrap_or(matrix);
    describe_picture(&mut found, pixels, alpha_mode, matrix, transfer);
    finish_kind(&mut found, path, &format);
    Some(found)
}

/// Splits on commas that are not inside brackets.
fn top_level(s: &str) -> Vec<&str> {
    let (mut depth, mut from, mut out) = (0, 0, Vec::new());
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => { out.push(s[from..i].trim()); from = i + 1; }
            _ => {}
        }
    }
    out.push(s[from..].trim());
    out
}

/// The log rounds 30000/1001 to 29.97.
fn exact_rate(s: &str) -> Option<f64> {
    let shown: f64 = match s.strip_suffix('k') { Some(n) => n.parse::<f64>().ok()? * 1000.0, None => s.parse().ok()? };
    let ntsc = shown.ceil() * 1000.0 / 1001.0;
    Some(if (ntsc - shown).abs() < 0.006 { ntsc } else { shown })
}

fn clock(s: &str) -> f64 {
    s.trim().split(':').try_fold(0.0, |sum, part| part.parse::<f64>().ok().map(|v| sum * 60.0 + v)).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two ways of asking must agree, since which one runs depends on the PC.
    #[test]
    fn ffprobe_and_the_log_agree() {
        let dir = process::Scratch::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/arcx-av/probe")).unwrap();
        let make = |name: &str, args: &[&str]| {
            let file = dir.file(name);
            process::run(process::quiet().add(args).path(&file), process::nothing).unwrap();
            file
        };
        let testsrc = ["-f", "lavfi", "-i", "testsrc=s=64x48:r=30000/1001:d=1"];
        let tone = ["-f", "lavfi", "-i", "sine=d=1"];
        let plain = make("plain.mp4", &[&testsrc[..], &tone, &["-pix_fmt", "yuv420p", "-colorspace", "bt709"]].concat());
        let turned = dir.file("turned.mp4");
        process::run(process::quiet().add(&["-display_rotation", "90"]).input(&plain).add(&["-c", "copy"]).path(&turned), process::nothing).unwrap();
        let wide = make("wide.mkv", &[&testsrc[..], &["-vf", "setsar=2"]].concat());
        let clear = make("clear.webm", &["-f", "lavfi", "-i", "color=red@0.5:s=64x64:d=0.4,format=yuva420p", "-c:v", "libvpx-vp9"]);
        let still = make("still.png", &["-f", "lavfi", "-i", "color=red:s=40x30", "-frames:v", "1"]);
        let sound = make("sound.mp3", &tone);
        let mono = make("mono.wav", &tone);
        let gif = make("moving.gif", &["-f", "lavfi", "-i", "testsrc=s=64x64:r=10:d=1"]);
        let hdr = make("hdr.mkv", &[&testsrc[..], &["-c:v", "ffv1", "-pix_fmt", "yuv420p10le", "-vf", "setparams=color_trc=arib-std-b67:color_primaries=bt2020:colorspace=bt2020nc"]].concat());

        let ffprobe = process::ffprobe();
        assert!(ffprobe.is_some());
        for file in [&plain, &turned, &wide, &clear, &still, &sound, &mono, &gif, &hdr] {
            let a = examine(file, ffprobe.as_deref()).unwrap();
            let mut b = examine(file, None).unwrap();
            assert!((a.info.duration - b.info.duration).abs() < 0.02, "{file:?}: {a:?} {b:?}");
            assert!((a.info.fps - b.info.fps).abs() < 0.02, "{file:?}: {a:?} {b:?}");
            b.info.duration = a.info.duration;
            b.info.fps = a.info.fps;
            assert_eq!(a, b, "{file:?}");
        }
        let info = |f: &Path| examine(f, ffprobe.as_deref()).unwrap();
        assert_eq!((info(&plain).info.width, info(&plain).info.height), (64, 48));
        assert!((info(&plain).info.fps - 29.97).abs() < 0.001 && info(&plain).info.has_audio);
        assert_eq!((info(&turned).info.width, info(&turned).info.height), (48, 64), "rotation swaps the sides");
        assert_eq!((info(&wide).info.width, info(&wide).info.height), (128, 48), "wide pixels");
        assert!(info(&clear).alpha && info(&clear).decoder.is_some());
        assert_eq!((info(&still).info.kind, info(&still).info.duration), (Kind::Image, 0.0));
        assert_eq!((info(&sound).info.kind, info(&mono).channels), (Kind::Audio, 1));
        assert_eq!(info(&gif).info.kind, Kind::Video);
        assert!(info(&hdr).hdr && !info(&plain).hdr);
    }

    #[test]
    fn damaged_and_missing_files_are_explained() {
        let dir = process::Scratch::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/arcx-av/bad")).unwrap();
        let file = dir.file("broken.mp4");
        std::fs::write(&file, b"this is not a film").unwrap();
        for tool in [process::ffprobe(), None] {
            let e = examine(&file, tool.as_deref()).unwrap_err();
            assert!(e.contains("broken.mp4") && e.contains("damaged"), "{e}");
        }
        assert!(probe(&dir.file("absent.mp4")).unwrap_err().contains("was not found"));
    }
}
