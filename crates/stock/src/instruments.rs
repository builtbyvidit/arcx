//! The instruments. Each note becomes a `Voice` that adds itself to its
//! channel until it has died away.

use crate::dsp::{decay, glide, hz, pan, samples, saw, settle, sine, soften, square, turn, Filter, Noise, Rng, Soft, RATE};

pub trait Voice {
    /// Adds the next stretch of sound; false once the note is over.
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Inst {
    // Struck and plucked
    Piano, Felt, Electric, Nylon, Steel, Muted, Pizzicato, Marimba, Kalimba, Glocken, Bell, Upright,
    // Sustained
    Pad, Warm, Air, Strings, Spiccato, Brass, Reed,
    // Electronic
    RoundBass, SawBass, Drone, Sequence, Lead,
    // Drums
    Kick, SoftKick, DeepKick, Snare, Brush, Rim, Clap, Snap, Hat, OpenHat, Shaker, Tom, Taiko, Crash, Wood, Clock, Crackle, Swell, Boom,
}

/// What one note needs. `key` is a MIDI number; for drums it shifts the pitch
/// around 60.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub key: f32,
    /// How hard it is played, 0 to 1.
    pub vel: f32,
    /// Samples until it is let go.
    pub gate: usize,
    /// Brightness around 1.
    pub bright: f32,
    pub pan: f32,
    pub seed: u32,
}

