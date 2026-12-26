//! Keeps search answers for a day. Pixabay requires it, and Openverse only
//! allows a few searches a day. Nothing here matters if it is lost.

use crate::search::Results;
use std::path::{Path, PathBuf};
use std::time::Duration;

const KEEP: Duration = Duration::from_secs(24 * 3600);

fn folder() -> PathBuf { std::env::temp_dir().join("arcx-stock") }

/// FNV-1a: the same on every run, unlike the standard library's hasher.
fn file(dir: &Path, name: &str) -> PathBuf {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    dir.join(format!("{hash:016x}.json"))
}

fn fresh(path: &Path) -> bool {
    path.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < KEEP)
}

pub fn get(name: &str) -> Option<Results> { get_in(&folder(), name) }
pub fn put(name: &str, results: &Results) { put_in(&folder(), name, results); }

fn get_in(dir: &Path, name: &str) -> Option<Results> {
    let path = file(dir, name);
    if !fresh(&path) { return None; }
    let (kept, results): (String, Results) = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (kept == name).then_some(results)
}

fn put_in(dir: &Path, name: &str, results: &Results) {
    let Ok(text) = serde_json::to_vec(&(name, results)) else { return };
    if std::fs::create_dir_all(dir).is_err() { return; }
    for old in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !fresh(&old.path()) { let _ = std::fs::remove_file(old.path()); }
    }
    // Written aside first, so a search running at the same time never reads half a file.
    let path = file(dir, name);
    let part = path.with_extension(format!("{}.part", std::process::id()));
    if std::fs::write(&part, text).is_err() || std::fs::rename(&part, &path).is_err() { let _ = std::fs::remove_file(&part); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_kept_by_name() {
        let dir = crate::text::test_dir("cache");
        let r = Results { more: true, ..Results::default() };
        put_in(&dir, "a", &r);
        assert_eq!(get_in(&dir, "a"), Some(r));
        assert_eq!(get_in(&dir, "b"), None);
        std::fs::write(file(&dir, "a"), "{").unwrap();
        assert_eq!(get_in(&dir, "a"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
