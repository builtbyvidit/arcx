use crate::{decode, Dir};
use arcx_av::{probe, rgba_to_yuv420, EncodeOptions, Encoder, Format, Preset};
use std::path::Path;

fn options(path: &Path, format: Format) -> EncodeOptions {
    EncodeOptions { path: path.into(), width: 64, height: 64, fps: 25.0, format, preset: Preset::Draft, audio: None, threads: 2, hardware: false }
}

fn solid(rgba: [u8; 4], format: Format) -> Vec<u8> {
    let frame = rgba.repeat(64 * 64);
    if format.takes_rgba() { return frame; }
    let mut out = Vec::new();
    rgba_to_yuv420(&frame, 64, 64, &mut out);
    out
}

fn tags(path: &Path) -> String {
    let out = std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v", "-show_entries", "stream=codec_name,pix_fmt,color_range,color_space,color_transfer,color_primaries", "-of", "csv=p=0"]).arg(path).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn colours_order_length_and_tags_survive() {
    let dir = Dir::new("encode");
    let tone = dir.make("tone.wav", "-f lavfi -i sine=d=0.8:r=48000 -ac 2");
    for (format, codec) in [(Format::Mp4, "h264"), (Format::Webm, "vp9")] {
        for preset in [Preset::Draft, Preset::Standard, Preset::High] {
            let path = dir.file(&format!("out.{}", format.extension()));
            let mut e = Encoder::start(&EncodeOptions { audio: Some(tone.clone()), preset, ..options(&path, format) }).unwrap();
            e.write(&solid([255, 0, 0, 255], format)).unwrap();
            for _ in 0..9 { e.repeat().unwrap(); }
            e.write(&solid([255, 255, 255, 255], format)).unwrap();
            for _ in 0..9 { e.repeat().unwrap(); }
            e.finish().unwrap();
            let info = probe(&path).unwrap();
            assert_eq!((info.width, info.height, info.fps, info.codec.as_str()), (64, 64, 25.0, codec));
            assert!((info.duration - 0.8).abs() < 0.03 && info.has_audio, "{info:?}");
            assert!(tags(&path).ends_with("yuv420p,tv,bt709,bt709,bt709"), "{}", tags(&path));
            // The Y plane as stored: no conversion can hide a range mistake.
            let raw = decode(&path, "-an -f rawvideo -pix_fmt yuv420p");
            assert_eq!(raw.len(), 20 * 64 * 64 * 3 / 2);
            let y = |n: usize| raw[n * 64 * 64 * 3 / 2 + 2000] as i32;
            assert!((y(0) - 63).abs() <= 2 && (y(9) - 63).abs() <= 2, "red is {} then {}", y(0), y(9));
            assert!((y(10) - 235).abs() <= 1 && (y(19) - 235).abs() <= 1, "white is {} then {}", y(10), y(19));
        }
    }
    assert_eq!(dir.names(), ["out.mp4", "out.webm", "tone.wav"], "no work files are left");
}

#[test]
fn transparent_mov() {
    let dir = Dir::new("mov");
    let path = dir.file("clear.mov");
    let tone = dir.make("tone.wav", "-f lavfi -i sine=d=0.2:r=48000 -ac 2");
    let mut e = Encoder::start(&EncodeOptions { audio: Some(tone), ..options(&path, Format::Mov) }).unwrap();
    let mut frame = solid([200, 40, 90, 255], Format::Mov);
    frame[..64 * 32 * 4].chunks_exact_mut(4).for_each(|p| p[3] = 0);
    for _ in 0..5 { e.write(&frame).unwrap(); }
    e.finish().unwrap();
    assert!(tags(&path).starts_with("prores,yuva444p1"), "{}", tags(&path));
    assert!(tags(&path).ends_with("bt709,bt709,bt709"), "{}", tags(&path));
    let rgba = decode(&path, "-an -f rawvideo -pix_fmt rgba");
    assert_eq!(rgba.len(), 5 * 64 * 64 * 4);
    assert!(rgba[3] < 3, "top is clear");
    let p = &rgba[(50 * 64 + 20) * 4..][..4];
    for (got, want) in p.iter().zip([200, 40, 90, 255]) { assert!((*got as i32 - want).abs() <= 3, "{p:?}"); }
    assert!(probe(&path).unwrap().has_audio);
}

