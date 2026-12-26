//! Looks over a finished export the way a careful person would.

use crate::analyse::{listen, Stretches};
use crate::loudness::Meter;
use crate::probe::{source, Kind, Source};
use crate::process;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the export should have turned out as.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Expect {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    /// The project has clips that should be heard.
    pub audio: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Possibly intended; worth a look.
    Note,
    /// A viewer would notice.
    Warning,
    /// The file is not what was asked for.
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub severity: Severity,
    /// Short name: size, fps, length, audio, clipping, loudness, black, frozen or silence.
    pub check: String,
    /// Seconds; left out when it concerns the whole file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    pub text: String,
    pub fix: String,
}

fn finding(severity: Severity, check: &str, range: Option<(f64, f64)>, text: String, fix: &str) -> Finding {
    let round = |t: f64| (t * 100.0).round() / 100.0;
    Finding { severity, check: check.into(), start: range.map(|r| round(r.0)), end: range.map(|r| round(r.1)), text, fix: fix.into() }
}

/// Checks an exported file, worst findings first. An empty list means it is fine.
pub fn check(path: &Path, expect: &Expect) -> Result<Vec<Finding>, String> {
    let source = source(path)?;
    let mut out = shape(&source, expect);
    let (sound, picture) = std::thread::scope(|s| {
        let sound = s.spawn(|| if source.info.has_audio { hear(path, &source, expect) } else { Ok(Vec::new()) });
        let picture = if source.info.kind == Kind::Video { watch(path, &source) } else { Ok(Vec::new()) };
        (sound.join().unwrap_or_else(|_| Err("Checking the sound failed.".into())), picture)
    });
    out.extend(sound?);
    out.extend(picture?);
    out.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal)));
    Ok(out)
}

fn shape(source: &Source, expect: &Expect) -> Vec<Finding> {
    let i = &source.info;
    let mut out = Vec::new();
    let mut wrong = |check: &str, text: String, fix: &str| out.push(finding(Severity::Error, check, None, text, fix));
    if (i.width, i.height) != (expect.width, expect.height) {
        wrong("size", format!("The picture is {}x{} but should be {}x{}.", i.width, i.height, expect.width, expect.height), "Export again at the project size.");
    }
    // Gif times are whole hundredths of a second, so its rate is approximate.
    let slack = if i.codec == "gif" { 0.15 } else { 0.01 };
    if i.kind != Kind::Video {
        wrong("fps", "The file holds a single picture, not a video.".into(), "Check that the project is longer than one frame, then export again.");
    } else if (i.fps - expect.fps).abs() > expect.fps * slack {
        wrong("fps", format!("It runs at {:.2} frames per second but should run at {:.2}.", i.fps, expect.fps), "Export again with the project's frame rate.");
    }
    let slack = (2.0 / expect.fps.max(1.0)).max(0.1);
    if (i.duration - expect.duration).abs() > slack {
        wrong("length", format!("It lasts {:.2} s but should last {:.2} s.", i.duration, expect.duration), "Export again; if it stays wrong, look for a clip that ends too early or late.");
    }
    if expect.audio && !i.has_audio && i.codec != "gif" {
        wrong("audio", "There is no sound in the file.".into(), "Check that tracks are not muted, then export again.");
    }
    out
}

/// Samples this close to full scale count as clipped when several follow each other.
const FULL: f32 = 0.999;
const SILENT: f32 = 1e-6; // -60 dB, as energy