pub fn voice(inst: Inst, t: Tone) -> Box<dyn Voice> {
    use Inst::*;
    let f = hz(t.key);
    let mut rng = Rng::new(u64::from(t.seed));
    match inst {
        Piano => piano(t, 1.0),
        Felt => piano(t, 0.5),
        Electric => Box::new(Tine::new(t)),
        Nylon => string(t, Pluck { ring: 3.2, damp: 0.42, dark: 2600.0, place: 0.22, body: 0.5, release: 0.12, level: 0.62 }),
        Steel => string(t, Pluck { ring: 4.5, damp: 0.24, dark: 4600.0, place: 0.14, body: 0.4, release: 0.14, level: 0.5 }),
        Muted => string(t, Pluck { ring: 0.55, damp: 0.45, dark: 2400.0, place: 0.12, body: 0.3, release: 0.06, level: 0.75 }),
        Pizzicato => string(t, Pluck { ring: 0.7, damp: 0.5, dark: 1700.0, place: 0.3, body: 0.8, release: 0.1, level: 0.95 }),
        Upright => string(t, Pluck { ring: 2.4, damp: 0.5, dark: 700.0, place: 0.35, body: 0.6, release: 0.09, level: 1.25 }),
        Marimba => Box::new(Struck::new(t, 0.004, &[(1.0, 1.0, 0.75), (3.94, 0.22, 0.16), (9.6, 0.07, 0.06)], 0.55, 60.0, 0.1)),
        Kalimba => Box::new(Struck::new(t, 0.003, &[(1.0, 1.0, 1.1), (2.0, 0.08, 0.7), (5.42, 0.16, 0.12), (8.9, 0.05, 0.06)], 0.5, 60.0, 0.12)),
        Glocken => Box::new(Struck::new(t, 0.002, &[(1.0, 1.0, 1.9), (2.76, 0.28, 0.8), (5.4, 0.1, 0.3)], 0.3, 78.0, 0.02)),
        Bell => Box::new(Struck::new(t, 0.012, &[(0.5, 0.35, 4.0), (1.0, 1.0, 3.4), (1.004, 0.5, 3.0), (2.0, 0.3, 1.9), (3.01, 0.13, 1.2), (4.2, 0.07, 0.7)], 0.3, 66.0, 0.0)),
        Pad => patch(t, Patch { voices: 5, detune: 0.13, width: 0.9, cutoff: 900.0, sweep: 0.5, sweep_time: 2.5, attack: 0.55, release: 1.1, level: 0.15, ..PLAIN }),
        Warm => patch(t, Patch { wave: Wave::Triangle, voices: 3, detune: 0.08, width: 0.8, cutoff: 700.0, attack: 0.7, release: 1.4, level: 0.27, ..PLAIN }),
        Air => patch(t, Patch { voices: 3, detune: 0.11, width: 1.0, cutoff: 620.0, sweep: 1.0, sweep_time: 6.0, attack: 2.0, release: 3.0, breath: 0.05, level: 0.2, ..PLAIN }),
        Strings => patch(t, Patch { voices: 4, detune: 0.09, width: 0.9, cutoff: 1500.0, follow: 0.3, attack: 0.28, release: 0.6, vibrato: 0.06, breath: 0.015, level: 0.15, ..PLAIN }),
        Spiccato => patch(t, Patch { voices: 3, detune: 0.08, width: 0.6, cutoff: 1100.0, follow: 0.4, sweep: 1.1, sweep_time: 0.09, attack: 0.012, decay: 0.34, sustain: 0.0, release: 0.12, breath: 0.03, level: 0.34, ..PLAIN }),
        Brass => patch(t, Patch { voices: 3, detune: 0.07, width: 0.5, cutoff: 520.0, follow: 0.4, sweep: 1.3, sweep_time: 0.7, attack: 0.09, release: 0.35, vibrato: 0.03, level: 0.25, ..PLAIN }),
        Reed => patch(t, Patch { wave: Wave::Square, voices: 1, cutoff: 900.0, follow: 0.5, attack: 0.03, release: 0.09, vibrato: 0.05, breath: 0.01, level: 0.3, ..PLAIN }),
        RoundBass => patch(t, Patch { wave: Wave::Triangle, voices: 1, cutoff: 420.0, sweep: 1.2, sweep_time: 0.12, attack: 0.006, decay: 1.6, sustain: 0.55, release: 0.07, sub: 0.5, level: 0.6, ..PLAIN }),
        SawBass => patch(t, Patch { voices: 2, detune: 0.05, cutoff: 260.0, sweep: 2.0, sweep_time: 0.13, resonance: 1.1, attack: 0.004, decay: 0.5, sustain: 0.35, release: 0.05, sub: 0.7, level: 0.42, ..PLAIN }),
        Drone => patch(t, Patch { voices: 3, detune: 0.1, width: 0.5, cutoff: 190.0, sweep: 1.3, sweep_time: 7.0, attack: 1.2, release: 1.8, sub: 0.6, level: 0.4, ..PLAIN }),
        Sequence => patch(t, Patch { voices: 3, detune: 0.09, width: 0.7, cutoff: 600.0, follow: 0.4, sweep: 1.7, sweep_time: 0.11, resonance: 1.4, attack: 0.004, decay: 0.32, sustain: 0.0, release: 0.12, level: 0.33, ..PLAIN }),
        Lead => patch(t, Patch { wave: Wave::Square, voices: 2, detune: 0.07, width: 0.4, cutoff: 1100.0, follow: 0.4, sweep: 0.7, sweep_time: 0.25, attack: 0.012, decay: 1.2, sustain: 0.6, release: 0.16, vibrato: 0.05, level: 0.22, ..PLAIN }),
        Kick => Box::new(Drum::new(t, 47.0, 155.0, 0.045, 0.42, 0.9).hit(0.35, 3200.0, 0.006)),
        SoftKick => Box::new(Drum::new(t, 50.0, 95.0, 0.05, 0.32, 0.85).hit(0.12, 900.0, 0.01)),
        DeepKick => Box::new(Drum::new(t, 41.0, 130.0, 0.06, 0.7, 0.95).hit(0.25, 2200.0, 0.008)),
        Tom => Box::new(Drum::new(t, 98.0 * (f / 261.6), 150.0 * (f / 261.6), 0.07, 0.55, 0.7).hit(0.2, 1500.0, 0.02)),
        Taiko => Box::new(Drum::new(t, 62.0 * (f / 261.6), 105.0 * (f / 261.6), 0.05, 1.1, 0.9).hit(0.5, 700.0, 0.05)),
        Boom => Box::new(Drum::new(t, 33.0, 72.0, 0.35, 2.6, 0.9).hit(0.35, 300.0, 0.25)),
        Snare => Box::new(Rattle::new(t, &[(1700.0, 0.7, 0.16, 0.5), (5200.0, 0.8, 0.12, 0.28)]).body(188.0, 0.11, 0.5)),
        Brush => Box::new(Rattle::new(t, &[(2600.0, 0.6, 0.13, 0.5)]).swell(0.012).body(170.0, 0.05, 0.14)),
        Rim => Box::new(Struck::new(Tone { key: 60.0, ..t }, 0.0004, &[(1.7, 0.7, 0.05), (4.1, 0.6, 0.035), (6.3, 0.3, 0.02)], 0.3, 60.0, 0.25)),
        Clap => Box::new(Rattle::new(t, &[(1250.0, 1.3, 0.17, 0.9), (2600.0, 0.9, 0.09, 0.3)]).hands(&[0.0, 0.011, 0.021, 0.03])),
        Snap => Box::new(Rattle::new(t, &[(2100.0, 2.6, 0.07, 1.4)]).hands(&[0.0, 0.008])),
        Hat => Box::new(Rattle::new(t, &[(9200.0, 0.9, 0.045, 0.45)])),
        OpenHat => Box::new(Rattle::new(t, &[(8400.0, 0.8, 0.3, 0.36)])),
        Shaker => Box::new(Rattle::new(t, &[(7200.0, 1.0, 0.06, 0.5)]).swell(0.022)),
        Crash => Box::new(Rattle::new(t, &[(7500.0, 0.5, 2.4, 0.3), (4200.0, 0.7, 1.3, 0.12)]).swell(0.004)),
        Wood => Box::new(Struck::new(t, 0.0006, &[(1.0, 1.0, 0.07), (2.42, 0.4, 0.04)], 0.5, 72.0, 0.1)),
        Clock => Box::new(Struck::new(Tone { key: 84.0 + rng.range(-0.3, 0.3), ..t }, 0.0003, &[(1.0, 0.7, 0.035), (2.31, 0.6, 0.022), (3.9, 0.4, 0.012)], 0.35, 84.0, 0.3)),
        Crackle => Box::new(Dust::new(t)),
        Swell => Box::new(Rise::new(t)),
    }
}

