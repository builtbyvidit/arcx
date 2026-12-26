//! Everything ArcX does with FFmpeg: reading media, mixing sound, encoding
//! frames, listening for beats and pauses, and checking a finished export.
//!
//! FFmpeg always runs as a separate program, fed and read through pipes, so
//! no decoded video or long recording is ever held in memory.

mod analyse;
mod check;
mod compare;
mod encode;
mod loudness;
mod mix;
mod probe;
mod process;
mod read;
mod yuv;

pub use analyse::{beats, peaks, scenes, silences, Beats};
pub use compare::{compare, Likeness};
pub use check::{check, Expect, Finding, Severity};
pub use encode::{EncodeOptions, Encoder, Format, Preset, FORMATS};
pub use mix::{has_sound, mix};
pub use probe::{probe, Info, Kind};
pub use process::ffmpeg;
pub use read::{frame_at, ReadOptions, Reader};
pub use yuv::rgba_to_yuv420;