fn hear(path: &Path, source: &Source, expect: &Expect) -> Result<Vec<Finding>, String> {
    const STEP: usize = 480;
    let mut meter = Meter::new();
    let mut quiet = Stretches::default();
    let (mut energy, mut count, mut at) = (0f32, 0, 0u64);
    let mut run = [0u32; 2];
    let mut clipped: Vec<(f64, f64)> = Vec::new();
    listen(path, source, 48_000, 2, |s| {
        meter.push(s);
        for frame in s.chunks_exact(2) {
            for (run, x) in run.iter_mut().zip(frame) {
                *run = if x.abs() >= FULL { *run + 1 } else { 0 };
                if *run == 3 {
                    let t = at as f64 / 48_000.0;
                    match clipped.last_mut() {
                        Some(last) if t - last.1 < 1.0 => last.1 = t,
                        _ => clipped.push((t, t)),
                    }
                }
            }
            energy += frame[0] * frame[0] + frame[1] * frame[1];
            at += 1;
            count += 1;
            if count == STEP {
                quiet.push(energy / (2 * STEP) as f32 <= SILENT, 0.01, 3.0);
                (energy, count) = (0.0, 0);
            }
        }
        Ok(())
    })?;
    quiet.close(0.01, 3.0);

    let mut out = Vec::new();
    let length = at as f64 / 48_000.0;
    let (loudness, peak) = (meter.loudness(), meter.peak());
    if peak < -60.0 {
        if expect.audio {
            out.push(finding(Severity::Warning, "silence", None, "The whole file is silent.".into(), "Check clip volumes and that tracks are not muted."));
        }
        return Ok(out);
    }
    for (a, b) in clipped.iter().take(10) {
        out.push(finding(Severity::Warning, "clipping", Some((*a, b.max(a + 0.01))), "The sound is distorted: it is louder than the format can hold.".into(), "Lower the volume of the clips here."));
    }
    if clipped.is_empty() && peak > -0.3 {
        out.push(finding(Severity::Note, "clipping", None, format!("The loudest peak reaches {peak:.1} dB, which some players distort."), "Lower the volume of the loudest clip a little."));
    }
    // Shorter sounds have no meaningful overall loudness.
    if length >= 1.0 {
        if loudness < -19.0 {
            let severity = if loudness < -24.0 { Severity::Warning } else { Severity::Note };
            out.push(finding(severity, "loudness", None, format!("It is quiet: {loudness:.1} LUFS, where online video is about -14."), "Raise the main voice or music; one very loud moment can also hold the rest down."));
        } else if loudness > -11.5 {
            out.push(finding(Severity::Warning, "loudness", None, format!("It is loud: {loudness:.1} LUFS, where online video is about -14."), "Mix the sound again with ArcX, which sets the level for you."));
        }
    }
    if expect.audio {
        for (a, b) in quiet.found {
            out.push(finding(Severity::Note, "silence", Some((a, b)), format!("No sound for {:.1} s.", b - a), "Fine if intended; otherwise extend the music or close the gap."));
        }
    }
    Ok(out)
}

fn watch(path: &Path, source: &Source) -> Result<Vec<Finding>, String> {
    let keep = |l: &str| l.contains("black_start:") || l.contains("lavfi.freezedetect.freeze_");
    // Half a million pixels are plenty to judge by, and quicker on a slow PC.
    let filter = "scale='min(960,iw)':-2:flags=bilinear,format=yuv420p,blackdetect=d=0.5:pix_th=0.05:pic_th=0.999,freezedetect=n=0.0002:d=3";
    let args = crate::read::decoder(source, path, 0.0).add(&["-v", "info", "-map", "0:v:0", "-vf", filter, "-f", "null", "-"]);
    let log = process::run(args, keep).map_err(|why| format!("Could not play {}: {why}", path.display()))?;
    let value = |line: &str, key: &str| -> Option<f64> { line.split_once(key)?.1.split_whitespace().next()?.parse().ok() };
    let end = source.info.duration;
    let whole = |a: f64, b: f64| b - a >= end - 0.2;
    let mut out = Vec::new();
    let mut black = Vec::new();
    // See-through pictures are black underneath by nature.
    for line in log.iter().filter(|_| !source.alpha) {
        let (Some(a), Some(b)) = (value(line, "black_start:"), value(line, "black_end:")) else { continue };
        black.push((a, b));
        if whole(a, b) {
            out.push(finding(Severity::Error, "black", Some((a, b)), "The whole video is black.".into(), "Check that clips are visible, on screen and not hidden."));
        } else {
            let severity = if b - a >= 1.0 { Severity::Warning } else { Severity::Note };
            out.push(finding(severity, "black", Some((a, b)), format!("The picture is black for {:.1} s.", b - a), "Close the gap between clips, or put something behind them."));
        }
    }
    let mut frozen = Vec::new();
    let mut since = None;
    for line in &log {
        if let Some(t) = value(line, "freeze_start:") { since = Some(t); }
        if let Some(t) = value(line, "freeze_end:") { frozen.extend(since.take().map(|s| (s, t))); }
    }
    frozen.extend(since.map(|s| (s, end)));
    for (a, b) in frozen {
        // A black stretch does not move either; saying so twice helps nobody.
        if black.iter().any(|k| k.0 <= a + 0.2 && k.1 >= b - 0.2) { continue; }
        let severity = if whole(a, b) { Severity::Warning } else { Severity::Note };
        out.push(finding(severity, "frozen", Some((a, b)), format!("Nothing moves for {:.1} s.", b - a), "Add movement, such as a slow zoom, or shorten this part."));
    }
    Ok(out)
}
