//! `cargo test -p arcx-av --release --test media -- --ignored --nocapture --test-threads 1`

use crate::Dir;
use arcx_av::*;
use std::time::Instant;

#[test]
#[ignore = "a measurement, not a check"]
fn full_hd_and_a_long_mix() {
    let dir = Dir::new("bench");
    let clip = dir.make("in.mp4", "-f lavfi -i testsrc2=s=1920x1080:r=30:d=10 -f lavfi -i anoisesrc=c=pink:a=0.4:r=48000:d=10 -c:v libx264 -preset veryfast -pix_fmt yuv420p");
    let t = Instant::now();
    let mut r = Reader::open(&clip, &ReadOptions { fps: 30.0, width: 1920, height: 1080, ..Default::default() }).unwrap();
    let mut rgba = vec![0; 1920 * 1080 * 4];
    let mut frames = Vec::new();
    let mut n = 0;
    while r.next(&mut rgba).unwrap() {
        n += 1;
        if n % 30 == 0 { let mut y = Vec::new(); rgba_to_yuv420(&rgba, 1920, 1080, &mut y); frames.push(y); }
    }
    println!("reading 1080p: {:.0} frames/s", n as f64 / t.elapsed().as_secs_f64());
    for (format, preset) in [(Format::Mp4, Preset::Draft), (Format::Mp4, Preset::Standard), (Format::Mp4, Preset::High), (Format::Webm, Preset::Draft), (Format::Webm, Preset::Standard)] {
        for (what, still) in [("changing", false), ("repeated", true)] {
            let t = Instant::now();
            let path = dir.file("out");
            let mut e = Encoder::start(&EncodeOptions { path, width: 1920, height: 1080, fps: 30.0, format, preset, audio: None, threads: 0, hardware: false }).unwrap();
            for i in 0..150 { if still && i > 0 { e.repeat().unwrap() } else { e.write(&frames[i % frames.len()]).unwrap() } }
            e.finish().unwrap();
            println!("{format:?} {preset:?}, {what} frames: {:.0} frames/s", 150.0 / t.elapsed().as_secs_f64());
        }
    }
    dir.make("long.mp3", "-f lavfi -i anoisesrc=c=pink:a=0.4:r=44100:d=600 -ac 2");
    let clip = |kind: &str, more: &str| format!(r#"{{"type":"audio","src":"long.mp3","start":0,"duration":600{more}}}"#).replace("KIND", kind);
    let p = arcx_core::project::Project::parse(&format!(r#"{{"arcx":1,"width":64,"height":64,"tracks":[{{"name":"Voice","clips":[{}]}},{{"clips":[{}]}}]}}"#,
        clip("", ""), clip("", r#","duck":true,"volume":0.4,"fadeIn":2"#))).unwrap();
    let t = Instant::now();
    mix(&p, dir.path(), &dir.file("m.wav"), None).unwrap();
    println!("mixing two 10-minute tracks with ducking: {:.1} s", t.elapsed().as_secs_f64());
    for (name, f) in [("peaks", (|p| { peaks(p, 50).unwrap(); }) as fn(&std::path::Path)), ("silences", |p| { silences(p, -35.0, 0.5).unwrap(); }), ("beats", |p| { beats(p).unwrap(); })] {
        let t = Instant::now();
        f(&dir.file("long.mp3"));
        println!("{name} of 10 minutes: {:.1} s", t.elapsed().as_secs_f64());
    }
}
