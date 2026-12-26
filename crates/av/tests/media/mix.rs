use crate::{decode, Dir};
use arcx_core::project::Project;
use serde_json::{json, Value};
use std::path::Path;

const RATE: f64 = 48_000.0;

fn project(tracks: Value) -> Project {
    Project::parse(&json!({"arcx": 1, "width": 64, "height": 64, "tracks": tracks}).to_string()).unwrap()
}

/// Mixes and returns the samples of both channels.
fn mixed(dir: &Dir, p: &Project, range: Option<(f64, f64)>) -> Vec<[f32; 2]> {
    let out = dir.file("mix.wav");
    arcx_av::mix(p, dir.path(), &out, range).unwrap();
    samples(&out)
}

fn samples(file: &Path) -> Vec<[f32; 2]> {
    decode(file, "-f f32le -ac 2 -ar 48000").chunks_exact(8)
        .map(|b| [f32::from_le_bytes(b[..4].try_into().unwrap()), f32::from_le_bytes(b[4..].try_into().unwrap())]).collect()
}

fn rms(s: &[[f32; 2]], from: f64, to: f64) -> f32 {
    let s = &s[(from * RATE) as usize..(to * RATE) as usize];
    (s.iter().map(|f| f[0] * f[0]).sum::<f32>() / s.len() as f32).sqrt()
}

/// First sample louder than a fifth of the loudest.
fn first_sound(s: &[[f32; 2]]) -> usize {
    let top = s.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
    s.iter().position(|f| f[0].abs() > top / 5.0).unwrap()
}

/// How often the wave crosses zero per second, halved: its frequency.
fn pitch(s: &[[f32; 2]], from: f64, to: f64) -> f64 {
    let s = &s[(from * RATE) as usize..(to * RATE) as usize];
    s.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count() as f64 / (to - from)
}

fn loudness(file: &Path) -> (f64, f64) {
    let out = std::process::Command::new(arcx_av::ffmpeg().unwrap()).args(["-hide_banner", "-nostdin", "-i"]).arg(file).args(["-af", "ebur128=peak=true:framelog=verbose", "-f", "null", "-"]).output().unwrap();
    let log = String::from_utf8_lossy(&out.stderr).into_owned();
    let value = |key: &str| log.lines().rev().find_map(|l| l.trim().strip_prefix(key)?.split_whitespace().next()?.parse().ok()).unwrap_or(-99.0);
    (value("I:"), value("Peak:"))
}

/// One second of a square-edged tone, so its start is a single exact sample.
fn beep(dir: &Dir, name: &str, more: &str) { dir.make(name, &format!("-f lavfi -i aevalsrc='0.4*cos(2*PI*500*t)':s=48000:d=1 {more}")); }

#[test]
fn no_sound_is_silence_of_the_right_length() {
    let dir = Dir::new("silent");
    let p = project(json!([{"clips": [{"type": "shape", "duration": 1.2345}]}]));
    let s = mixed(&dir, &p, None);
    assert_eq!(s.len(), (1.2345 * RATE) as usize);
    assert!(s.iter().all(|f| *f == [0.0, 0.0]));
    assert_eq!(mixed(&dir, &p, Some((0.5, 0.75))).len(), 12_000);
    assert_eq!(dir.names(), ["mix.wav"], "no work files are left");
}

#[test]
fn clips_start_on_the_exact_sample() {
    let dir = Dir::new("start");
    beep(&dir, "-b.wav", "");
    beep(&dir, "b.m4a", "-b:a 256k");
    beep(&dir, "44.flac", "-ar 44100");
    for (src, slack) in [("-b.wav", 0), ("44.flac", 3), ("b.m4a", 40)] {
        let p = project(json!([{"clips": [{"type": "audio", "src": src, "start": 0.7531, "duration": 0.5}]}, {"clips": [{"type": "shape", "duration": 2}]}]));
        let s = mixed(&dir, &p, None);
        assert_eq!(s.len(), 96_000);
        let at = first_sound(&s) as i64;
        assert!((at - 36_149).abs() <= slack, "{src} starts at {at}");
        assert!(rms(&s, 1.26, 2.0) < 1e-4, "it stops after half a second");
        assert!((s[40_000][0] - s[40_000][1]).abs() < 1e-3 , "mono plays from both sides");
        // The same moment, seen through a window that opens inside the clip.
        let part = mixed(&dir, &p, Some((0.7, 1.0)));
        assert_eq!(part.len(), 14_400);
        assert!((first_sound(&part) as i64 - 2549).abs() <= slack);
    }
}

