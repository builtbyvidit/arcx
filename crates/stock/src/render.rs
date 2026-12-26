//! Plays a list of notes through channels, shared space and a master stage,
//! a small block at a time so memory stays the same for any length.

use crate::dsp::{gain, glide, pan, samples, soften, Chorus, Filter, Limiter, Line, Reverb, Soft, LOOKAHEAD, RATE};
use crate::instruments::{voice, Inst, Tone, Voice};

const BLOCK: usize = 256;

#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub at: u64,
    pub inst: Inst,
    pub tone: Tone,
}

/// How one instrument sits in the mix. Levels are in decibels.
#[derive(Clone, Copy, Debug)]
pub struct Channel {
    pub inst: Inst,
    pub level: f32,
    pub pan: f32,
    pub reverb: f32,
    pub echo: f32,
    /// How far it dips under each kick, 0 to 1.
    pub duck: f32,
    pub chorus: f32,
    /// Everything below this many Hz is removed; 0 leaves it alone.
    pub cut: f32,
}

impl Channel {
    pub const fn new(inst: Inst, level: f32) -> Channel { Channel { inst, level, pan: 0.0, reverb: 0.0, echo: 0.0, duck: 0.0, chorus: 0.0, cut: 0.0 } }
    pub const fn pan(self, pan: f32) -> Channel { Channel { pan, ..self } }
    pub const fn reverb(self, reverb: f32) -> Channel { Channel { reverb, ..self } }
    pub const fn echo(self, echo: f32) -> Channel { Channel { echo, ..self } }
    pub const fn duck(self, duck: f32) -> Channel { Channel { duck, ..self } }
    pub const fn chorus(self, chorus: f32) -> Channel { Channel { chorus, ..self } }
    pub const fn cut(self, cut: f32) -> Channel { Channel { cut, ..self } }
}

#[derive(Clone, Copy, Debug)]
pub struct Space {
    /// Seconds the reverberation lasts.
    pub seconds: f32,
    pub size: f32,
    /// Where its treble starts to fade, in Hz.
    pub bright: f32,
}

pub struct Piece<'a> {
    /// Sorted by time.
    pub notes: &'a [Note],
    pub channels: &'a [Channel],
    pub space: Space,
    /// Seconds between echoes.
    pub echo: f32,
    pub level: f32,
    /// Treble above this is softened over the whole mix, for a worn sound; 0 leaves it.
    pub dull: f32,
    pub frames: u64,
    pub fade: u64,
}

struct Strip { set: Channel, voices: Vec<Box<dyn Voice>>, left: [f32; BLOCK], right: [f32; BLOCK], cut: Option<[Filter; 2]>, chorus: Option<Chorus>, gains: (f32, f32) }

/// The master stage, shared by music and effects.
struct Master { rumble: [Filter; 2], side: Soft, speech: [Filter; 2], dull: Option<[Filter; 2]>, limiter: Limiter }

const CEILING: f32 = 0.84;
/// Speech is clearest between 1 and 4 kHz, so music steps back there a little.
const SPEECH_DIP: f32 = 0.72;

impl Master {
    fn new(dull: f32) -> Master {
        let two = |f: f32, q: f32| [Filter::new(f, q), Filter::new(f, q)];
        Master { rumble: two(30.0, 0.7), side: Soft::new(140.0), speech: two(2300.0, 0.55), dull: (dull > 0.0).then(|| two(dull, 0.6)), limiter: Limiter::new(CEILING) }
    }
    #[inline]
    fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = (self.rumble[0].high(l), self.rumble[1].high(r));
        // Bass stays in the middle, where small speakers can use it.
        let (mid, side) = ((l + r) * 0.5, self.side.high((l - r) * 0.5));
        let (mut l, mut r) = (self.speech[0].bell(mid + side, SPEECH_DIP), self.speech[1].bell(mid - side, SPEECH_DIP));
        if let Some(d) = &mut self.dull { l = d[0].low(l); r = d[1].low(r); }
        self.limiter.run(soften(l * 0.9) * 1.1, soften(r * 0.9) * 1.1)
    }
}