/// Fades a voice out after it is let go, and says when nothing is left.
struct Release { left: usize, gain: f32, fall: f32 }

impl Release {
    fn new(gate: usize, seconds: f32) -> Release { Release { left: gate, gain: 1.0, fall: decay(seconds) } }
    #[inline]
    fn next(&mut self) -> f32 {
        if self.left > 0 { self.left -= 1 } else { self.gain *= self.fall }
        self.gain
    }
    fn over(&self) -> bool { self.gain < 4e-4 }
}

const LANES: usize = 8;

/// Eight decaying partials computed together. Each is a turning vector that
/// shrinks a little every sample, which is far cheaper than a sine per partial.
#[derive(Clone, Default)]
struct Bank { re: [f32; LANES], im: [f32; LANES], cos: [f32; LANES], sin: [f32; LANES], left: f32, right: f32 }

impl Bank {
    fn set(&mut self, i: usize, freq: f32, level: f32, seconds: f32) {
        // Above this a partial would fold back into hearing.
        if freq > RATE * 0.42 { return; }
        let turn = std::f32::consts::TAU * freq / RATE;
        let keep = decay(seconds);
        self.re[i] = level;
        self.cos[i] = turn.cos() * keep;
        self.sin[i] = turn.sin() * keep;
    }
    #[inline]
    fn next(&mut self) -> f32 {
        let mut sum = 0.0;
        let mut out = [0f32; LANES];
        for i in 0..LANES {
            let re = self.re[i] * self.cos[i] - self.im[i] * self.sin[i];
            let im = self.re[i] * self.sin[i] + self.im[i] * self.cos[i];
            self.re[i] = re;
            self.im[i] = im;
            out[i] = im;
        }
        for x in out { sum += x; }
        sum
    }
    /// Silences partials that have died away and says whether any are left.
    fn alive(&mut self) -> bool {
        let mut left = false;
        for i in 0..LANES {
            if self.re[i].abs() + self.im[i].abs() < 2e-6 { (self.re[i], self.im[i]) = (0.0, 0.0); } else { left = true; }
        }
        left
    }
}

/// A short knock or breath of filtered noise at the start of a note.
struct Knock { noise: Noise, tone: Soft, level: f32, fall: f32 }

impl Knock {
    #[inline]
    fn next(&mut self) -> f32 {
        if self.level < 1e-5 { return 0.0; }
        self.level *= self.fall;
        self.tone.low(self.noise.next()) * self.level
    }
}

/// Piano, bells and bars: a sum of decaying partials.
struct Struck { banks: Vec<Bank>, knock: Knock, attack: f32, rise: f32, release: Release }

impl Struck {
    /// `partials` are (ratio, level, seconds at key `home`).
    fn new(t: Tone, attack: f32, partials: &[(f32, f32, f32)], level: f32, home: f32, knock: f32) -> Struck {
        let f = hz(t.key);
        let mut bank = Bank::default();
        // Higher notes ring for less time.
        let ring = ((home - t.key) / 22.0).exp2();
        for (i, (ratio, amp, seconds)) in partials.iter().take(LANES).enumerate() {
            let shine = if i == 0 { 1.0 } else { t.bright * (0.35 + 0.65 * t.vel) };
            // The small offsets stop repeated notes from sounding stamped out.
            bank.set(i, f * ratio, amp * shine * level * t.vel, (seconds * ring * 3.0).max(0.02));
        }
        (bank.left, bank.right) = pan(t.pan);
        Struck {
            banks: vec![bank],
            knock: Knock { noise: Noise::new(t.seed), tone: Soft::new(1800.0), level: knock * t.vel, fall: decay(0.03) },
            attack: 0.0, rise: 1.0 / (attack * RATE).max(1.0), release: Release::new(usize::MAX, 0.3),
        }
    }
}

