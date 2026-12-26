use crate::Dir;
use arcx_av::{check, Expect, Finding, Severity};
use std::path::Path;

fn expect(duration: f64) -> Expect { Expect { width: 128, height: 72, fps: 25.0, duration, audio: true } }

fn names(path: &Path, e: &Expect) -> Vec<String> { check(path, e).unwrap().into_iter().map(|f| f.check).collect() }

fn one<'a>(all: &'a [Finding], name: &str) -> &'a Finding { all.iter().find(|f| f.check == name).unwrap_or_else(|| panic!("no {name} in {all:?}")) }

/// Pink noise at about -14 LUFS.
const GOOD: &str = "-f lavfi -i anoisesrc=c=pink:r=48000:a=0.7:d=6,loudnorm=I=-14:TP=-2,aresample=48000 -ac 2";

#[test]
fn a_good_file_passes() {
    let dir = Dir::new("good");
    let file = dir.make("g.mp4", &format!("-f lavfi -i testsrc=s=128x72:r=25:d=6 {GOOD} -pix_fmt yuv420p -shortest"));
    assert_eq!(check(&file, &expect(6.0)).unwrap(), []);
}

#[test]
fn wrong_shape_and_missing_sound() {
    let dir = Dir::new("shape");
    let file = dir.make("s.mp4", "-f lavfi -i testsrc=s=64x64:r=30:d=1 -pix_fmt yuv420p");
    let all = check(&file, &expect(2.0)).unwrap();
    for name in ["size", "fps", "length", "audio"] { assert_eq!(one(&all, name).severity, Severity::Error); }
    assert!(one(&all, "size").text.contains("64x64") && one(&all, "size").text.contains("128x72"));
    let fine = Expect { width: 64, height: 64, fps: 30.0, duration: 1.0, audio: false };
    assert!(names(&file, &fine).is_empty());
}

#[test]
fn black_frozen_and_silent_parts_have_times() {
    let dir = Dir::new("parts");
    // Moving 0-2, black 2-3.5, still 3.5-8; sound only for the first 3 s.
    let file = dir.make("p.mp4", "-f lavfi -i testsrc=s=128x72:r=25:d=2 -f lavfi -i color=black:s=128x72:r=25:d=1.5 -f lavfi -i color=teal:s=128x72:r=25:d=4.5 \
        -f lavfi -i anoisesrc=c=pink:r=48000:a=0.5:d=3,apad=whole_dur=8 -filter_complex [0][1][2]concat=n=3 -map 3:a -pix_fmt yuv420p");
    let all = check(&file, &expect(8.0)).unwrap();
    let range = |name: &str| { let f = one(&all, name); (f.start.unwrap(), f.end.unwrap()) };
    let close = |name: &str, a: f64, b: f64| { let r = range(name); assert!((r.0 - a).abs() < 0.12 && (r.1 - b).abs() < 0.12, "{name} {r:?}"); };
    close("black", 2.0, 3.5);
    close("frozen", 3.5, 8.0);
    close("silence", 3.0, 8.0);
    assert_eq!(one(&all, "black").severity, Severity::Warning);
    assert!(all.iter().all(|f| !f.text.is_empty() && !f.fix.is_empty()));
}

#[test]
fn all_black_and_all_silent() {
    let dir = Dir::new("nothing");
    let file = dir.make("n.mp4", "-f lavfi -i color=black:s=128x72:r=25:d=2 -f lavfi -i anullsrc=r=48000:d=2 -pix_fmt yuv420p");
    let all = check(&file, &expect(2.0)).unwrap();
    assert_eq!((one(&all, "black").severity, one(&all, "silence").severity), (Severity::Error, Severity::Warning));
    assert!(!names(&file, &Expect { audio: false, ..expect(2.0) }).contains(&"silence".into()));
}

#[test]
fn clipping_and_loudness() {
    let dir = Dir::new("levels");
    let film = "-f lavfi -i testsrc=s=128x72:r=25:d=3";
    let loud = dir.make("loud.mov", &format!("{film} -f lavfi -i aevalsrc='clip(3*sin(2*PI*200*t)*between(t,1,1.5)+0.5*sin(2*PI*300*t),-1,1)':s=48000:d=3 -c:a pcm_s16le -pix_fmt yuv420p"));
    let all = check(&loud, &expect(3.0)).unwrap();
    let c = one(&all, "clipping");
    assert!((c.start.unwrap() - 1.0).abs() < 0.05 && (c.end.unwrap() - 1.5).abs() < 0.05, "{c:?}");
    assert!(one(&all, "loudness").text.contains("loud"));
    let soft = dir.make("soft.mov", &format!("{film} -f lavfi -i aevalsrc='0.01*sin(2*PI*300*t)':s=48000:d=3 -c:a pcm_s16le -pix_fmt yuv420p"));
    assert_eq!(names(&soft, &expect(3.0)), ["loudness"]);
}
