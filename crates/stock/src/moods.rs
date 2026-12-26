//! The ten moods: their harmony, their players and what each one does in a bar.

use crate::compose::{ch, over, Band, Bar, Role, Style};
use crate::compose::{ADD9, DOM, MADD9, MAJ, MAJ7, MAJ9, MIN, MIN7, MIN9, SIX, SUS, SUS2, SUS9};
use crate::instruments::Inst;
use crate::render::{Channel, Space};

const MAJOR: &[i32] = &[0, 2, 4, 5, 7, 9, 11];
const MAJOR_FIVE: &[i32] = &[0, 2, 4, 7, 9];
const MINOR: &[i32] = &[0, 2, 3, 5, 7, 8, 10];
const MINOR_FIVE: &[i32] = &[0, 3, 5, 7, 10];
const LYDIAN_SIX: &[i32] = &[0, 2, 4, 6, 7, 11];

const fn on(inst: Inst, level: f32) -> Channel { Channel::new(inst, level) }

pub const STYLES: &[Style] = &[
    Style {
        id: "calm-piano", name: "Calm piano", about: "Soft felt piano over warm strings. For stories, reflection and thanks.",
        bpm: 74.0, tonic: (58, 65), scale: MAJOR,
        verses: &[
            [ch(0, ADD9), over(7, MAJ, 11), ch(9, MIN7), ch(5, MAJ7)],
            [ch(0, ADD9), ch(4, MIN7), ch(5, MAJ7), over(5, SIX, 7)],
            [ch(9, MIN7), ch(5, MAJ9), over(0, ADD9, 4), ch(7, SUS)],
        ],
        bridges: &[[ch(5, MAJ7), over(0, MAJ, 4), ch(2, MIN7), ch(7, SUS)], [ch(9, MIN9), over(4, MIN7, 7), ch(5, ADD9), ch(5, MIN)]],
        turn: ch(7, SUS9), home: ch(0, ADD9),
        cells: &[&[(0, 6), (6, 2), (8, 8)], &[(0, 4), (4, 4), (8, 6)], &[(2, 2), (4, 4), (8, 4), (12, 4)], &[(0, 3), (3, 3), (6, 8)]],
        swing: 0.0, loose: 9.0, space: Space { seconds: 2.9, size: 1.15, bright: 4200.0 }, echo_steps: 6.0, level: 5.0, dull: 0.0,
        channels: &[
            on(Inst::Felt, 0.0).reverb(0.32), on(Inst::Warm, -11.0).reverb(0.5).cut(120.0),
            on(Inst::Strings, -13.0).reverb(0.6).cut(160.0), on(Inst::Bell, -22.0).reverb(0.7).echo(0.2),
        ],
        play: calm_piano,
    },
    Style {
        id: "acoustic", name: "Warm acoustic", about: "Fingerpicked guitar, upright bass and light percussion. For travel, craft and home.",
        bpm: 96.0, tonic: (55, 62), scale: MAJOR_FIVE,
        verses: &[
            [ch(0, ADD9), ch(5, ADD9), ch(9, MIN7), ch(7, SUS)],
            [ch(0, MAJ), over(7, MAJ, 11), ch(9, MIN7), ch(5, ADD9)],
            [ch(5, MAJ7), ch(0, MAJ), ch(7, MAJ), ch(9, MIN7)],
        ],
        bridges: &[[ch(9, MIN7), ch(5, MAJ7), over(0, MAJ, 4), ch(7, MAJ)], [ch(2, MIN7), ch(5, ADD9), ch(0, ADD9), ch(7, SUS)]],
        turn: ch(7, SUS), home: ch(0, ADD9),
        cells: &[&[(0, 3), (3, 3), (6, 2), (8, 6)], &[(0, 2), (2, 2), (4, 4), (10, 4)], &[(2, 2), (4, 2), (6, 4), (12, 3)], &[(0, 6), (6, 2), (8, 4)]],
        swing: 0.05, loose: 7.0, space: Space { seconds: 1.5, size: 0.8, bright: 5000.0 }, echo_steps: 6.0, level: 5.0, dull: 0.0,
        channels: &[
            on(Inst::Nylon, 0.0).pan(-0.18).reverb(0.2), on(Inst::Steel, -4.0).pan(0.3).reverb(0.26).echo(0.12), on(Inst::Upright, -3.0).reverb(0.06),
            on(Inst::Warm, -15.0).reverb(0.4).cut(150.0), on(Inst::SoftKick, -8.0).reverb(0.08), on(Inst::Brush, -13.0).reverb(0.18),
            on(Inst::Shaker, -19.0).pan(0.35).reverb(0.1), on(Inst::Glocken, -19.0).pan(-0.3).reverb(0.4),
        ],
        play: acoustic,
    },
    Style {
        id: "lofi", name: "Lo-fi", about: "Dusty drums and jazzy electric piano with a lazy swing. For study, daily life and voice-overs.",
        bpm: 78.0, tonic: (56, 63), scale: MAJOR_FIVE,
        verses: &[
            [ch(5, MAJ9), ch(4, MIN7), ch(2, MIN9), ch(0, MAJ9)],
            [ch(2, MIN9), ch(7, SUS9), ch(0, MAJ9), ch(9, MIN9)],
            [ch(0, MAJ9), ch(9, MIN9), ch(2, MIN9), ch(7, DOM)],
        ],
        bridges: &[[ch(5, MAJ9), ch(5, MIN7), ch(4, MIN7), ch(9, MIN9)], [ch(9, MIN9), ch(2, MIN9), ch(5, MAJ9), ch(7, SUS9)]],
        turn: ch(7, SUS9), home: ch(0, MAJ9),
        cells: &[&[(2, 2), (5, 1), (6, 4)], &[(0, 3), (3, 1), (4, 6)], &[(4, 2), (6, 2), (8, 3), (11, 3)], &[(0, 2), (6, 2), (8, 5)]],
        swing: 0.27, loose: 8.0, space: Space { seconds: 1.2, size: 0.7, bright: 3200.0 }, echo_steps: 6.0, level: 5.0, dull: 5200.0,
        channels: &[
            on(Inst::Electric, -3.0).reverb(0.18).chorus(0.45).duck(0.28).cut(110.0), on(Inst::RoundBass, -5.0).duck(0.2),
            on(Inst::SoftKick, -1.0).reverb(0.04), on(Inst::Brush, -5.0).reverb(0.14), on(Inst::Rim, -13.0).pan(0.2).reverb(0.2),
            on(Inst::Hat, -15.0).pan(-0.2), on(Inst::Crackle, -23.0), on(Inst::Kalimba, -10.0).pan(0.25).reverb(0.3).echo(0.35),
        ],
        play: lofi,
    },
    Style {
        id: "uplifting", name: "Uplifting", about: "Piano, bright plucks and claps that build to a lift. For launches, results and good news.",
        bpm: 118.0, tonic: (57, 64), scale: MAJOR_FIVE,
        verses: &[
            [ch(0, ADD9), ch(7, SUS), ch(9, MIN7), ch(5, ADD9)],
            [ch(5, ADD9), ch(0, ADD9), ch(7, MAJ), ch(9, MIN7)],
            [ch(0, MAJ), over(0, MAJ, 4), ch(5, ADD9), ch(7, SUS)],
        ],
        bridges: &[[ch(9, MIN7), ch(5, MAJ7), ch(0, ADD9), ch(7, MAJ)], [ch(5, MAJ7), ch(7, MAJ), ch(9, MIN7), over(0, MAJ, 4)]],
        turn: ch(7, SUS), home: ch(0, ADD9),
        cells: &[&[(0, 3), (3, 3), (6, 2), (8, 4), (12, 4)], &[(0, 2), (4, 2), (6, 4), (12, 4)], &[(2, 2), (4, 4), (8, 3), (11, 5)], &[(0, 6), (6, 2), (8, 6)]],
        swing: 0.0, loose: 3.0, space: Space { seconds: 1.9, size: 1.0, bright: 5500.0 }, echo_steps: 3.0, level: 4.0, dull: 0.0,
        channels: &[
            on(Inst::Piano, -4.0).reverb(0.2).cut(130.0), on(Inst::Steel, -9.0).pan(-0.3).reverb(0.2).echo(0.25).cut(180.0),
            on(Inst::Pad, -9.0).reverb(0.35).duck(0.45).cut(180.0), on(Inst::RoundBass, -5.0).duck(0.45),
            on(Inst::Kick, -4.0), on(Inst::Clap, -11.0).reverb(0.25), on(Inst::Shaker, -18.0).pan(0.3), on(Inst::OpenHat, -21.0).pan(-0.2),
            on(Inst::Tom, -9.0).reverb(0.25), on(Inst::Crash, -21.0).reverb(0.3), on(Inst::Swell, -19.0).reverb(0.3), on(Inst::Glocken, -13.0).pan(0.2).reverb(0.35).echo(0.2),
        ],
        play: uplifting,
    },
    Style {
        id: "clean", name: "Clean and confident", about: "Muted guitar, soft keys and a light beat that stay out of the way. For products, how-tos and business.",
        bpm: 106.0, tonic: (55, 62), scale: MAJOR_FIVE,
        verses: &[
            [ch(0, ADD9), ch(9, MIN7), ch(5, MAJ7), ch(7, SUS)],
            [ch(5, ADD9), ch(7, SUS2), ch(0, ADD9), over(0, MAJ, 4)],
            [ch(9, MIN7), ch(5, ADD9), ch(0, SUS2), ch(7, SUS2)],
        ],
        bridges: &[[ch(2, MIN7), ch(5, MAJ7), ch(9, MIN7), ch(7, SUS)], [ch(5, MAJ7), over(0, MAJ, 4), ch(2, MIN7), ch(5, ADD9)]],
        turn: ch(7, SUS), home: ch(0, ADD9),
        cells: &[&[(0, 4), (6, 4), (12, 4)], &[(4, 2), (6, 2), (8, 6)], &[(0, 3), (3, 5), (10, 4)]],
        swing: 0.0, loose: 4.0, space: Space { seconds: 1.4, size: 0.8, bright: 5000.0 }, echo_steps: 3.0, level: 5.0, dull: 0.0,
        channels: &[
            on(Inst::Muted, -3.0).pan(-0.25).reverb(0.14).echo(0.3).cut(150.0), on(Inst::Electric, -6.0).pan(0.12).reverb(0.25).duck(0.15).cut(130.0),
            on(Inst::Warm, -12.0).reverb(0.4).duck(0.2).cut(150.0), on(Inst::RoundBass, -5.0).duck(0.25), on(Inst::SoftKick, -2.0).reverb(0.04),
            on(Inst::Snap, -11.0).reverb(0.22), on(Inst::Shaker, -18.0).pan(0.35), on(Inst::Marimba, -7.0).pan(0.25).reverb(0.28).echo(0.2), on(Inst::Swell, -23.0).reverb(0.3),
        ],
        play: clean,
    },
    Style {
        id: "tension", name: "Cinematic tension", about: "Ticking clock, low strings and distant drums. For problems, mysteries and countdowns.",
        bpm: 92.0, tonic: (48, 53), scale: MINOR,
        verses: &[
            [ch(0, MADD9), ch(0, MIN), ch(8, MAJ7), ch(5, MIN)],
            [ch(0, MIN), over(8, MAJ, 0), over(5, MIN, 0), over(7, SUS, 0)],
            [ch(0, MADD9), ch(1, MAJ), ch(0, MIN), ch(8, MAJ)],
        ],
        bridges: &[[ch(5, MIN), ch(1, MAJ7), ch(0, MIN), ch(7, SUS)], [ch(8, MAJ), ch(7, MIN), ch(5, MIN7), ch(1, MAJ)]],
        turn: ch(7, MAJ), home: ch(0, MADD9),
        cells: &[&[(0, 8), (8, 6)], &[(0, 6), (6, 2), (8, 8)], &[(4, 4), (8, 8)]],
        swing: 0.0, loose: 3.0, space: Space { seconds: 3.4, size: 1.35, bright: 3000.0 }, echo_steps: 3.0, level: 5.0, dull: 0.0,
        channels: &[
            on(Inst::Drone, -5.0).reverb(0.15), on(Inst::Clock, -15.0).pan(0.25).reverb(0.35).echo(0.15), on(Inst::Spiccato, -4.0).pan(-0.15).reverb(0.3),
            on(Inst::Air, -10.0).reverb(0.55).cut(180.0), on(Inst::Strings, -11.0).pan(0.15).reverb(0.5).cut(200.0), on(Inst::Taiko, -6.0).reverb(0.4),
            on(Inst::Boom, -5.0).reverb(0.35), on(Inst::Swell, -15.0).reverb(0.4), on(Inst::Felt, -7.0).reverb(0.6).echo(0.3),
        ],
        play: tension,
    },
    Style {
        id: "epic", name: "Epic", about: "Full strings, brass and big drums. For trailers, sport and grand openings.",
        bpm: 86.0, tonic: (50, 55), scale: MINOR,
        verses: &[
            [ch(0, MIN), ch(8, MAJ), ch(3, MAJ), ch(10, MAJ)],
            [ch(0, MIN), over(8, MAJ, 0), ch(5, MIN), ch(10, SUS)],
            [ch(8, MAJ), ch(10, MAJ), ch(0, MIN), over(3, MAJ, 7)],
        ],
        bridges: &[[ch(5, MIN), ch(8, MAJ), ch(3, MAJ), ch(7, SUS)], [ch(8, MAJ7), over(3, MAJ, 7), ch(5, MIN7), ch(10, MAJ)]],
        // A major chord at the end of a minor piece: relief after the struggle.
        turn: ch(10, SUS), home: ch(0, MAJ),
        cells: &[&[(0, 6), (6, 2), (8, 8)], &[(0, 8), (8, 4), (12, 4)], &[(0, 4), (4, 4), (8, 8)]],
        swing: 0.0, loose: 5.0, space: Space { seconds: 3.0, size: 1.35, bright: 4500.0 }, echo_steps: 4.0, level: 3.0, dull: 0.0,
        channels: &[
            on(Inst::Strings, -5.0).reverb(0.4).cut(110.0), on(Inst::Spiccato, -7.0).pan(-0.25).reverb(0.3).cut(110.0), on(Inst::Brass, -7.0).pan(0.15).reverb(0.4).cut(90.0),
            on(Inst::Drone, -9.0).reverb(0.1), on(Inst::Taiko, -3.0).reverb(0.35), on(Inst::Tom, -7.0).pan(0.2).reverb(0.35), on(Inst::Boom, -6.0).reverb(0.25),
            on(Inst::Crash, -18.0).reverb(0.4), on(Inst::Swell, -14.0).reverb(0.4), on(Inst::Warm, -9.0).reverb(0.5).cut(120.0),
        ],
        play: epic,
    },
    Style {
        id: "playful", name: "Playful", about: "Pizzicato strings, marimba and a cheeky clarinet. For kids, pets and comedy.",
        bpm: 124.0, tonic: (55, 62), scale: MAJOR,
        verses: &[
            [ch(0, SIX), ch(9, MIN7), ch(2, MIN7), ch(7, DOM)],
            [ch(0, MAJ), ch(0, DOM), ch(5, SIX), ch(7, DOM)],
            [ch(0, SIX), ch(2, DOM), ch(7, DOM), ch(0, SIX)],
        ],
        bridges: &[[ch(5, SIX), ch(0, SIX), ch(2, DOM), ch(7, DOM)], [ch(9, MIN), ch(4, DOM), ch(5, MAJ), ch(7, DOM)]],
        turn: ch(7, DOM), home: ch(0, SIX),
        cells: &[&[(0, 2), (2, 2), (4, 2), (8, 2), (12, 2)], &[(0, 1), (2, 1), (3, 1), (4, 3), (10, 2)], &[(2, 2), (4, 2), (6, 2), (8, 4)], &[(0, 3), (3, 1), (4, 2), (6, 2), (8, 2)]],
        swing: 0.12, loose: 6.0, space: Space { seconds: 1.0, size: 0.65, bright: 5500.0 }, echo_steps: 4.0, level: 6.0, dull: 0.0,
        channels: &[
            on(Inst::Pizzicato, -2.0).pan(-0.2).reverb(0.25), on(Inst::Upright, -3.0).reverb(0.1), on(Inst::Marimba, -3.0).pan(0.25).reverb(0.22),
            on(Inst::Reed, -8.0).pan(-0.1).reverb(0.25), on(Inst::Wood, -11.0).pan(0.4).reverb(0.2), on(Inst::Snap, -11.0).reverb(0.2),
            on(Inst::Shaker, -19.0).pan(-0.35).reverb(0.1), on(Inst::Glocken, -15.0).pan(0.3).reverb(0.3),
        ],
        play: playful,
    },
    Style {
        id: "ambient", name: "Ambient", about: "Slow, wide chords and distant bells, with no beat. For nature, space and calm explanations.",
        bpm: 62.0, tonic: (53, 60), scale: LYDIAN_SIX,
        verses: &[
            [ch(0, MAJ9), ch(0, ADD9), ch(9, MIN9), ch(9, MIN7)],
            [ch(0, MAJ9), over(7, MAJ7, 0), ch(4, MIN7), over(7, MAJ, 11)],
            [ch(9, MIN9), ch(4, MIN7), ch(0, MAJ9), over(2, MAJ, 0)],
        ],
        bridges: &[[ch(4, MIN9), ch(0, MAJ9), ch(7, ADD9), ch(9, MIN9)], [over(2, MAJ, 0), ch(0, MAJ7), ch(9, MIN9), ch(7, ADD9)]],
        turn: over(2, MAJ, 0), home: ch(0, MAJ9),
        cells: &[&[(0, 10)], &[(4, 8)], &[(0, 6), (8, 8)]],
        swing: 0.0, loose: 30.0, space: Space { seconds: 5.5, size: 1.6, bright: 3400.0 }, echo_steps: 5.0, level: 6.0, dull: 0.0,
        channels: &[
            on(Inst::Air, -4.0).reverb(0.55).chorus(0.35).cut(90.0), on(Inst::Warm, -8.0).reverb(0.6).cut(110.0), on(Inst::Drone, -11.0).reverb(0.25),
            on(Inst::Bell, -13.0).reverb(0.8).echo(0.5), on(Inst::Felt, -9.0).reverb(0.7).echo(0.35),
        ],
        play: ambient,
    },
    Style {
        id: "electronic", name: "Driving electronic", about: "Four-on-the-floor kick, rolling bass and a bright sequence. For tech, fitness and fast cuts.",
        bpm: 122.0, tonic: (52, 58), scale: MINOR_FIVE,
        verses: &[
            [ch(0, MIN9), ch(8, MAJ7), ch(3, ADD9), ch(10, SUS)],
            [ch(0, MIN7), ch(0, MIN7), ch(8, MAJ7), ch(10, ADD9)],
            [ch(0, MIN7), ch(3, MAJ), ch(5, MIN7), ch(8, MAJ7)],
        ],
        bridges: &[[ch(8, MAJ7), ch(10, ADD9), ch(0, MIN9), ch(7, MIN7)], [ch(5, MIN9), ch(8, MAJ7), ch(0, MIN7), ch(10, SUS)]],
        turn: ch(10, SUS), home: ch(0, MIN9),
        cells: &[&[(0, 3), (3, 3), (6, 4), (12, 3)], &[(2, 2), (6, 2), (8, 3), (11, 3)], &[(0, 6), (6, 6), (12, 4)]],
        swing: 0.0, loose: 0.0, space: Space { seconds: 1.8, size: 0.95, bright: 5500.0 }, echo_steps: 3.0, level: 3.0, dull: 0.0,
        channels: &[
            on(Inst::Kick, -2.0), on(Inst::SawBass, -5.0).duck(0.75), on(Inst::Sequence, -8.0).pan(-0.12).reverb(0.18).echo(0.3).duck(0.3).cut(200.0),
            on(Inst::Pad, -9.0).reverb(0.3).duck(0.65).cut(200.0), on(Inst::Clap, -11.0).reverb(0.22), on(Inst::Hat, -17.0).pan(0.2), on(Inst::OpenHat, -18.0).pan(-0.15),
            on(Inst::Lead, -9.0).pan(0.1).reverb(0.3).echo(0.35).duck(0.2).cut(200.0), on(Inst::Swell, -15.0).reverb(0.3), on(Inst::Crash, -20.0).reverb(0.3),
            on(Inst::Boom, -8.0).reverb(0.15), on(Inst::Snare, -12.0).reverb(0.2),
        ],
        play: electronic,
    },
];

