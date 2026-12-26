//! Small building blocks for synthesis: chance, oscillators, filters and space.

use std::f32::consts::{PI, TAU};

pub const RATE: f32 = 48_000.0;

/// A repeatable source of chance (SplitMix64), so a seed always gives the same file.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng { Rng(seed ^ 0x5bd1_e995_9d1b_54a5) }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// 0 to 1.
    pub fn unit(&mut self) -> f32 { (self.next() >> 40) as f32 / (1u64 << 24) as f32 }
    pub fn range(&mut self, low: f32, high: f32) -> f32 { low + (high - low) * self.unit() }
    /// Around zero, mostly within one either way.
    pub fn sway(&mut self) -> f32 { (self.unit() + self.unit() + self.unit() - 1.5) * 1.15 }
    pub fn chance(&mut self, p: f32) -> bool { self.unit() < p }
    pub fn below(&mut self, n: usize) -> usize { (self.next() >> 33) as usize % n.max(1) }
    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T { &from[self.below(from.len())] }
}

/// White noise that costs next to nothing.
#[derive(Clone)]
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Noise { Noise(seed.wrapping_mul(0x9e37_79b9) | 1) }
    #[inline]
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as i32 as f32 * (1.0 / 2_147_483_648.0)
    }
}

pub fn hz(key: f32) -> f32 { 440.0 * ((key - 69.0) / 12.0).exp2() }
pub fn gain(db: f32) -> f32 { 10f32.powf(db / 20.0) }
pub fn samples(seconds: f32) -> usize { (seconds * RATE).max(0.0) as usize }

/// The factor per sample that falls to a thousandth in `seconds`.
pub fn decay(seconds: f32) -> f32 { (-6.907_755 / (seconds.max(1e-4) * RATE)).exp() }
/// The share of the remaining distance to cover per sample.
pub fn glide(seconds: f32) -> f32 { 1.0 - (-1.0 / (seconds.max(1e-5) * RATE)).exp() }

/// Sine of a phase in turns, for phases from -30 000 to 30 000.
#[inline]
pub fn sine(turns: f32) -> f32 {
    let mut x = turns - turns as i32 as f32;
    if x > 0.5 { x -= 1.0 } else if x < -0.5 { x += 1.0 }
    if x > 0.25 { x = 0.5 - x } else if x < -0.25 { x = -0.5 - x }
    let x = x * TAU;
    let s = x * x;
    x * (1.0 + s * (-1.666_665_7e-1 + s * (8.333_05e-3 + s * (-1.980_84e-4 + s * 2.601_9e-6))))
}

/// Rounds the corner of a jump so the oscillator stays band-limited.
#[inline]
fn blep(phase: f32, step: f32) -> f32 {
    if phase < step {
        let t = phase / step;
        t + t - t * t - 1.0
    } else if phase > 1.0 - step {
        let t = (phase - 1.0) / step;
        t * t + t + t + 1.0
    } else { 0.0 }
}

#[inline]
pub fn saw(phase: f32, step: f32) -> f32 { phase + phase - 1.0 - blep(phase, step) }

#[inline]
pub fn square(phase: f32, step: f32) -> f32 {
    let half = if phase >= 0.5 { phase - 0.5 } else { phase + 0.5 };
    (if phase < 0.5 { 1.0 } else { -1.0 }) + blep(phase, step) - blep(half, step)
}

#[inline]
pub fn turn(phase: &mut f32, step: f32) -> f32 {
    *phase += step;
    if *phase >= 1.0 { *phase -= 1.0; }
    *phase
}