fn piano(t: Tone, hardness: f32) -> Box<dyn Voice> {
    let f = hz(t.key);
    let mut rng = Rng::new(u64::from(t.seed));
    let stiff = 0.000_35 * ((t.key - 60.0) / 16.0).exp2();
    // A soft hammer leaves out the upper partials.
    let top = (420.0 + 2300.0 * hardness * t.vel) * t.bright + f * 0.55;
    let ring = 9.0 * ((60.0 - t.key) / 19.0).exp2().clamp(0.12, 1.9);
    let mut banks = Vec::new();
    // Two sets of slightly different strings: one loud and brief, one quiet
    // and long. Their slow beating is what makes a held note feel alive.
    for (side, share, time, drift) in [(-0.28, 0.68, 0.32, 0.0), (0.28, 0.36, 1.0, rng.range(0.12, 0.3))] {
        for group in 0..2 {
            let mut bank = Bank::default();
            for i in 0..LANES {
                let n = (group * LANES + i + 1) as f32;
                let freq = f * n * (1.0 + stiff * n * n).sqrt() + drift * n.sqrt();
                // The hammer strikes at an eighth of the string, so every eighth partial is weak.
                let place = 0.25 + 0.75 * sine(n / 16.0).abs();
                let level = (-(freq - f) / top).exp() * place / n.powf(0.4);
                bank.set(i, freq, level * share * t.vel.powf(1.2) * 0.62, (ring * time / (1.0 + 0.32 * (n - 1.0))).max(0.05));
            }
            // Low notes sit a little left, high ones right, as at the keyboard.
            (bank.left, bank.right) = pan(t.pan + side + (t.key - 62.0) / 90.0);
            if bank.alive() { banks.push(bank); }
        }
    }
    Box::new(Struck {
        banks,
        knock: Knock { noise: Noise::new(t.seed), tone: Soft::new(320.0), level: 0.16 * t.vel, fall: decay(0.07) },
        attack: 0.0,
        rise: 1.0 / (RATE * (0.0015 + 0.004 * (1.0 - hardness))),
        // Dampers take longer to quiet the heavy bass strings.
        release: Release::new(t.gate, if t.key < 48.0 { 0.55 } else { 0.35 }),
    })
}

impl Voice for Struck {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.attack = (self.attack + self.rise).min(1.0);
            let g = self.attack * self.release.next();
            let k = self.knock.next();
            let (mut a, mut b) = (k, k);
            for bank in &mut self.banks {
                let x = bank.next();
                a += x * bank.left;
                b += x * bank.right;
            }
            *l += a * g;
            *r += b * g;
        }
        self.banks.retain_mut(Bank::alive);
        !self.release.over() && !self.banks.is_empty()
    }
}

/// An electric piano: a sine whose phase is moved by another, plus the short
/// high "tine" that gives the attack its glassy edge.
struct Tine { phase: f32, step: f32, tine: f32, index: f32, index_fall: f32, rest: f32, chime: f32, chime_fall: f32, amp: f32, fall: f32, attack: f32, wobble: f32, pan: f32, release: Release }

impl Tine {
    fn new(t: Tone) -> Tine {
        let ring = ((60.0 - t.key) / 24.0).exp2();
        Tine {
            phase: 0.0, step: hz(t.key) / RATE, tine: 0.0,
            index: 0.34 * t.vel * t.bright, index_fall: decay(1.3 * ring), rest: 0.05 * t.bright,
            chime: 0.07 * t.vel * t.vel * t.bright, chime_fall: decay(0.28),
            amp: 0.5 * t.vel, fall: decay(6.5 * ring), attack: 0.0,
            wobble: Rng::new(u64::from(t.seed)).unit(), pan: t.pan, release: Release::new(t.gate, 0.28),
        }
    }
}

impl Voice for Tine {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            turn(&mut self.phase, self.step);
            turn(&mut self.tine, (self.step * 14.0).min(0.4));
            turn(&mut self.wobble, 4.3 / RATE);
            self.index = settle(self.index * self.index_fall);
            self.chime = settle(self.chime * self.chime_fall);
            self.amp *= self.fall;
            self.attack = (self.attack + 1.0 / 90.0).min(1.0);
            let x = sine(self.phase + sine(self.phase) * (self.index + self.rest) * 0.8) + sine(self.tine) * self.chime;
            let g = self.amp * self.attack * self.release.next();
            let lean = self.pan + 0.22 * sine(self.wobble);
            *l += x * g * (1.0 - lean);
            *r += x * g * (1.0 + lean);
        }
        !self.release.over() && self.amp > 2e-4
    }
}

struct Pluck { ring: f32, damp: f32, dark: f32, place: f32, body: f32, release: f32, level: f32 }

