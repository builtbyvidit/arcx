//! Any media file as a stream of 16 kHz mono sound.

use crate::process::{command, ffmpeg, Running};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

pub const RATE: usize = 16_000;

/// The whole length in seconds, known once FFmpeg has read the header. Shared
/// with whoever reports progress.
#[derive(Clone, Default)]
pub struct Length(Arc<AtomicU64>);

impl Length {
    pub fn get(&self) -> Option<f64> { Some(f64::from_bits(self.0.load(Ordering::Relaxed))).filter(|&d| d > 0.0) }
    fn read(&self, line: &str) {
        if self.get().is_some() { return; }
        let Some(rest) = line.trim().strip_prefix("Duration: ") else { return };
        let parts = rest.split(',').next().unwrap_or("").split(':').map(|p| p.trim().parse::<f64>());
        if let Ok(seconds) = parts.collect::<Result<Vec<_>, _>>().map(|p| p.iter().fold(0.0, |t, x| t * 60.0 + x)) {
            self.0.store(seconds.to_bits(), Ordering::Relaxed);
        }
    }
}

/// An FFmpeg command that reads the sound of `path`. If the sound starts later
/// than the picture, silence is added so that times match the file.
pub fn decode(path: &Path, extra_filter: &str) -> Result<Command, String> {
    if !path.is_file() { return Err(format!("{} was not found.", path.display())); }
    let full = std::path::absolute(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut c = command(&ffmpeg()?);
    c.args(["-hide_banner", "-nostdin", "-nostats", "-i"]).arg(full).args(["-map", "0:a:0", "-vn", "-ac", "1", "-ar", "16000"]);
    c.args(["-af", &format!("aresample=16000:async=1:first_pts=0{extra_filter}")]);
    Ok(c)
}

/// Reads FFmpeg's messages in the background and keeps the last few for an error.
pub fn watch(stderr: impl Read + Send + 'static, length: Length, mut each: impl FnMut(&str) + Send + 'static) -> JoinHandle<Vec<String>> {
    std::thread::spawn(move || {
        let mut tail: Vec<String> = Vec::new();
        for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line).trim_end().to_string();
            length.read(&line);
            each(&line);
            if !line.trim().is_empty() { tail.push(line); }
            if tail.len() > 12 { tail.remove(0); }
        }
        tail
    })
}

/// Why FFmpeg could not read the sound, in words a person can act on.
pub fn explain(path: &Path, tail: &[String]) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    let all = tail.join("\n");
    if all.contains("matches no streams") || all.contains("does not contain any stream") {
        return format!("{name} has no sound, so there is nothing to transcribe.");
    }
    if all.contains("Invalid data found") {
        return format!("{name} is not a media file FFmpeg can read, or it is damaged.");
    }
    format!("FFmpeg could not read the sound of {name}: {}", tail.last().map_or("no reason given", |l| l.trim()))
}