/// How long the notes of the last chord are held: to the end of the file.
fn rest(bar: &Bar) -> f32 { bar.steps.max(1.0) }

fn full(bar: &Bar) -> bool { matches!(bar.role, Role::Main | Role::Lift) }

/// The last chord as a player would end: the notes one after another, upwards.
fn roll(b: &mut Band, bar: &Bar, inst: Inst, keys: &[i32], gap: f32, vel: f32) {
    for (i, k) in keys.iter().enumerate() { b.note(bar, inst, i as f32 * gap, rest(bar), *k, vel * (1.0 - 0.05 * i as f32)); }
}

fn calm_piano(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 41);
    let keys = b.chord(bar, 0, 60, 3);
    let pad = b.chord(bar, 1, 60, 4);
    if bar.role == Role::End {
        let mut all = vec![low - 12, low];
        all.extend(&keys);
        all.push(b.key(0, 79));
        roll(b, bar, Inst::Felt, &all, 0.7, 0.5);
        b.hold(bar, Inst::Warm, &pad, rest(bar), 0.6);
        return;
    }
    // The left hand opens the chord from the bottom up; the pedal keeps it ringing.
    let hand = [low, low + 7, keys[0], keys[1], keys[2], keys[1], keys[0], keys[1]];
    let order: &[usize] = match bar.role { Role::Intro | Role::Outro | Role::Break => &[0, 2, 4, 6], _ => &[0, 1, 2, 3, 4, 5, 6, 7] };
    for i in order {
        let step = *i as f32 * 2.0;
        let vel = if *i == 0 { 0.52 } else { 0.3 + 0.03 * (*i as f32 - 4.0).abs() };
        b.note(bar, Inst::Felt, step, 16.0 - step, hand[*i], vel);
    }
    if full(bar) { b.note(bar, Inst::Felt, 0.0, 16.0, low - 12, 0.4); }
    if bar.role != Role::Intro { b.hold(bar, Inst::Warm, &pad, 16.5, if full(bar) { 0.75 } else { 0.5 }); }
    if full(bar) { b.hold(bar, Inst::Strings, &pad[1..], 16.5, if bar.role == Role::Lift { 0.8 } else { 0.5 }); }
    // The tune starts early, so even a short piece has something to say.
    if bar.role == Role::Intro && bar.place < 2 && bar.next.eq(&bar.chord) { return; }
    let tune = b.tune(bar, 74);
    b.sing(bar, Inst::Felt, &tune, 0, if full(bar) { 0.66 } else { 0.5 });
    if bar.role == Role::Lift { b.sing(bar, Inst::Bell, &tune, 12, 0.5); }
}

