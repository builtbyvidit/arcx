//! Listening and looking: waveform peaks, pauses, beats and scene changes.

use crate::probe::{source, Kind, Source};
use crate::process::{self, Job};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Stdio;

/// Streams the sound of a file as interleaved floats, starting at time 0 of
/// the file even when its sound starts later.
pub(crate) fn listen(path: &Path, source: &Source, rate: u32, channels: u32, each: impl FnMut(&[f32]) -> Result<(), String>) -> Result<(), String> {
    let spread = if channels == 2 { source.spread() } else { "" };
    let args = process::quiet().add(&["-vn"]).input(path).add(&[
        "-map", "0:a:0", "-af", &format!("{spread}aresample={rate}:async=1:first_pts=0"),
        "-ac", &channels.to_string(), "-f", "f32le", "pipe:1",
    ]);
    let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing)?;
    let mut pipe = job.stdout();
    process::samples(&mut pipe, each)?;
    drop(pipe);
    job.finish().map(|_| ()).map_err(|why| format!("Could not read the sound of {}: {why}", path.display()))
}

fn with_sound(path: &Path) -> Result<Source, String> {
    let source = source(path)?;
    if source.info.has_audio { return Ok(source); }
    Err(format!("{} has no sound to analyse.", path.display()))
}

/// The waveform: the highest level (0 to 255) in each 1/`per_second` s. Empty
/// for a file without sound.
pub fn peaks(path: &Path, per_second: u32) -> Result<Vec<u8>, String> {
    if !(1..=1000).contains(&per_second) { return Err(format!("{per_second} peaks per second will not work. Use 1 to 1000.")); }
    let source = source(path)?;
    if !source.info.has_audio { return Ok(Vec::new()); }
    const RATE: u64 = 48_000;
    let (mut out, mut high, mut at) = (Vec::new(), 0f32, 0u64);
    let mut edge = RATE / per_second as u64;
    listen(path, &source, RATE as u32, 2, |s| {
        for frame in s.chunks_exact(2) {
            high = high.max(frame[0].abs()).max(frame[1].abs());
            at += 1;
            if at >= edge {
                out.push((high * 255.0).round().min(255.0) as u8);
                high = 0.0;
                edge = (out.len() as u64 + 1) * RATE / per_second as u64;
            }
        }
        Ok(())
    })?;
    if at > out.len() as u64 * RATE / per_second as u64 { out.push((high * 255.0).round().min(255.0) as u8); }
    Ok(out)
}

/// Finds stretches where a yes-or-no signal, sampled every `step` seconds, stays yes.
#[derive(Default)]
pub(crate) struct Stretches { pub found: Vec<(f64, f64)>, since: Option<u64>, at: u64 }

impl Stretches {
    pub fn push(&mut self, yes: bool, step: f64, min: f64) {
        if yes { self.since.get_or_insert(self.at); } else { self.close(step, min); }
        self.at += 1;
    }
    pub fn close(&mut self, step: f64, min: f64) {
        let Some(from) = self.since.take() else { return };
        let (a, b) = (from as f64 * step, self.at as f64 * step);
        if b - a >= min - step / 2.0 { self.found.push((a, b)); }
    }
}

/// Pauses of at least `min` seconds quieter than `level_db` (such as -35),
/// as start and end times to the nearest 10 ms.
pub fn silences(path: &Path, level_db: f64, min: f64) -> Result<Vec<(f64, f64)>, String> {
    let source = with_sound(path)?;
    const RATE: u32 = 16_000;
    const STEP: usize = RATE as usize / 100;
    let limit = 10f64.powf(level_db / 10.0) as f32;
    let mut found = Stretches::default();
    let (mut energy, mut count) = ([0f32; 2], 0);
    listen(path, &source, RATE, 2, |s| {
        for frame in s.chunks_exact(2) {
            energy[0] += frame[0] * frame[0];
            energy[1] += frame[1] * frame[1];
            count += 1;
            if count == STEP {
                found.push(energy[0].max(energy[1]) / (STEP as f32) < limit, 0.01, min);
                (energy, count) = ([0.0; 2], 0);
            }
        }
        Ok(())
    })?;
    found.close(0.01, min);
    Ok(found.found)
}