pub struct Decoder {
    child: Running,
    out: ChildStdout,
    messages: Option<JoinHandle<Vec<String>>>,
    path: std::path::PathBuf,
    pub length: Length,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Decoder, String> {
        let mut child = decode(path, "")?.args(["-f", "s16le", "-"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| format!("Could not start FFmpeg: {e}"))?;
        let length = Length::default();
        let messages = watch(child.stderr.take().expect("piped"), length.clone(), |_| {});
        let out = child.stdout.take().expect("piped");
        Ok(Decoder { child: Running(child), out, messages: Some(messages), path: path.into(), length })
    }

    /// Appends up to `count` samples. Fewer means the sound has ended.
    fn read(&mut self, count: usize, into: &mut Vec<i16>) -> Result<usize, String> {
        let mut bytes = Vec::with_capacity(count * 2);
        self.out.by_ref().take(count as u64 * 2).read_to_end(&mut bytes).map_err(|e| format!("FFmpeg stopped sending sound: {e}"))?;
        into.extend(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
        Ok(bytes.len() / 2)
    }

    fn finish(&mut self) -> Result<(), String> {
        let status = self.child.0.wait().map_err(|e| format!("FFmpeg did not finish: {e}"))?;
        let tail = self.messages.take().and_then(|m| m.join().ok()).unwrap_or_default();
        if status.success() { Ok(()) } else { Err(explain(&self.path, &tail)) }
    }
}

/// Sound in stretches of bounded length, cut where it is quiet so that no word is
/// split. Only one stretch is in memory at a time.
pub struct Pieces {
    decoder: Decoder,
    longest: usize,
    kept: Vec<i16>,
    at: usize,
    ended: bool,
}

pub struct Piece {
    pub start: f64,
    pub samples: Vec<i16>,
}

impl Pieces {
    pub fn new(decoder: Decoder, seconds: usize) -> Pieces {
        Pieces { decoder, longest: seconds * RATE, kept: Vec::new(), at: 0, ended: false }
    }

    pub fn next(&mut self) -> Result<Option<Piece>, String> {
        while !self.ended && self.kept.len() < self.longest {
            let want = self.longest - self.kept.len();
            if self.decoder.read(want, &mut self.kept)? < want {
                self.ended = true;
                self.decoder.finish()?;
            }
        }
        if self.kept.is_empty() { return Ok(None); }
        let cut = if self.ended { self.kept.len() } else { quietest(&self.kept, self.longest * 2 / 3) };
        let rest = self.kept.split_off(cut);
        let piece = Piece { start: self.at as f64 / RATE as f64, samples: std::mem::replace(&mut self.kept, rest) };
        self.at += cut;
        Ok(Some(piece))
    }
}

/// The middle of the quietest fifth of a second after sample `from`.
fn quietest(samples: &[i16], from: usize) -> usize {
    const STEP: usize = RATE / 20;
    let levels: Vec<f64> = samples[from..].chunks_exact(STEP).map(|c| c.iter().map(|&s| f64::from(s).powi(2)).sum()).collect();
    let best = levels.windows(4).enumerate().min_by(|a, b| a.1.iter().sum::<f64>().total_cmp(&b.1.iter().sum()));
    best.map_or(samples.len(), |(i, _)| from + (i + 2) * STEP)
}

/// Where the sound rises clearly above the background, as a start and end in seconds.
pub fn voiced(samples: &[i16]) -> Option<(f64, f64)> {
    const STEP: usize = RATE / 50;
    let levels: Vec<f64> = samples.chunks(STEP).map(|c| (c.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / c.len() as f64).sqrt()).collect();
    let loudest = levels.iter().copied().fold(0.0, f64::max);
    if loudest < 60.0 { return None; }
    let first = levels.iter().position(|&l| l > loudest * 0.06)?;
    let last = levels.iter().rposition(|&l| l > loudest * 0.06)?;
    let time = |i: usize| (i * STEP) as f64 / RATE as f64;
    Some((time(first), time(last + 1).min(samples.len() as f64 / RATE as f64)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::make;

    #[test]
    fn cuts_long_sound_in_the_quiet_and_loses_nothing() {
        // A tone with a silent quarter of a second in every second and a half.
        let file = make("wav", &["-f", "lavfi", "-i", "aevalsrc=0.5*sin(2*PI*300*t)*gt(mod(t\\,1.5)\\,0.25):d=20:s=44100"]);
        let mut pieces = Pieces::new(Decoder::open(&file.0).unwrap(), 6);
        let (mut total, mut count) = (0, 0);
        while let Some(p) = pieces.next().unwrap() {
            assert!((p.start - total as f64 / RATE as f64).abs() < 1e-9);
            if count > 0 {
                assert!(p.samples[..800].iter().all(|s| s.abs() < 100), "piece {count} starts in the silence");
            }
            total += p.samples.len();
            count += 1;
        }
        assert!(count >= 4);
        assert!((total as f64 / RATE as f64 - 20.0).abs() < 0.05, "{total}");
        assert!((pieces.decoder.length.get().unwrap() - 20.0).abs() < 0.05);
    }

    #[test]
    fn sound_that_starts_late_keeps_its_place() {
        let file = make("mkv", &["-f", "lavfi", "-i", "color=s=32x32:r=10:d=3", "-itsoffset", "1", "-f", "lavfi", "-i", "sine=d=2", "-c:a", "pcm_s16le"]);
        let p = Pieces::new(Decoder::open(&file.0).unwrap(), 60).next().unwrap().unwrap();
        let (from, to) = voiced(&p.samples).unwrap();
        assert!((from - 1.0).abs() < 0.06 && (to - 3.0).abs() < 0.1, "{from} {to}");
    }

    #[test]
    fn explains_files_without_sound() {
        let silent = make("mp4", &["-f", "lavfi", "-i", "color=s=32x32:r=10:d=0.5"]);
        let run = |p: &Path| Pieces::new(Decoder::open(p).unwrap(), 60).next().err().unwrap();
        assert!(run(&silent.0).contains("no sound"));
        let junk = crate::process::Temp::new("mp4").unwrap();
        std::fs::write(&junk.0, b"this is not a video").unwrap();
        assert!(run(&junk.0).contains("not a media file"));
        assert!(Decoder::open(Path::new("missing.wav")).err().unwrap().contains("not found"));
    }
}