fn acoustic(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 43);
    let keys = b.chord(bar, 0, 62, 4);
    if bar.role == Role::End {
        let mut all = vec![low];
        all.extend(&keys);
        roll(b, bar, Inst::Nylon, &all, 0.35, 0.7);
        b.note(bar, Inst::Upright, 0.0, rest(bar), low - 12, 0.75);
        b.hold(bar, Inst::Warm, &keys, rest(bar), 0.5);
        let top = b.key(0, 84);
        b.note(bar, Inst::Glocken, 2.0, 8.0, top, 0.5);
        return;
    }
    // Travis picking: the thumb keeps time while the fingers fall between.
    let fifth = b.root(&bar.chord, 43) + 7;
    for (step, key) in [(0.0, low), (4.0, fifth), (8.0, low), (12.0, fifth)] { b.note(bar, Inst::Nylon, step, 6.0, key, 0.6); }
    let fingers: &[(f32, usize)] = match (bar.role, bar.place % 2) {
        (Role::Intro | Role::Outro, _) => &[(2.0, 1), (6.0, 2), (8.0, 3), (10.0, 1), (14.0, 2)],
        (_, 0) => &[(0.0, 3), (2.0, 1), (3.0, 2), (6.0, 3), (7.0, 1), (10.0, 2), (11.0, 3), (14.0, 1)],
        _ => &[(2.0, 2), (3.0, 1), (6.0, 3), (8.0, 2), (10.0, 1), (11.0, 2), (14.0, 3), (15.0, 1)],
    };
    for (step, i) in fingers { let v = b.rng.range(0.36, 0.52); b.note(bar, Inst::Nylon, *step, 7.0, keys[*i], v); }

    let beat = full(bar) || (bar.role == Role::Build && bar.place > 1);
    if bar.role != Role::Intro && bar.role != Role::Break {
        b.note(bar, Inst::Upright, 0.0, 7.0, low - 12, 0.75);
        b.note(bar, Inst::Upright, 8.0, 5.0, if bar.place % 2 == 0 { fifth - 12 } else { low - 12 }, 0.6);
        let step = b.approach(bar, 31);
        if bar.closes || full(bar) { b.note(bar, Inst::Upright, 14.0, 2.0, step, 0.5); }
    }
    if beat {
        b.beat(bar, Inst::SoftKick, if bar.place % 2 == 0 { "8.......7.3....." } else { "8.....3.7......." }, 0.8);
        b.beat(bar, Inst::Brush, if bar.closes { "....7.......7.34" } else { "....7..2....7..." }, 0.8);
    }
    if bar.role != Role::Intro { b.beat(bar, Inst::Shaker, "6.3.8.3.6.3.8.34", if beat { 0.8 } else { 0.5 }); }
    if matches!(bar.role, Role::Break | Role::Lift) { b.hold(bar, Inst::Warm, &keys, 16.0, 0.6); }
    if bar.role != Role::Intro {
        let tune = b.tune(bar, 70);
        b.sing(bar, Inst::Steel, &tune, 0, if full(bar) { 0.72 } else { 0.55 });
        if bar.role == Role::Lift { b.sing(bar, Inst::Glocken, &tune, 12, 0.5); }
    }
}

