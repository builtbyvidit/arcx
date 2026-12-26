//! Loudness (ITU-R BS.1770, as used by EBU R 128), true peak, and a limiter.
//!
//! Doing this here instead of in FFmpeg means one pass over the samples can
//! measure, correct and check, many times faster than real time.

use std::collections::VecDeque;

pub(crate) const RATE: usize = 48_000;

#[derive(Default, Clone, Copy)]
struct Biquad { b: [f64; 3], a: [f64; 2], z: [f64; 2] }

impl Biquad {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The K weighting of BS.1770 at 48 kHz: a high shelf, then a high pass.
fn k_weighting() -> [Biquad; 2] {
    [
        Biquad { b: [1.53512485958697, -2.69169618940638, 1.19839281085285], a: [-1.69065929318241, 0.73248077421585], z: [0.0; 2] },
        Biquad { b: [1.0, -2.0, 1.0], a: [-1.99004745483398, 0.99007225036621], z: [0.0; 2] },
    ]
}

const TAPS: usize = 12;
/// `PeakFinder` answers this many samples late.
const PEAK_DELAY: usize = TAPS / 2;

/// The height of the wave between samples, found by 4x oversampling.
struct PeakFinder { phases: [[f32; TAPS]; 3], bound: f32, line: Vec<f32> }

impl PeakFinder {
    fn new() -> PeakFinder {
        let mut phases = [[0f32; TAPS]; 3];
        for (i, phase) in phases.iter_mut().enumerate() {
            let offset = (TAPS / 2 - 1) as f64 + (i + 1) as f64 / 4.0;
            for (k, tap) in phase.iter_mut().enumerate() {
                let x = (k as f64 - offset) * std::f64::consts::PI;
                let window = (x / (TAPS as f64 + 1.0)).cos().powi(2);
                *tap = (x.sin() / x * window) as f32;
            }
            let sum: f32 = phase.iter().sum();
            phase.iter_mut().for_each(|t| *t /= sum);
        }
        let bound = phases.iter().map(|p| p.iter().map(|t| t.abs()).sum::<f32>()).fold(1.0, f32::max);
        PeakFinder { phases, bound, line: vec![0.0; TAPS - 1] }
    }

    /// Writes one height per sample into `out`. Where nothing could exceed
    /// `floor` the plain sample is used, which saves most of the work.
    fn scan(&mut self, block: impl Iterator<Item = f32>, floor: f32, out: &mut Vec<f32>) {
        self.line.extend(block);
        out.clear();
        let count = self.line.len() - (TAPS - 1);
        for from in (0..count).step_by(32) {
            let to = (from + 32).min(count);
            let span = &self.line[from..to + TAPS - 1];
            let loud = span.iter().fold(0f32, |m, x| m.max(x.abs())) * self.bound > floor;
            for w in span.windows(TAPS) {
                let mut high = w[TAPS / 2 - 1].abs();
                if loud {
                    for p in &self.phases {
                        high = high.max(p.iter().zip(w).map(|(a, b)| a * b).sum::<f32>().abs());
                    }
                }
                out.push(high);
            }
        }
        self.line.drain(..count);
    }
}

/// Measures interleaved 48 kHz stereo.
pub(crate) struct Meter {
    weights: [[Biquad; 2]; 2],
    /// Mean energy of each finished 100 ms.
    tenths: Vec<f32>,
    energy: f64,
    count: usize,
    finders: [PeakFinder; 2],
    heights: Vec<f32>,
    peak: f32,
}

impl Meter {
    pub fn new() -> Meter {
        Meter {
            weights: [k_weighting(); 2], tenths: Vec::new(), energy: 0.0, count: 0,
            finders: [PeakFinder::new(), PeakFinder::new()], heights: Vec::new(), peak: 0.0,
        }
    }

    pub fn push(&mut self, stereo: &[f32]) {
        for frame in stereo.chunks_exact(2) {
            for (w, x) in self.weights.iter_mut().zip(frame) {
                let shelved = w[0].run(*x as f64);
                let y = w[1].run(shelved);
                self.energy += y * y;
            }
            self.count += 1;
            if self.count == RATE / 10 {
                self.tenths.push((self.energy / self.count as f64) as f32);
                (self.energy, self.count) = (0.0, 0);
            }
        }
        for (c, finder) in self.finders.iter_mut().enumerate() {
            finder.scan(stereo.iter().skip(c).step_by(2).copied(), self.peak, &mut self.heights);
            self.peak = self.heights.iter().copied().fold(self.peak, f32::max);
        }
    }