/// A plucked string (Karplus-Strong): a burst of noise going round a loop
/// that loses a little treble each time.
struct Twang {
    loop_: Vec<f32>, at: usize, keep: f32, damp: f32, last: f32, tune: f32, tune_in: f32, tune_out: f32,
    body: [Filter; 2], body_mix: f32, level: f32, left: f32, right: f32, attack: f32, release: Release, quiet: f32,
}

fn string(t: Tone, p: Pluck) -> Box<dyn Voice> {
    let f = hz(t.key).max(20.0);
    let damp = (p.damp / t.bright.max(0.3)).clamp(0.05, 0.5);
    // The loop filter delays by `damp` samples; an all-pass makes up the fraction.
    let period = RATE / f - damp;
    let len = (period - 0.2) as usize;
    let part = period - len as f32;
    let mut noise = Noise::new(t.seed);
    let burst: Vec<f32> = (0..len).map(|_| noise.next()).collect();
    let mut soft = [Soft::new(p.dark * t.bright * (0.4 + 0.8 * t.vel)), Soft::new(p.dark * t.bright * 1.6)];
    // The same burst goes through the filters twice and the second pass is kept,
    // so the end of the loop meets its start without a step.
    let raw: Vec<f32> = burst.iter().chain(&burst).map(|x| { let y = soft[0].low(*x); soft[1].low(y) }).skip(len).collect();
    let offset = ((len as f32 * p.place) as usize).max(1);
    let mut wave: Vec<f32> = (0..len).map(|i| raw[i] - raw[(i + offset) % len]).collect();
    let mean = wave.iter().sum::<f32>() / len as f32;
    let rms = (wave.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / len as f32).sqrt().max(1e-6);
    for x in &mut wave { *x = (*x - mean) / rms * 0.25; }
    let ring = p.ring * ((60.0 - t.key) / 30.0).exp2();
    let (left, right) = pan(t.pan);
    // The filters in the loop also begin as if it had been turning already.
    let end = wave[len - 1];
    Box::new(Twang {
        loop_: wave, at: 0, keep: 10f32.powf(-3.0 / (f * ring)), damp, last: end, tune: (1.0 - part) / (1.0 + part), tune_in: end, tune_out: end,
        body: [Filter::new(118.0, 1.6), Filter::new(235.0, 1.8)], body_mix: p.body, level: p.level * t.vel, left, right,
        attack: 0.0, release: Release::new(t.gate, p.release), quiet: 1.0,
    })
}

impl Voice for Twang {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        let mut peak = 0f32;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = self.loop_[self.at];
            let y = self.keep * ((1.0 - self.damp) * x + self.damp * self.last);
            self.last = x;
            let tuned = self.tune * y + self.tune_in - self.tune * self.tune_out;
            self.tune_in = y;
            self.tune_out = tuned;
            self.loop_[self.at] = tuned;
            self.at += 1;
            if self.at == self.loop_.len() { self.at = 0; }
            peak = peak.max(x.abs());
            let wood = self.body[0].band(x) + self.body[1].band(x);
            // The loop starts at any value; a finger takes about a millisecond to let go.
            self.attack = (self.attack + 1.0 / 60.0).min(1.0);
            let out = (x + wood * self.body_mix) * self.level * self.attack * self.release.next();
            *l += out * self.left;
            *r += out * self.right;
        }
        self.quiet = self.quiet * 0.9 + peak * 0.1;
        !self.release.over() && self.quiet > 2e-4
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Wave { Saw, Square, Triangle }

/// Settings for oscillators through a filter: pads, strings, basses and leads.
#[derive(Clone, Copy)]
struct Patch {
    wave: Wave, voices: usize, detune: f32, width: f32,
    cutoff: f32, follow: f32, sweep: f32, sweep_time: f32, resonance: f32,
    attack: f32, decay: f32, sustain: f32, release: f32,
    vibrato: f32, sub: f32, breath: f32, level: f32,
}

const PLAIN: Patch = Patch {
    wave: Wave::Saw, voices: 1, detune: 0.0, width: 0.0, cutoff: 1000.0, follow: 0.2, sweep: 0.0, sweep_time: 1.0, resonance: 0.7,
    attack: 0.01, decay: 1.0, sustain: 1.0, release: 0.2, vibrato: 0.0, sub: 0.0, breath: 0.0, level: 0.3,
};

struct Synth {
    p: Patch, phases: [f32; 5], steps: [f32; 5], gains: [(f32, f32); 5], sub: f32, sub_step: f32, filters: [Filter; 2],
    cutoff: f32, sweep: f32, sweep_fall: f32, amp: f32, attacking: bool, attack: f32, decay: f32, level: f32,
    shake: f32, shake_step: f32, age: f32, bend: f32, noise: Noise, breath: Soft, release: Release, left: f32, right: f32,
}