fn lofi(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 34);
    let keys = b.chord(bar, 0, 61, 4);
    if bar.index == 0 { b.note(bar, Inst::Crackle, 0.0, 1e6, 60, 0.8); }
    if bar.role == Role::End {
        roll(b, bar, Inst::Electric, &keys, 0.5, 0.6);
        b.note(bar, Inst::RoundBass, 0.0, rest(bar) * 0.8, low, 0.7);
        b.beat(bar, Inst::SoftKick, "8", 0.8);
        let top = b.key(4, 80);
        b.note(bar, Inst::Kalimba, 3.0, 6.0, top, 0.45);
        return;
    }
    // Two lazy stabs, the second a little ahead of the third beat.
    let second = [10.0, 7.0, 10.0, 6.0][bar.place % 4];
    for (step, len, vel) in [(0.0, second - 1.0, 0.56), (second, 15.0 - second, 0.42)] {
        for (i, k) in keys.iter().enumerate() { b.note(bar, Inst::Electric, step + 0.12 * i as f32, len, *k, vel); }
    }
    let quiet = matches!(bar.role, Role::Intro | Role::Outro);
    if !quiet || bar.place > 1 {
        b.note(bar, Inst::RoundBass, 0.0, 5.0, low, 0.8);
        b.note(bar, Inst::RoundBass, 7.0, 2.5, low, 0.55);
        let step = b.approach(bar, 34);
        b.note(bar, Inst::RoundBass, 10.0, 3.5, low + 12, 0.45);
        b.note(bar, Inst::RoundBass, 14.0, 2.0, step, 0.55);
    }
    if !quiet && bar.role != Role::Break {
        b.beat(bar, Inst::SoftKick, ["9..2..6...8.....", "9......3..8..2.."][bar.place % 2], 0.9);
        b.beat(bar, Inst::Brush, if bar.closes { "....8.......8.35" } else { "....8..1....8..." }, 0.9);
        b.beat(bar, Inst::Hat, "7.4.7.42.7.4.742", 0.7);
        if bar.place % 2 == 1 { b.beat(bar, Inst::Rim, "..........5..3..", 0.7); }
    } else if bar.role == Role::Break || bar.closes {
        b.beat(bar, Inst::Hat, "6...6...6...6.33", 0.6);
        b.beat(bar, Inst::Rim, "....6.......6...", 0.7);
    }
    if full(bar) || bar.role == Role::Break || (bar.role == Role::Build && bar.place % 2 == 1) {
        let tune = b.tune(bar, 75);
        b.sing(bar, Inst::Kalimba, &tune, 0, 0.6);
    }
}