    /// Integrated loudness in LUFS; minus infinity for silence or under 0.4 s.
    pub fn loudness(&self) -> f64 {
        let blocks: Vec<f64> = self.tenths.windows(4).map(|w| w.iter().map(|e| *e as f64).sum::<f64>() / 4.0).collect();
        let level = |energy: f64| -0.691 + 10.0 * energy.log10();
        let mean = |gate: f64| {
            let (sum, n) = blocks.iter().filter(|e| level(**e) > gate).fold((0.0, 0), |(s, n), e| (s + e, n + 1));
            if n == 0 { f64::NEG_INFINITY } else { level(sum / n as f64) }
        };
        let rough = mean(-70.0);
        if rough.is_finite() { mean((rough - 10.0).max(-70.0)) } else { rough }
    }

    /// True peak in dBTP.
    pub fn peak(&mut self) -> f64 {
        // The last few samples are still waiting for what follows them.
        self.push(&[0.0; TAPS * 2]);
        20.0 * (self.peak as f64).log10()
    }
}

/// How far ahead the limiter looks, in samples (5 ms).
const AHEAD: usize = RATE / 200;

/// Applies a gain and keeps the result under a ceiling. The gain starts to
/// fall before a peak arrives, so nothing is clipped and nothing clicks.
pub(crate) struct Limiter {
    gain: f32,
    ceiling: f32,
    finders: [PeakFinder; 2],
    heights: [Vec<f32>; 2],
    waiting: VecDeque<[f32; 2]>,
    /// Smallest gain needed in the look-ahead window, as rising (time, gain) pairs.
    lows: VecDeque<(u64, f32)>,
    recent: VecDeque<f32>,
    sum: f64,
    level: f32,
    recover: f32,
    time: u64,
    skip: usize,
}

impl Limiter {
    pub fn new(gain_db: f64, ceiling_db: f64) -> Limiter {
        Limiter {
            gain: 10f64.powf(gain_db / 20.0) as f32, ceiling: 10f64.powf(ceiling_db / 20.0) as f32,
            finders: [PeakFinder::new(), PeakFinder::new()], heights: [Vec::new(), Vec::new()],
            waiting: VecDeque::new(), lows: VecDeque::new(),
            recent: std::iter::repeat_n(1.0, AHEAD).collect(), sum: AHEAD as f64, level: 1.0,
            // Back to full level in roughly a quarter of a second.
            recover: 1.0 - (-1.0 / (0.08 * RATE as f32)).exp(),
            time: 0, skip: AHEAD - 1 + PEAK_DELAY,
        }
    }

    /// Appends the processed sound to `out`. The delay of the look-ahead is
    /// taken off the start, so output lags input until `flush`.
    pub fn run(&mut self, stereo: &[f32], out: &mut Vec<f32>) {
        for c in 0..2 {
            self.finders[c].scan(stereo.iter().skip(c).step_by(2).map(|x| x * self.gain), self.ceiling, &mut self.heights[c]);
        }
        for (i, frame) in stereo.chunks_exact(2).enumerate() {
            self.waiting.push_back([frame[0] * self.gain, frame[1] * self.gain]);
            let high = self.heights[0][i].max(self.heights[1][i]);
            let need = if high > self.ceiling { self.ceiling / high } else { 1.0 };
            while self.lows.back().is_some_and(|l| l.1 >= need) { self.lows.pop_back(); }
            self.lows.push_back((self.time, need));
            if self.lows[0].0 + (AHEAD as u64) <= self.time { self.lows.pop_front(); }
            self.time += 1;
            self.level = self.lows[0].1.min(self.level + (1.0 - self.level) * self.recover);
            self.sum += (self.level - self.recent.pop_front().unwrap_or(1.0)) as f64;
            self.recent.push_back(self.level);
            if self.skip > 0 { self.skip -= 1; continue; }
            let g = (self.sum / AHEAD as f64) as f32;
            if let Some([l, r]) = self.waiting.pop_front() { out.extend([l * g, r * g]); }
        }
    }