/// Tempo in beats per minute and the time of each beat. With no clear beat,
/// `bpm` is 0 and `beats` is empty.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Beats {
    pub bpm: f64,
    pub beats: Vec<f64>,
}

const BEAT_RATE: u32 = 12_800;
/// Samples between two spectra, which makes 100 of them a second.
const HOP: usize = 128;
const WINDOW: usize = 256;
const PER_SECOND: f64 = BEAT_RATE as f64 / HOP as f64;
/// A sound shows up in the window before its start reaches the middle.
const HEARD_EARLY: f64 = 0.005;

pub fn beats(path: &Path) -> Result<Beats, String> {
    let source = with_sound(path)?;
    let mut onsets = Onsets::new();
    listen(path, &source, BEAT_RATE, 1, |s| { onsets.push(s); Ok(()) })?;
    Ok(track(&onsets.finish()))
}

/// Turns sound into a curve that jumps wherever something new starts: the
/// rise in level, on a log scale, summed over 20 bands.
struct Onsets {
    line: Vec<f32>,
    window: Vec<f32>,
    bands: Vec<(usize, usize)>,
    before: Vec<f32>,
    curve: Vec<f32>,
}

impl Onsets {
    fn new() -> Onsets {
        let mut edges: Vec<usize> = (0..=20).map(|i| (1.2 * (106.0f64).powf(i as f64 / 20.0)).round() as usize).collect();
        edges.dedup();
        let bands: Vec<_> = edges.windows(2).map(|e| (e[0], e[1])).collect();
        Onsets {
            // Half a window of silence puts the first window's middle at time 0.
            line: vec![0.0; WINDOW / 2],
            window: (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect(),
            before: vec![0.0; bands.len()], bands, curve: Vec::new(),
        }
    }

    fn push(&mut self, samples: &[f32]) {
        self.line.extend_from_slice(samples);
        let mut at = 0;
        while at + WINDOW <= self.line.len() {
            let mut re: Vec<f32> = self.line[at..at + WINDOW].iter().zip(&self.window).map(|(a, b)| a * b).collect();
            let mut im = vec![0.0; WINDOW];
            fft(&mut re, &mut im);
            let mut rise = 0.0;
            for (&(a, b), before) in self.bands.iter().zip(&mut self.before) {
                let energy: f32 = (a..b).map(|i| re[i] * re[i] + im[i] * im[i]).sum();
                let level = (1.0 + energy.sqrt()).ln();
                rise += (level - *before).max(0.0);
                *before = level;
            }
            self.curve.push(rise);
            at += HOP;
        }
        self.line.drain(..at);
    }

    /// Smooths a little, and removes the slow average so only accents remain.
    fn finish(mut self) -> Vec<f32> {
        self.push(&[0.0; WINDOW]);
        let c = &self.curve;
        let near = |i: usize, by: isize| c.get(i.wrapping_add_signed(by)).copied().unwrap_or(0.0);
        let soft: Vec<f32> = (0..c.len()).map(|i| near(i, 0) * 0.4 + (near(i, -1) + near(i, 1)) * 0.24 + (near(i, -2) + near(i, 2)) * 0.06).collect();
        let half = PER_SECOND as usize / 2;
        let mut sums = vec![0f64];
        for v in &soft { sums.push(sums[sums.len() - 1] + *v as f64); }
        (0..soft.len()).map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half).min(soft.len()));
            (soft[i] - ((sums[b] - sums[a]) / (b - a).max(1) as f64) as f32).max(0.0)
        }).collect()
    }
}