#[test]
fn moving_gif_keeps_its_transparency() {
    let dir = Dir::new("gif");
    let path = dir.file("a.gif");
    let mut e = Encoder::start(&options(&path, Format::Gif)).unwrap();
    // A green square walks over a clear background.
    for n in 0..10 {
        let mut frame = vec![0u8; 64 * 64 * 4];
        for y in 8..24 { for x in n * 4..n * 4 + 16 { frame[(y * 64 + x) * 4..][..4].copy_from_slice(&[0, 200, 0, 255]); } }
        e.write(&frame).unwrap();
    }
    e.finish().unwrap();
    let rgba = decode(&path, "-f rawvideo -pix_fmt rgba -fps_mode passthrough");
    assert_eq!(rgba.len(), 10 * 64 * 64 * 4);
    let at = |n: usize, x: usize| &rgba[(n * 64 * 64 + 12 * 64 + x) * 4..][..4];
    assert_eq!(at(0, 2), [0, 200, 0, 255]);
    assert_eq!(at(9, 2)[3], 0, "nothing is left behind where the square was");
    assert_eq!(at(9, 40), [0, 200, 0, 255]);
    assert_eq!(dir.names(), ["a.gif"]);
}

#[test]
fn an_unfinished_export_leaves_the_old_file_alone() {
    let dir = Dir::new("cancel");
    let path = dir.file("film.mp4");
    std::fs::write(&path, b"the previous export").unwrap();
    let frame = solid([9, 9, 9, 255], Format::Mp4);
    for frames in [0, 1, 30] {
        let mut e = Encoder::start(&options(&path, Format::Mp4)).unwrap();
        for _ in 0..frames { e.write(&frame).unwrap(); }
        drop(e);
        assert_eq!(dir.names(), ["film.mp4"]);
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"the previous export");
    let e = Encoder::start(&options(&path, Format::Mp4)).unwrap();
    assert!(e.finish().unwrap_err().contains("no frames"));
    assert_eq!(std::fs::read(&path).unwrap(), b"the previous export");
}

/// A sound file FFmpeg cannot open makes it quit while frames keep coming.
#[test]
fn ffmpeg_dying_is_reported_and_never_hangs() {
    let dir = Dir::new("dying");
    let bad = dir.file("bad.wav");
    std::fs::write(&bad, b"nonsense").unwrap();
    let mut e = Encoder::start(&EncodeOptions { width: 1280, height: 720, audio: Some(bad), ..options(&dir.file("x.mp4"), Format::Mp4) }).unwrap();
    let frame = vec![128; 1280 * 720 * 3 / 2];
    let error = (0..200).find_map(|_| e.write(&frame).err()).expect("the failure is noticed");
    assert!(error.contains("x.mp4") && error.contains("Invalid data"), "{error}");
    assert!(e.write(&frame).is_err());
    drop(e);
    assert_eq!(dir.names(), ["bad.wav"]);
}

#[test]
fn wrong_requests() {
    let dir = Dir::new("wrong");
    let o = options(&dir.file("x.mp4"), Format::Mp4);
    assert!(Encoder::start(&EncodeOptions { width: 63, ..o.clone() }).err().unwrap().contains("even"));
    assert!(Encoder::start(&EncodeOptions { fps: 0.0, ..o.clone() }).is_err());
    let mut e = Encoder::start(&o).unwrap();
    assert!(e.repeat().is_err());
    assert!(e.write(&[0; 7]).unwrap_err().contains("6144"));
    assert!(Format::parse("avi").unwrap_err().contains("webm"));
}