fn uplifting(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 33);
    let keys = b.chord(bar, 0, 64, 4);
    let pad = b.chord(bar, 1, 60, 4);
    if bar.role == Role::End {
        b.hold(bar, Inst::Piano, &keys, rest(bar), 0.7);
        b.hold(bar, Inst::Piano, &[low + 12, low + 24], rest(bar), 0.65);
        b.hold(bar, Inst::Pad, &pad, rest(bar) * 0.7, 0.8);
        b.note(bar, Inst::RoundBass, 0.0, rest(bar) * 0.7, low, 0.8);
        b.beat(bar, Inst::Kick, "9", 0.9);
        b.beat(bar, Inst::Crash, "7", 0.9);
        let top = b.key(0, 84);
        b.note(bar, Inst::Glocken, 0.0, 8.0, top, 0.6);
        return;
    }
    // A pushed rhythm, three against four, gives the lift its bounce.
    let stabs: &[(f32, f32)] = match bar.role {
        Role::Intro | Role::Break | Role::Outro => &[(0.0, 8.0), (8.0, 8.0)],
        _ => &[(0.0, 3.0), (3.0, 3.0), (6.0, 4.0), (10.0, 3.0), (13.0, 3.0)],
    };
    for (i, (step, len)) in stabs.iter().enumerate() {
        let vel = if i == 0 { 0.66 } else { 0.5 };
        for k in &keys { b.note(bar, Inst::Piano, *step, *len, *k, vel); }
    }
    if bar.role != Role::Intro || bar.closes {
        let top = [keys[0] + 12, keys[2], keys[1] + 12, keys[3], keys[2] + 12, keys[1], keys[3], keys[2]];
        for i in 0..8 { b.note(bar, Inst::Steel, i as f32 * 2.0, 3.0, top[i], if i % 4 == 0 { 0.62 } else { 0.42 }); }
    }
    if bar.role != Role::Intro { b.hold(bar, Inst::Pad, &pad, 16.0, if full(bar) { 0.8 } else { 0.55 }); }
    if matches!(bar.role, Role::Build | Role::Main | Role::Lift) {
        for i in 0..8 { b.note(bar, Inst::RoundBass, i as f32 * 2.0, 1.7, low, if i % 2 == 0 { 0.75 } else { 0.55 }); }
    } else if bar.role != Role::Intro { b.note(bar, Inst::RoundBass, 0.0, 15.0, low, 0.65); }
    match bar.role {
        Role::Build => {
            b.beat(bar, Inst::Kick, "8.......8.......", 0.7);
            b.beat(bar, Inst::Shaker, "5.3.7.3.5.3.7.3.", 0.7);
        }
        Role::Main | Role::Lift => {
            b.beat(bar, Inst::Kick, "9...8...9...8...", 0.85);
            b.beat(bar, Inst::Clap, "....8.......8...", 0.9);
            b.beat(bar, Inst::Shaker, "6.4.8.4.6.4.8.45", 0.8);
            if bar.role == Role::Lift { b.beat(bar, Inst::OpenHat, "..7...7...7...7.", 0.8); }
        }
        _ => {}
    }
    if bar.opens && full(bar) { b.beat(bar, Inst::Crash, "8", 0.8); }
    if bar.before_rise { b.beat(bar, Inst::Tom, "........4.5.6789", 0.8); }
    b.swell(bar, 0.8);
    if full(bar) || (bar.role == Role::Break) {
        let tune = b.tune(bar, 76);
        b.sing(bar, Inst::Glocken, &tune, if bar.role == Role::Lift { 12 } else { 0 }, 0.7);
    }
}

