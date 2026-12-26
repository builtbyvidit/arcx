//! Turning a mood, a length and a seed into notes.
//!
//! This file knows harmony, melody, rhythm and form. What makes one mood
//! different from another is in `moods.rs`; how notes sound is in `instruments.rs`.

use crate::dsp::{Rng, RATE};
use crate::instruments::{Inst, Tone};
use crate::moods::STYLES;
use crate::render::{frames, play, Channel, Note, Piece, Space};
use crate::wav::Wav;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mood {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The usual speed, used when a score does not ask for one.
    pub bpm: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Score {
    pub mood: String,
    pub seconds: f64,
    /// Left out, the speed is close to the mood's own and adjusted so the bars fit the length.
    pub bpm: Option<f64>,
    pub seed: u64,
}

impl Default for Score {
    fn default() -> Score { Score { mood: STYLES[0].id.into(), seconds: 30.0, bpm: None, seed: 1 } }
}

pub fn moods() -> Vec<Mood> {
    STYLES.iter().map(|s| Mood { id: s.id.into(), name: s.name.into(), about: s.about.into(), bpm: s.bpm }).collect()
}

/// Composes a piece and writes it as a 48 kHz stereo WAV of exactly the length asked for.
pub fn compose(s: &Score, out: &Path) -> Result<(), String> {
    let song = write_song(s)?;
    let mut wav = Wav::create(out, song.frames)?;
    play(&song.piece(), |_| true, |l, r| wav.write(l, r))?;
    wav.finish()
}

// Harmony

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chord {
    /// Semitones above the key note.
    root: i32,
    /// Semitones above the root.
    tones: &'static [i32],
    bass: i32,
}

pub const fn ch(root: i32, tones: &'static [i32]) -> Chord { Chord { root, tones, bass: root } }
/// A chord over another bass note.
pub const fn over(root: i32, tones: &'static [i32], bass: i32) -> Chord { Chord { root, tones, bass } }

pub const MAJ: &[i32] = &[0, 4, 7];
pub const MIN: &[i32] = &[0, 3, 7];
pub const SUS: &[i32] = &[0, 5, 7];
pub const SUS2: &[i32] = &[0, 2, 7];
pub const ADD9: &[i32] = &[0, 4, 7, 14];
pub const MADD9: &[i32] = &[0, 3, 7, 14];
pub const SIX: &[i32] = &[0, 4, 7, 9];
pub const DOM: &[i32] = &[0, 4, 7, 10];
pub const MAJ7: &[i32] = &[0, 4, 7, 11];
pub const MIN7: &[i32] = &[0, 3, 7, 10];
pub const MAJ9: &[i32] = &[0, 4, 7, 11, 14];
pub const MIN9: &[i32] = &[0, 3, 7, 10, 14];
pub const SUS9: &[i32] = &[0, 5, 7, 10, 14];

impl Chord {
    fn has(&self, note: i32) -> bool { self.tones.iter().any(|t| (self.root + t - note).rem_euclid(12) == 0) }

    /// The notes worth playing with only `count` fingers: the fifth goes first,
    /// then the root, since the bass has it. Extra fingers double them.
    fn choose(&self, count: usize) -> Vec<i32> {
        let mut tones = self.tones.to_vec();
        for spare in [7, 0] {
            if tones.len() > count { tones.retain(|t| *t != spare); }
        }
        tones.truncate(count);
        for double in [0, 7, 0] {
            if tones.len() < count { tones.push(double); }
        }
        tones.iter().map(|t| (self.root + t).rem_euclid(12)).collect()
    }
}

/// Places a chord so each voice moves as little as possible from the last one.
fn lead(chord: &Chord, tonic: i32, last: &[i32], centre: i32, count: usize) -> Vec<i32> {
    let choices: Vec<Vec<i32>> = chord.choose(count).iter()
        .map(|pc| (centre - 12..=centre + 12).filter(|k| (k - tonic - pc).rem_euclid(12) == 0).collect()).collect();
    let combos: usize = choices.iter().map(Vec::len).product();
    let mut best = (f32::MAX, Vec::new());
    for mut n in 0..combos {
        let mut keys: Vec<i32> = choices.iter().map(|c| { let k = c[n % c.len()]; n /= c.len(); k }).collect();
        keys.sort_unstable();
        let mean = keys.iter().sum::<i32>() as f32 / keys.len() as f32;
        let mut cost = (mean - centre as f32).abs() * 0.8 + ((keys[keys.len() - 1] - keys[0] - 15).max(0) * 2) as f32;
        if last.len() == keys.len() { cost += keys.iter().zip(last).map(|(a, b)| (a - b).abs() as f32).sum::<f32>(); }
        for pair in keys.windows(2) {
            let gap = pair[1] - pair[0];
            // Close notes are muddy low down and harsh when a semitone apart.
            if pair[0] < 53 && gap < 4 { cost += 7.0; }
            if gap == 1 { cost += 4.0; }
            if gap == 0 { cost += 40.0; }
        }
        if cost < best.0 { best = (cost, keys); }
    }
    best.1
}

// Form

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role { Intro, Build, Main, Lift, Break, Outro, End }

/// One bar and its place in the piece.
#[derive(Clone, Debug)]
pub struct Bar {
    /// First frame, unrounded so long pieces do not drift.
    at: f64,
    /// Sixteenths in the bar; the last one lasts as long as there is time left.
    pub steps: f32,
    pub role: Role,
    /// Which bar of its phrase this is, from 0.
    pub place: usize,
    /// The phrase's last bar.
    pub closes: bool,
    /// The first bar of a new section.
    pub opens: bool,
    /// The next bar starts a fuller section.
    pub before_rise: bool,
    /// How many phrases with this role came before.
    pub pass: usize,
    /// Bars since the start.
    pub index: usize,
    pub chord: Chord,
    pub next: Chord,
}

/// What kind of section each phrase is, for a piece of `n` phrases.
fn form(n: usize) -> Vec<Role> {
    use Role::*;
    match n {
        0 => vec![],
        1 => vec![Main],
        2 => vec![Intro, Main],
        3 => vec![Intro, Build, Main],
        4 => vec![Intro, Build, Main, Lift],
        5 => vec![Intro, Build, Main, Lift, Outro],
        _ => {
            let mut roles = vec![Intro, Build];
            let cycle = [Main, Main, Lift, Break, Build];
            roles.extend((0..n - 4).map(|i| cycle[i % cycle.len()]));
            // Never slide from a quiet stretch into the final peak without warning.
            if roles.last() == Some(&Break) { *roles.last_mut().expect("not empty") = Main; }
            roles.extend([Lift, Outro]);
            roles
        }
    }
}

fn fullness(r: Role) -> u8 {
    match r { Role::End => 0, Role::Intro | Role::Outro | Role::Break => 1, Role::Build => 2, Role::Main => 3, Role::Lift => 4 }
}

/// Seconds per bar and the number of whole bars before the final chord.
fn fit(seconds: f64, usual: f64, wanted: Option<f64>) -> (f64, usize) {
    if let Some(bpm) = wanted {
        let bar = 240.0 / bpm;
        let ring = (bar * 0.8).clamp(1.4, 3.0).min(seconds * 0.5);
        return (bar, ((seconds - ring) / bar + 1e-9).floor().max(0.0) as usize);
    }
    const RING: f64 = 1.3;
    let bar = 240.0 / usual;
    let bars = (seconds / bar - RING).round().max(0.0);
    let give = if bars >= 4.0 { 1.09 } else { 1.35 };
    let exact = (seconds / (bars + RING)).clamp(bar / give, bar * give);
    let bars = if bars * exact > seconds * 0.8 { bars - 1.0 } else { bars };
    (exact, bars.max(0.0) as usize)
}

/// Everything that defines a mood.
pub struct Style {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub bpm: f64,
    /// Lowest and highest key note, as MIDI numbers.
    pub tonic: (i32, i32),
    /// Notes a melody may use, in semitones above the key note.
    pub scale: &'static [i32],
    /// Progressions of four chords for most sections, and for contrast.
    pub verses: &'static [[Chord; 4]],
    pub bridges: &'static [[Chord; 4]],
    /// The chord that asks for an ending, and the one that answers.
    pub turn: Chord,
    pub home: Chord,
    /// Rhythms for melodies: (sixteenth, length).
    pub cells: &'static [&'static [(u8, u8)]],
    /// How late every second sixteenth comes, 0 to 0.33.
    pub swing: f32,
    /// How far players stray from the beat, in milliseconds.
    pub loose: f32,
    pub space: Space,
    pub echo_steps: f32,
    pub level: f32,
    pub dull: f32,
    pub channels: &'static [Channel],
    pub play: fn(&mut Band, &Bar),
}

/// A short tune: a rhythm and the shape that goes with it.
#[derive(Clone)]
struct Motif { cell: Vec<(u8, u8)>, shape: Vec<i32> }

impl Motif {
    fn new(cell: &[(u8, u8)], rng: &mut Rng) -> Motif {
        const SHAPES: &[&[i32]] = &[&[0, 1, 2, 1, 0], &[2, 1, 0, 1, 0], &[0, 2, 1, 0, -1], &[0, 0, 2, 1, 2], &[0, -1, 0, 2, 1], &[0, 2, 4, 2, 1], &[4, 2, 1, 0, 1]];
        let shape = rng.pick(SHAPES);
        Motif { cell: cell.to_vec(), shape: (0..cell.len()).map(|i| shape[i % shape.len()]).collect() }
    }
}

pub struct Song {
    notes: Vec<Note>,
    channels: &'static [Channel],
    space: Space,
    echo: f32,
    level: f32,
    dull: f32,
    pub frames: u64,
    fade: u64,
}

impl Song {
    pub fn piece(&self) -> Piece<'_> {
        Piece { notes: &self.notes, channels: self.channels, space: self.space, echo: self.echo, level: self.level, dull: self.dull, frames: self.frames, fade: self.fade }
    }
}

fn write_song(s: &Score) -> Result<Song, String> {
    let style = STYLES.iter().find(|m| m.id == s.mood).ok_or_else(|| {
        format!("There is no mood \"{}\". Choose one of: {}.", s.mood, STYLES.iter().map(|m| m.id).collect::<Vec<_>>().join(", "))
    })?;
    if !(1.0..=3600.0).contains(&s.seconds) { return Err("Music can be from 1 second to 1 hour long.".into()); }
    if s.bpm.is_some_and(|b| !(40.0..=220.0).contains(&b)) { return Err("The speed must be from 40 to 220 beats per minute.".into()); }

    let mut rng = Rng::new(s.seed);
    let (bar_seconds, count) = fit(s.seconds, style.bpm * f64::from(rng.range(0.97, 1.03)), s.bpm);
    let total = frames(s.seconds);
    let bar_frames = bar_seconds * f64::from(RATE);
    let tonic = style.tonic.0 + rng.below((style.tonic.1 - style.tonic.0 + 1) as usize) as i32;
    let bars = lay_out(style, count, bar_frames, total, &mut rng);

    let first = rng.below(style.cells.len());
    let second = (first + 1 + rng.below(style.cells.len().max(2) - 1)) % style.cells.len();
    let motifs = [first, second, second, first].map(|c| Motif::new(style.cells[c], &mut rng));
    let mut band = Band { notes: Vec::new(), rng, style, tonic, step: bar_frames / 16.0, layers: vec![Vec::new(); 4], motifs, sung: 0, total };
    for bar in &bars { (style.play)(&mut band, bar); }

    let mut notes = band.notes;
    notes.sort_by_key(|n| n.at);
    let ring = bars.last().map_or(0.0, |b| s.seconds - b.at / f64::from(RATE));
    Ok(Song {
        notes, channels: style.channels, space: style.space, echo: (style.echo_steps * bar_seconds as f32 / 16.0).min(1.5), level: style.level, dull: style.dull,
        frames: total, fade: frames((ring * 0.55).min(3.0)),
    })
}

/// Plans every bar: phrases of four, chords under them, and the final chord.
fn lay_out(style: &Style, count: usize, bar_frames: f64, total: u64, rng: &mut Rng) -> Vec<Bar> {
    // An odd number of bars is taken up at the start, so phrases end on time.
    let lead_in = count % 4;
    let roles = form(count.div_ceil(4));
    let verse = rng.pick(style.verses);
    let bridge = rng.pick(style.bridges);
    let mut bars: Vec<Bar> = Vec::new();
    let mut index = 0;
    for (p, role) in roles.iter().enumerate() {
        let len = if p == 0 && lead_in > 0 { lead_in } else { 4 };
        let pass = roles[..p].iter().filter(|r| *r == role).count();
        let contrast = *role == Role::Break || (*role == Role::Build && pass > 0) || (*role == Role::Main && pass % 4 == 3);
        let chords = if contrast { bridge } else { verse };
        for place in 0..len {
            // A short lead-in uses the end of the progression, which pulls towards its start.
            let chord = if roles.len() > 1 { chords[4 - len + place] } else { chords[place] };
            bars.push(Bar {
                at: index as f64 * bar_frames, steps: 16.0, role: *role, place, closes: place + 1 == len,
                opens: place == 0 && (p == 0 || roles[p - 1] != *role),
                before_rise: place + 1 == len && roles.get(p + 1).is_some_and(|n| fullness(*n) > fullness(*role)),
                pass, index, chord, next: chord,
            });
            index += 1;
        }
    }
    if let Some(last) = bars.last_mut() { last.chord = style.turn; }
    let at = count as f64 * bar_frames;
    bars.push(Bar {
        at, steps: ((total as f64 - at) / bar_frames * 16.0) as f32, role: Role::End, place: 0, closes: true, opens: true, before_rise: false,
        pass: 0, index, chord: style.home, next: style.home,
    });
    for i in 1..bars.len() { bars[i - 1].next = bars[i].chord; }
    bars
}

// Playing

/// The players: they turn bars into notes, with small human imperfections.
pub struct Band {
    notes: Vec<Note>,
    pub rng: Rng,
    style: &'static Style,
    tonic: i32,
    /// Frames per sixteenth.
    step: f64,
    /// The last chord each accompanying part played, for voice leading.
    layers: Vec<Vec<i32>>,
    motifs: [Motif; 4],
    /// The melody's last note, so the next bar starts near it.
    sung: i32,
    total: u64,
}

/// One melody note: when, how long (in sixteenths), and which key.
pub type Sung = (f32, f32, i32);

impl Band {
    /// The key note's distance from C, for parts that name their own notes.
    pub fn key(&self, degree: i32, around: i32) -> i32 { near(self.tonic + degree, around) }

    pub fn note(&mut self, bar: &Bar, inst: Inst, step: f32, len: f32, key: i32, vel: f32) { self.shaped(bar, inst, step, len, key as f32, vel, 1.0, 0.0); }

    #[allow(clippy::too_many_arguments)]
    pub fn shaped(&mut self, bar: &Bar, inst: Inst, step: f32, len: f32, key: f32, vel: f32, bright: f32, pan: f32) {
        if step >= bar.steps { return; }
        let late = if step.fract() == 0.0 && step as i32 % 2 == 1 { self.style.swing } else { 0.0 };
        let stray = f64::from(self.rng.sway() * self.style.loose * 0.001 * RATE);
        let at = (bar.at + f64::from(step + late) * self.step + stray).max(0.0) as u64;
        if at >= self.total { return; }
        let vel = (vel * (1.0 + 0.09 * self.rng.sway())).clamp(0.02, 1.0);
        let gate = (f64::from(len) * self.step).max(1.0) as usize;
        self.notes.push(Note { at, inst, tone: Tone { key, vel, gate, bright, pan, seed: self.rng.next() as u32 } });
    }

    /// A drum pattern: digits are how hard, anything else is a rest.
    pub fn beat(&mut self, bar: &Bar, inst: Inst, pattern: &str, vel: f32) {
        for (i, c) in pattern.bytes().enumerate() {
            if c.is_ascii_digit() {
                let key = 60.0 + 0.35 * self.rng.sway();
                self.shaped(bar, inst, i as f32, 2.0, key, vel * f32::from(c - b'0') / 9.0, 1.0, 0.0);
            }
        }
    }

    /// The bar's chord for one accompanying part, close to what it last played.
    pub fn chord(&mut self, bar: &Bar, layer: usize, centre: i32, count: usize) -> Vec<i32> {
        let keys = lead(&bar.chord, self.tonic, &self.layers[layer], centre, count);
        self.layers[layer] = keys.clone();
        keys
    }

    pub fn hold(&mut self, bar: &Bar, inst: Inst, keys: &[i32], len: f32, vel: f32) {
        for k in keys { self.note(bar, inst, 0.0, len, *k, vel); }
    }

    /// The bass note at or above `lowest`.
    pub fn bass(&self, chord: &Chord, lowest: i32) -> i32 { lowest + (self.tonic + chord.bass - lowest).rem_euclid(12) }
    pub fn root(&self, chord: &Chord, lowest: i32) -> i32 { lowest + (self.tonic + chord.root - lowest).rem_euclid(12) }

    /// A step from this bar's bass to the next one's, for the end of a bar.
    pub fn approach(&mut self, bar: &Bar, lowest: i32) -> i32 {
        let (from, to) = (self.bass(&bar.chord, lowest), self.bass(&bar.next, lowest));
        if from == to { return if self.rng.chance(0.5) { from + 7 } else { from }; }
        self.scale_near(to + (from - to).signum() * 2)
    }

    fn in_scale(&self, key: i32) -> bool { self.style.scale.contains(&(key - self.tonic).rem_euclid(12)) }
    fn scale_near(&self, key: i32) -> i32 { nearest(key, |k| self.in_scale(k)) }

    /// `n` scale steps up or down from a key.
    fn along(&self, key: i32, n: i32) -> i32 {
        let mut k = self.scale_near(key);
        for _ in 0..n.abs() {
            loop { k += n.signum(); if self.in_scale(k) { break; } }
        }
        k
    }

    /// The melody for this bar. The same motif returns through a phrase, moved
    /// to fit each chord; the last bar breathes and settles.
    pub fn tune(&mut self, bar: &Bar, centre: i32) -> Vec<Sung> {
        let contrast = if bar.role == Role::Break || bar.pass % 4 == 3 { 2 } else { 0 };
        // The phrase climbs to its third bar and comes back.
        let arc = [0, 2, 4, 1][bar.place % 4];
        let last = if self.sung == 0 { centre } else { self.sung };
        let aim = ((last + centre * 2) as f32 / 3.0).round() as i32 + arc;
        let anchor = nearest(aim.clamp(centre - 7, centre + 9), |k| bar.chord.has(k - self.tonic));
        if bar.closes {
            let rest = self.along(anchor, 1);
            let ends: [Vec<Sung>; 3] = [
                vec![(0.0, 10.0, anchor)],
                vec![(0.0, 3.5, rest), (4.0, 9.0, anchor)],
                vec![(0.0, 6.0, anchor), (8.0, 6.0, nearest(anchor - 3, |k| bar.chord.has(k - self.tonic)))],
            ];
            self.sung = anchor;
            let choice = self.rng.below(3);
            return ends[choice].clone();
        }
        let mut motif = self.motifs[contrast + bar.place % 2].clone();
        // On its return the tune is the same but for its last note.
        if bar.place == 2 || bar.pass % 2 == 1 {
            if let Some(end) = motif.shape.last_mut() { *end += if self.rng.chance(0.6) { 1 } else { -1 }; }
        }
        let mut out = Vec::new();
        for ((step, len), shape) in motif.cell.iter().zip(&motif.shape) {
            let mut key = self.along(anchor, *shape);
            let leans = *step % 8 == 0 || *len >= 4;
            // Long and strong notes belong to the chord. So does any note that
            // would rub against one the chord has borrowed from another key.
            let rubs = [-1, 1].iter().any(|d| bar.chord.has(key + d - self.tonic) && !self.in_scale(key + d));
            if leans || rubs { key = nearest(key, |k| bar.chord.has(k - self.tonic)); }
            out.push((f32::from(*step), f32::from(*len), key));
        }
        if let Some(n) = out.last() { self.sung = n.2; }
        out
    }

    pub fn sing(&mut self, bar: &Bar, inst: Inst, tune: &[Sung], shift: i32, vel: f32) {
        for (step, len, key) in tune {
            let accent = if *step as i32 % 8 == 0 { 1.0 } else { 0.86 };
            self.note(bar, inst, *step, len * 0.95, key + shift, vel * accent);
        }
    }

    /// A swell of noise into a fuller section.
    pub fn swell(&mut self, bar: &Bar, vel: f32) {
        if bar.before_rise { self.shaped(bar, Inst::Swell, 4.0, 12.0, 60.0, vel, 1.0, 0.0); }
    }
}

/// The nearest key that passes, looking below first when two are equally near.
fn nearest(key: i32, ok: impl Fn(i32) -> bool) -> i32 {
    (0..12).flat_map(|d| [key - d, key + d]).find(|k| ok(*k)).unwrap_or(key)
}

/// The same note in the octave closest to `around`.
fn near(key: i32, around: i32) -> i32 { around - 6 + (key - around + 6).rem_euclid(12) }

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::effects::tests::{measure, Measure};
    use crate::wav::Wav;

    fn sound(mood: &str, seconds: f64, bpm: Option<f64>, seed: u64) -> (Vec<[f32; 2]>, Measure) {
        let song = write_song(&Score { mood: mood.into(), seconds, bpm, seed }).unwrap();
        let mut all = Vec::new();
        play(&song.piece(), |_| true, |l, r| { all.push([l, r]); Ok(()) }).unwrap();
        let m = measure(&all);
        (all, m)
    }

    #[test]
    fn every_mood_is_clean_sound_of_the_right_length() {
        for mood in moods() {
            for (seconds, seed) in [(16.0, 1), (3.3, 2)] {
                let (all, m) = sound(&mood.id, seconds, None, seed);
                let name = format!("{} {seconds}s {m:?}", mood.id);
                assert_eq!(all.len(), (seconds * 48_000.0) as usize, "{name}");
                assert!(m.peak < 0.9 && m.peak > 0.1, "{name}");
                assert!(m.rms > 0.01, "{name}");
                assert!(m.dc < 0.002, "{name}");
                assert!(m.jump < 0.45, "{name}");
                assert!(all.last().unwrap().iter().all(|x| x.abs() < 1e-3), "{name}: ends in silence");
                // The ending rings on rather than stopping: the last chord is still heard, more quietly.
                let level = |from: f64, to: f64| measure(&all[(from * 48_000.0) as usize..(to * 48_000.0) as usize]).rms;
                assert!(level(seconds - 1.0, seconds - 0.5) < level(seconds * 0.3, seconds * 0.7), "{name}");
            }
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_file() {
        let dir = crate::text::test_dir("same");
        let make = |name: &str, seed| {
            let path = dir.join(name);
            compose(&Score { mood: "lofi".into(), seconds: 6.0, bpm: None, seed }, &path).unwrap();
            std::fs::read(path).unwrap()
        };
        let (a, b, c) = (make("a.wav", 7), make("b.wav", 7), make("c.wav", 8));
        assert_eq!(a.len(), 44 + 6 * 192_000);
        assert!(a == b && a != c);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "no temporary files are left");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn moods_differ_in_colour_and_movement() {
        let all: Vec<(String, Measure)> = moods().iter().map(|m| (m.id.clone(), sound(&m.id, 20.0, None, 3).1)).collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let apart: f32 = a.1.bands.iter().zip(&b.1.bands).map(|(x, y)| (x - y).abs()).sum::<f32>() + (a.1.motion - b.1.motion).abs() * 10.0;
                assert!(apart > 4.0, "{} and {} are too alike ({apart} dB)", a.0, b.0);
            }
        }
        let find = |id: &str| &all.iter().find(|m| m.0 == id).unwrap().1;
        assert!(find("ambient").motion < find("electronic").motion, "ambient music is steadier than dance music");
    }

    #[test]
    fn length_and_speed_are_respected() {
        for seconds in [1.0, 2.0, 5.0, 12.5, 30.0, 61.0, 600.0] {
            for style in STYLES {
                let (bar, bars) = fit(seconds, style.bpm, None);
                let ring = seconds - bar * bars as f64;
                assert!(ring > 0.6 && ring <= bar * 3.1, "{} {seconds}: {bars} bars of {bar}, {ring} left", style.id);
                if bars >= 4 { assert!((240.0 / bar / style.bpm - 1.0).abs() < 0.1, "{} {seconds}", style.id); }
            }
            assert_eq!(fit(seconds, 90.0, Some(120.0)).0, 2.0);
        }
        assert!(compose(&Score { seconds: 0.0, ..Score::default() }, Path::new("x.wav")).is_err());
        assert!(compose(&Score { mood: "sad trombone".into(), ..Score::default() }, Path::new("x.wav")).unwrap_err().contains("lofi"));
        assert!(compose(&Score { bpm: Some(f64::NAN), ..Score::default() }, Path::new("x.wav")).is_err());
    }

    #[test]
    fn pieces_have_a_shape() {
        for n in 1..40 {
            let f = form(n);
            assert_eq!(f.len(), n);
            assert!(f.contains(&Role::Main) || n == 0);
            if n > 1 { assert_eq!(f[0], Role::Intro); }
        }
        let mut rng = Rng::new(1);
        let bars = lay_out(&STYLES[0], 14, 1000.0, 16_000, &mut rng);
        assert_eq!(bars.len(), 15);
        assert_eq!((bars[13].chord, bars[14].chord), (STYLES[0].turn, STYLES[0].home));
    }

    #[test]
    fn chords_move_smoothly() {
        for style in STYLES {
            for p in style.verses.iter().chain(style.bridges) {
                let mut last = lead(&p[3], 60, &[], 62, 4);
                for c in p {
                    let now = lead(c, 60, &last, 62, 4);
                    if now.len() == last.len() {
                        let moved = now.iter().zip(&last).map(|(a, b)| (a - b).abs()).sum::<i32>() as f32 / now.len() as f32;
                        assert!(moved <= 4.0, "{}: {last:?} to {now:?}", style.id);
                    }
                    assert!(now.iter().all(|k| (50..=74).contains(k)));
                    last = now;
                }
            }
        }
    }

    #[test]
    fn melodies_rest_on_the_chord() {
        for style in STYLES {
            for seed in 0..5 {
                let song = write_song(&Score { mood: style.id.into(), seconds: 40.0, bpm: None, seed }).unwrap();
                assert!(song.notes.len() > 20, "{}", style.id);
                assert!(song.notes.iter().all(|n| (20.0..=105.0).contains(&n.tone.key)), "{}", style.id);
                assert!(song.notes.iter().all(|n| style.channels.iter().any(|c| c.inst == n.inst)), "{} plays an instrument it has no channel for", style.id);
            }
        }
    }

    #[test]
    #[ignore = "a tool: prints what each instrument costs"]
    fn speed() {
        use crate::instruments::voice;
        let mut costs: Vec<(f64, Inst)> = Vec::new();
        for inst in STYLES.iter().flat_map(|s| s.channels).map(|c| c.inst) {
            if costs.iter().any(|c| c.1 == inst) { continue; }
            let mut best = f64::MAX;
            for _ in 0..12 {
                let mut v = voice(inst, Tone { key: 57.0, vel: 0.7, gate: 24_000, bright: 1.0, pan: 0.0, seed: 1 });
                let (mut l, mut r) = ([0f32; 256], [0f32; 256]);
                let (mut n, start) = (0, std::time::Instant::now());
                while n < 90 && v.add(&mut l, &mut r) { n += 1; }
                best = best.min(start.elapsed().as_nanos() as f64 / (n.max(1) * 256) as f64);
            }
            costs.push((best, inst));
        }
        costs.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("{}", costs.iter().map(|c| format!("{:?} {:.0} ns", c.1, c.0)).collect::<Vec<_>>().join(", "));
        let piece = |channels| Piece { notes: &[], channels, space: STYLES[0].space, echo: 0.3, level: 0.0, dull: 0.0, frames: 48_000, fade: 100 };
        for channels in [&STYLES[3].channels[..0], STYLES[3].channels] {
            let best = (0..12).map(|_| { let t = std::time::Instant::now(); play(&piece(channels), |_| true, |_, _| Ok(())).unwrap(); t.elapsed().as_nanos() as f64 / 48_000.0 }).fold(f64::MAX, f64::min);
            println!("empty mix with {} channels: {best:.0} ns", channels.len());
        }
        for style in STYLES {
            let song = write_song(&Score { mood: style.id.into(), seconds: 20.0, bpm: None, seed: 1 }).unwrap();
            let best = (0..4).map(|_| { let t = std::time::Instant::now(); play(&song.piece(), |_| true, |_, _| Ok(())).unwrap(); t.elapsed().as_secs_f64() }).fold(f64::MAX, f64::min);
            println!("{:<11} {:.0}x real time, {} notes", style.id, 20.0 / best, song.notes.len());
        }
    }

    /// Writes every mood for listening, and prints how loud each part is.
    #[test]
    #[ignore = "a tool for balancing the mix; writes files to out/stock/listen"]
    fn listen() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/stock/listen");
        std::fs::create_dir_all(&dir).unwrap();
        for style in STYLES {
            let song = write_song(&Score { mood: style.id.into(), seconds: 45.0, bpm: None, seed: 1 }).unwrap();
            let start = std::time::Instant::now();
            let mut wav = Wav::create(&dir.join(format!("{}.wav", style.id)), song.frames).unwrap();
            let mut all = Vec::new();
            play(&song.piece(), |_| true, |l, r| { all.push([l, r]); wav.write(l, r) }).unwrap();
            wav.finish().unwrap();
            let took = start.elapsed().as_secs_f64();
            let m = measure(&all);
            println!("{:<11} {:>4.0}x  loud {:>6.1}  peak {:.2}  bands {:?}  motion {:.2}", style.id, 45.0 / took, m.loud, m.peak, m.bands.map(|b| b.round()), m.motion);
            if std::env::var("ARCX_PARTS").is_err() { continue; }
            let mut parts = String::new();
            for c in style.channels {
                let mut part = Vec::new();
                play(&song.piece(), |i| i == c.inst, |l, r| { part.push([l, r]); Ok(()) }).unwrap();
                parts += &format!("{:?} {:.0}  ", c.inst, measure(&part).loud);
            }
            println!("            {parts}");
        }
    }
}
