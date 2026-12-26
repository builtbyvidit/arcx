//! Makes tiny clips with FFmpeg and checks real pixels and samples.

mod analyse;
mod check;
mod encode;
mod mix;
mod read;
mod speed;

use std::path::{Path, PathBuf};
use std::process::Command;

/// A folder for one test, removed afterwards. Its name has a space and
/// letters outside ASCII, so every test also covers those.
pub struct Dir(PathBuf);

impl Dir {
    pub fn new(name: &str) -> Dir {
        let dir = std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/arcx-av").join(format!("{name} \u{e9}\u{444} {}", std::process::id()))).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
    pub fn file(&self, name: &str) -> PathBuf { self.0.join(name) }
    pub fn path(&self) -> &Path { &self.0 }
    pub fn names(&self) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }
    /// Runs FFmpeg with these arguments, separated by spaces, writing `name`.
    pub fn make(&self, name: &str, args: &str) -> PathBuf {
        let file = self.file(name);
        let done = Command::new(arcx_av::ffmpeg().unwrap()).args(["-v", "error", "-nostdin", "-y"]).args(args.split_whitespace()).arg(&file).output().unwrap();
        assert!(done.status.success(), "{args}: {}", String::from_utf8_lossy(&done.stderr));
        file
    }
}

impl Drop for Dir {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// Decodes to raw bytes with FFmpeg itself, independent of the code under test.
pub fn decode(file: &Path, args: &str) -> Vec<u8> {
    let out = Command::new(arcx_av::ffmpeg().unwrap()).args(["-v", "error", "-nostdin", "-i"]).arg(file).args(args.split_whitespace()).arg("-").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

/// A clip whose frame `n` has a stored brightness of `16 + n * 7`, 25 frames a second.
pub fn counter(dir: &Dir, name: &str, seconds: f64) -> PathBuf {
    dir.make(name, &format!("-f lavfi -i color=black:s=64x64:r=25:d={seconds},format=yuv420p,geq=lum='16+N*7':cb=128:cr=128 -c:v libx264 -qp 1 -g 12 -bf 2 -pix_fmt yuv420p -color_range tv -colorspace bt709"))
}