fn clean(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 34);
    let keys = b.chord(bar, 0, 62, 4);
    let pad = b.chord(bar, 1, 59, 3);
    if bar.role == Role::End {
        roll(b, bar, Inst::Electric, &keys, 0.3, 0.6);
        b.hold(bar, Inst::Warm, &pad, rest(bar), 0.6);
        b.note(bar, Inst::RoundBass, 0.0, rest(bar) * 0.6, low, 0.7);
        b.beat(bar, Inst::SoftKick, "8", 0.8);
        let top = b.key(0, 79);
        b.note(bar, Inst::Marimba, 0.0, 6.0, top, 0.6);
        return;
    }
    // A two-note figure that repeats while the chords change beneath it.
    let (a, c) = (keys[3], keys[1]);
    let figure = [(0.0, a), (2.0, c), (3.0, a), (6.0, c), (8.0, a), (10.0, c), (11.0, a), (14.0, keys[2])];
    for (i, (step, key)) in figure.iter().enumerate() {
        if bar.role == Role::Break && i % 2 == 1 { continue; }
        b.note(bar, Inst::Muted, *step, 2.0, *key, if i % 4 == 0 { 0.68 } else { 0.46 });
    }
    b.hold(bar, Inst::Warm, &pad, 16.0, if bar.role == Role::Intro { 0.45 } else { 0.7 });
    if bar.role != Role::Intro {
        for k in &keys { b.note(bar, Inst::Electric, 0.0, 7.0, *k, 0.42); }
        if full(bar) { for k in &keys[1..] { b.note(bar, Inst::Electric, 10.0, 4.0, *k, 0.32); } }
    }
    if matches!(bar.role, Role::Build | Role::Main | Role::Lift) {
        b.note(bar, Inst::RoundBass, 0.0, 5.0, low, 0.75);
        b.note(bar, Inst::RoundBass, 6.0, 2.0, low, 0.5);
        b.note(bar, Inst::RoundBass, 8.0, 5.0, low, 0.65);
        let step = b.approach(bar, 34);
        b.note(bar, Inst::RoundBass, 14.0, 2.0, step, 0.5);
        b.beat(bar, Inst::SoftKick, if full(bar) { "9.....4.8......." } else { "8.......7......." }, 0.85);
        b.beat(bar, Inst::Shaker, "5.3.6.3.5.3.6.3.", 0.75);
    }
    if full(bar) { b.beat(bar, Inst::Snap, if bar.closes { "....8.......8..5" } else { "....8.......8..." }, 0.8); }
    b.swell(bar, 0.7);
    if full(bar) || bar.role == Role::Break {
        let tune = b.tune(bar, 72);
        b.sing(bar, Inst::Marimba, &tune, 0, 0.62);
        if bar.role == Role::Lift { b.sing(bar, Inst::Marimba, &tune, 12, 0.35); }
    }
}

