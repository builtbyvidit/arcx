//! Writing 48 kHz stereo 16-bit WAV files piece by piece.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

pub struct Wav { out: BufWriter<File>, part: PathBuf, path: PathBuf, frames: u64, promised: u64, done: bool }

fn failed(e: std::io::Error) -> String { format!("Could not write the sound file: {e}. Check the folder and the free disk space.") }

impl Wav {
    /// Writes beside `path` and only takes its place once complete.
    pub fn create(path: &Path, frames: u64) -> Result<Wav, String> {
        let mut name = path.file_name().ok_or("The sound file needs a name.")?.to_os_string();
        name.push(format!(".{}.part", std::process::id()));
        let part = path.with_file_name(name);
        let mut out = BufWriter::with_capacity(64 << 10, File::create(&part).map_err(failed)?);
        let bytes = u32::try_from(frames * 4).map_err(|_| "That is too long for one sound file.")?;
        let mut head = Vec::with_capacity(44);
        head.extend(b"RIFF");
        head.extend((36 + bytes).to_le_bytes());
        head.extend(b"WAVEfmt ");
        head.extend(16u32.to_le_bytes());
        for v in [1u16, 2] { head.extend(v.to_le_bytes()); }
        for v in [48_000u32, 192_000] { head.extend(v.to_le_bytes()); }
        for v in [4u16, 16] { head.extend(v.to_le_bytes()); }
        head.extend(b"data");
        head.extend(bytes.to_le_bytes());
        out.write_all(&head).map_err(failed)?;
        Ok(Wav { out, part, path: path.into(), frames: 0, promised: frames, done: false })
    }

    pub fn write(&mut self, left: f32, right: f32) -> Result<(), String> {
        self.frames += 1;
        let word = |x: f32| ((x * 32_767.0).round().clamp(-32_767.0, 32_767.0) as i16).to_le_bytes();
        let (l, r) = (word(left), word(right));
        self.out.write_all(&[l[0], l[1], r[0], r[1]]).map_err(failed)
    }

    pub fn finish(mut self) -> Result<(), String> {
        debug_assert_eq!(self.frames, self.promised);
        self.out.flush().map_err(failed)?;
        std::fs::rename(&self.part, &self.path).map_err(failed)?;
        self.done = true;
        Ok(())
    }
}

impl Drop for Wav {
    fn drop(&mut self) {
        if !self.done { let _ = std::fs::remove_file(&self.part); }
    }
}
