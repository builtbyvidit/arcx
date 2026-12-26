use crate::{counter, Dir};
use arcx_av::{frame_at, probe, Kind, ReadOptions, Reader};
use std::path::Path;

fn options(start: f64) -> ReadOptions { ReadOptions { start, fps: 25.0, width: 64, height: 64, ..Default::default() } }

/// Which frame of `counter` a picture shows.
fn number(frame: &[u8]) -> i32 {
    // Green depends least on colour, which the encoder may round by one step.
    let grey = frame[(32 * 64 + 32) * 4 + 1] as f64;
    (grey * 219.0 / 255.0 / 7.0).round() as i32
}

fn numbers(file: &Path, o: &ReadOptions, count: usize) -> (Vec<i32>, Vec<bool>) {
    let mut r = Reader::open(file, o).unwrap();
    let mut buf = vec![0; 64 * 64 * 4];
    (0..count).map(|_| { let fresh = r.next(&mut buf).unwrap(); (number(&buf), fresh) }).unzip()
}

#[test]
fn starts_exactly_and_holds_the_last_frame() {
    let dir = Dir::new("read");
    let clip = counter(&dir, "-counter film.mp4", 1.0);
    let (got, fresh) = numbers(&clip, &options(0.0), 28);
    assert_eq!(got[..25], (0..25).collect::<Vec<_>>());
    assert_eq!(got[25..], [24, 24, 24]);
    assert_eq!(fresh.iter().filter(|f| **f).count(), 25, "false once only the held frame is left");
    // In the middle of a group of pictures, and between two frames.
    assert_eq!(numbers(&clip, &options(0.6), 4).0, [15, 16, 17, 18]);
    assert_eq!(numbers(&clip, &options(0.61), 3).0, [15, 16, 17]);
    // Past the end there is still a picture.
    assert_eq!(numbers(&clip, &options(7.0), 2), (vec![24, 24], vec![false, false]));
}

#[test]
fn speed_and_rate() {
    let dir = Dir::new("speed");
    let clip = counter(&dir, "c.mp4", 1.0);
    assert_eq!(numbers(&clip, &ReadOptions { speed: 2.0, ..options(0.2) }, 5).0, [5, 7, 9, 11, 13]);
    assert_eq!(numbers(&clip, &ReadOptions { speed: 0.5, ..options(0.0) }, 6).0, [0, 0, 1, 1, 2, 2], "half speed shows each frame twice");
    assert_eq!(numbers(&clip, &ReadOptions { fps: 12.5, ..options(0.0) }, 4).0, [0, 2, 4, 6]);
}

#[test]
fn loops_back_to_the_trim_point() {
    let dir = Dir::new("loop");
    let clip = counter(&dir, "c.mp4", 0.6);
    let o = ReadOptions { looped: true, loop_from: 0.2, ..options(0.4) };
    let (got, fresh) = numbers(&clip, &o, 26);
    assert_eq!(got, [10, 11, 12, 13, 14, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 5]);
    assert!(fresh.iter().all(|f| *f));
    // Starting on a later round lands in the same place as playing up to it.
    assert_eq!(numbers(&clip, &ReadOptions { start: 0.4 + 0.4 * 3.0 + 0.12, ..o }, 3).0, [13, 14, 5]);
}

#[test]
fn single_frames() {
    let dir = Dir::new("frame");
    let clip = counter(&dir, "c.mp4", 1.0);
    for (t, n) in [(0.0, 0), (0.44, 11), (0.96, 24), (1.0, 24), (50.0, 24)] {
        assert_eq!(number(&frame_at(&clip, t, 64, 64).unwrap()), n, "at {t}");
    }
}