#[test]
fn trim_mute_hide_and_clips_without_sound() {
    let dir = Dir::new("trim");
    dir.make("steps.wav", "-f lavfi -i aevalsrc='0.3*sin(2*PI*(300+300*floor(t))*t)':s=48000:d=3");
    dir.make("mute.mp4", "-f lavfi -i color=red:s=64x64:d=1 -pix_fmt yuv420p");
    dir.make("film.mp4", "-f lavfi -i color=red:s=64x64:d=1 -f lavfi -i sine=1200:d=1 -pix_fmt yuv420p");
    let p = project(json!([
        {"clips": [{"type": "audio", "src": "steps.wav", "trim": 1, "duration": 1}, {"type": "audio", "src": "steps.wav", "start": 2, "duration": 1, "hidden": true}]},
        {"clips": [{"type": "video", "src": "mute.mp4", "start": 0, "duration": 1}, {"type": "video", "src": "film.mp4", "start": 1, "duration": 1}]},
        {"muted": true, "clips": [{"type": "audio", "src": "gone.wav", "duration": 3}]}]));
    let s = mixed(&dir, &p, None);
    assert!((pitch(&s, 0.1, 0.9) - 600.0).abs() < 3.0, "the second step: {}", pitch(&s, 0.1, 0.9));
    assert!((pitch(&s, 1.1, 1.9) - 1200.0).abs() < 3.0);
    assert!(rms(&s, 2.05, 3.0) < 1e-4, "hidden and muted clips are not heard");
}

#[test]
fn missing_files_are_named() {
    let dir = Dir::new("missing");
    let p = project(json!([{"clips": [{"id": "intro", "type": "audio", "src": "gone.wav", "duration": 1}]}]));
    let e = arcx_av::mix(&p, dir.path(), &dir.file("x.wav"), None).unwrap_err();
    assert!(e.contains("intro") && e.contains("gone.wav"), "{e}");
    assert!(dir.names().is_empty());
}

#[test]
fn speed_keeps_the_pitch() {
    let dir = Dir::new("tempo");
    dir.make("a.wav", "-f lavfi -i aevalsrc='if(lt(t,6),0.3*sin(2*PI*440*t),0)':s=48000:d=12");
    for speed in [0.1, 0.5, 1.5, 4.0, 16.0] {
        let sounding = (6.0 / speed as f64).min(3.0);
        let p = project(json!([{"clips": [{"type": "audio", "src": "a.wav", "duration": 3, "speed": speed}]}]));
        let s = mixed(&dir, &p, None);
        assert_eq!(s.len(), 144_000);
        let hz = pitch(&s, sounding * 0.1, sounding * 0.9);
        assert!((hz - 440.0).abs() < 12.0, "{speed}x gives {hz} Hz");
        assert!(rms(&s, sounding * 0.5, sounding * 0.95) > 0.05, "{speed}x sounds to the end");
        if sounding < 2.9 { assert!(rms(&s, sounding + 0.03, 3.0) < 0.01, "{speed}x ends on time"); }
    }
}

