//! How alike two videos look, for checking that a change did what it should.

use crate::process::{self, Job};
use crate::probe::{probe, Kind};
use serde::Serialize;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Stdio;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Likeness {
    /// Structural similarity over the whole video: 1 is the same picture.
    pub similarity: f64,
    /// The frame that differs most, and when it is seen.
    pub lowest: f64,
    pub lowest_at: f64,
    pub frames: u64,
    /// Lengths in seconds.
    pub lengths: (f64, f64),
}

/// Compares two videos frame by frame, `b` at the size and rate of `a`. With
/// `side`, also writes both next to each other.
pub fn compare(a: &Path, b: &Path, side: Option<&Path>) -> Result<Likeness, String> {
    let (one, two) = (probe(a)?, probe(b)?);
    for (i, p) in [(&one, a), (&two, b)] { if i.kind != Kind::Video { return Err(format!("{} is not a video.", p.display())); } }
    let fps = one.fps.clamp(1.0, 120.0);
    let rate = process::rate(fps);
    let same = format!("scale={}:{},fps={rate}:start_time=0,format=yuv420p,setpts=PTS-STARTPTS", one.width / 2 * 2, one.height / 2 * 2);
    let args = process::quiet().input(a).input(b)
        .add(&["-lavfi", &format!("[0:v]{same}[a];[1:v]{same}[b];[a][b]ssim=stats_file=-:shortest=1"), "-f", "null", "-"]);
    let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing)?;
    let (mut sum, mut frames, mut lowest, mut at) = (0.0, 0u64, f64::INFINITY, 0.0);
    for line in BufReader::new(job.stdout()).lines().map_while(Result::ok) {
        let Some(v) = line.split_whitespace().find_map(|w| w.strip_prefix("All:")).and_then(|v| v.parse::<f64>().ok()) else { continue };
        if v < lowest { (lowest, at) = (v, frames as f64 / fps); }
        sum += v;
        frames += 1;
    }
    job.finish().map_err(|why| format!("Could not compare the videos: {why}"))?;
    if frames == 0 { return Err("The videos have no frames in common.".into()); }
    if let Some(out) = side {
        let partial = process::beside(out, "part");
        let args = process::quiet().input(a).input(b)
            .add(&["-lavfi", &format!("[0:v]{same}[a];[1:v]{same}[b];[a][b]hstack=shortest=1"), "-an", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-f", "mp4"]).path(&partial);
        process::run(args, process::nothing).map_err(|why| format!("Could not write {}: {why}", out.display()))?;
        process::put_in_place(&partial, out)?;
    }
    let round = |v: f64| (v * 1e4).round() / 1e4;
    Ok(Likeness { similarity: round(sum / frames as f64), lowest: round(lowest), lowest_at: round(at), frames, lengths: (one.duration, two.duration) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_moment_is_found() {
        let dir = std::env::temp_dir().join(format!("arcx-compare-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, extra: &str| {
            let out = dir.join(name);
            process::run(process::quiet().add(&["-f", "lavfi", "-i", &format!("testsrc=s=320x180:r=10:d=2{extra}"), "-c:v", "libx264", "-crf", "12", "-f", "mp4"]).path(&out), process::nothing).unwrap();
            out
        };
        let (a, b) = (make("a.mp4", ""), make("b.mp4", ",drawbox=0:0:160:180:red:t=fill:enable='between(t,1,1.3)'"));
        let same = compare(&a, &a, None).unwrap();
        assert!(same.similarity > 0.999 && same.frames == 20, "{same:?}");
        let other = compare(&a, &b, Some(&dir.join("side.mp4"))).unwrap();
        assert!(other.similarity < 0.99 && (0.95..1.35).contains(&other.lowest_at), "{other:?}");
        assert_eq!(probe(&dir.join("side.mp4")).unwrap().width, 640);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