/// Renders the piece, handing each finished frame to `out`. Only channels for
/// which `solo` is true are heard, which the tests use to measure balance.
pub fn play(piece: &Piece, solo: impl Fn(Inst) -> bool, mut out: impl FnMut(f32, f32) -> Result<(), String>) -> Result<(), String> {
    let mut strips: Vec<Strip> = piece.channels.iter().map(|c| {
        let (l, r) = pan(c.pan);
        let g = gain(c.level) * f32::from(u8::from(solo(c.inst)));
        Strip {
            set: *c, voices: Vec::new(), left: [0.0; BLOCK], right: [0.0; BLOCK], gains: (l * g, r * g),
            cut: (c.cut > 0.0).then(|| [Filter::new(c.cut, 0.7), Filter::new(c.cut, 0.7)]), chorus: (c.chorus > 0.0).then(Chorus::new),
        }
    }).collect();
    let mut reverb = Reverb::new(piece.space.seconds, piece.space.size, 0.022, piece.space.bright);
    let mut echo = [Line::new(samples(piece.echo) + 1), Line::new(samples(piece.echo) + 1)];
    let mut echo_tone = [Soft::new(2600.0), Soft::new(2600.0)];
    let echo_len = samples(piece.echo).max(1);
    let mut master = Master::new(piece.dull);
    let (mut duck, mut duck_now) = (0f32, 0f32);
    let (duck_fall, duck_glide) = (1.0 - glide(0.11), glide(0.004));
    let level = gain(piece.level);

    let late = LOOKAHEAD as u64 - 1;
    let total = piece.frames + late;
    let mut next = 0;
    let mut at = 0u64;
    let mut kicks: Vec<usize> = Vec::new();
    while at < total {
        kicks.clear();
        for s in &mut strips {
            s.left.fill(0.0);
            s.right.fill(0.0);
            s.voices.retain_mut(|v| v.add(&mut s.left, &mut s.right));
        }
        while let Some(note) = piece.notes.get(next).filter(|n| n.at < at + BLOCK as u64) {
            next += 1;
            let from = note.at.saturating_sub(at) as usize;
            if matches!(note.inst, Inst::Kick | Inst::SoftKick | Inst::DeepKick) { kicks.push(from); }
            let Some(s) = strips.iter_mut().find(|s| s.set.inst == note.inst) else {
                debug_assert!(false, "{:?} has no channel", note.inst);
                continue;
            };
            let mut v = voice(note.inst, note.tone);
            if v.add(&mut s.left[from..], &mut s.right[from..]) { s.voices.push(v); }
        }

        let mut dip = [0f32; BLOCK];
        for (i, d) in dip.iter_mut().enumerate() {
            if kicks.contains(&i) { duck = 1.0; }
            duck *= duck_fall;
            duck_now += (duck - duck_now) * duck_glide;
            *d = duck_now;
        }
        let (mut left, mut right) = ([0f32; BLOCK], [0f32; BLOCK]);
        let (mut wet_l, mut wet_r) = ([0f32; BLOCK], [0f32; BLOCK]);
        let (mut say_l, mut say_r) = ([0f32; BLOCK], [0f32; BLOCK]);
        for s in &mut strips {
            if let Some(cut) = &mut s.cut {
                for x in &mut s.left { *x = cut[0].high(*x); }
                for x in &mut s.right { *x = cut[1].high(*x); }
            }
            if let Some(c) = &mut s.chorus { c.run(&mut s.left, &mut s.right, s.set.chorus); }
            for i in 0..BLOCK {
                let g = 1.0 - s.set.duck * dip[i];
                let (l, r) = (s.left[i] * s.gains.0 * g, s.right[i] * s.gains.1 * g);
                left[i] += l;
                right[i] += r;
                wet_l[i] += l * s.set.reverb;
                wet_r[i] += r * s.set.reverb;
                say_l[i] += l * s.set.echo;
                say_r[i] += r * s.set.echo;
            }
        }
        for i in 0..BLOCK {
            // The echo crosses from side to side as it fades.
            let (a, b) = (echo[0].get(echo_len - 1), echo[1].get(echo_len - 1));
            echo[0].push(echo_tone[0].low((say_l[i] + say_r[i]) * 0.7 + b * 0.42));
            echo[1].push(echo_tone[1].low(a));
            left[i] += a;
            right[i] += b;
            wet_l[i] += a * 0.25;
            wet_r[i] += b * 0.25;
        }
        reverb.run(&mut wet_l, &mut wet_r);
        for i in 0..BLOCK {
            let (l, r) = master.run((left[i] + wet_l[i]) * level, (right[i] + wet_r[i]) * level);
            let now = at + i as u64;
            if now < late || now >= total { continue; }
            let rest = piece.frames - (now - late) - 1;
            // A cosine fade reaches exactly zero on the last frame.
            let g = if rest < piece.fade { 0.5 - 0.5 * (std::f32::consts::PI * rest as f32 / piece.fade as f32).cos() } else { 1.0 };
            out(l * g, r * g)?;
        }
        at += BLOCK as u64;
    }
    Ok(())
}

/// Seconds to whole frames.
pub fn frames(seconds: f64) -> u64 { (seconds * f64::from(RATE)).round().max(1.0) as u64 }