    pub fn flush(&mut self, out: &mut Vec<f32>) { self.run(&[0.0; (AHEAD - 1 + PEAK_DELAY) * 2], out); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{self, Job};
    use std::process::Stdio;

    fn noise(n: usize, level: f32) -> Vec<f32> {
        let mut seed = 1u32;
        (0..n * 2).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * level }).collect()
    }

    #[test]
    fn a_standard_tone_measures_as_the_standard_says() {
        // BS.1770: a 997 Hz sine at 0 dBFS in one channel reads -3.01 LUFS.
        let tone: Vec<f32> = (0..RATE * 3).flat_map(|i| [(i as f32 * 997.0 / RATE as f32 * std::f32::consts::TAU).sin(), 0.0]).collect();
        let mut m = Meter::new();
        m.push(&tone);
        assert!((m.loudness() + 3.01).abs() < 0.05, "{}", m.loudness());
        assert!(m.peak().abs() < 0.1);
        // A quarter-rate sine sampled at 45 degrees peaks 3 dB above its samples.
        let sly: Vec<f32> = (0..RATE).flat_map(|i| { let x = ((i as f32 + 0.5) * std::f32::consts::FRAC_PI_2).sin(); [x, x] }).collect();
        let mut m = Meter::new();
        m.push(&sly);
        assert!(m.peak().abs() < 0.3, "{}", m.peak());
    }

    #[test]
    fn agrees_with_ffmpeg() {
        let graph = "aevalsrc='0.4*random(0)*sin(3*t)+0.3*sin(2*PI*180*t)|0.5*sin(2*PI*(400+900*t)*t)*gt(mod(t,2),0.8)':s=48000:d=8";
        let out = process::command(&process::ffmpeg().unwrap())
            .args(["-hide_banner", "-nostdin", "-f", "lavfi", "-i", graph, "-af", "ebur128=peak=true:framelog=verbose", "-f", "null", "-"]).output().unwrap();
        let log = String::from_utf8_lossy(&out.stderr).into_owned();
        let value = |key: &str| log.lines().rev().find_map(|l| l.trim().strip_prefix(key)?.split_whitespace().next()?.parse::<f64>().ok()).unwrap();
        let args = process::quiet().add(&["-f", "lavfi", "-i", graph, "-f", "f32le", "pipe:1"]);
        let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing).unwrap();
        let mut m = Meter::new();
        process::samples(&mut job.stdout(), |s| { m.push(s); Ok(()) }).unwrap();
        assert!((m.loudness() - value("I:")).abs() < 0.11, "{} against {}", m.loudness(), value("I:"));
        assert!((m.peak() - value("Peak:")).abs() < 0.3, "{} against {}", m.peak(), value("Peak:"));
    }

    #[test]
    fn the_limiter_holds_the_ceiling_and_keeps_time() {
        let input = noise(RATE, 0.9);
        let (mut l, mut out) = (Limiter::new(6.0, -1.5), Vec::new());
        for block in input.chunks(1234) { l.run(block, &mut out); }
        l.flush(&mut out);
        assert_eq!(out.len(), input.len());
        let mut m = Meter::new();
        m.push(&out);
        assert!(m.peak() < -1.2, "{}", m.peak());
        // Quiet sound passes untouched and at the same sample.
        let mut quiet = noise(5000, 0.1);
        quiet[2468] = 0.4;
        let (mut l, mut out) = (Limiter::new(0.0, -1.5), Vec::new());
        l.run(&quiet, &mut out);
        l.flush(&mut out);
        assert!(quiet.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn silence_is_minus_infinity() {
        let mut m = Meter::new();
        m.push(&vec![0.0; RATE * 2]);
        assert_eq!((m.loudness(), m.peak()), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    }

    #[test]
    #[ignore = "a measurement, not a check"]
    fn speed_of_a_minute() {
        let input = noise(RATE * 60, 0.7);
        let t = std::time::Instant::now();
        Meter::new().push(&input);
        let metered = t.elapsed();
        let (mut l, mut out) = (Limiter::new(3.0, -1.5), Vec::new());
        l.run(&input, &mut out);
        println!("meter {metered:?}, limiter {:?}", t.elapsed() - metered);
    }
}
