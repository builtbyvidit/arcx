//! Downloads one search result and keeps where it came from.

use crate::net;
use crate::providers::SOURCES;
use crate::search::Item;
use crate::text::file_stem;
use arcx_core::project::Credit;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fetched {
    pub file: PathBuf,
    pub credit: Credit,
}

/// Drawings are read whole to check them, so they are held to a small size.
const MAX_SVG: u64 = 10 << 20;

fn limit(kind: &str) -> Result<u64, String> {
    match kind {
        "image" => Ok(60 << 20),
        "audio" => Ok(120 << 20),
        "video" => Ok(500 << 20),
        other => Err(format!("Cannot download \"{other}\". Choose an image, video or audio result.")),
    }
}

pub fn fetch(item: &Item, dir: &Path) -> Result<Fetched, String> {
    let limit = limit(&item.kind)?;
    net::https_host(&item.url)?;
    if item.bytes > limit { return Err(format!("This file is {} MB, which is more than ArcX downloads. Pick a smaller one.", item.bytes >> 20)); }
    let folder = |e: std::io::Error| format!("Could not write to the folder {}: {e}. Check that it exists and is not full.", dir.display());
    fs::create_dir_all(dir).map_err(folder)?;

    static COUNT: AtomicU32 = AtomicU32::new(0);
    let part = dir.join(format!(".arcx-{}-{}.part", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let mut file = OpenOptions::new().read(true).write(true).create_new(true).open(&part).map_err(folder)?;
    let kept = net::download(&item.url, limit, &mut file).and_then(|_| check(&mut file, &item.kind));
    drop(file);
    let named = kept.and_then(|ending| {
        let stem = file_stem(&item.title, &format!("{}-{}", item.provider, item.id));
        place(&part, dir, &stem, ending).map_err(folder)
    });
    if named.is_err() { let _ = fs::remove_file(&part); }
    Ok(Fetched { file: named?, credit: credit(item) })
}

fn credit(item: &Item) -> Credit {
    let source = SOURCES.iter().find(|s| s.id == item.provider).map_or(item.provider.as_str(), |s| s.name);
    Credit {
        title: item.title.clone(),
        author: item.author.clone(),
        license: if item.license.trim().is_empty() { "Unknown".into() } else { item.license.clone() },
        license_url: item.license_url.clone(),
        source: source.into(),
        page: item.page.clone(),
    }
}

/// Moves the finished file to the first free name. Creating the name first
/// means two downloads at once cannot take the same one.
fn place(part: &Path, dir: &Path, stem: &str, ending: &str) -> std::io::Result<PathBuf> {
    for n in 1..10_000 {
        let name = if n == 1 { format!("{stem}.{ending}") } else { format!("{stem}-{n}.{ending}") };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return fs::rename(part, &path).map(|()| path.clone()).inspect_err(|_| { let _ = fs::remove_file(&path); }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many files with this name"))
}

/// Decides the file type from its first bytes and returns the ending to use.
fn check(file: &mut File, kind: &str) -> Result<&'static str, String> {
    let read = |e: std::io::Error| format!("Could not read the download back: {e}.");
    let mut head = Vec::new();
    file.seek(SeekFrom::Start(0)).map_err(read)?;
    file.by_ref().take(4096).read_to_end(&mut head).map_err(read)?;
    let wrong = || format!("The download is not a usable {kind} file. The page may have moved; pick another result.");
    let ending = sniff(&head, kind).ok_or_else(wrong)?;
    if ending == "svg" {
        if file.metadata().map_err(read)?.len() > MAX_SVG { return Err("This drawing is too large to use. Pick another result.".into()); }
        let mut all = Vec::new();
        file.seek(SeekFrom::Start(0)).map_err(read)?;
        file.read_to_end(&mut all).map_err(read)?;
        if has_active_content(&all) { return Err("This drawing contains program code, so it was not kept. Pick another result.".into()); }
    }
    Ok(ending)
}

fn sniff(head: &[u8], kind: &str) -> Option<&'static str> {
    let starts = |magic: &[u8]| head.starts_with(magic);
    let at = |from: usize, magic: &[u8]| head.get(from..from + magic.len()) == Some(magic);
    let contains = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
    match kind {
        "image" => {
            if starts(b"\xff\xd8\xff") { Some("jpg") }
            else if starts(b"\x89PNG\r\n\x1a\n") { Some("png") }
            else if starts(b"GIF87a") || starts(b"GIF89a") { Some("gif") }
            else if starts(b"RIFF") && at(8, b"WEBP") { Some("webp") }
            else if is_svg(head) { Some("svg") }
            else { None }
        }
        "video" => {
            if at(4, b"ftyp") {
                let brand = head.get(8..12)?;
                if [&b"avif"[..], b"heic", b"mif1", b"M4A "].contains(&brand) { None } else if brand == b"qt  " { Some("mov") } else { Some("mp4") }
            }
            else if starts(b"\x1a\x45\xdf\xa3") { Some(if contains(b"webm") { "webm" } else { "mkv" }) }
            else if starts(b"OggS") && contains(b"\x80theora") { Some("ogv") }
            else { None }
        }
        "audio" => {
            if starts(b"ID3") || matches!(head, [0xff, b, ..] if b & 0xe0 == 0xe0 && b & 0x06 != 0) { Some("mp3") }
            else if starts(b"RIFF") && at(8, b"WAVE") { Some("wav") }
            else if starts(b"fLaC") { Some("flac") }
            else if starts(b"OggS") && !contains(b"\x80theora") { Some("ogg") }
            else if at(4, b"ftyp") && (at(8, b"M4A ") || at(8, b"mp42") || at(8, b"isom")) { Some("m4a") }
            else { None }
        }
        _ => None,
    }
}

/// True when the first element is `<svg>`, after any declaration or comments.
fn is_svg(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    loop {
        let end = if rest.starts_with("<?") { "?>" } else if rest.starts_with("<!--") { "-->" } else if rest.starts_with("<!") {
            // A doctype may carry definitions in brackets, which hold ">" themselves.
            let bracket = rest.find('[').filter(|b| rest.find('>').is_some_and(|g| *b < g));
            if bracket.is_some() { "]>" } else { ">" }
        } else { break };
        let Some(at) = rest.find(end) else { return false };
        rest = rest[at + end.len()..].trim_start();
    }
    let Some(after) = rest.strip_prefix("<svg:svg").or(rest.strip_prefix("<svg")) else { return false };
    after.starts_with(|c: char| c.is_whitespace() || c == '>')
}

/// Scripts, event handlers and embedded pages have no place in a still picture.
fn has_active_content(svg: &[u8]) -> bool {
    // Another encoding could hide a script from this check.
    let Ok(text) = std::str::from_utf8(svg) else { return true };
    let lower = text.to_ascii_lowercase();
    if ["<script", ":script", "javascript:", "<foreignobject", ":foreignobject", "<iframe", "<handler"].iter().any(|s| lower.contains(s)) { return true; }
    lower.match_indices("on").any(|(at, _)| {
        let before = lower[..at].chars().next_back();
        let name = lower[at..].bytes().take_while(u8::is_ascii_alphabetic).count();
        before.is_some_and(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '/') && name > 3 && {
            let rest = lower[at + name..].trim_start();
            rest.strip_prefix('=').is_some_and(|r| r.trim_start().starts_with(['"', '\'']))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_are_decided_by_content() {
        for (head, kind, want) in [
            (&b"\xff\xd8\xff\xe0"[..], "image", Some("jpg")), (b"\x89PNG\r\n\x1a\n", "image", Some("png")), (b"RIFF\0\0\0\0WEBPVP8 ", "image", Some("webp")),
            (b"<!DOCTYPE html><html><svg></svg></html>", "image", None), (b"<html>", "video", None), (b"MZ\x90\0", "audio", None), (b"", "image", None),
            (b"<?xml version='1.0'?>\n<!-- x -->\n<!DOCTYPE svg PUBLIC \"a\" \"b\" [<!ENTITY n \"m\">]>\n<svg xmlns='x'>", "image", Some("svg")),
            (b"\0\0\0\x20ftypisom\0\0", "video", Some("mp4")), (b"\0\0\0\x14ftypqt  ", "video", Some("mov")), (b"\0\0\0\x20ftypavif", "video", None),
            (b"\x1a\x45\xdf\xa3\x01\0\x42\x82\x84webm", "video", Some("webm")), (b"OggS\0\x02 \x80theora", "video", Some("ogv")), (b"OggS\0\x02 \x01vorbis", "video", None),
            (b"ID3\x04", "audio", Some("mp3")), (b"\xff\xfb\x90\0", "audio", Some("mp3")), (b"\xff\xff\xff\xff", "audio", Some("mp3")), (b"RIFF\0\0\0\0WAVEfmt ", "audio", Some("wav")),
            (b"fLaC", "audio", Some("flac")), (b"OggS\0\x02 \x01vorbis", "audio", Some("ogg")), (b"\0\0\0\x20ftypM4A ", "audio", Some("m4a")),
        ] {
            assert_eq!(sniff(head, kind), want, "{:?} as {kind}", String::from_utf8_lossy(head));
        }
    }

    #[test]
    fn drawings_with_code_are_refused() {
        for bad in ["<svg><script>x</script></svg>", "<svg onload=\"x()\">", "<svg\nonclick = 'x'>", "<svg><a href=\"javascript:x\"/></svg>", "<svg><foreignObject/></svg>"] {
            assert!(has_active_content(bad.as_bytes()), "{bad}");
        }
        assert!(has_active_content(b"<svg>\xff\xfe</svg>"));
        assert!(!has_active_content("<svg><title>on and on = one</title><path d=\"M0 0\"/></svg>".as_bytes()));
    }

    #[test]
    fn names_do_not_collide() {
        let dir = crate::text::test_dir("place");
        let mut names = Vec::new();
        for i in 0..3 {
            let part = dir.join(format!("{i}.part"));
            fs::write(&part, [i]).unwrap();
            names.push(place(&part, &dir, "lava", "jpg").unwrap());
        }
        assert!(names[0].ends_with("lava.jpg") && names[2].ends_with("lava-3.jpg"));
        assert_eq!(fs::read(&names[2]).unwrap(), [2]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unsafe_items_are_refused_without_a_download() {
        let dir = crate::text::test_dir("refuse");
        let item = |url: &str, kind: &str, bytes| Item { url: url.into(), kind: kind.into(), bytes, ..Item::default() };
        for (i, want) in [
            (item("http://example.com/a.jpg", "image", 0), "https"), (item("https://127.0.0.1/a.jpg", "image", 0), "private"),
            (item("https://example.com/a.exe", "program", 0), "image, video or audio"), (item("https://example.com/a.jpg", "image", 1 << 40), "MB"),
        ] {
            let e = fetch(&i, &dir).unwrap_err();
            assert!(e.contains(want), "{e}");
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "no temporary files are left");
        fs::remove_dir_all(dir).unwrap();
    }
}