#[test]
fn rotation_odd_sizes_and_uneven_frame_times() {
    let dir = Dir::new("odd");
    // Red on the left, blue on the right, then marked as turned a quarter.
    let flat = dir.make("flat.mp4", "-f lavfi -i color=red:s=32x32:d=0.4[a];color=blue:s=32x32:d=0.4[b];[a][b]hstack -c:v libx264 -qp 5 -pix_fmt yuv420p");
    let turned = dir.file("turned.mp4");
    let done = std::process::Command::new(arcx_av::ffmpeg().unwrap()).args(["-v", "error", "-y", "-display_rotation", "-90", "-i"]).arg(&flat).args(["-c", "copy"]).arg(&turned).status().unwrap();
    assert!(done.success());
    let info = probe(&turned).unwrap();
    assert_eq!((info.width, info.height), (32, 64));
    let picture = frame_at(&turned, 0.0, 32, 64).unwrap();
    let at = |y: usize| { let i = (y * 32 + 16) * 4; (picture[i] > 200, picture[i + 2] > 200) };
    assert_eq!((at(8), at(56)), ((true, false), (false, true)), "turned clockwise, left becomes top");

    let odd = dir.make("odd.webm", "-f lavfi -i color=lime:s=63x41:d=0.2 -c:v libvpx-vp9 -pix_fmt yuv444p");
    let p = frame_at(&odd, 0.0, 33, 17).unwrap();
    assert_eq!(p.len(), 33 * 17 * 4);
    assert!(p[0] < 12 && p[1] > 243 && p[2] < 12 && p[3] == 255, "{:?}", &p[..4]);

    // Frame n is shown from n*n/50 s: 0, 0.02, 0.08, 0.18, 0.32, 0.5...
    let uneven = dir.make("uneven.mkv", "-f lavfi -i color=black:s=64x64:r=50:d=0.2,format=yuv420p,geq=lum='16+N*7':cb=128:cr=128,setpts=N*N/50/TB -fps_mode vfr -c:v ffv1 -pix_fmt yuv420p -color_range tv");
    let mut r = Reader::open(&uneven, &ReadOptions { fps: 50.0, ..options(0.0) }).unwrap();
    let mut buf = vec![0; 64 * 64 * 4];
    let got: Vec<i32> = (0..30).map(|_| { r.next(&mut buf).unwrap(); number(&buf) }).collect();
    let want: Vec<i32> = (0..30).map(|t| (0..10).filter(|n| n * n <= t).max().unwrap()).collect();
    assert_eq!(got, want);
    // Seeking into a frame that began long before still finds it.
    assert_eq!(numbers(&uneven, &options(0.42), 1).0, [4]);
}

#[test]
fn transparent_webm() {
    let dir = Dir::new("alpha");
    let clear = dir.make("clear.webm", "-f lavfi -i color=red@0.5:s=64x64:d=0.2,format=yuva420p -c:v libvpx-vp9");
    let p = frame_at(&clear, 0.0, 64, 64).unwrap();
    assert!((120..=135).contains(&p[3]), "alpha {}", p[3]);
}

#[test]
fn picture_files_repeat_forever() {
    let dir = Dir::new("still");
    let made = dir.make("a.png", "-f lavfi -i color=0x336699:s=64x64,format=rgb24 -frames:v 1 -update 1");
    let still = dir.file("100%03d.png");
    std::fs::rename(made, &still).unwrap();
    assert_eq!(probe(&still).unwrap().kind, Kind::Image);
    let mut r = Reader::open(&still, &options(3.0)).unwrap();
    let mut buf = vec![0; 64 * 64 * 4];
    assert!(r.next(&mut buf).unwrap());
    assert!(!r.next(&mut buf).unwrap());
    assert_eq!(buf[..4], [0x33, 0x66, 0x99, 255]);
}

#[test]
fn problems_are_explained() {
    let dir = Dir::new("problems");
    let sound = dir.make("a.wav", "-f lavfi -i sine=d=0.1");
    assert!(Reader::open(&sound, &options(0.0)).err().unwrap().contains("no picture"));
    assert!(Reader::open(&dir.file("none.mp4"), &options(0.0)).err().unwrap().contains("not found"));
    let clip = counter(&dir, "c.mp4", 0.2);
    assert!(Reader::open(&clip, &ReadOptions { width: 0, ..options(0.0) }).is_err());
    assert!(Reader::open(&clip, &options(0.0)).unwrap().next(&mut [0; 5]).unwrap_err().contains("16384"));
}

#[test]
fn a_dropped_reader_lets_go_of_the_file() {
    let dir = Dir::new("drop");
    let clip = dir.make("long.mp4", "-f lavfi -i testsrc=s=320x240:d=20 -c:v libx264 -preset ultrafast");
    let mut r = Reader::open(&clip, &ReadOptions { width: 320, height: 240, ..options(0.0) }).unwrap();
    r.next(&mut vec![0; 320 * 240 * 4]).unwrap();
    drop(r);
    // Windows refuses to delete a file that a running program has open.
    std::fs::remove_file(&clip).unwrap();
}