/// Smooth saturation: linear when quiet, never beyond one.
#[inline]
pub fn soften(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// Added to signals that feed themselves. Without it, silence decays into
/// numbers so small that processors handle them a hundred times more slowly.
pub const HUSH: f32 = 1e-18;

/// Zero once a decaying control no longer matters, for the same reason.
#[inline]
pub fn settle(x: f32) -> f32 { if x.abs() < 1e-9 { 0.0 } else { x } }

/// State variable filter (Simper's form): stable while its cutoff moves.
#[derive(Clone, Default)]
pub struct Filter { a: f32, b: f32, k: f32, a1: f32, a2: f32, a3: f32 }

impl Filter {
    pub fn new(freq: f32, q: f32) -> Filter {
        let mut f = Filter::default();
        f.tune(freq, q);
        f
    }
    pub fn tune(&mut self, freq: f32, q: f32) {
        let g = (PI * (freq / RATE).clamp(0.0001, 0.47)).tan();
        self.k = 1.0 / q.max(0.05);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }
    #[inline]
    fn run(&mut self, x: f32) -> (f32, f32) {
        let v3 = x + HUSH - self.b;
        let band = self.a1 * self.a + self.a2 * v3;
        let low = self.b + self.a2 * self.a + self.a3 * v3;
        self.a = band + band - self.a;
        self.b = low + low - self.b;
        (low, band)
    }
    #[inline]
    pub fn low(&mut self, x: f32) -> f32 { self.run(x).0 }
    #[inline]
    pub fn high(&mut self, x: f32) -> f32 { let (l, b) = self.run(x); x - self.k * b - l }
    /// Unity gain at the centre.
    #[inline]
    pub fn band(&mut self, x: f32) -> f32 { self.run(x).1 * self.k }
    /// Lifts or lowers the area around the centre.
    #[inline]
    pub fn bell(&mut self, x: f32, gain: f32) -> f32 { x + (gain - 1.0) * self.band(x) }
}

/// The gentlest filter: one pole.
#[derive(Clone, Default)]
pub struct Soft { y: f32, c: f32 }

impl Soft {
    pub fn new(freq: f32) -> Soft { Soft { y: 0.0, c: 1.0 - (-TAU * freq / RATE).exp() } }
    #[inline]
    pub fn low(&mut self, x: f32) -> f32 { self.y += self.c * (x + HUSH - self.y); self.y }
    #[inline]
    pub fn high(&mut self, x: f32) -> f32 { x - self.low(x) }
}

/// A delay line whose length is a power of two.
pub struct Line { data: Vec<f32>, at: usize }

impl Line {
    pub fn new(longest: usize) -> Line { Line { data: vec![0.0; (longest + 4).next_power_of_two()], at: 0 } }
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.at = (self.at + 1) & (self.data.len() - 1);
        self.data[self.at] = x;
    }
    /// The value pushed `back` samples ago; 0 is the latest.
    #[inline]
    pub fn get(&self, back: usize) -> f32 { self.data[self.at.wrapping_sub(back) & (self.data.len() - 1)] }
    #[inline]
    pub fn between(&self, back: f32) -> f32 {
        let whole = back as usize;
        let part = back - whole as f32;
        let (a, b) = (self.get(whole), self.get(whole + 1));
        a + (b - a) * part
    }
}

struct Diffuser { line: Line, len: usize }

impl Diffuser {
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        const G: f32 = 0.62;
        let old = self.line.get(self.len - 1);
        let v = x - G * old;
        self.line.push(v);
        old + G * v
    }
}

const TANKS: usize = 8;

/// A feedback delay network: diffusion, then eight damped delays that feed
/// each other. Two of them drift slowly, which hides metallic ringing.
pub struct Reverb {
    before: [Line; 2],
    wait: usize,
    diffuse: [[Diffuser; 3]; 2],
    tanks: Vec<Line>,
    lens: [f32; TANKS],
    keep: [f32; TANKS],
    damp: [f32; TANKS],
    lows: [f32; TANKS],
    damping: f32,
    phase: f32,
    drift: f32,
}

impl Reverb {
    /// `seconds` to fall by 60 dB; `bright` is where the treble starts to fade, in Hz.
    pub fn new(seconds: f32, size: f32, wait: f32, bright: f32) -> Reverb {
        const PRIMES: [f32; TANKS] = [1433.0, 1601.0, 1867.0, 2053.0, 2251.0, 2399.0, 2797.0, 3089.0];
        const SPREAD: [[usize; 3]; 2] = [[241, 379, 563], [263, 353, 601]];
        let lens = PRIMES.map(|p| p * size);
        Reverb {
            before: [Line::new(samples(wait) + 1), Line::new(samples(wait) + 1)],
            wait: samples(wait),
            diffuse: SPREAD.map(|side| side.map(|len| Diffuser { line: Line::new(len), len })),
            tanks: lens.iter().map(|l| Line::new(*l as usize + 24)).collect(),
            lens,
            keep: lens.map(|l| 10f32.powf(-3.0 * l / (seconds * RATE))),
            damp: [0.0; TANKS],
            lows: [0.0; TANKS],
            damping: 1.0 - (-TAU * bright / RATE).exp(),
            phase: 0.0,
            drift: 0.0,
        }
    }

    /// Replaces the dry input with the reverberation alone.
    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        let low = 1.0 - (-TAU * 90.0 / RATE).exp();
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            if i % 32 == 0 {
                self.phase = (self.phase + 32.0 * 0.31 / RATE).fract();
                self.drift = sine(self.phase) * 9.0 + 10.0;
            }
            let mut input = [*l + HUSH, *r - HUSH];
            for side in 0..2 {
                self.before[side].push(input[side]);
                input[side] = self.diffuse[side].iter_mut().fold(self.before[side].get(self.wait), |x, d| d.run(x));
            }
            let mut out = [0f32; TANKS];
            for t in 0..TANKS {
                let len = self.lens[t];
                let x = match t { 0 => self.tanks[t].between(len + self.drift), 5 => self.tanks[t].between(len + 20.0 - self.drift), _ => self.tanks[t].get(len as usize) };
                self.damp[t] += self.damping * (x - self.damp[t]);
                self.lows[t] += low * (self.damp[t] - self.lows[t]);
                // Bass dies a little sooner, so long tails stay clear.
                out[t] = (self.damp[t] - 0.35 * self.lows[t]) * self.keep[t];
            }
            // Householder mix: every tank feeds every other without gaining energy.
            let share = out.iter().sum::<f32>() * (2.0 / TANKS as f32);
            for t in 0..TANKS { self.tanks[t].push(input[t & 1] * 0.5 + out[t] - share); }
            *l = (out[0] - out[2] + out[4] - out[6]) * 0.7;
            *r = (out[1] - out[3] + out[5] - out[7]) * 0.7;
        }
    }
}

