//! Stock media, its credits, and built-in music and sound effects.
//!
//! Searching and downloading go through the system `curl`. Music and effects
//! are synthesised, so they need no download and no licence.

mod cache;
mod compose;
mod credits;
mod dsp;
mod effects;
mod fetch;
mod instruments;
mod licence;
mod moods;
mod net;
mod providers;
mod render;
mod search;
mod text;
mod wav;

pub use compose::{compose, moods, Mood, Score};
pub use credits::credits;
pub use effects::{effect, effects, Effect};
pub use fetch::{fetch, Fetched};
pub use providers::{providers, Provider};
pub use search::{search, Item, Query, Results};
