//! Speech for ArcX: turning talk into timed words and text into talk.
//!
//! Everything runs on this computer unless the person picks the online service.
//! Engines are separate programs the person already has; ArcX finds and runs them.
//! Models are looked for in ARCX_MODELS (by default a `models` folder beside the
//! program) and the usual caches, and are only downloaded when asked.

mod align;
mod audio;
mod cues;
mod endpoint;
mod engines;
mod fillers;
mod models;
mod process;
mod python;
mod subtitles;
mod transcribe;
mod voices;
mod words;

pub use align::align;
pub use endpoint::{configure, Endpoint};
pub use engines::{engines, rescan, Engine, Model};
pub use fillers::fillers;
pub use arcx_core::project::Word;
pub use models::folder as models_folder;
pub use subtitles::{read_subtitles, write_subtitles};
pub use transcribe::{transcribe, Options, Transcript};
pub use voices::{download_voice, speak, voices, Voice};
pub use words::join;

#[cfg(test)]
mod tests {
    use crate::process::{command, ffmpeg, Temp};
    use std::sync::Once;

    /// Points temporary files and models at the build's own output folder.
    pub fn setup() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/speech");
            std::env::set_var("ARCX_TEMP", out.join("tmp"));
            std::env::set_var("ARCX_MODELS", out.join("models"));
        });
    }

    /// Makes a small media file with FFmpeg.
    pub fn make(extension: &str, args: &[&str]) -> Temp {
        setup();
        let file = Temp::new(extension).unwrap();
        let out = command(&ffmpeg().unwrap()).args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]).args(args).arg(&file.0).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        file
    }
}