/// Gains are relative, since the finished mix is always brought to -14 LUFS.
#[test]
fn volume_keys_and_fades_follow_their_curves() {
    let dir = Dir::new("volume");
    dir.make("a.wav", "-f lavfi -i aevalsrc='0.2*sin(2*PI*1000*t)':s=48000:d=4");
    let p = project(json!([{"clips": [{"type": "audio", "src": "a.wav", "duration": 4, "volume": 0.3, "keys": {"volume": [
        {"t": 0, "v": 1}, {"t": 1, "v": 1}, {"t": 2, "v": 0.5, "ease": "linear"}, {"t": 3, "v": 0.5}, {"t": 3.5, "v": 0, "ease": "hold"}]}}]}]));
    let s = mixed(&dir, &p, None);
    let full = rms(&s, 0.2, 0.8);
    let near = |a: f64, b: f64, want: f32| { let r = rms(&s, a, b) / full; assert!((r - want).abs() < 0.01, "{a}..{b} is {r}, not {want}"); };
    near(1.24, 1.26, 0.875);
    near(1.49, 1.51, 0.75);
    near(2.2, 2.8, 0.5);
    near(3.4, 3.495, 0.5);
    near(3.505, 4.0, 0.0);
    // A range that opens halfway down the slope continues the same curve.
    let part = mixed(&dir, &p, Some((1.5, 3.0)));
    assert!((rms(&part, 0.0, 0.02) / rms(&part, 0.7, 1.4) - 1.49).abs() < 0.03);

    let p = project(json!([{"clips": [{"type": "audio", "src": "a.wav", "duration": 3, "fadeIn": 1, "fadeOut": 0.5}]}]));
    let s = mixed(&dir, &p, None);
    let full = rms(&s, 1.1, 2.4);
    assert!(rms(&s, 0.0, 0.01) / full < 0.02);
    assert!((rms(&s, 0.49, 0.51) / full - 0.707).abs() < 0.02);
    assert!((rms(&s, 2.74, 2.76) / full - 0.707).abs() < 0.02);
    assert!(rms(&s, 2.99, 3.0) / full < 0.05);
}

#[test]
fn loops_repeat_from_the_trim_point_without_a_gap() {
    let dir = Dir::new("looped");
    // A loud mark, then 0.25 s of tone made of whole waves.
    dir.make("a.wav", "-f lavfi -i aevalsrc='if(lt(t,0.1),0.9,0.3*sin(2*PI*400*(t-0.1)))':s=48000:d=0.35");
    let clip = json!({"type": "audio", "src": "a.wav", "duration": 1.1, "trim": 0.1, "loop": true});
    let s = mixed(&dir, &project(json!([{"clips": [clip]}])), None);
    assert_eq!(s.len(), 52_800);
    let top = s[1000..50_000].iter().map(|f| f[0].abs()).fold(0.0, f32::max);
    for i in 1000..40_000 { assert!((s[i][0] - s[i + 12_000][0]).abs() < top * 0.01, "sample {i}"); }
    let steepest = s[1000..50_000].windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    assert!(steepest < top * 0.06, "no click at the seam: {steepest} of {top}");
    // A window that opens on the third round.
    let part = mixed(&dir, &project(json!([{"clips": [clip]}])), Some((0.6, 1.1)));
    assert!((pitch(&part, 0.05, 0.45) - 400.0).abs() < 3.0);
}

#[test]
fn music_dips_under_speech_only() {
    let dir = Dir::new("duck");
    dir.make("music.wav", "-f lavfi -i sine=300:d=6:r=48000");
    // Speech is stood in for by a soft high tone between 2 and 4 seconds.
    dir.make("voice.wav", "-f lavfi -i aevalsrc='0.05*sin(2*PI*3000*t)':s=48000:d=2");
    let level = |name: &str| {
        let p = project(json!([
            {"name": name, "clips": [{"type": "audio", "src": "voice.wav", "start": 2, "duration": 2}]},
            {"name": "Music", "clips": [{"type": "audio", "src": "music.wav", "duration": 6, "duck": true}]}]));
        let s = mixed(&dir, &p, None);
        // The strength of the 300 Hz music alone, by correlating with it.
        move |from: f64, to: f64| {
            let (a, b) = ((from * RATE) as usize, (to * RATE) as usize);
            let (mut x, mut y) = (0.0, 0.0);
            for (i, f) in s[a..b].iter().enumerate() {
                let w = i as f64 / RATE * 300.0 * std::f64::consts::TAU;
                x += f[0] as f64 * w.sin();
                y += f[0] as f64 * w.cos();
            }
            2.0 * (x * x + y * y).sqrt() / (b - a) as f64
        }
    };
    let voice = level("voice");
    let dip = 20.0 * (voice(2.5, 3.9) / voice(0.5, 1.5)).log10();
    assert!((-15.0..=-7.0).contains(&dip), "music drops by {dip:.1} dB");
    assert!(voice(2.0, 2.1) / voice(0.5, 1.5) < 0.45, "already down at the first word");
    assert!(voice(5.6, 6.0) / voice(0.5, 1.5) > 0.9, "and back up afterwards");
    let effects = level("Effects");
    assert!((effects(2.5, 3.9) / effects(0.5, 1.5) - 1.0).abs() < 0.05, "other sounds do not push it down");
}