fn patch(t: Tone, p: Patch) -> Box<dyn Voice> {
    let f = hz(t.key);
    let mut rng = Rng::new(u64::from(t.seed));
    let n = p.voices.clamp(1, 5);
    let (mut phases, mut steps, mut gains) = ([0.0; 5], [0.0; 5], [(0.0, 0.0); 5]);
    for i in 0..n {
        let spread = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 * 2.0 - 1.0 };
        // Uneven spacing avoids a regular beat between the copies.
        let cents = spread * p.detune * (1.0 + 0.25 * rng.sway());
        phases[i] = if n == 1 && p.wave != Wave::Saw { 0.0 } else { rng.unit() };
        steps[i] = f * (cents / 12.0).exp2() / RATE;
        let side = if i % 2 == 0 { spread } else { -spread };
        let (l, r) = pan(side * p.width);
        gains[i] = (l / (n as f32).sqrt(), r / (n as f32).sqrt());
    }
    let (left, right) = pan(t.pan);
    let cutoff = p.cutoff * (f / 261.6).powf(p.follow) * t.bright * (0.55 + 0.6 * t.vel);
    Box::new(Synth {
        phases, steps, gains, sub: 0.0, sub_step: (if f > 70.0 { f * 0.5 } else { f }) / RATE,
        filters: [Filter::new(cutoff, p.resonance), Filter::new(cutoff, p.resonance)], cutoff,
        // Quick sweeps close from bright to dark; slow ones open up.
        sweep: 1.0, sweep_fall: decay(p.sweep_time * 1.6), amp: 0.0, attacking: true, attack: 1.0 / (p.attack * RATE), decay: glide(p.decay * 0.4),
        level: p.level * t.vel, shake: rng.unit(), shake_step: rng.range(4.8, 5.7) / RATE, age: 0.0, bend: 1.0,
        noise: Noise::new(t.seed), breath: Soft::new((f * 3.0).min(5000.0)), release: Release::new(t.gate, p.release * 1.4), left, right, p,
    })
}

impl Voice for Synth {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = self.p.voices.clamp(1, 5);
        let opening = self.p.sweep_time > 1.0;
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            if i % 16 == 0 {
                // Slow controls do not need every sample.
                self.sweep = settle(self.sweep * self.sweep_fall.powi(16));
                self.age += 16.0 / RATE;
                let amount = if opening { 1.0 - self.sweep } else { self.sweep };
                if self.p.sweep != 0.0 {
                    let freq = (self.cutoff * (self.p.sweep * amount).exp2()).min(16_000.0);
                    for f in &mut self.filters { f.tune(freq, self.p.resonance); }
                }
                if self.p.vibrato > 0.0 {
                    turn(&mut self.shake, self.shake_step * 16.0);
                    // A player settles on the note before the vibrato starts.
                    let depth = self.p.vibrato * ((self.age - 0.25) * 2.0).clamp(0.0, 1.0);
                    self.bend = (sine(self.shake) * depth / 12.0).exp2();
                }
            }
            if self.attacking {
                self.amp += self.attack;
                if self.amp >= 1.0 { self.amp = 1.0; self.attacking = false; }
            } else { self.amp += (self.p.sustain - self.amp) * self.decay; }
            let (mut a, mut b) = (0.0, 0.0);
            for v in 0..n {
                let step = self.steps[v] * self.bend;
                let phase = turn(&mut self.phases[v], step);
                let x = match self.p.wave {
                    Wave::Saw => saw(phase, step),
                    Wave::Square => square(phase, step) * 0.8,
                    // Corners this soft alias far below hearing.
                    Wave::Triangle => 1.6 * (1.0 - 4.0 * (phase - 0.5).abs()),
                };
                a += x * self.gains[v].0;
                b += x * self.gains[v].1;
            }
            if self.p.breath > 0.0 {
                let air = self.breath.low(self.noise.next()) * self.p.breath * 8.0;
                a += air;
                b += air;
            }
            a = self.filters[0].low(a);
            b = self.filters[1].low(b);
            if self.p.sub > 0.0 {
                let x = sine(turn(&mut self.sub, self.sub_step)) * self.p.sub;
                a += x;
                b += x;
            }
            // Squaring the attack makes slow entries sound smooth rather than ramped.
            let g = self.level * (if self.attacking { self.amp * self.amp } else { self.amp }) * self.release.next();
            *l += a * g * self.left;
            *r += b * g * self.right;
        }
        !self.release.over() && !(self.p.sustain == 0.0 && !self.attacking && self.amp < 4e-4)
    }
}

/// Kicks, toms and booms: a sine that drops in pitch, and a short thud.
struct Drum { phase: f32, low: f32, drop: f32, drop_fall: f32, amp: f32, fall: f32, attack: f32, level: f32, knock: Knock, left: f32, right: f32 }