/// In-place radix-2 FFT.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j |= bit;
        if i < j { re.swap(i, j); im.swap(i, j); }
    }
    let mut len = 2;
    while len <= n {
        let (step_im, step_re) = (-std::f32::consts::TAU / len as f32).sin_cos();
        for start in (0..n).step_by(len) {
            let (mut wr, mut wi) = (1f32, 0f32);
            for k in start..start + len / 2 {
                let m = k + len / 2;
                let (r, i) = (re[m] * wr - im[m] * wi, re[m] * wi + im[m] * wr);
                (re[m], im[m]) = (re[k] - r, im[k] - i);
                re[k] += r;
                im[k] += i;
                (wr, wi) = (wr * step_re - wi * step_im, wr * step_im + wi * step_re);
            }
        }
        len *= 2;
    }
}

/// Finds the tempo by comparing the onset curve with itself at a delay, then
/// places beats by dynamic programming: strong onsets, evenly spaced.
fn track(curve: &[f32]) -> Beats {
    let lowest = 45.0;
    let slowest = (PER_SECOND * 60.0 / lowest) as usize;
    let energy: f32 = curve.iter().map(|v| v * v).sum::<f32>() / curve.len().max(1) as f32;
    // Fewer than four slow beats is too short to speak of a tempo.
    if curve.len() < slowest * 2 || energy < 1e-4 { return Beats::default(); }

    let longest = (slowest * 4 + 2).min(curve.len() * 3 / 4);
    // Around its mean, so that shapeless noise matches itself nowhere.
    let mean = curve.iter().sum::<f32>() / curve.len() as f32;
    let echo: Vec<f32> = (0..=longest).map(|lag| {
        let n = curve.len() - lag;
        curve[..n].iter().zip(&curve[lag..]).map(|(a, b)| (a - mean) * (b - mean)).sum::<f32>() / n as f32
    }).collect();
    let echo_at = |lag: f64| {
        let i = lag as usize;
        if i + 1 >= echo.len() { return 0.0; }
        let part = (lag - i as f64) as f32;
        (echo[i] * (1.0 - part) + echo[i + 1] * part) / echo[0]
    };
    let match_of = |bpm: f64| {
        let period = PER_SECOND * 60.0 / bpm;
        let n = (1..=4).take_while(|k| period * *k as f64 + 1.0 < echo.len() as f64).count().max(1);
        (1..=n).map(|k| echo_at(period * k as f64)).sum::<f32>() as f64 / n as f64
    };
    // Every tempo also fits at half speed, so prefer those near 120.
    let score = |bpm: f64| match_of(bpm) * (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp();
    let tempos: Vec<f64> = (0..).map(|i| lowest + i as f64 * 0.25).take_while(|b| *b <= 210.0).collect();
    let mut bpm = tempos.iter().copied().max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(120.0);
    if match_of(bpm) < 0.12 { return Beats::default(); }
    // When the halfway points are just as strong, they are beats too.
    if let Some(double) = tempos.iter().copied().filter(|b| (b / bpm - 2.0).abs() < 0.02).max_by(|a, b| match_of(*a).total_cmp(&match_of(*b))) {
        if match_of(double) > 0.88 * match_of(bpm) { bpm = double; }
    }

    let period = PER_SECOND * 60.0 / bpm;
    let scale = 1.0 / energy.sqrt();
    let (near, far) = ((period * 0.5) as usize, (period * 2.0) as usize);
    let cost: Vec<f32> = (0..=far).map(|d| -100.0 * ((d.max(1) as f64 / period).ln().powi(2)) as f32).collect();
    let mut total: Vec<f32> = Vec::with_capacity(curve.len());
    let mut link: Vec<usize> = Vec::with_capacity(curve.len());
    for i in 0..curve.len() {
        let best = (near.max(1)..=far.min(i)).map(|d| (total[i - d] + cost[d], i - d)).max_by(|a, b| a.0.total_cmp(&b.0));
        let (sum, from) = best.filter(|b| b.0 > 0.0).unwrap_or((0.0, usize::MAX));
        total.push(curve[i] * scale + sum);
        link.push(from);
    }
    let mut at = (curve.len().saturating_sub(period.ceil() as usize)..curve.len()).max_by(|a, b| total[*a].total_cmp(&total[*b])).unwrap_or(0);
    let mut hits = vec![at];
    while link[at] != usize::MAX { at = link[at]; hits.push(at); }
    hits.reverse();

    // The chain runs on through silence before and after the music.
    let strength = |i: usize| curve[i.saturating_sub(2)..(i + 3).min(curve.len())].iter().copied().fold(0.0, f32::max);
    let usual = hits.iter().map(|h| strength(*h)).sum::<f32>() / hits.len() as f32;
    while hits.last().is_some_and(|h| strength(*h) < usual * 0.25) { hits.pop(); }
    let quiet = hits.iter().take_while(|h| strength(**h) < usual * 0.25).count();
    hits.drain(..quiet);
    if hits.len() < 3 { return Beats::default(); }

    let beats: Vec<f64> = hits.iter().map(|&i| ((i as f64 + summit(curve, i)) / PER_SECOND + HEARD_EARLY).max(0.0)).collect();
    // The slope of a line through all beats is far more exact than one gap.
    let n = beats.len() as f64;
    let (mx, my) = ((n - 1.0) / 2.0, beats.iter().sum::<f64>() / n);
    let (mut up, mut down) = (0.0, 0.0);
    for (i, b) in beats.iter().enumerate() {
        up += (i as f64 - mx) * (b - my);
        down += (i as f64 - mx).powi(2);
    }
    let round = |v: f64, to: f64| (v * to).round() / to;
    Beats { bpm: round(60.0 * down / up, 100.0), beats: beats.into_iter().map(|b| round(b, 1000.0)).collect() }
}

/// Where between the samples around `i` the curve really peaks (-0.5 to 0.5).
fn summit(curve: &[f32], i: usize) -> f64 {
    if i == 0 || i + 1 >= curve.len() { return 0.0; }
    let (a, b, c) = (curve[i - 1] as f64, curve[i] as f64, curve[i + 1] as f64);
    let bend = a - 2.0 * b + c;
    if bend >= -1e-9 { 0.0 } else { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) }
}