fn tension(b: &mut Band, bar: &Bar) {
    let root = b.key(0, 33);
    let keys = b.chord(bar, 0, 62, 3);
    if bar.role == Role::End {
        b.beat(bar, Inst::Boom, "9", 1.0);
        b.note(bar, Inst::Drone, 0.0, rest(bar) * 0.6, root, 0.8);
        b.hold(bar, Inst::Air, &keys, rest(bar) * 0.6, 0.6);
        let ring = b.key(3, 63);
        b.hold(bar, Inst::Felt, &[root + 12, root + 24, ring], rest(bar), 0.55);
        return;
    }
    // One held note under everything: the harmony strains against it.
    if bar.place % 2 == 0 { b.note(bar, Inst::Drone, 0.0, if bar.closes { 16.0 } else { 32.0 }, root, 0.8); }
    b.beat(bar, Inst::Clock, if full(bar) { "8.4.6.4.8.4.6.4." } else { "8...5...8...5..." }, 0.85);
    b.hold(bar, Inst::Air, &keys, 17.0, 0.7);
    if bar.opens { b.beat(bar, Inst::Boom, "8", if bar.role == Role::Intro { 0.6 } else { 1.0 }); }
    if matches!(bar.role, Role::Build | Role::Main | Role::Lift) {
        // The low strings circle the root; the accents shift against the clock.
        let base = b.root(&bar.chord, 41);
        let third = if bar.chord.eq(&ch(0, MIN)) { 3 } else { 7 };
        let line = [0, 0, third, 0, 0, 12, 0, third, 0, 0, third, 0, 12, 0, 10, third];
        let every = if bar.role == Role::Build { 2 } else { 1 };
        for i in (0..16).step_by(every) {
            let vel = [0.7, 0.36, 0.42, 0.6, 0.36, 0.42, 0.62, 0.36][i % 8];
            b.note(bar, Inst::Spiccato, i as f32, 1.0, base + line[i], vel * if bar.role == Role::Lift { 1.2 } else { 1.0 });
        }
    }
    if full(bar) {
        b.beat(bar, Inst::Taiko, if bar.closes { "9.....6...7.6789" } else { "9.....6...7....." }, 0.9);
        // A high note a semitone from comfort, swelling through the section.
        let high = b.key(if bar.place % 2 == 0 { 7 } else { 8 }, 76);
        b.note(bar, Inst::Strings, 0.0, 16.0, high, if bar.role == Role::Lift { 0.75 } else { 0.45 });
    } else {
        let tune = b.tune(bar, 68);
        for (step, len, key) in tune.into_iter().take(2) { b.note(bar, Inst::Felt, step, len, key, 0.42); }
    }
    b.swell(bar, 0.9);
}

fn epic(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 31);
    let keys = b.chord(bar, 0, 62, 4);
    let horns = b.chord(bar, 1, 54, 3);
    if bar.role == Role::End {
        b.hold(bar, Inst::Strings, &keys, rest(bar) * 0.65, 0.9);
        b.hold(bar, Inst::Brass, &horns, rest(bar) * 0.55, 0.85);
        b.note(bar, Inst::Drone, 0.0, rest(bar) * 0.6, low, 0.8);
        b.beat(bar, Inst::Boom, "9", 1.0);
        b.beat(bar, Inst::Taiko, "9", 1.0);
        b.beat(bar, Inst::Crash, "8", 1.0);
        return;
    }
    if bar.place == 0 || bar.role != Role::Intro { b.note(bar, Inst::Drone, 0.0, 16.0, low, 0.65); }
    match bar.role {
        Role::Intro | Role::Outro | Role::Break => b.hold(bar, Inst::Warm, &keys, 16.5, 0.8),
        _ => b.hold(bar, Inst::Strings, &keys, 16.5, if bar.role == Role::Lift { 0.85 } else { 0.62 }),
    }
    // Restless short strings drive the slow beat.
    if bar.role != Role::Outro {
        let r = b.root(&bar.chord, 50);
        let run = [r, r + 7, r + 12, r + 7];
        let every = if matches!(bar.role, Role::Intro | Role::Break) { 2 } else { 1 };
        for i in (0..16).step_by(every) { b.note(bar, Inst::Spiccato, i as f32, 1.0, run[(i / every) % 4], if i % 4 == 0 { 0.7 } else { 0.4 }); }
    }
    if full(bar) {
        for (step, len) in [(0.0, 10.0), (12.0, 4.0)] { for k in &horns { b.note(bar, Inst::Brass, step, len, *k, 0.7); } }
        b.beat(bar, Inst::Taiko, if bar.closes { "9..6..8.9.678899" } else { "9..6..8...8.6..." }, 0.95);
        b.beat(bar, Inst::Tom, "....7.......7.4.", 0.8);
        if bar.opens { b.beat(bar, Inst::Crash, "8", 0.9); b.beat(bar, Inst::Boom, "9", 0.9); }
    } else if bar.role == Role::Build {
        b.beat(bar, Inst::Taiko, ["8.......6.......", "8.......6...5.6."][usize::from(bar.closes)], 0.8);
    }
    b.swell(bar, 0.9);
    if bar.role != Role::Intro {
        let tune = b.tune(bar, 69);
        b.sing(bar, Inst::Strings, &tune, 0, if full(bar) { 1.0 } else { 0.7 });
        if bar.role == Role::Lift { b.sing(bar, Inst::Brass, &tune, -12, 0.85); }
    }
}

