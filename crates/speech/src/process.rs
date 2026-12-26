//! Finding and running other programs, and temporary files.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};

/// A command that opens no console window and yields to whatever the person is
/// doing: on two cores, transcription at normal priority makes the editor stutter.
pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    c
}

/// Ends the program when the work is abandoned, so none is left running.
pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// The path in `variable`, else beside ArcX, else on PATH.
pub fn find(variable: &str, name: &str) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(variable).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(&file)));
    beside.filter(|p| p.is_file()).or_else(|| on_path(&file).into_iter().next())
}

pub fn on_path(file: &str) -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    // An app alias from the Microsoft Store cannot be opened as a file, but it can be started.
    std::env::split_paths(&path).map(|d| d.join(file)).filter(|p| p.is_absolute() && std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir())).collect()
}

pub fn ffmpeg() -> Result<PathBuf, String> {
    find("ARCX_FFMPEG", "ffmpeg").ok_or_else(|| "FFmpeg was not found. Install it, or set ARCX_FFMPEG to its full path.".into())
}

pub fn curl() -> Result<PathBuf, String> {
    find("ARCX_CURL", "curl").ok_or_else(|| "The program curl was not found. Windows 10 and later include it; otherwise install it.".into())
}

/// A file that is deleted when it goes out of scope.
pub struct Temp(pub PathBuf);

impl Temp {
    /// In ARCX_TEMP or beside the models rather than the system's temporary
    /// folder, which is on the system drive and often short of space.
    pub fn new(extension: &str) -> Result<Temp, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("arcx-{}-{}.{extension}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let mut last = String::new();
        let folders = [std::env::var_os("ARCX_TEMP").map(PathBuf::from), Some(crate::models::folder().join("tmp")), Some(std::env::temp_dir())];
        for dir in folders.into_iter().flatten() {
            match std::fs::create_dir_all(&dir) {
                Ok(()) => return Ok(Temp(dir.join(name))),
                Err(e) => last = format!("Could not create the temporary folder {}: {e}", dir.display()),
            }
        }
        Err(last)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Real cores. Speech models slow down when hyper-threads compete for one unit.
pub fn cores() -> usize {
    let logical = std::thread::available_parallelism().map_or(2, usize::from);
    physical().unwrap_or(logical).clamp(1, logical)
}

#[cfg(all(windows, target_pointer_width = "64"))]
fn physical() -> Option<usize> {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Entry { mask: usize, relation: u32, detail: [u64; 2] }
    // Exported by kernel32, which the standard library already links.
    extern "system" {
        fn GetLogicalProcessorInformation(buffer: *mut Entry, bytes: *mut u32) -> i32;
    }
    let mut list = vec![Entry::default(); 1024];
    let mut bytes = std::mem::size_of_val(list.as_slice()) as u32;
    // SAFETY: the buffer is as long as `bytes` says, and Entry matches the documented layout.
    let ok = unsafe { GetLogicalProcessorInformation(list.as_mut_ptr(), &mut bytes) };
    if ok == 0 { return None; }
    let count = bytes as usize / std::mem::size_of::<Entry>();
    Some(list[..count].iter().filter(|e| e.relation == 0).count()).filter(|&n| n > 0)
}

#[cfg(not(all(windows, target_pointer_width = "64")))]
fn physical() -> Option<usize> {
    let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    let mut cores: Vec<(&str, &str)> = Vec::new();
    for block in info.split("\n\n") {
        let field = |name: &str| block.lines().find(|l| l.starts_with(name)).and_then(|l| l.split(':').nth(1)).map(str::trim);
        cores.extend(field("physical id").zip(field("core id")));
    }
    cores.sort_unstable();
    cores.dedup();
    Some(cores.len()).filter(|&n| n > 0)
}