/// Times where the picture cuts to something else. `sensitivity` goes from 0
/// (only the plainest cuts) to 1 (nearly any); 0.5 suits most footage. Slow
/// dissolves are not reported.
pub fn scenes(path: &Path, sensitivity: f64) -> Result<Vec<f64>, String> {
    let source = source(path)?;
    if source.info.kind != Kind::Video { return Err(format!("{} is not a video, so it has no scenes.", path.display())); }
    let fps = source.info.fps.clamp(1.0, 60.0);
    let filter = format!("fps={}:start_time=0,scale=64:36:flags=area,format=yuv444p", process::rate(fps));
    let args = crate::read::decoder(&source, path, 0.0).add(&["-map", "0:v:0", "-vf", &filter, "-f", "rawvideo", "pipe:1"]);
    let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing)?;
    let mut pipe = job.stdout();
    let (mut now, mut before) = (vec![0u8; 64 * 36 * 3], vec![0u8; 64 * 36 * 3]);
    let mut change: Vec<f32> = Vec::new();
    while process::fill(&mut pipe, &mut now).map_err(|e| format!("Reading {} failed: {e}", path.display()))? == now.len() {
        let sum: u32 = now.iter().zip(&before).map(|(a, b)| a.abs_diff(*b) as u32).sum();
        change.push(if change.is_empty() { 0.0 } else { sum as f32 / (64.0 * 36.0) });
        std::mem::swap(&mut now, &mut before);
    }
    drop(pipe);
    job.finish().map_err(|why| format!("Could not decode {}: {why}", path.display()))?;
    let limit = 6.0 + 48.0 * (1.0 - sensitivity.clamp(0.0, 1.0) as f32);
    Ok((1..change.len()).filter(|&i| {
        // A cut is one large step. Fast motion and camera flashes give
        // several in a row, so the neighbours must be much smaller.
        let around = [i.wrapping_sub(2), i - 1, i + 1, i + 2].iter().filter_map(|n| change.get(*n)).copied().fold(0.0, f32::max);
        change[i] > limit && change[i] > around * 2.0
    }).map(|i| (i as f64 / fps * 1000.0).round() / 1000.0).collect())
}