impl Drum {
    fn new(t: Tone, low: f32, high: f32, drop: f32, seconds: f32, level: f32) -> Drum {
        let (left, right) = pan(t.pan);
        Drum {
            phase: 0.0, low, drop: high - low, drop_fall: decay(drop * 2.5), amp: 1.0, fall: decay(seconds * 1.4), attack: 0.0, level: level * t.vel,
            knock: Knock { noise: Noise::new(t.seed), tone: Soft::new(1000.0), level: 0.0, fall: 0.0 }, left, right,
        }
    }
    fn hit(mut self, level: f32, freq: f32, seconds: f32) -> Drum {
        self.knock.level = level;
        self.knock.tone = Soft::new(freq);
        self.knock.fall = decay(seconds * 2.5);
        self
    }
}

impl Voice for Drum {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.drop = settle(self.drop * self.drop_fall);
            self.amp *= self.fall;
            self.attack = (self.attack + 1.0 / 48.0).min(1.0);
            let body = sine(turn(&mut self.phase, (self.low + self.drop) / RATE)) * self.amp;
            let x = soften((body + self.knock.next() * 2.0) * 1.25) * self.attack * self.level;
            *l += x * self.left;
            *r += x * self.right;
        }
        self.amp > 4e-4
    }
}

/// Snares, hats, claps and shakers: noise in one or two bands, with an
/// optional drum head underneath.
struct Rattle {
    noise: [Noise; 2], bands: Vec<(Filter, Filter, f32, f32, f32)>, attack: f32, rise: f32, hands: Vec<usize>, age: usize,
    head: f32, head_step: f32, head_amp: f32, head_fall: f32, level: f32, left: f32, right: f32,
}

impl Rattle {
    /// `bands` are (centre, q, seconds, level).
    fn new(t: Tone, bands: &[(f32, f32, f32, f32)]) -> Rattle {
        let shift = ((t.key - 60.0) / 12.0).exp2();
        let (left, right) = pan(t.pan);
        Rattle {
            noise: [Noise::new(t.seed), Noise::new(t.seed ^ 0x5555_1234)],
            bands: bands.iter().map(|(f, q, s, level)| {
                let f = (f * shift * t.bright.powf(0.5)).min(15_000.0);
                (Filter::new(f, *q), Filter::new(f, *q), 1.0, decay(s * 1.8), *level)
            }).collect(),
            attack: 0.0, rise: 1.0 / 24.0, hands: Vec::new(), age: 0, head: 0.0, head_step: 0.0, head_amp: 0.0, head_fall: 1.0, level: t.vel, left, right,
        }
    }
    fn swell(mut self, seconds: f32) -> Rattle { self.rise = 1.0 / (seconds * RATE); self }
    fn body(mut self, freq: f32, seconds: f32, level: f32) -> Rattle {
        (self.head_step, self.head_amp, self.head_fall) = (freq / RATE, level, decay(seconds * 1.8));
        self
    }
    /// Several quick strikes, like many hands not quite together.
    fn hands(mut self, at: &[f32]) -> Rattle { self.hands = at.iter().map(|s| samples(*s)).collect(); self }
}

impl Voice for Rattle {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.attack = (self.attack + self.rise).min(1.0);
            // Before the last strike the noise is cut into short bursts.
            let mut chop = 1.0;
            if let Some(last) = self.hands.last().copied().filter(|h| self.age < *h) {
                let since = self.hands.iter().rev().find(|h| **h <= self.age).map_or(self.age, |h| self.age - h);
                chop = (-(since as f32) / 160.0).exp() * (since as f32 / 12.0).min(1.0);
                debug_assert!(last > 0);
            }
            let holding = self.hands.last().is_some_and(|h| self.age < *h);
            self.age += 1;
            let (n1, n2) = (self.noise[0].next(), self.noise[1].next());
            let (mut a, mut b) = (0.0, 0.0);
            for (f1, f2, amp, fall, level) in &mut self.bands {
                if !holding { *amp = settle(*amp * *fall); }
                // Mostly one source, with a little of its own on each side.
                a += f1.band(n1 * 0.85 + n2 * 0.4) * *amp * *level;
                b += f2.band(n1 * 0.85 - n2 * 0.4) * *amp * *level;
            }
            if self.head_amp > 1e-4 {
                self.head_amp *= self.head_fall;
                let x = sine(turn(&mut self.head, self.head_step * (1.0 + self.head_amp * 0.5))) * self.head_amp;
                a += x;
                b += x;
            }
            let g = self.attack * self.level * chop;
            *l += a * g * self.left;
            *r += b * g * self.right;
        }
        self.bands.iter().any(|b| b.2 > 4e-4) || self.head_amp > 1e-3
    }
}