#[test]
fn loudness_target_ceiling_and_near_silence() {
    let dir = Dir::new("loud");
    let one = |src: &str, d: f64| project(json!([{"clips": [{"type": "audio", "src": src, "duration": d}]}]));
    let out = dir.file("out.wav");
    dir.make("quiet.wav", "-f lavfi -i anoisesrc=d=4:c=pink:a=0.1:r=48000");
    dir.make("hot.wav", "-f lavfi -i anoisesrc=d=4:c=white:a=1:r=48000");
    // Bursts far above the rest: this cannot reach -14 without limiting.
    dir.make("peaky.wav", "-f lavfi -i aevalsrc='(0.05+0.75*lt(mod(t,0.5),0.004))*sin(2*PI*700*t)':s=48000:d=4");
    for src in ["quiet.wav", "hot.wav"] {
        arcx_av::mix(&one(src, 4.0), dir.path(), &out, None).unwrap();
        let (lufs, peak) = loudness(&out);
        assert!((lufs + 14.0).abs() < 0.6 && peak <= -1.3, "{src}: {lufs} LUFS, {peak} dBTP");
    }
    arcx_av::mix(&one("peaky.wav", 4.0), dir.path(), &out, None).unwrap();
    let (lufs, peak) = loudness(&out);
    assert!(peak <= -1.3 && lufs > -24.0, "{lufs} LUFS, {peak} dBTP");
    // Room noise at -70 dB stays where it is.
    dir.make("hiss.wav", "-f lavfi -i anoisesrc=d=2:a=0.0006:r=48000 -c:a pcm_f32le");
    let s = mixed(&dir, &one("hiss.wav", 2.0), None);
    assert!(rms(&s, 0.1, 1.9) < 0.001);
}

#[test]
fn one_gain_for_the_whole_project() {
    let dir = Dir::new("steady");
    dir.make("a.wav", "-f lavfi -i aevalsrc='0.2*sin(2*PI*500*t)*if(lt(t,2),1,0.1)':s=48000:d=4");
    let s = mixed(&dir, &project(json!([{"clips": [{"type": "audio", "src": "a.wav", "duration": 4}]}])), None);
    let ratio = rms(&s, 2.2, 3.8) / rms(&s, 0.2, 1.8);
    assert!((ratio - 0.1).abs() < 0.002, "the soft half is not pumped up: {ratio}");
}

#[test]
fn many_clips_are_mixed_in_stages() {
    let dir = Dir::new("many");
    dir.make("tick.wav", "-f lavfi -i aevalsrc='0.5*cos(2*PI*1000*t)':s=48000:d=0.02");
    let clips: Vec<Value> = (0..60).map(|i| json!({"type": "audio", "src": "tick.wav", "start": i as f64 * 0.05, "duration": 0.02})).collect();
    let s = mixed(&dir, &project(json!([{"clips": clips}])), None);
    assert_eq!(s.len(), (2.97 * RATE) as usize);
    let top = s.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
    for i in 0..60 {
        let at = i * 2400;
        assert!(s[at][0] > top * 0.9, "tick {i}");
        if at > 0 { assert!(s[at - 1][0].abs() < 1e-3, "tick {i} is not early"); }
    }
}
