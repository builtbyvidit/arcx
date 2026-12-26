//! Undo history, kept beside the project. The editor, the command line and an
//! agent are separate programs, so each step goes to disk where all of them can
//! take it back, today or tomorrow.

use crate::studio::Failure;
use arcx_core::project::Project;
use std::path::{Path, PathBuf};

const DEPTH: usize = 80;

/// Two folders of numbered files. Each holds the label of a step and the whole
/// project on the far side of it.
pub struct Journal { past: PathBuf, future: PathBuf }

impl Journal {
    pub fn of(project: &Path) -> Journal {
        let dir = arcx_core::project::own_folder(project.parent().unwrap_or(Path::new("."))).join("undo").join(project.file_stem().unwrap_or_default());
        Journal { past: dir.join("past"), future: dir.join("future") }
    }

    /// Forgets everything, for a new project that takes the name of an old one.
    pub fn clear(&self) { empty(&self.past); empty(&self.future); }

    pub fn can_undo(&self) -> bool { !steps(&self.past).is_empty() }
    pub fn can_redo(&self) -> bool { !steps(&self.future).is_empty() }

    /// Notes the project as it was before a change.
    pub fn record(&self, label: &str, before: &Project) -> Result<(), Failure> {
        let done = steps(&self.past);
        write(&self.past, done.last().map_or(1, |n| n + 1), label, before)?;
        for old in done.iter().take((done.len() + 1).saturating_sub(DEPTH)) { let _ = std::fs::remove_file(file(&self.past, *old)); }
        empty(&self.future);
        Ok(())
    }

    /// The label of the last step and the project before it.
    pub fn undo(&self, now: &Project) -> Result<(String, Project), Failure> {
        let n = *steps(&self.past).last().ok_or("nothing to undo")?;
        turn(&self.past, &self.future, n, now)
    }

    pub fn redo(&self, now: &Project) -> Result<(String, Project), Failure> {
        let n = *steps(&self.future).first().ok_or("nothing to redo")?;
        turn(&self.future, &self.past, n, now)
    }
}

fn file(dir: &Path, n: u32) -> PathBuf { dir.join(format!("{n:06}.json")) }

fn steps(dir: &Path) -> Vec<u32> {
    let mut all: Vec<u32> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".json")?.parse().ok()).collect();
    all.sort_unstable();
    all
}

fn empty(dir: &Path) { for n in steps(dir) { let _ = std::fs::remove_file(file(dir, n)); } }

/// First line the label, then the project.
fn write(dir: &Path, n: u32, label: &str, project: &Project) -> Result<(), Failure> {
    let text = format!("{}\n{}", label.replace(['\n', '\r'], " "), project.to_json());
    std::fs::create_dir_all(dir).and_then(|_| std::fs::write(file(dir, n), text)).map_err(|e| format!("cannot save the undo step: {e}").into())
}

fn turn(from: &Path, to: &Path, n: u32, now: &Project) -> Result<(String, Project), Failure> {
    let text = std::fs::read_to_string(file(from, n)).map_err(|e| format!("cannot read the undo step: {e}"))?;
    let (label, project) = text.split_once('\n').ok_or("the undo step is damaged")?;
    let project = Project::parse(project)?;
    write(to, n, label, now)?;
    let _ = std::fs::remove_file(file(from, n));
    Ok((label.into(), project))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_back_and_forward_through_every_state() {
        let dir = std::env::temp_dir().join(format!("arcx-journal-{}", std::process::id()));
        let j = Journal::of(&dir.join("film.json"));
        let p = |n: u32| Project::parse(&format!(r#"{{"arcx":1,"name":"{n}","width":64,"height":36,"tracks":[]}}"#)).unwrap();
        for n in 0..100 { j.record(&format!("Step {n}"), &p(n)).unwrap(); }
        assert_eq!(steps(&j.past).len(), DEPTH);
        let (label, back) = j.undo(&p(100)).unwrap();
        assert_eq!((label.as_str(), back.name.as_str()), ("Step 99", "99"));
        let (label, back) = j.undo(&back).unwrap();
        assert_eq!((label.as_str(), back.name.as_str()), ("Step 98", "98"));
        // Another program with the same project open carries on from here.
        let (label, next) = Journal::of(&dir.join("film.json")).redo(&back).unwrap();
        assert_eq!((label.as_str(), next.name.as_str()), ("Step 98", "99"));
        j.record("Something else", &next).unwrap();
        assert!(!j.can_redo() && j.can_undo());
        j.clear();
        assert!(j.undo(&next).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