/// The crackle and faint hiss of an old record.
struct Dust { noise: Noise, rng: Rng, wait: usize, pop: f32, fall: f32, side: f32, tone: [Filter; 2], hiss: Filter, level: f32, release: Release, attack: f32 }

impl Dust {
    fn new(t: Tone) -> Dust {
        Dust {
            noise: Noise::new(t.seed), rng: Rng::new(u64::from(t.seed)), wait: 400, pop: 0.0, fall: 0.9, side: 0.0,
            tone: [Filter::new(2400.0, 0.9), Filter::new(2400.0, 0.9)], hiss: Filter::new(5200.0, 0.4), level: t.vel, release: Release::new(t.gate, 0.4), attack: 0.0,
        }
    }
}

impl Voice for Dust {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            if self.wait == 0 {
                let loud = self.rng.unit();
                self.pop = 0.1 + 0.9 * loud * loud * loud;
                self.fall = self.rng.range(0.8, 0.95);
                self.side = self.rng.range(-0.7, 0.7);
                self.wait = 1 + (-(self.rng.unit() + 1e-6).ln() * RATE / 11.0) as usize;
            }
            self.wait -= 1;
            let white = self.noise.next();
            let pop = white * self.pop;
            self.pop = settle(self.pop * self.fall);
            self.attack = (self.attack + 1.0 / 9600.0).min(1.0);
            let hiss = self.hiss.band(white) * 0.02;
            let g = self.level * self.attack * self.release.next();
            *l += (self.tone[0].band(pop * (1.0 - self.side)) + hiss) * g;
            *r += (self.tone[1].band(pop * (1.0 + self.side)) + hiss) * g;
        }
        !self.release.over()
    }
}

/// Noise that grows and opens until the note ends: a lead-in to a new section.
struct Rise { noise: [Noise; 2], filters: [Filter; 2], age: usize, len: usize, level: f32, bright: f32 }

impl Rise {
    fn new(t: Tone) -> Rise {
        Rise { noise: [Noise::new(t.seed), Noise::new(t.seed ^ 77)], filters: [Filter::new(500.0, 0.8), Filter::new(500.0, 0.8)], age: 0, len: t.gate.max(480), level: t.vel, bright: t.bright }
    }
}

impl Voice for Rise {
    fn add(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            if self.age >= self.len { return false; }
            let p = self.age as f32 / self.len as f32;
            if i % 32 == 0 { for f in &mut self.filters { f.tune(500.0 * self.bright * (p * 3.4).exp2(), 0.8); } }
            // The last few milliseconds close quickly, leaving room for the next beat.
            let end = ((self.len - self.age) as f32 / 700.0).min(1.0);
            let g = p * p * p * end * self.level * 0.5;
            *l += self.filters[0].band(self.noise[0].next()) * g;
            *r += self.filters[1].band(self.noise[1].next()) * g;
            self.age += 1;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a string's loop closes there must be no step standing out from the
    /// rest of the wave: it would click once per cycle.
    #[test]
    fn plucked_loops_close_smoothly() {
        for (inst, key) in [(Inst::Upright, 31.0), (Inst::Upright, 37.0), (Inst::Nylon, 45.0), (Inst::Nylon, 61.0), (Inst::Steel, 72.0), (Inst::Pizzicato, 64.0), (Inst::Muted, 60.0)] {
            for seed in 0..20 {
                let len = 100 + (2.0 * RATE / hz(key)) as usize;
                let (mut l, mut r) = (vec![0f32; len], vec![0f32; len]);
                voice(inst, Tone { key, vel: 0.7, gate: 24_000, bright: 1.0, pan: 0.0, seed }).add(&mut l, &mut r);
                let mut steps: Vec<f32> = l[60..].windows(2).map(|w| (w[1] - w[0]).abs()).collect();
                steps.sort_by(|a, b| b.total_cmp(a));
                assert!(steps[0] < 2.0 * steps[7], "{inst:?} {key} {seed}: {:?}", &steps[..8]);
            }
        }
    }

    /// A note that starts away from zero is heard as a click.
    #[test]
    fn notes_start_from_silence() {
        for inst in crate::moods::STYLES.iter().flat_map(|s| s.channels).map(|c| c.inst) {
            for seed in 0..20 {
                let (mut l, mut r) = ([0f32; 512], [0f32; 512]);
                voice(inst, Tone { key: 45.0, vel: 0.9, gate: 24_000, bright: 1.0, pan: 0.0, seed }).add(&mut l, &mut r);
                assert!(l[0].abs().max(r[0].abs()) < 0.06, "{inst:?} {seed} starts at {} {}", l[0], r[0]);
            }
        }
    }
}
