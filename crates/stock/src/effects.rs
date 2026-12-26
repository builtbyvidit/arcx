//! Sound effects for editing. Each is a few seconds at most, so it is shaped
//! in memory, then levelled and written.

use crate::dsp::{decay, gain, hz, pan, samples, saw, sine, soften, square, turn, Filter, Noise, Reverb, Rng, Soft, RATE};
use crate::instruments::{voice, Inst, Tone};
use crate::wav::Wav;
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    pub id: String,
    pub name: String,
    pub about: String,
}

/// Id, name, what it is for, peak level in dB, and the recipe.
type Recipe = (&'static str, &'static str, &'static str, f32, fn(&mut Rng) -> Sound);

const RECIPES: &[Recipe] = &[
    ("whoosh", "Whoosh", "Air rushing past; for moving titles and cuts", -4.0, |r| whoosh(r, 0.75, 420.0, 2.6, 0.5)),
    ("whoosh-fast", "Fast whoosh", "A quick pass for snappy cuts", -4.0, |r| whoosh(r, 0.36, 800.0, 2.4, 0.42)),
    ("whoosh-deep", "Deep whoosh", "A slow, heavy pass for large moves", -4.0, |r| whoosh(r, 1.5, 150.0, 2.7, 0.58)),
    ("swipe", "Swipe", "A light flick for sliding panels", -8.0, swipe),
    ("pop", "Pop", "A small round pop for things that appear", -5.0, pop),
    ("bubble", "Bubbles", "A run of little pops for lists and stickers", -6.0, bubble),
    ("click", "Click", "A mouse button", -8.0, click),
    ("tick", "Tick", "One dry tick for counters and steps", -8.0, tick),
    ("typing", "Typing", "A short burst on a keyboard", -8.0, typing),
    ("page-turn", "Page turn", "A sheet of paper turning over", -7.0, page_turn),
    ("shutter", "Camera shutter", "A photo being taken", -5.0, shutter),
    ("notification", "Notification", "Two soft notes for a message", -7.0, notification),
    ("ding", "Ding", "One clear bell for a key point", -7.0, ding),
    ("success", "Success", "Rising notes for something done", -6.0, success),
    ("error", "Error", "Two low buzzes for something wrong", -7.0, error),
    ("sparkle", "Sparkle", "A shimmer of tiny bells", -8.0, sparkle),
    ("riser", "Riser", "Three seconds of build-up into a reveal", -4.0, riser),
    ("reverse", "Reverse swell", "A cymbal played backwards into a cut", -4.0, reverse),
    ("impact", "Impact", "A deep cinematic hit", -2.0, impact),
    ("sub-drop", "Sub drop", "A falling bass note; best on headphones", -2.0, sub_drop),
    ("transition", "Transition hit", "A whoosh that lands on an impact", -2.0, transition),
    ("glitch", "Glitch", "Broken digital stutter", -5.0, glitch),
    ("tape-stop", "Tape stop", "A chord slowing to a halt", -5.0, tape_stop),
];

pub fn effects() -> Vec<Effect> {
    RECIPES.iter().map(|r| Effect { id: r.0.into(), name: r.1.into(), about: r.2.into() }).collect()
}

/// Makes one effect and writes it as a 48 kHz stereo WAV. Another seed gives a variation.
pub fn effect(id: &str, seed: u64, out: &Path) -> Result<(), String> {
    let sound = make(id, seed)?;
    let mut wav = Wav::create(out, sound.0.len() as u64)?;
    for [l, r] in sound.0 { wav.write(l, r)?; }
    wav.finish()
}

fn make(id: &str, seed: u64) -> Result<Sound, String> {
    let (.., level, recipe) = RECIPES.iter().find(|r| r.0 == id).ok_or_else(|| {
        format!("There is no sound effect \"{id}\". Choose one of: {}.", RECIPES.iter().map(|r| r.0).collect::<Vec<_>>().join(", "))
    })?;
    let mut sound = recipe(&mut Rng::new(seed));
    sound.polish(*level);
    Ok(sound)
}

struct Sound(Vec<[f32; 2]>);

impl Sound {
    fn new(seconds: f32) -> Sound { Sound(vec![[0.0; 2]; samples(seconds)]) }

    /// Adds a mono source from `at` seconds on; `make` gets the time since then.
    fn add(&mut self, at: f32, seconds: f32, side: f32, mut make: impl FnMut(f32) -> f32) {
        let (l, r) = pan(side);
        for (i, frame) in self.0.iter_mut().skip(samples(at)).take(samples(seconds)).enumerate() {
            let x = make(i as f32 / RATE);
            frame[0] += x * l;
            frame[1] += x * r;
        }
    }

    /// Adds a stereo source.
    fn add_wide(&mut self, at: f32, seconds: f32, mut make: impl FnMut(f32) -> [f32; 2]) {
        for (i, frame) in self.0.iter_mut().skip(samples(at)).take(samples(seconds)).enumerate() {
            let x = make(i as f32 / RATE);
            frame[0] += x[0];
            frame[1] += x[1];
        }
    }

    fn play(&mut self, at: f32, inst: Inst, key: f32, hold: f32, vel: f32, bright: f32, side: f32, seed: u32) {
        let from = samples(at).min(self.0.len());
        let len = self.0.len() - from;
        let (mut l, mut r) = (vec![0.0; len], vec![0.0; len]);
        voice(inst, Tone { key, vel, gate: samples(hold), bright, pan: side, seed }).add(&mut l, &mut r);
        for (frame, (a, b)) in self.0[from..].iter_mut().zip(l.into_iter().zip(r)) { frame[0] += a; frame[1] += b; }
    }

    fn room(mut self, seconds: f32, size: f32, bright: f32, amount: f32) -> Sound {
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = self.0.iter().map(|f| (f[0], f[1])).unzip();
        Reverb::new(seconds, size, 0.008, bright).run(&mut l, &mut r);
        for (frame, (a, b)) in self.0.iter_mut().zip(l.into_iter().zip(r)) { frame[0] += a * amount; frame[1] += b * amount; }
        self
    }

    /// Removes any offset, sets the peak, drops trailing silence and makes both ends start and finish at zero.
    fn polish(&mut self, level: f32) {
        let mut high = [Filter::new(24.0, 0.7), Filter::new(24.0, 0.7)];
        for frame in &mut self.0 { for side in 0..2 { frame[side] = high[side].high(frame[side]); } }
        self.level(gain(level));
        let end = self.0.iter().rposition(|f| f[0].abs().max(f[1].abs()) > 0.0012).map_or(self.0.len(), |i| (i + 1).min(self.0.len()));
        self.0.truncate(end.max(samples(0.05)));
        let n = self.0.len();
        let (rise, fall) = (24.min(n), (n / 8).clamp(96, 2400).min(n));
        for i in 0..rise { for x in &mut self.0[i] { *x *= i as f32 / rise as f32; } }
        for i in 0..fall {
            let g = i as f32 / fall as f32;
            for x in &mut self.0[n - 1 - i] { *x *= g * g * (3.0 - 2.0 * g); }
        }
        // The loudest moment of a click can lie inside the fade, so the level is set again.
        self.level(gain(level));
    }

    fn level(&mut self, peak: f32) {
        let g = peak / self.0.iter().flatten().fold(1e-9f32, |m, x| m.max(x.abs()));
        for x in self.0.iter_mut().flatten() { *x *= g; }
    }
}

/// Rises to one at `top` (0 to 1 of the way) and falls again, smoothly at both ends.
fn hump(p: f32, top: f32) -> f32 {
    let x = if p < top { p / top } else { (1.0 - p) / (1.0 - top) }.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn seed(r: &mut Rng) -> u32 { r.next() as u32 }

/// Noise through a filter that opens as it approaches and closes as it leaves,
/// while it crosses from one side to the other.
fn add_air(s: &mut Sound, r: &mut Rng, at: f32, len: f32, low: f32, octaves: f32, top: f32, level: f32) {
    let way = if r.chance(0.5) { 1.0 } else { -1.0 };
    let wander = r.range(5.0, 9.0);
    let mut noise = [Noise::new(seed(r)), Noise::new(seed(r)), Noise::new(seed(r))];
    let mut body = [Filter::new(low, 0.9), Filter::new(low, 0.9)];
    let mut edge = [Filter::new(low, 2.2), Filter::new(low, 2.2)];
    let mut rumble = [Soft::new(low * 0.6), Soft::new(low * 0.6)];
    let mut n = 0u32;
    s.add_wide(at, len, |t| {
        let p = t / len;
        let near = hump(p, top);
        if n % 16 == 0 {
            // Past its nearest point the pitch falls, as passing things do.
            let bend = if p > top { -0.5 * (p - top) / (1.0 - top) } else { 0.0 };
            let f = low * (octaves * near + bend + 0.12 * sine(t * wander)).exp2();
            for i in 0..2 { body[i].tune(f, 0.9); edge[i].tune(f * 2.1, 2.2); }
        }
        n += 1;
        let shared = noise[2].next();
        let place = pan(way * (p * 2.0 - 1.0) * 0.75);
        let loud = near * near * level;
        let mut out = [0.0; 2];
        for i in 0..2 {
            let x = shared * 0.7 + noise[i].next() * 0.6;
            let sound = body[i].band(x) + edge[i].band(x) * 0.35 + rumble[i].low(x) * 0.8;
            out[i] = sound * loud * if i == 0 { place.0 } else { place.1 };
        }
        out
    });
}

fn whoosh(r: &mut Rng, len: f32, low: f32, octaves: f32, top: f32) -> Sound {
    let len = len * r.range(0.9, 1.12);
    let low = low * r.range(0.85, 1.18);
    let mut s = Sound::new(len + 0.5);
    add_air(&mut s, r, 0.0, len, low, octaves, top, 1.0);
    s.room(0.7, 0.7, 5000.0, 0.16)
}

fn swipe(r: &mut Rng) -> Sound {
    let mut s = Sound::new(0.45);
    let (len, low) = (r.range(0.17, 0.22), r.range(1300.0, 1900.0));
    add_air(&mut s, r, 0.0, len, low, 1.5, 0.35, 1.0);
    s.room(0.3, 0.4, 7000.0, 0.12)
}

/// A drop of pitch in a few hundredths of a second.
fn add_pop(s: &mut Sound, r: &mut Rng, at: f32, low: f32, level: f32, side: f32) {
    let (mut phase, len) = (0.0, r.range(0.06, 0.085));
    let up = r.range(1.7, 2.3);
    s.add(at, len, side, |t| {
        let p = t / len;
        // Up at the end, like a cork leaving a bottle.
        turn(&mut phase, low * (1.0 + (up - 1.0) * p * p) / RATE);
        sine(phase) * (t / 0.002).min(1.0) * (1.0 - p).powi(2) * level
    });
    let mut noise = Noise::new(seed(r));
    let mut tone = Filter::new(2600.0, 1.0);
    s.add(at, 0.012, side, |t| tone.band(noise.next()) * (1.0 - t / 0.012).powi(2) * 0.35 * level);
}

fn pop(r: &mut Rng) -> Sound {
    let mut s = Sound::new(0.3);
    let low = r.range(330.0, 520.0);
    add_pop(&mut s, r, 0.0, low, 1.0, 0.0);
    s.room(0.25, 0.4, 5000.0, 0.12)
}

fn bubble(r: &mut Rng) -> Sound {
    let mut s = Sound::new(1.0);
    let mut at = 0.0;
    for i in 0..r.below(3) + 5 {
        let (low, level, side) = (r.range(300.0, 480.0) * (1.0 + 0.13 * i as f32), r.range(0.55, 1.0), r.range(-0.5, 0.5));
        add_pop(&mut s, r, at, low, level, side);
        at += r.range(0.055, 0.12);
    }
    s.room(0.35, 0.5, 5000.0, 0.15)
}

/// A hard little contact: a burst of noise and the ring of a small body.
fn add_tap(s: &mut Sound, r: &mut Rng, at: f32, freq: f32, seconds: f32, level: f32, side: f32) {
    let mut noise = Noise::new(seed(r));
    let mut tone = [Filter::new(freq, 2.5), Filter::new(freq * 2.3, 3.0)];
    let (mut amp, fall) = (1.0, decay(seconds));
    s.add(at, seconds * 1.3, side, |t| {
        amp *= fall;
        let x = noise.next() * (-t / 0.0016).exp();
        (tone[0].band(x) + tone[1].band(x) * 0.6 + x * 0.25) * (t / 0.0002).min(1.0) * amp.sqrt() * level
    });
    let mut phase = 0.0;
    s.add(at, seconds, side, |t| sine(turn(&mut phase, freq * 0.23 / RATE)) * (-t / (seconds * 0.16)).exp() * (t / 0.0005).min(1.0) * 0.3 * level);
}

fn click(r: &mut Rng) -> Sound {
    let mut s = Sound::new(0.2);
    let f = r.range(2300.0, 3000.0);
    let back = r.range(0.062, 0.085);
    add_tap(&mut s, r, 0.0, f, 0.03, 1.0, 0.0);
    // The button coming back up is lighter and higher.
    add_tap(&mut s, r, back, f * 1.25, 0.022, 0.5, 0.0);
    s
}

fn tick(r: &mut Rng) -> Sound {
    let mut s = Sound::new(0.2);
    let f = r.range(1700.0, 2300.0);
    add_tap(&mut s, r, 0.0, f, 0.05, 1.0, 0.0);
    s.room(0.2, 0.4, 5000.0, 0.1)
}

fn typing(r: &mut Rng) -> Sound {
    let mut s = Sound::new(2.0);
    let mut at = 0.0;
    let keys = r.below(4) + 10;
    for i in 0..keys {
        let last = i + 1 == keys;
        // The last stroke is the space bar: lower and heavier.
        let f = if last { r.range(700.0, 850.0) } else { r.range(1300.0, 2400.0) };
        let (level, side) = (if last { 1.0 } else { r.range(0.5, 0.85) }, r.range(-0.35, 0.35));
        add_tap(&mut s, r, at, f, 0.045, level, side);
        add_tap(&mut s, r, at + r.clone().range(0.05, 0.08), f * 1.3, 0.025, level * 0.3, side);
        at += if r.chance(0.2) { r.range(0.17, 0.24) } else { r.range(0.075, 0.135) };
    }
    s.room(0.25, 0.4, 5000.0, 0.1)
}

fn page_turn(r: &mut Rng) -> Sound {
    let mut s = Sound::new(1.0);
    let len = r.range(0.5, 0.65);
    let mut noise = [Noise::new(seed(r)), Noise::new(seed(r))];
    let mut tone = [Filter::new(1800.0, 0.6), Filter::new(1800.0, 0.6)];
    let mut chance = r.clone();
    let (mut crease, mut n) = (0.4, 0u32);
    let mut smooth = Soft::new(90.0);
    s.add_wide(0.0, len, |t| {
        let p = t / len;
        // Paper does not hiss evenly: it crackles as it bends.
        if n % 380 == 0 { crease = 0.15 + chance.unit().powi(2); }
        if n % 32 == 0 { for f in &mut tone { f.tune(1500.0 + 3200.0 * hump(p, 0.62), 0.6); } }
        n += 1;
        let loud = (0.35 * hump(p, 0.25) + hump(p, 0.68)) * smooth.low(crease);
        let place = pan(0.7 - 1.4 * p);
        [tone[0].band(noise[0].next()) * loud * place.0, tone[1].band(noise[1].next()) * loud * place.1]
    });
    // The sheet landing.
    let mut noise = Noise::new(seed(r));
    let mut low = Filter::new(420.0, 0.8);
    s.add(len * 0.86, 0.12, -0.4, |t| low.band(noise.next()) * (t / 0.004).min(1.0) * (-t / 0.022).exp() * 0.8);
    s.room(0.3, 0.5, 6000.0, 0.08)
}

fn shutter(r: &mut Rng) -> Sound {
    let mut s = Sound::new(0.5);
    let f = r.range(1500.0, 1900.0);
    let gap = r.range(0.075, 0.11);
    add_tap(&mut s, r, 0.0, f, 0.04, 0.8, -0.1);
    add_tap(&mut s, r, 0.014, f * 1.6, 0.03, 0.5, 0.1);
    let mut noise = Noise::new(seed(r));
    let mut tone = Filter::new(3300.0, 0.7);
    s.add(0.012, gap, 0.0, |t| tone.band(noise.next()) * hump(t / gap, 0.4) * 0.22);
    add_tap(&mut s, r, gap + 0.01, f * 0.8, 0.055, 1.0, 0.1);
    add_tap(&mut s, r, gap + 0.026, f * 1.9, 0.03, 0.45, -0.1);
    s.room(0.3, 0.5, 5000.0, 0.12)
}

fn notification(r: &mut Rng) -> Sound {
    let mut s = Sound::new(1.8);
    let key = 76.0 + r.below(5) as f32;
    let step = *r.pick(&[5.0, 7.0, 4.0]);
    for (at, k, vel) in [(0.0, key, 0.6), (0.13, key + step, 0.7)] {
        let n = seed(r);
        s.play(at, Inst::Kalimba, k, 1.0, vel, 0.8, 0.0, n);
        s.play(at, Inst::Bell, k, 1.0, vel * 0.35, 0.6, 0.0, n);
    }
    s.room(1.0, 0.8, 5000.0, 0.22)
}

fn ding(r: &mut Rng) -> Sound {
    let mut s = Sound::new(3.0);
    let key = 81.0 + r.below(6) as f32;
    let n = seed(r);
    s.play(0.0, Inst::Glocken, key, 2.0, 0.8, 1.0, 0.0, n);
    s.play(0.0, Inst::Bell, key, 2.0, 0.3, 0.8, 0.0, n);
    s.room(1.4, 0.9, 5500.0, 0.25)
}

fn success(r: &mut Rng) -> Sound {
    let mut s = Sound::new(2.4);
    let key = 67.0 + r.below(5) as f32;
    let shape = *r.pick(&[[0.0, 4.0, 7.0, 12.0], [0.0, 5.0, 9.0, 12.0], [0.0, 7.0, 12.0, 16.0]]);
    for (i, step) in shape.iter().enumerate() {
        let (at, n) = (i as f32 * 0.085, seed(r));
        s.play(at, Inst::Marimba, key + step, 1.0, 0.7, 1.0, 0.15 * (i as f32 - 1.5), n);
        s.play(at, Inst::Glocken, key + step + 12.0, 1.0, if i == 3 { 0.6 } else { 0.3 }, 0.9, 0.0, n);
    }
    s.room(1.2, 0.9, 5500.0, 0.22)
}

fn error(r: &mut Rng) -> Sound {
    let mut s = Sound::new(0.9);
    let f = r.range(150.0, 185.0);
    for (at, f, len) in [(0.0, f, 0.13), (0.17, f * 0.84, 0.24)] {
        let (mut a, mut b) = (0.0, 0.3);
        let mut tone = Filter::new(950.0, 0.9);
        s.add(at, len, 0.0, |t| {
            let x = square(turn(&mut a, f / RATE), f / RATE) + square(turn(&mut b, f * 1.012 / RATE), f * 1.012 / RATE);
            tone.low(x) * 0.4 * (t / 0.006).min(1.0) * ((len - t) / 0.03).clamp(0.0, 1.0)
        });
    }
    s.room(0.3, 0.5, 3000.0, 0.1)
}

fn sparkle(r: &mut Rng) -> Sound {
    let mut s = Sound::new(2.6);
    let root = 84.0 + r.below(5) as f32;
    let mut at = 0.0;
    for i in 0..14 {
        let key = root + [0.0, 2.0, 4.0, 7.0, 9.0, 12.0, 14.0][(i * 2 + r.below(3)) % 7];
        let (vel, side, n) = (r.range(0.25, 0.6) * (1.0 - i as f32 / 22.0), r.range(-0.8, 0.8), seed(r));
        s.play(at, Inst::Glocken, key, 0.5, vel, 0.8, side, n);
        at += r.range(0.035, 0.085);
    }
    s.room(1.6, 1.0, 7000.0, 0.4)
}

fn riser(r: &mut Rng) -> Sound {
    const LEN: f32 = 3.0;
    let mut s = Sound::new(LEN + 0.6);
    let mut noise = [Noise::new(seed(r)), Noise::new(seed(r))];
    let mut tone = [Filter::new(300.0, 1.4), Filter::new(300.0, 1.4)];
    let base = hz(40.0 + r.below(6) as f32);
    let mut phases = [0.1, 0.4, 0.7, 0.9];
    let mut warm = [Filter::new(400.0, 0.9), Filter::new(400.0, 0.9)];
    let mut n = 0u32;
    s.add_wide(0.0, LEN, |t| {
        let p = t / LEN;
        if n % 32 == 0 {
            for f in &mut tone { f.tune(260.0 * (p * 4.6).exp2(), 1.4); }
            for f in &mut warm { f.tune(300.0 * (p * 3.6).exp2(), 0.9); }
        }
        n += 1;
        let step = base * (p * p * 1.6).exp2() / RATE;
        let mut out = [0.0; 2];
        for (i, phase) in phases.iter_mut().enumerate() {
            let step = step * [1.0, 1.006, 1.997, 2.012][i];
            out[i % 2] += saw(turn(phase, step), step) * 0.22;
        }
        // A tremble that speeds up tells the ear the end is near.
        let shake = 1.0 - 0.45 * p * (0.5 + 0.5 * sine(t * (3.0 + 5.0 * p)));
        let end = ((LEN - t) / 0.02).min(1.0);
        for i in 0..2 { out[i] = (warm[i].low(out[i]) + tone[i].band(noise[i].next()) * 0.6) * (0.04 + p * p) * shake * end; }
        out
    });
    s.room(1.4, 1.1, 5000.0, 0.25)
}

fn reverse(r: &mut Rng) -> Sound {
    let len = r.range(1.4, 1.8);
    let mut s = Sound::new(len);
    let (n, key) = (seed(r), 60.0 + r.range(-2.0, 2.0));
    s.play(0.0, Inst::Crash, key, 1.0, 1.0, 0.9, 0.0, n);
    s.play(0.0, Inst::OpenHat, key - 8.0, 1.0, 0.5, 0.9, 0.0, n ^ 9);
    let mut s = s.room(2.0, 1.2, 6000.0, 0.5);
    let total = s.0.len();
    // The tail becomes the start, so it is faded in as well.
    for (i, f) in s.0.iter_mut().enumerate() { let g = 1.0 - i as f32 / total as f32; f[0] *= g; f[1] *= g; }
    s.0.reverse();
    s
}

fn add_impact(s: &mut Sound, r: &mut Rng, at: f32) {
    let tune = r.range(-2.0, 2.0);
    let n = seed(r);
    s.play(at, Inst::Boom, 60.0, 1.0, 1.0, 1.0, 0.0, n);
    s.play(at, Inst::Taiko, 55.0 + tune, 1.0, 0.9, 1.0, 0.0, n ^ 1);
    s.play(at, Inst::DeepKick, 60.0, 1.0, 0.7, 1.0, 0.0, n ^ 2);
    let mut noise = [Noise::new(seed(r)), Noise::new(seed(r))];
    let mut tone = [Soft::new(1500.0), Soft::new(1500.0)];
    s.add_wide(at, 0.8, |t| {
        let g = (t / 0.001).min(1.0) * ((-t / 0.03).exp() * 0.9 + (-t / 0.2).exp() * 0.14);
        [tone[0].low(noise[0].next()) * g, tone[1].low(noise[1].next()) * g]
    });
}

fn impact(r: &mut Rng) -> Sound {
    let mut s = Sound::new(3.6);
    add_impact(&mut s, r, 0.0);
    s.room(2.4, 1.4, 2600.0, 0.35)
}

fn sub_drop(r: &mut Rng) -> Sound {
    const LEN: f32 = 1.9;
    let mut s = Sound::new(LEN);
    let (high, low) = (r.range(95.0, 125.0), r.range(28.0, 33.0));
    let mut phase = 0.0;
    s.add(0.0, LEN, 0.0, |t| {
        let p = t / LEN;
        let f = low + (high - low) * (1.0 - p).powi(3);
        // A little saturation adds overtones that small speakers can play.
        soften(sine(turn(&mut phase, f / RATE)) * 1.7) * (t / 0.012).min(1.0) * (1.0 - p).powf(0.8)
    });
    s
}

fn transition(r: &mut Rng) -> Sound {
    let mut s = Sound::new(3.4);
    let len = r.range(0.55, 0.7);
    let low = r.range(260.0, 360.0);
    add_air(&mut s, r, 0.0, len * 1.12, low, 3.0, 0.88, 1.1);
    add_impact(&mut s, r, len);
    s.room(1.8, 1.2, 3200.0, 0.3)
}

fn glitch(r: &mut Rng) -> Sound {
    let mut s = Sound::new(0.8);
    let mut at = 0.0;
    while at < 0.6 {
        let len = *r.pick(&[0.018, 0.03, 0.045, 0.07]);
        let repeats = if r.chance(0.4) { 3 } else { 1 };
        let (kind, f, side, level) = (r.below(4), r.range(180.0, 1900.0), r.range(-0.7, 0.7), r.range(0.45, 0.9));
        let n = seed(r);
        for k in 0..repeats {
            let mut noise = Noise::new(n);
            let (mut phase, mut held, mut count) = (0.0, 0.0, 0u32);
            s.add(at + k as f32 * len * 1.15, len, side, |t| {
                let x = match kind {
                    0 => square(turn(&mut phase, f / RATE), f / RATE) * 0.5,
                    1 => {
                        // Holding each sample is the sound of too few of them.
                        if count % 22 == 0 { held = noise.next(); }
                        count += 1;
                        held * 0.6
                    }
                    2 => sine(turn(&mut phase, f * (1.0 + 3.0 * t / len) / RATE)) * 0.8,
                    _ => sine(turn(&mut phase, f / RATE) + 0.8 * sine(t * f * 2.76)) * 0.7,
                };
                x * level * (t / 0.0012).min(1.0) * ((len - t) / 0.0012).clamp(0.0, 1.0)
            });
        }
        at += len * 1.15 * repeats as f32;
        if r.chance(0.35) { at += r.range(0.015, 0.05); }
    }
    let mut tone = [Soft::new(6500.0), Soft::new(6500.0)];
    for f in &mut s.0 { *f = [tone[0].low(f[0]), tone[1].low(f[1])]; }
    s
}

fn tape_stop(r: &mut Rng) -> Sound {
    const LEN: f32 = 1.3;
    let mut s = Sound::new(LEN + 0.1);
    let root = 52.0 + r.below(6) as f32;
    let hold = 0.25;
    let mut phases = [0.0f32; 8];
    let mut tone = [Filter::new(1500.0, 0.7), Filter::new(1500.0, 0.7)];
    let mut n = 0u32;
    s.add_wide(0.0, LEN, |t| {
        let slow = ((t - hold) / (LEN - hold)).clamp(0.0, 1.0);
        let speed = (1.0 - slow).powf(1.5);
        // The treble goes as the tape slows.
        if n % 32 == 0 { for f in &mut tone { f.tune(120.0 + 1700.0 * speed, 0.7); } }
        n += 1;
        let mut out = [0.0; 2];
        for (i, phase) in phases.iter_mut().enumerate() {
            let step = hz(root + [0.0, 7.0, 12.0, 16.0][i / 2]) * if i % 2 == 0 { 0.998 } else { 1.002 } * speed / RATE;
            // Once nearly still, the wave would only add an offset.
            out[i % 2] += if step > 1e-5 { saw(turn(phase, step), step) } else { 0.0 } * 0.2;
        }
        let g = (t / 0.004).min(1.0) * (1.0 - slow).powf(0.6);
        [tone[0].low(out[0]) * g, tone[1].low(out[1]) * g]
    });
    s
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[derive(Debug)]
    pub struct Measure {
        pub peak: f32,
        pub rms: f32,
        pub dc: f32,
        /// The largest step between two samples.
        pub jump: f32,
        /// Loudness close to LUFS.
        pub loud: f32,
        /// Energy around 60, 180, 500, 1500, 4000 and 10 000 Hz, in dB against the whole.
        pub bands: [f32; 6],
        /// How much the level changes from moment to moment.
        pub motion: f32,
    }

    pub fn measure(all: &[[f32; 2]]) -> Measure {
        let n = all.len().max(1) as f32;
        let db = |x: f32| 10.0 * x.max(1e-12).log10();
        let power = all.iter().flatten().map(|x| x * x).sum::<f32>() / (2.0 * n);
        let dc = (0..2).map(|s| (all.iter().map(|f| f64::from(f[s])).sum::<f64>() / f64::from(n)).abs() as f32).fold(0.0, f32::max);
        let jump = all.windows(2).map(|w| (w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs())).fold(0.0, f32::max);
        let bands = [60.0, 180.0, 500.0, 1500.0, 4000.0, 10_000.0].map(|f| {
            let mut filter = Filter::new(f, 1.0);
            db(all.iter().map(|x| filter.band((x[0] + x[1]) * 0.5).powi(2)).sum::<f32>() / n) - db(power)
        });
        // The weighting of ITU-R BS.1770: less bass, a little more treble.
        let mut weigh = [(Filter::new(60.0, 0.5), Filter::new(1700.0, 0.7)), (Filter::new(60.0, 0.5), Filter::new(1700.0, 0.7))];
        let blocks: Vec<f32> = all.chunks(4800).map(|c| {
            c.iter().map(|f| (0..2).map(|s| { let x = weigh[s].0.high(f[s]); (x + 0.585 * weigh[s].1.high(x)).powi(2) }).sum::<f32>()).sum::<f32>() / c.len() as f32
        }).collect();
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
        let heard: Vec<f32> = blocks.iter().copied().filter(|b| *b > 1e-7).collect();
        let gate = mean(&heard) * 0.1;
        let kept: Vec<f32> = heard.iter().copied().filter(|b| *b > gate).collect();
        let steps: Vec<f32> = all.chunks(2400).map(|c| (c.iter().flatten().map(|x| x * x).sum::<f32>() / (2 * c.len()) as f32).sqrt()).collect();
        let motion = steps.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / steps.iter().sum::<f32>().max(1e-9);
        Measure { peak: all.iter().flatten().fold(0.0, |m, x| m.max(x.abs())), rms: power.sqrt(), dc, jump, loud: db(mean(&kept)) - 0.69, bands, motion }
    }

    #[test]
    fn every_effect_is_well_formed() {
        for e in effects() {
            for seed in [1, 2, 3] {
                let s = make(&e.id, seed).unwrap().0;
                let m = measure(&s);
                let name = format!("{} {seed} {:.2}s {m:?}", e.id, s.len() as f32 / RATE);
                assert!((0.05..=4.0).contains(&(s.len() as f32 / RATE)), "{name}");
                assert!(m.peak < 0.85 && m.peak > 0.3, "{name}");
                assert!(m.dc < 0.004, "{name}");
                assert!(s[0] == [0.0; 2] && s[s.len() - 1] == [0.0; 2], "{name}: starts and ends at zero");
                assert!(m.jump < 0.75, "{name}");
            }
        }
        assert!(effects().len() >= 20);
    }

    #[test]
    fn seeds_repeat_and_vary() {
        for e in effects() {
            let same = |a: &Sound, b: &Sound| a.0 == b.0;
            let (a, b, c) = (make(&e.id, 5).unwrap(), make(&e.id, 5).unwrap(), make(&e.id, 6).unwrap());
            assert!(same(&a, &b) && !same(&a, &c), "{}", e.id);
        }
    }

    #[test]
    fn effects_do_what_their_names_say() {
        let of = |id: &str| make(id, 4).unwrap().0;
        let part = |s: &[[f32; 2]], a: f32, b: f32| measure(&s[(s.len() as f32 * a) as usize..(s.len() as f32 * b) as usize]).rms;
        let riser = of("riser");
        assert!(part(&riser, 0.6, 0.8) > 4.0 * part(&riser, 0.0, 0.2), "a riser grows");
        let hit = of("impact");
        assert!(part(&hit, 0.0, 0.15) > 6.0 * part(&hit, 0.7, 0.9), "an impact dies away");
        let (deep, light) = (measure(&of("sub-drop")).bands, measure(&of("sparkle")).bands);
        assert!(deep[0] > deep[4] + 30.0 && light[4] > light[0] + 20.0, "{deep:?} {light:?}");
        assert!(make("kazoo", 1).err().unwrap().contains("whoosh"));
    }

    #[test]
    fn files_are_written_whole() {
        let dir = crate::text::test_dir("effect");
        effect("pop", 1, &dir.join("pop.wav")).unwrap();
        let bytes = std::fs::read(dir.join("pop.wav")).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize, bytes.len() - 44);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "a tool for listening; writes files to out/stock/listen"]
    fn listen() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/stock/listen");
        std::fs::create_dir_all(&dir).unwrap();
        for e in effects() {
            effect(&e.id, 1, &dir.join(format!("fx-{}.wav", e.id))).unwrap();
            let s = make(&e.id, 1).unwrap().0;
            let m = measure(&s);
            println!("{:<13} {:.2}s loud {:>6.1} jump {:.2} bands {:?}", e.id, s.len() as f32 / RATE, m.loud, m.jump, m.bands.map(|b| b.round()));
        }
    }
}