/// Two slightly moving copies, left and right in opposite directions.
pub struct Chorus { lines: [Line; 2], phase: f32 }

impl Chorus {
    pub fn new() -> Chorus { Chorus { lines: [Line::new(1200), Line::new(1200)], phase: 0.0 } }
    pub fn run(&mut self, left: &mut [f32], right: &mut [f32], amount: f32) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            turn(&mut self.phase, 0.55 / RATE);
            let sway = sine(self.phase) * 130.0;
            self.lines[0].push(*l);
            self.lines[1].push(*r);
            *l += self.lines[0].between(520.0 + sway) * amount;
            *r += self.lines[1].between(610.0 - sway) * amount;
        }
    }
}

/// Holds peaks under a ceiling by turning down slightly before they arrive.
pub struct Limiter { left: Line, right: Line, queue: std::collections::VecDeque<(u64, f32)>, window: Vec<f32>, sum: f64, at: u64, ceiling: f32 }

pub const LOOKAHEAD: usize = 240;

impl Limiter {
    pub fn new(ceiling: f32) -> Limiter {
        Limiter {
            left: Line::new(LOOKAHEAD * 2), right: Line::new(LOOKAHEAD * 2), queue: Default::default(),
            window: vec![1.0; LOOKAHEAD], sum: LOOKAHEAD as f64, at: 0, ceiling,
        }
    }
    /// The output is `LOOKAHEAD - 1` samples late.
    #[inline]
    pub fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = l.abs().max(r.abs());
        let want = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };
        while self.queue.back().is_some_and(|q| q.1 >= want) { self.queue.pop_back(); }
        self.queue.push_back((self.at, want));
        while self.queue.front().is_some_and(|q| q.0 + LOOKAHEAD as u64 <= self.at) { self.queue.pop_front(); }
        let least = self.queue.front().map_or(1.0, |q| q.1);
        // Averaging the lowest gains over the same span gives a smooth curve that still arrives in time.
        let slot = (self.at % LOOKAHEAD as u64) as usize;
        self.sum += f64::from(least) - f64::from(self.window[slot]);
        self.window[slot] = least;
        self.at += 1;
        self.left.push(l);
        self.right.push(r);
        let g = (self.sum / LOOKAHEAD as f64) as f32;
        let hold = |x: f32| (x * g).clamp(-self.ceiling, self.ceiling);
        (hold(self.left.get(LOOKAHEAD - 1)), hold(self.right.get(LOOKAHEAD - 1)))
    }
}

/// Equal loudness from left (-1) to right (1).
pub fn pan(at: f32) -> (f32, f32) {
    let a = (at.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
    (a.cos() * std::f32::consts::SQRT_2, a.sin() * std::f32::consts::SQRT_2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_sine_is_accurate() {
        for i in -4000..4000 {
            let x = i as f32 * 0.00173;
            assert!((sine(x) - (x * TAU).sin()).abs() < 2e-4, "{x}");
        }
    }

    #[test]
    fn oscillators_stay_band_limited() {
        // Energy that does not sit on a harmonic is aliasing.
        let f = 48_000.0 * 37.0 / 1024.0;
        for osc in [saw as fn(f32, f32) -> f32, square] {
            let mut phase = 0.0;
            let wave: Vec<f32> = (0..1024).map(|_| osc(turn(&mut phase, f / RATE), f / RATE)).collect();
            let power = |bin: usize| {
                let (mut re, mut im) = (0.0, 0.0);
                for (i, x) in wave.iter().enumerate() { let a = TAU * (bin * i % 1024) as f32 / 1024.0; re += x * a.cos(); im += x * a.sin(); }
                re * re + im * im
            };
            let (mut on, mut off) = (0.0, 0.0);
            for bin in 1..200 { if bin % 37 == 0 { on += power(bin) } else { off += power(bin) } }
            assert!(off < on * 1e-4, "{off} {on}");
        }
    }

    #[test]
    fn limiter_never_passes_the_ceiling() {
        let mut lim = Limiter::new(0.8);
        let mut rng = Rng::new(1);
        for i in 0..20_000 {
            let loud = if (i / 700) % 3 == 0 { 3.0 } else { 0.4 };
            let (l, r) = lim.run(rng.range(-loud, loud), rng.range(-loud, loud));
            assert!(l.abs() <= 0.8 && r.abs() <= 0.8);
        }
    }

    #[test]
    fn reverb_dies_away() {
        let mut rev = Reverb::new(1.5, 1.0, 0.02, 5000.0);
        let mut energy = Vec::new();
        for block in 0..60 {
            let (mut l, mut r) = (vec![0.0; 2048], vec![0.0; 2048]);
            if block == 0 { l[0] = 1.0; r[0] = 1.0; }
            rev.run(&mut l, &mut r);
            energy.push(l.iter().chain(&r).map(|x| x * x).sum::<f32>());
        }
        assert!(energy[2] > 0.0 && energy[55] < energy[2] * 1e-4, "{energy:?}");
    }
}