fn playful(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 43);
    let keys = b.chord(bar, 0, 64, 3);
    if bar.role == Role::End {
        // Three dry steps home, then one bright chord.
        let home = b.key(0, 45);
        for (step, key) in [(0.0, home + 7), (2.0, home + 2), (4.0, home)] { b.note(bar, Inst::Upright, step, 1.6, key, 0.7); }
        for k in &keys { b.note(bar, Inst::Pizzicato, 4.0, 4.0, *k, 0.75); b.note(bar, Inst::Marimba, 4.0, 4.0, *k + 12, 0.55); }
        let top = b.key(0, 88);
        b.note(bar, Inst::Glocken, 4.0, 8.0, top, 0.6);
        b.beat(bar, Inst::Wood, "....7", 0.8);
        return;
    }
    let fifth = b.root(&bar.chord, 38) + 7;
    b.note(bar, Inst::Upright, 0.0, 2.2, low, 0.75);
    b.note(bar, Inst::Upright, 8.0, 2.2, if fifth > 50 { fifth - 12 } else { fifth }, 0.65);
    if bar.closes { let step = b.approach(bar, 43); b.note(bar, Inst::Upright, 12.0, 1.6, step, 0.55); }
    for step in if bar.role == Role::Intro { &[4.0, 12.0][..] } else { &[4.0, 6.0, 12.0, 14.0] } {
        let vel = if *step == 4.0 || *step == 12.0 { 0.6 } else { 0.38 };
        for k in &keys { b.note(bar, Inst::Pizzicato, *step, 1.5, *k, vel); }
    }
    if bar.role != Role::Intro {
        b.beat(bar, Inst::Snap, "....7.......7...", 0.8);
        b.beat(bar, Inst::Shaker, "5.3.5.3.5.3.5.33", 0.7);
    }
    if full(bar) { b.beat(bar, Inst::Wood, ["7..5..6.........", "......5..5..7..."][bar.place % 2], 0.6); }
    if bar.role == Role::Intro && !bar.closes { return; }
    let tune = b.tune(bar, 74);
    // Two characters take turns, and play together at the high point.
    let reed = (bar.place / 2 + bar.pass) % 2 == 1 || bar.role == Role::Break;
    if reed || bar.role == Role::Lift { b.sing(bar, Inst::Reed, &tune, 0, 0.7); }
    if !reed || bar.role == Role::Lift { b.sing(bar, Inst::Marimba, &tune, 0, 0.75); }
    if bar.role == Role::Lift && bar.closes { let top = b.key(7, 86); b.note(bar, Inst::Glocken, 12.0, 4.0, top, 0.5); }
}

fn ambient(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 36);
    let keys = b.chord(bar, 0, 60, 4);
    let end = bar.role == Role::End;
    let len = if end { rest(bar) * 0.5 } else { 17.0 };
    b.hold(bar, Inst::Air, &keys, len, if full(bar) { 0.8 } else { 0.6 });
    if full(bar) || end { let high = b.chord(bar, 1, 71, 3); b.hold(bar, Inst::Warm, &high, len, 0.5); }
    if bar.place % 2 == 0 || end { b.note(bar, Inst::Drone, 0.0, if end { len } else { 28.0 }, low, 0.7); }
    // Bells fall where chance puts them, always on notes that fit.
    let count = if end { 2 } else if full(bar) { 3 } else { 2 };
    for i in 0..count {
        let key = keys[b.rng.below(keys.len())] + *b.rng.pick(&[12, 12, 24]);
        let step = (i as f32 + b.rng.unit()) * (14.0 / count as f32);
        let pan = b.rng.range(-0.6, 0.6);
        let vel = b.rng.range(0.3, 0.6);
        b.shaped(bar, Inst::Bell, step.floor(), 8.0, key.min(88) as f32, vel, 1.0, pan);
    }
    if bar.role != Role::Intro && !end {
        let tune = b.tune(bar, 67);
        b.sing(bar, Inst::Felt, &tune, 0, 0.42);
    }
}

fn electronic(b: &mut Band, bar: &Bar) {
    let low = b.bass(&bar.chord, 33);
    let keys = b.chord(bar, 0, 62, 4);
    if bar.role == Role::End {
        b.beat(bar, Inst::Kick, "9", 1.0);
        b.beat(bar, Inst::Boom, "8", 0.9);
        b.beat(bar, Inst::Crash, "7", 0.9);
        b.hold(bar, Inst::Pad, &keys, rest(bar) * 0.6, 0.85);
        b.note(bar, Inst::SawBass, 0.0, 6.0, low, 0.7);
        b.note(bar, Inst::Sequence, 0.0, 2.0, keys[3] + 12, 0.7);
        return;
    }
    let drums = matches!(bar.role, Role::Main | Role::Lift);
    // The sequence opens up as the piece fills out.
    let open = match bar.role { Role::Intro => 0.55 + 0.12 * bar.place as f32, Role::Build => 0.8 + 0.12 * bar.place as f32, Role::Lift => 1.6, Role::Main => 1.25, _ => 0.7 };
    let order = [0, 2, 3, 1, 2, 3, 1, 3];
    for i in 0..16usize {
        let key = keys[order[(i * 3 / 2) % 8]] + if i % 8 == 6 { 12 } else { 0 };
        let vel = if i % 4 == 0 { 0.72 } else if i % 2 == 0 { 0.52 } else { 0.4 };
        b.shaped(bar, Inst::Sequence, i as f32, 1.0, key as f32, vel, open, 0.0);
    }
    if bar.role != Role::Intro { b.hold(bar, Inst::Pad, &keys, 16.0, if drums { 0.75 } else { 0.6 }); }
    if drums || bar.role == Role::Build {
        // Notes between the kicks, so both are heard.
        for i in 0..16 { if i % 4 != 0 { b.note(bar, Inst::SawBass, i as f32, 0.9, if i % 8 == 7 { low + 12 } else { low }, if i % 4 == 2 { 0.8 } else { 0.55 }); } }
    }
    if drums {
        b.beat(bar, Inst::Kick, if bar.closes { "9...9...9...9.7." } else { "9...9...9...9..." }, 0.95);
        b.beat(bar, Inst::Clap, "....8.......8...", 0.9);
        b.beat(bar, Inst::Hat, "7.45.7.47.45.7.4", 0.75);
        b.beat(bar, Inst::OpenHat, "..7...7...7...7.", 0.8);
    } else if bar.role == Role::Build || bar.role == Role::Outro {
        b.beat(bar, Inst::Kick, "9...9...9...9...", 0.8);
        b.beat(bar, Inst::Hat, "..6...6...6...6.", 0.7);
    }
    if bar.opens && drums { b.beat(bar, Inst::Crash, "8", 0.9); b.beat(bar, Inst::Boom, "8", 0.8); }
    if bar.before_rise { b.beat(bar, Inst::Snare, "4...4...4.5.6789", 0.8); }
    b.swell(bar, 0.9);
    if bar.role == Role::Lift || bar.role == Role::Break || (bar.role == Role::Main && bar.pass % 2 == 1) {
        let tune = b.tune(bar, 74);
        b.sing(bar, Inst::Lead, &tune, 0, 0.7);
    }
}
