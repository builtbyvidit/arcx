//! The places ArcX can search. Each has a function that asks and a function
//! that reads the answer; the second takes plain JSON so it can be tested.
//!
//! Answers are untrusted: every field is optional and any shape is tolerated.

use crate::licence::Licence;
use crate::net;
use crate::search::{Item, Query};
use crate::text::{encode, encode_path, plain, tidy_url};
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};

const PER_PAGE: u32 = 20;
/// Files larger than this are passed over when a smaller version exists.
const COMFORTABLE_IMAGE: u64 = 15 << 20;
const COMFORTABLE_VIDEO: u64 = 150 << 20;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub kinds: Vec<String>,
    pub needs_key: bool,
    pub has_key: bool,
    pub about: String,
    /// Where to get a key, and the environment variable that holds it.
    pub key_url: String,
    pub key_name: String,
}

pub struct Found {
    pub item: Item,
    pub commercial: bool,
}

pub struct Page {
    pub found: Vec<Found>,
    pub more: bool,
}

pub struct Source {
    pub id: &'static str,
    pub name: &'static str,
    pub kinds: &'static [&'static str],
    pub key_name: &'static str,
    key_url: &'static str,
    about: &'static str,
    pub ask: fn(&Query, &str, Instant) -> Result<Page, String>,
}

pub const SOURCES: &[Source] = &[
    Source {
        id: "commons", name: "Wikimedia Commons", kinds: &["image", "video", "audio"], key_name: "", key_url: "",
        about: "Free media that anyone may use and change, also commercially.", ask: commons,
    },
    Source {
        id: "openverse", name: "Openverse", kinds: &["image", "audio"], key_name: "", key_url: "",
        about: "Openly licensed images and audio from many sites. Made using Openverse, but not endorsed or certified by it. A few searches a day.", ask: openverse,
    },
    Source {
        id: "nasa", name: "NASA", kinds: &["image", "video", "audio"], key_name: "", key_url: "",
        about: "Space, Earth and aviation. Credit NASA and do not suggest it endorses you.", ask: nasa,
    },
    Source {
        id: "archive", name: "Internet Archive", kinds: &["image", "video", "audio"], key_name: "", key_url: "",
        about: "Historic film, sound and pictures. Licences are stated by the uploader, so check them.", ask: archive,
    },
    Source {
        id: "pexels", name: "Pexels", kinds: &["image", "video"], key_name: "PEXELS_API_KEY", key_url: "https://www.pexels.com/api/",
        about: "Photos and videos provided by Pexels.", ask: pexels,
    },
    Source {
        id: "pixabay", name: "Pixabay", kinds: &["image", "video"], key_name: "PIXABAY_API_KEY", key_url: "https://pixabay.com/api/docs/",
        about: "Photos, illustrations and videos from Pixabay.", ask: pixabay,
    },
    Source {
        id: "freesound", name: "Freesound", kinds: &["audio"], key_name: "FREESOUND_API_KEY", key_url: "https://freesound.org/apiv2/apply/",
        about: "Sound effects and field recordings, as good-quality MP3 previews.", ask: freesound,
    },
];

impl Source {
    /// The user's key, empty when it is missing or not needed.
    pub fn key(&self) -> String {
        if self.key_name.is_empty() { return String::new(); }
        std::env::var(self.key_name).unwrap_or_default().trim().to_string()
    }
}

pub fn providers() -> Vec<Provider> {
    SOURCES.iter().map(|s| Provider {
        id: s.id.into(),
        name: s.name.into(),
        kinds: s.kinds.iter().map(|k| k.to_string()).collect(),
        needs_key: !s.key_name.is_empty(),
        has_key: !s.key().is_empty(),
        about: s.about.into(),
        key_url: s.key_url.into(),
        key_name: s.key_name.into(),
    }).collect()
}

// Reading JSON that may have any shape.

fn json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|_| "sent an answer that could not be read".into())
}

fn list<'a>(v: &'a Value, path: &str) -> &'a [Value] {
    v.pointer(path).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Text at a path; the first entry if it is a list, digits if it is a number.
fn text(v: &Value, path: &str) -> String {
    match v.pointer(path) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(a)) => a.iter().find_map(Value::as_str).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

fn number(v: &Value, path: &str) -> f64 {
    let n = match v.pointer(path) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or_else(|_| clock(s)),
        _ => 0.0,
    };
    if n.is_finite() && n > 0.0 { n } else { 0.0 }
}

/// "1:02:03" in seconds, a form the Internet Archive sometimes uses.
fn clock(s: &str) -> f64 {
    s.split(':').try_fold(0.0, |sum, part| part.trim().parse::<f64>().ok().map(|n| sum * 60.0 + n)).unwrap_or(0.0)
}

fn whole(v: &Value, path: &str) -> u32 { number(v, path).min(1e6) as u32 }

/// Width and height after scaling to a given width.
fn scaled(width: u32, height: u32, to: u32) -> (u32, u32) {
    if width == 0 { return (0, 0); }
    (to, (f64::from(height) * f64::from(to) / f64::from(width)).round() as u32)
}

fn found(source: &str, kind: &str, licence: Licence, item: Item) -> Option<Found> {
    if item.url.is_empty() || item.id.is_empty() { return None; }
    let title = plain(&item.title);
    Some(Found {
        commercial: licence.commercial,
        item: Item {
            provider: source.into(),
            kind: kind.into(),
            title: if title.is_empty() { "Untitled".into() } else { title },
            author: plain(&item.author),
            note: [licence.note(), item.note].iter().filter(|n| !n.is_empty()).cloned().collect::<Vec<_>>().join(" "),
            editable: !licence.no_derivatives,
            license: licence.name,
            license_url: licence.url,
            ..item
        },
    })
}

/// Runs one request per entry at the same time and keeps the ones that answered.
fn each<T: Sync>(entries: &[T], work: impl Fn(&T) -> Option<Found> + Sync) -> Vec<Found> {
    std::thread::scope(|s| {
        let running: Vec<_> = entries.iter().map(|e| s.spawn(|| work(e))).collect();
        running.into_iter().filter_map(|r| r.join().ok().flatten()).collect()
    })
}

// Wikimedia Commons: https://commons.wikimedia.org/w/api.php

fn commons(q: &Query, _: &str, deadline: Instant) -> Result<Page, String> {
    let (types, module, prefix) = match q.kind.as_str() {
        "image" => ("bitmap|drawing", "imageinfo", "ii"),
        "video" => ("video", "videoinfo", "vi"),
        _ => ("audio", "videoinfo", "vi"),
    };
    // A colon would turn a word into a search command.
    let words = q.text.replace(':', " ");
    let extra = if prefix == "vi" { "|derivatives" } else { "" };
    let url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&format=json&formatversion=2&generator=search&gsrnamespace=6&gsrlimit={PER_PAGE}&gsroffset={}&gsrsearch={}&prop={module}&{prefix}prop={}&{prefix}urlwidth=500&{prefix}extmetadatafilter={}",
        (q.page - 1) * PER_PAGE,
        encode(&format!("{words} filetype:{types}")),
        encode(&format!("url|size|mime|extmetadata{extra}")),
        encode("ObjectName|Artist|LicenseShortName|LicenseUrl"),
    );
    // Search there is often briefly "too busy"; a second try usually works.
    loop {
        let answer = json(&net::ask(&url, &[], deadline)?)?;
        let code = text(&answer, "/error/code");
        if code.is_empty() { return Ok(read_commons(&answer, &q.kind)); }
        if !code.contains("busy") && !code.contains("ratelimited") { return Err(format!("said: {}", plain(&text(&answer, "/error/info")))); }
        if deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(2) { return Err("is too busy at the moment; try again shortly".into()); }
        std::thread::sleep(Duration::from_millis(900));
    }
}

fn read_commons(answer: &Value, kind: &str) -> Page {
    let mut pages: Vec<&Value> = list(answer, "/query/pages").iter().collect();
    pages.sort_by_key(|p| whole(p, "/index"));
    let found = pages.into_iter().filter_map(|p| {
        let info = p.pointer("/imageinfo/0").or_else(|| p.pointer("/videoinfo/0"))?;
        let meta = |name: &str| text(info, &format!("/extmetadata/{name}/value"));
        let mut licence = Licence::read(&meta("LicenseShortName"), &meta("LicenseUrl"));
        // Commons only accepts files that may be used commercially and changed,
        // so a licence we do not recognise by name is still a free one.
        let limited = licence.name.split(['-', ' ']).any(|w| matches!(w, "NC" | "ND"));
        if licence.name != "Unknown" && !limited { licence.commercial = true; }

        let file = match kind {
            "image" => commons_image(info),
            "video" => commons_video(info),
            _ => commons_audio(info),
        }?;
        let object = meta("ObjectName");
        let name = text(p, "/title");
        let stem = name.trim_start_matches("File:").rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
        found("commons", kind, licence, Item {
            id: text(p, "/pageid"),
            title: if object.trim().is_empty() { stem.replace('_', " ") } else { object },
            author: meta("Artist"),
            page: tidy_url(&text(info, "/descriptionurl")),
            thumb: if kind == "audio" { String::new() } else { without_query(&text(info, "/thumburl")) },
            duration: number(info, "/duration"),
            ..file
        })
    }).collect();
    Page { found, more: answer.pointer("/continue/gsroffset").is_some() }
}

/// Drops the tracking parameters Commons adds to its addresses.
fn without_query(url: &str) -> String { tidy_url(url.split('?').next().unwrap_or("")) }

fn commons_image(info: &Value) -> Option<Item> {
    let (width, height, bytes) = (whole(info, "/width"), whole(info, "/height"), number(info, "/size") as u64);
    let mime = text(info, "/mime");
    let original = without_query(&text(info, "/url"));
    let small = without_query(&text(info, "/thumburl"));
    // The server only makes certain widths; these are two of them.
    let step = if scaled(width, height, 1920).1 >= 1080 { 1920 } else { 3840 };
    let ready = matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp" | "image/gif");
    let vector = mime == "image/svg+xml";
    let (folder, name) = small.rsplit_once('/')?;
    let render = |to: u32| {
        let (width, height) = scaled(width, height, to);
        Item { url: format!("{folder}/{}", name.replacen("500px-", &format!("{to}px-"), 1)), width, height, ..Item::default() }
    };
    let can_render = name.contains("500px-");
    let light = bytes <= COMFORTABLE_IMAGE;
    if ready && light && (width <= step || mime == "image/gif" || !can_render) {
        return Some(Item { url: original, width, height, bytes, ..Item::default() });
    }
    if !can_render { return None; }
    // Drawings scale to any size; photographs are not enlarged.
    if vector { return Some(render(1920)); }
    [step, 1920, 1280, 960, 500].iter().find(|w| **w < width).map(|w| render(*w))
}

fn commons_video(info: &Value) -> Option<Item> {
    let original = Item {
        url: without_query(&text(info, "/url")), width: whole(info, "/width"), height: whole(info, "/height"),
        bytes: number(info, "/size") as u64, ..Item::default()
    };
    let mime = text(info, "/mime");
    let short = original.width.min(original.height);
    if matches!(mime.as_str(), "video/webm" | "video/mp4") && short <= 1080 && original.bytes <= COMFORTABLE_VIDEO {
        return Some(original);
    }
    let seconds = number(info, "/duration");
    let best = list(info, "/derivatives").iter().filter_map(|d| {
        let kind = text(d, "/type");
        let (width, height) = (whole(d, "/width"), whole(d, "/height"));
        let usable = (kind.starts_with("video/webm") || kind.starts_with("video/mp4")) && width.min(height) <= 1080 && height > 0;
        let bytes = (number(d, "/bandwidth") * seconds / 8.0) as u64;
        usable.then(|| Item { url: without_query(&text(d, "/src")), width, height, bytes, ..Item::default() })
    }).max_by_key(|i| u64::from(i.width) * u64::from(i.height));
    best.or((original.bytes <= COMFORTABLE_VIDEO).then_some(original))
}

fn commons_audio(info: &Value) -> Option<Item> {
    let original = Item { url: without_query(&text(info, "/url")), bytes: number(info, "/size") as u64, ..Item::default() };
    let mp3 = list(info, "/derivatives").iter().find(|d| text(d, "/type").starts_with("audio/mpeg"));
    if let Some(d) = mp3 {
        let bytes = (number(d, "/bandwidth") * number(info, "/duration") / 8.0) as u64;
        return Some(Item { url: without_query(&text(d, "/src")), bytes, ..Item::default() });
    }
    (!text(info, "/mime").contains("midi")).then_some(original)
}

// Openverse: https://api.openverse.org/v1/

fn openverse(q: &Query, _: &str, deadline: Instant) -> Result<Page, String> {
    // Commons is searched directly, with better file choices, so its copies are left out.
    let (path, extra) = if q.kind == "image" { ("images", "&excluded_source=wikimedia&size=medium,large") } else { ("audio", "&excluded_source=wikimedia_audio") };
    let licences = if q.commercial { "&license_type=commercial" } else { "" };
    let words: String = q.text.chars().take(200).collect();
    let url = format!("https://api.openverse.org/v1/{path}/?q={}&page={}&page_size={PER_PAGE}{extra}{licences}", encode(&words), q.page);
    let answer = net::ask(&url, &[], deadline).map_err(|e| {
        if e.contains("too many requests") { "allows only a few searches a day, and today's are used up".into() } else { e }
    })?;
    Ok(read_openverse(&json(&answer)?, &q.kind))
}

fn read_openverse(answer: &Value, kind: &str) -> Page {
    let found = list(answer, "/results").iter().filter_map(|r| {
        let mut licence = Licence::read("", &text(r, "/license_url"));
        if licence.name == "Unknown" {
            licence = match text(r, "/license").as_str() {
                "pdm" => Licence::read("Public domain", ""),
                "cc0" => Licence::read("CC0", ""),
                "" => Licence::unknown(),
                code => Licence::read(&format!("CC {code} {}", text(r, "/license_version")), ""),
            };
        }
        let source = text(r, "/source");
        found("openverse", kind, licence, Item {
            id: text(r, "/id"),
            title: text(r, "/title"),
            author: text(r, "/creator"),
            page: tidy_url(&text(r, "/foreign_landing_url")),
            thumb: tidy_url(&text(r, "/thumbnail")),
            url: tidy_url(&text(r, "/url")),
            width: whole(r, "/width"),
            height: whole(r, "/height"),
            duration: number(r, "/duration") / 1000.0,
            // For Freesound this is the size of the original, not of the preview that is downloaded.
            bytes: if source == "freesound" { 0 } else { number(r, "/filesize") as u64 },
            ..Item::default()
        })
    }).collect();
    Page { found, more: number(answer, "/page_count") > number(answer, "/page") }
}

// NASA: https://images.nasa.gov/docs/images.nasa.gov_api_docs.pdf

const NASA_TERMS: &str = "https://www.nasa.gov/nasa-brand-center/images-and-media/";

fn nasa(q: &Query, _: &str, deadline: Instant) -> Result<Page, String> {
    // Films and sound need one more request each to learn their files.
    let size = if q.kind == "image" { PER_PAGE } else { 12 };
    let url = format!("https://images-api.nasa.gov/search?q={}&media_type={}&page={}&page_size={size}", encode(&q.text), q.kind, q.page);
    let answer = json(&net::ask(&url, &[], deadline)?)?;
    let more = list(&answer, "/collection/links").iter().any(|l| text(l, "/rel") == "next");
    let items = list(&answer, "/collection/items");
    if q.kind == "image" {
        return Ok(Page { found: items.iter().filter_map(|i| read_nasa(i, "image", nasa_image(i)?)).collect(), more });
    }
    let found = each(items, |i| {
        let id = text(i, "/data/0/nasa_id");
        if id.is_empty() { return None; }
        let files = json(&net::ask(&format!("https://images-api.nasa.gov/asset/{}", encode(&id)), &[], deadline).ok()?).ok()?;
        read_nasa(i, &q.kind, Item { url: nasa_file(&files, &q.kind)?, ..Item::default() })
    });
    if found.is_empty() && !items.is_empty() { return Err("did not answer in time".into()); }
    Ok(Page { found, more })
}

fn nasa_image(item: &Value) -> Option<Item> {
    let files = list(item, "/links").iter().map(|l| Item {
        url: tidy_url(&text(l, "/href")), width: whole(l, "/width"), height: whole(l, "/height"), bytes: number(l, "/size") as u64, ..Item::default()
    }).filter(|f| has_ending(&f.url, &["jpg", "jpeg", "png"]));
    let area = |f: &Item| u64::from(f.width) * u64::from(f.height);
    let (light, heavy): (Vec<Item>, Vec<Item>) = files.partition(|f| f.bytes <= COMFORTABLE_IMAGE && f.width <= 5000);
    light.into_iter().max_by_key(area).or_else(|| heavy.into_iter().min_by_key(area))
}

fn nasa_file(files: &Value, kind: &str) -> Option<String> {
    let urls: Vec<String> = list(files, "/collection/items").iter().map(|f| tidy_url(&text(f, "/href"))).collect();
    // "large" is a full HD version; "orig" can be a master of several gigabytes.
    let order: &[&str] = if kind == "video" { &["~large.mp4", "~medium.mp4", "~orig.mp4", "~mobile.mp4", "~small.mp4", ".mp4"] }
        else { &["~128k.mp3", ".mp3", ".m4a", ".wav"] };
    order.iter().find_map(|end| urls.iter().find(|u| u.to_ascii_lowercase().ends_with(end))).cloned()
}

fn read_nasa(item: &Value, kind: &str, file: Item) -> Option<Found> {
    let data = item.pointer("/data/0")?;
    let id = text(data, "/nasa_id");
    let maker = [text(data, "/photographer"), text(data, "/secondary_creator")].into_iter().find(|s| !s.trim().is_empty()).unwrap_or_default();
    // NASA's terms cover its own work; pictures it only shows are marked with their owner's name.
    let words = format!("{maker} {} {}", text(data, "/description"), text(data, "/title"));
    let (licence, note) = if names_other_owner(&words) {
        (Licence { url: NASA_TERMS.into(), ..Licence::unknown() }, "The description names another owner.")
    } else {
        (Licence::named("NASA media guidelines", NASA_TERMS, true), "Do not suggest that NASA endorses you. Logos and recognisable people need permission in advertising.")
    };
    let author = if maker.is_empty() { "NASA".into() } else if maker.contains("NASA") { maker } else { format!("NASA / {maker}") };
    let small = list(item, "/links").iter().find(|l| text(l, "/rel") == "preview").map(|l| tidy_url(&text(l, "/href"))).unwrap_or_default();
    found("nasa", kind, licence, Item {
        title: text(data, "/title"),
        author,
        page: format!("https://images.nasa.gov/details/{}", encode(&id)),
        thumb: small,
        note: note.into(),
        id,
        ..file
    })
}

fn names_other_owner(text: &str) -> bool {
    let lower = text.to_lowercase();
    if ["copyright", "\u{a9}", "(c)", "courtesy", "all rights reserved", "getty", "associated press", "used with permission", "used by permission"]
        .iter().any(|sign| lower.contains(sign)) { return true; }
    text.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "ESA" | "JAXA" | "CSA" | "ESO" | "Roscosmos" | "SpaceX" | "STScI" | "AURA" | "Boeing"))
}

fn has_ending(url: &str, endings: &[&str]) -> bool {
    let lower = url.to_ascii_lowercase();
    endings.iter().any(|e| lower.strip_suffix(e).is_some_and(|rest| rest.ends_with('.')))
}

// Internet Archive: https://archive.org/advancedsearch.php and https://archive.org/developers/md-read.html

fn archive(q: &Query, _: &str, deadline: Instant) -> Result<Page, String> {
    const ROWS: u32 = 40;
    let media = match q.kind.as_str() { "video" => "movies", other => other };
    // Only plain words, in lower case, so nothing acts as a search operator.
    let words: String = q.text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    if words.trim().is_empty() { return Ok(Page { found: Vec::new(), more: false }); }
    // Items without a stated licence, and collections of re-uploaded material,
    // are left out: their real terms cannot be told.
    let query = format!("({}) AND mediatype:{media} AND licenseurl:* AND NOT collection:(opensource_movies OR opensource_audio OR opensource_image OR opensource_media OR opensource OR mirrortube OR social-media-video OR vhsvault OR podcasts OR radioprograms) AND NOT access-restricted-item:true",
        words.split_whitespace().collect::<Vec<_>>().join(" "));
    let url = format!("https://archive.org/advancedsearch.php?q={}&fl[]=identifier&fl[]=title&fl[]=creator&fl[]=licenseurl&rows={ROWS}&page={}&output=json", encode(&query), q.page);
    let answer = json(&net::ask(&url, &[], deadline)?)?;
    if answer.pointer("/response/docs").is_none() { return Err("could not run this search; try simpler words".into()); }
    let docs: Vec<&Value> = list(&answer, "/response/docs").iter()
        .filter(|d| !q.commercial || Licence::read("", &text(d, "/licenseurl")).commercial).take(12).collect();
    let more = number(&answer, "/response/numFound") > f64::from(q.page) * f64::from(ROWS);
    let found = each(&docs, |d| {
        let files = net::ask(&format!("https://archive.org/metadata/{}/files?count=400", encode(&text(d, "/identifier"))), &[], deadline).ok()?;
        read_archive(d, &json(&files).ok()?, &q.kind)
    });
    if found.is_empty() && !docs.is_empty() { return Err("did not answer in time".into()); }
    Ok(Page { found, more })
}

fn read_archive(doc: &Value, files: &Value, kind: &str) -> Option<Found> {
    let id = text(doc, "/identifier");
    if id.is_empty() { return None; }
    let (endings, limit): (&[&str], u64) = match kind {
        "video" => (&["mp4", "webm", "ogv"], 400 << 20),
        "audio" => (&["mp3", "ogg", "flac", "wav"], 60 << 20),
        _ => (&["jpg", "jpeg", "png", "gif"], COMFORTABLE_IMAGE),
    };
    let usable = list(files, "/result").iter().filter(|f| {
        let name = text(f, "/name");
        has_ending(&name, endings) && !name.contains("__ia_thumb") && !name.contains(".thumbs/") && !name.contains("_thumb.")
            && !matches!(text(f, "/format").as_str(), "Thumbnail" | "Item Tile" | "Spectrogram")
            && (1.0..=limit as f64).contains(&number(f, "/size"))
            && whole(f, "/height") <= if kind == "video" { 1080 } else { u32::MAX }
    });
    let place = |f: &Value| endings.iter().position(|e| has_ending(&text(f, "/name"), &[e])).unwrap_or(endings.len());
    let file = if kind == "audio" { usable.min_by_key(|f| place(f)) } else {
        // Largest picture first; among equals, the format that plays most widely.
        usable.max_by_key(|f| (whole(f, "/height"), if kind == "image" { number(f, "/size") as u64 } else { 0 }, usize::MAX - place(f)))
    }?;
    let title = [if kind == "audio" { text(file, "/title") } else { String::new() }, text(doc, "/title"), id.clone()].into_iter().find(|t| !t.trim().is_empty())?;
    found("archive", kind, Licence::read("", &text(doc, "/licenseurl")), Item {
        title,
        author: text(doc, "/creator"),
        page: format!("https://archive.org/details/{}", encode(&id)),
        thumb: if kind == "audio" { String::new() } else { format!("https://archive.org/services/img/{}", encode(&id)) },
        url: format!("https://archive.org/download/{}/{}", encode(&id), encode_path(&text(file, "/name"))),
        width: whole(file, "/width"),
        height: whole(file, "/height"),
        duration: number(file, "/length"),
        bytes: number(file, "/size") as u64,
        note: "The uploader states this licence; check it on the page.".into(),
        id,
        ..Item::default()
    })
}

// Pexels: https://www.pexels.com/api/documentation/

fn pexels(q: &Query, key: &str, deadline: Instant) -> Result<Page, String> {
    let path = if q.kind == "video" { "videos/search" } else { "search" };
    let url = format!("https://api.pexels.com/v1/{path}?query={}&page={}&per_page={PER_PAGE}", encode(&q.text), q.page);
    Ok(read_pexels(&json(&net::ask(&url, &[format!("Authorization: {key}")], deadline)?)?, &q.kind))
}

fn read_pexels(answer: &Value, kind: &str) -> Page {
    let licence = || Licence::named("Pexels License", "https://www.pexels.com/license/", true);
    let found = if kind == "video" {
        list(answer, "/videos").iter().filter_map(|v| {
            let file = best_file(list(v, "/video_files").iter().filter(|f| text(f, "/file_type") == "video/mp4").map(|f| Item {
                url: tidy_url(&text(f, "/link")), width: whole(f, "/width"), height: whole(f, "/height"), bytes: number(f, "/size") as u64, ..Item::default()
            }))?;
            let page = tidy_url(&text(v, "/url"));
            found("pexels", kind, licence(), Item {
                id: text(v, "/id"), title: title_from_page(&page), author: text(v, "/user/name"), page,
                thumb: tidy_url(&text(v, "/image")), duration: number(v, "/duration"), ..file
            })
        }).collect()
    } else {
        list(answer, "/photos").iter().filter_map(|p| {
            let (width, height) = (whole(p, "/width"), whole(p, "/height"));
            // "large2x" fits in 1880 x 1300: right for a wide picture, too small for a tall one.
            let wide = width >= height && !text(p, "/src/large2x").is_empty();
            let shrink = (1880.0 / f64::from(width.max(1))).min(1300.0 / f64::from(height.max(1))).min(1.0);
            let size = |n: u32| if wide { (f64::from(n) * shrink).round() as u32 } else { n };
            found("pexels", kind, licence(), Item {
                id: text(p, "/id"),
                title: text(p, "/alt"),
                author: text(p, "/photographer"),
                page: tidy_url(&text(p, "/url")),
                thumb: tidy_url(&text(p, "/src/medium")),
                url: tidy_url(&text(p, if wide { "/src/large2x" } else { "/src/original" })),
                width: size(width),
                height: size(height),
                ..Item::default()
            })
        }).collect()
    };
    Page { found, more: !text(answer, "/next_page").is_empty() }
}

/// The largest file up to full HD, or the smallest one when all are larger.
fn best_file(files: impl Iterator<Item = Item>) -> Option<Item> {
    let area = |f: &Item| u64::from(f.width) * u64::from(f.height);
    let (fits, large): (Vec<Item>, Vec<Item>) = files.filter(|f| !f.url.is_empty()).partition(|f| f.width.min(f.height) <= 1080);
    fits.into_iter().max_by_key(area).or_else(|| large.into_iter().min_by_key(area))
}

/// Pexels gives videos no title, but their address ends in one: ".../video/lava-flow-123/".
fn title_from_page(page: &str) -> String {
    let slug = page.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let words: Vec<&str> = slug.split('-').filter(|w| !w.is_empty() && !w.bytes().all(|b| b.is_ascii_digit())).collect();
    capital(&words.join(" "))
}

fn capital(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

// Pixabay: https://pixabay.com/api/docs/

fn pixabay(q: &Query, key: &str, deadline: Instant) -> Result<Page, String> {
    let path = if q.kind == "video" { "videos/" } else { "" };
    let words: String = q.text.chars().take(100).collect();
    // This API only takes the key in the address, which still goes to curl on stdin.
    let url = format!("https://pixabay.com/api/{path}?key={}&q={}&page={}&per_page={PER_PAGE}&safesearch=true", encode(key), encode(&words), q.page);
    let answer = net::ask(&url, &[], deadline).map_err(|e| if e.contains("HTTP 400") { "refused the request; check that the key is right".into() } else { e })?;
    let mut page = read_pixabay(&json(&answer)?, &q.kind);
    page.more = page.more && !page.found.is_empty() && f64::from(q.page * PER_PAGE) < number(&json(&answer)?, "/totalHits");
    Ok(page)
}

fn read_pixabay(answer: &Value, kind: &str) -> Page {
    let found = list(answer, "/hits").iter().filter_map(|h| {
        let (file, thumb) = if kind == "video" {
            let version = |name: &str| Item {
                url: tidy_url(&text(h, &format!("/videos/{name}/url"))), width: whole(h, &format!("/videos/{name}/width")),
                height: whole(h, &format!("/videos/{name}/height")), bytes: number(h, &format!("/videos/{name}/size")) as u64, ..Item::default()
            };
            let thumb = ["small", "tiny", "medium"].iter().map(|n| text(h, &format!("/videos/{n}/thumbnail"))).find(|t| !t.is_empty()).unwrap_or_default();
            (best_file(["large", "medium", "small", "tiny"].iter().map(|n| version(n)))?, thumb)
        } else {
            let (width, height) = (whole(h, "/imageWidth"), whole(h, "/imageHeight"));
            // The full HD version is only offered to approved accounts; the other is at most 1280 px.
            let full = text(h, "/fullHDURL");
            let (url, side) = if full.is_empty() { (text(h, "/largeImageURL"), 1280.0) } else { (full, 1920.0) };
            let shrink = (side / f64::from(width.max(height).max(1))).min(1.0);
            let size = |n: u32| (f64::from(n) * shrink).round() as u32;
            (Item { url: tidy_url(&url), width: size(width), height: size(height), ..Item::default() }, text(h, "/webformatURL"))
        };
        found("pixabay", kind, Licence::named("Pixabay Content License", "https://pixabay.com/service/license-summary/", true), Item {
            id: text(h, "/id"),
            title: capital(&text(h, "/tags")),
            author: text(h, "/user"),
            page: tidy_url(&text(h, "/pageURL")),
            thumb: tidy_url(&thumb),
            duration: number(h, "/duration"),
            ..file
        })
    }).collect();
    Page { found, more: true }
}

// Freesound: https://freesound.org/docs/api/

fn freesound(q: &Query, key: &str, deadline: Instant) -> Result<Page, String> {
    let url = format!("https://freesound.org/apiv2/search/?query={}&page={}&page_size={}&fields=id,name,username,license,url,duration,previews", encode(&q.text), q.page, PER_PAGE * 2);
    Ok(read_freesound(&json(&net::ask(&url, &[format!("Authorization: Token {key}")], deadline)?)?))
}

fn read_freesound(answer: &Value) -> Page {
    let found = list(answer, "/results").iter().filter_map(|r| {
        // Older answers give a licence's address, newer ones its name.
        let licence = text(r, "/license");
        let licence = if licence.starts_with("http") { Licence::read("", &licence) }
            else if licence.starts_with("Attribution") { Licence::read(&format!("Creative Commons {licence}"), "") }
            else { Licence::read(&licence, "") };
        let duration = number(r, "/duration");
        found("freesound", "audio", licence, Item {
            id: text(r, "/id"),
            title: text(r, "/name"),
            author: text(r, "/username"),
            page: tidy_url(&text(r, "/url")),
            // Originals need the user to sign in; this preview is a 128 kbit/s MP3.
            url: tidy_url(&text(r, "/previews/preview-hq-mp3")),
            duration,
            bytes: (duration * 16_000.0) as u64,
            ..Item::default()
        })
    }).collect();
    Page { found, more: !text(answer, "/next").is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn commons_page(info: Value) -> Value {
        json!({"continue": {"gsroffset": 20}, "query": {"pages": [{"pageid": 7, "index": 1, "title": "File:Tavurvur volcano.jpg", "imageinfo": [info]}]}})
    }

    #[test]
    fn commons_images_use_a_rendered_size() {
        let page = read_commons(&commons_page(json!({
            "size": 3262652, "width": 3844, "height": 2544, "mime": "image/jpeg",
            "url": "https://upload.wikimedia.org/wikipedia/commons/e/e6/Tavurvur.jpg?utm_source=x",
            "thumburl": "https://thumb.wikimedia.org/wikipedia/commons/thumb/e/e6/Tavurvur.jpg/500px-Tavurvur.jpg?utm_source=x",
            "descriptionurl": "https://commons.wikimedia.org/wiki/File:Tavurvur.jpg",
            "extmetadata": {"Artist": {"value": "<a href=\"x\">Taro Taylor</a>"}, "LicenseShortName": {"value": "CC BY 2.0"},
                "LicenseUrl": {"value": "https://creativecommons.org/licenses/by/2.0"}}
        })), "image");
        assert!(page.more);
        let i = &page.found[0].item;
        assert!(page.found[0].commercial && i.editable);
        assert_eq!(i.url, "https://thumb.wikimedia.org/wikipedia/commons/thumb/e/e6/Tavurvur.jpg/1920px-Tavurvur.jpg");
        assert_eq!((i.width, i.height), (1920, 1271));
        assert_eq!((i.title.as_str(), i.author.as_str(), i.license.as_str()), ("Tavurvur volcano", "Taro Taylor", "CC BY 2.0"));
        assert!(!i.thumb.contains("utm"));
    }

    #[test]
    fn commons_formats_that_need_converting() {
        let make = |mime: &str, name: &str, thumb: &str, width: u32| read_commons(&commons_page(json!({
            "size": 900, "width": width, "height": width, "mime": mime, "url": format!("https://upload.wikimedia.org/a/{name}"),
            "thumburl": format!("https://thumb.wikimedia.org/thumb/a/{name}/{thumb}")})), "image").found.pop().map(|f| f.item);
        assert!(make("image/svg+xml", "a.svg", "500px-a.svg.png", 100).unwrap().url.ends_with("/1920px-a.svg.png"));
        let tiff = make("image/tiff", "a.tif", "lossy-page1-500px-a.tif.jpg", 1500).unwrap();
        assert!(tiff.url.ends_with("/lossy-page1-1280px-a.tif.jpg") && tiff.width == 1280);
        let small = make("image/png", "a.png", "a.png", 300).unwrap();
        assert!(small.url.ends_with("/a/a.png") && small.license == "Unknown");
    }

    #[test]
    fn commons_video_and_audio_versions() {
        let info = json!({"size": 101974016, "width": 3840, "height": 2160, "duration": 100, "mime": "video/webm", "url": "https://upload.wikimedia.org/v.webm",
            "derivatives": [
                {"src": "https://upload.wikimedia.org/v.240p.webm", "type": "video/webm; codecs=\"vp9\"", "width": 426, "height": 240, "bandwidth": 92576},
                {"src": "https://upload.wikimedia.org/v.1080p.webm", "type": "video/webm; codecs=\"vp9\"", "width": 1920, "height": 1080, "bandwidth": 2339400},
                {"src": "https://upload.wikimedia.org/v.2160p.webm", "type": "video/webm; codecs=\"vp9\"", "width": 3840, "height": 2160, "bandwidth": 9339400}]});
        let v = commons_video(&info).unwrap();
        assert_eq!((v.url.as_str(), v.bytes), ("https://upload.wikimedia.org/v.1080p.webm", 29242500));
        let audio = json!({"mime": "application/ogg", "url": "https://upload.wikimedia.org/a.ogg", "duration": 8,
            "derivatives": [{"src": "https://upload.wikimedia.org/a.ogg.mp3", "type": "audio/mpeg", "bandwidth": 128000}]});
        assert_eq!(commons_audio(&audio).unwrap().url, "https://upload.wikimedia.org/a.ogg.mp3");
        assert!(commons_audio(&json!({"mime": "audio/midi", "url": "https://upload.wikimedia.org/a.mid"})).is_none());
    }

    #[test]
    fn openverse_answers() {
        let page = read_openverse(&json!({"page_count": 3, "page": 1, "results": [
            {"id": "a", "title": "Volcano", "foreign_landing_url": "https://www.flickr.com/p/1", "url": "http://live.staticflickr.com/1_b.jpg", "creator": "NASA Goddard",
             "license": "by", "license_version": "2.0", "license_url": "https://creativecommons.org/licenses/by/2.0/", "height": 576, "width": 1024, "thumbnail": "https://api.openverse.org/v1/images/a/thumb/"},
            {"id": "b", "title": null, "url": "https://cdn.freesound.org/b.mp3", "source": "freesound", "license": "by-nc-nd", "license_version": "4.0", "license_url": null, "duration": 62861, "filesize": 14844242}]}), "image");
        assert!(page.more);
        assert!(page.found[0].item.url.starts_with("https://live."));
        let b = &page.found[1];
        assert_eq!((b.item.license.as_str(), b.commercial, b.item.editable, b.item.title.as_str()), ("CC BY-NC-ND 4.0", false, false, "Untitled"));
        assert!((b.item.duration - 62.861).abs() < 1e-9 && b.item.bytes == 0);
    }

    #[test]
    fn nasa_answers() {
        let item = json!({"data": [{"nasa_id": "PIA 1", "title": "Volcano", "secondary_creator": "NASA/JPL/ASU", "description": "Lava on Mars"}], "links": [
            {"href": "https://images-assets.nasa.gov/image/PIA 1/PIA 1~medium.jpg", "rel": "alternate", "width": 585, "size": 92000, "height": 1280},
            {"href": "https://images-assets.nasa.gov/image/PIA 1/PIA 1~thumb.jpg", "rel": "preview", "width": 292, "size": 23000, "height": 640},
            {"href": "https://images-assets.nasa.gov/image/PIA 1/PIA 1~large.jpg", "rel": "alternate", "width": 1334, "size": 432000, "height": 2916},
            {"href": "https://images-assets.nasa.gov/image/PIA 1/PIA 1~orig.tif", "rel": "canonical", "width": 9000, "size": 99432000, "height": 9000}]});
        let f = read_nasa(&item, "image", nasa_image(&item).unwrap()).unwrap();
        assert!(f.commercial);
        assert_eq!(f.item.url, "https://images-assets.nasa.gov/image/PIA%201/PIA%201~large.jpg");
        assert_eq!(f.item.author, "NASA/JPL/ASU");
        let mut other = item.clone();
        other["data"][0]["description"] = json!("Image copyright A. Person, shown with permission");
        let f = read_nasa(&other, "image", nasa_image(&other).unwrap()).unwrap();
        assert!(!f.commercial && f.item.license == "Unknown");
        let files = json!({"collection": {"items": [{"href": "http://images-assets.nasa.gov/v~orig.mp4"}, {"href": "http://images-assets.nasa.gov/v~large.mp4"}, {"href": 5}]}});
        assert_eq!(nasa_file(&files, "video").unwrap(), "https://images-assets.nasa.gov/v~large.mp4");
        assert!(nasa_file(&files, "audio").is_none());
    }

    #[test]
    fn archive_answers() {
        let doc = json!({"identifier": "a-month-later", "title": "A month later", "creator": ["Someone", "Else"], "licenseurl": "https://creativecommons.org/licenses/by/4.0/"});
        let files = json!({"result": [
            {"name": "__ia_thumb.jpg", "size": "5516", "format": "Item Tile"},
            {"name": "film master.mov", "size": "1575202577", "format": "QuickTime", "width": "1920", "height": "1440"},
            {"name": "sub/film.mp4", "size": "97521941", "format": "h.264", "length": "1036.73", "width": "640", "height": "480"},
            {"name": "sub/film.ogv", "size": "47521941", "format": "Ogg Video", "length": "17:16", "width": "640", "height": "480"},
            {"name": "x.thumbs/film_1.jpg", "size": "62021", "format": "Thumbnail"}, null, 3]});
        let f = read_archive(&doc, &files, "video").unwrap();
        assert_eq!(f.item.url, "https://archive.org/download/a-month-later/sub/film.mp4");
        assert_eq!((f.item.author.as_str(), f.item.height, f.commercial), ("Someone", 480, true));
        assert!(f.item.note.contains("check it"));
        assert!(read_archive(&doc, &files, "image").is_none());
        assert_eq!(clock("17:16"), 1036.0);
    }

    #[test]
    fn keyed_providers() {
        let page = read_pexels(&json!({"next_page": "https://api.pexels.com/v1/search?page=2", "photos": [
            {"id": 5, "width": 5472, "height": 3648, "url": "https://www.pexels.com/photo/x-5/", "photographer": "Ana", "alt": "Lava", "src": {"original": "https://images.pexels.com/5.jpeg", "large2x": "https://images.pexels.com/5.jpeg?w=940&dpr=2", "medium": "https://images.pexels.com/5.jpeg?h=350"}},
            {"id": 6, "width": 3000, "height": 4000, "src": {"original": "https://images.pexels.com/6.jpeg", "large2x": "https://images.pexels.com/6.jpeg?w=940"}}]}), "image");
        assert_eq!((page.found[0].item.width, page.found[0].item.height), (1880, 1253));
        assert_eq!(page.found[1].item.url, "https://images.pexels.com/6.jpeg");
        assert!(page.more && page.found[0].item.license == "Pexels License");

        let page = read_pexels(&json!({"videos": [{"id": 9, "url": "https://www.pexels.com/video/lava-flow-at-night-9/", "duration": 12, "image": "https://images.pexels.com/9.jpeg", "user": {"name": "Bo"}, "video_files": [
            {"file_type": "video/mp4", "width": 3840, "height": 2160, "link": "https://videos.pexels.com/9-uhd.mp4"},
            {"file_type": "video/mp4", "width": 1920, "height": 1080, "link": "https://videos.pexels.com/9-hd.mp4"},
            {"file_type": "video/mp4", "width": null, "height": null, "link": "https://videos.pexels.com/9.m3u8"}]}]}), "video");
        assert_eq!((page.found[0].item.title.as_str(), page.found[0].item.url.as_str()), ("Lava flow at night", "https://videos.pexels.com/9-hd.mp4"));

        let page = read_pixabay(&json!({"hits": [{"id": 1, "tags": "volcano, lava", "user": "cy", "imageWidth": 6000, "imageHeight": 4000, "largeImageURL": "https://pixabay.com/get/1_1280.jpg", "webformatURL": "https://pixabay.com/get/1_640.jpg"}]}), "image");
        assert_eq!((page.found[0].item.title.as_str(), page.found[0].item.width), ("Volcano, lava", 1280));
        let page = read_pixabay(&json!({"hits": [{"id": 2, "videos": {"large": {"url": "", "width": 0, "height": 0}, "medium": {"url": "https://cdn.pixabay.com/2.mp4", "width": 1280, "height": 720, "size": 9, "thumbnail": "https://cdn.pixabay.com/2.jpg"}}}]}), "video");
        assert_eq!((page.found[0].item.height, page.found[0].item.thumb.as_str()), (720, "https://cdn.pixabay.com/2.jpg"));

        let page = read_freesound(&json!({"next": null, "results": [
            {"id": 3, "name": "boom.wav", "username": "di", "license": "Attribution NonCommercial", "duration": 2.0, "url": "https://freesound.org/people/di/sounds/3/", "previews": {"preview-hq-mp3": "https://cdn.freesound.org/3-hq.mp3"}},
            {"id": 4, "license": "http://creativecommons.org/publicdomain/zero/1.0/", "previews": {"preview-hq-mp3": "https://cdn.freesound.org/4-hq.mp3"}}, {"id": 5}]}));
        assert_eq!(page.found.iter().map(|f| (f.item.license.as_str(), f.commercial)).collect::<Vec<_>>(), [("CC BY-NC", false), ("CC0", true)]);
        assert!(!page.more);
    }

    /// Any JSON at all must be survivable.
    #[test]
    fn odd_json_does_not_panic() {
        let odd = [json!(null), json!([]), json!("x"), json!({"query": {"pages": {"1": 2}}}), json!({"query": {"pages": [null, {"imageinfo": []}, {"imageinfo": [{"url": 1, "thumburl": {}, "width": -5, "height": 1e300}], "pageid": 1}]}}),
            json!({"results": [null, 1, {"id": [], "url": ["https://a.org"]}], "page_count": "many"}), json!({"hits": {"a": 1}, "photos": [{"id": {}, "width": "NaN", "src": 1}], "videos": [{"video_files": "x"}], "result": [[]]})];
        for v in &odd {
            for kind in ["image", "video", "audio"] {
                read_commons(v, kind);
                read_openverse(v, kind);
                read_pexels(v, kind);
                read_pixabay(v, kind);
                read_archive(v, v, kind);
                nasa_file(v, kind);
                read_nasa(v, kind, Item::default());
            }
            nasa_image(v);
            read_freesound(v);
        }
    }

    #[test]
    fn every_kind_has_a_provider_that_needs_no_key() {
        for kind in ["image", "video", "audio"] {
            assert!(SOURCES.iter().filter(|s| s.key_name.is_empty() && s.kinds.contains(&kind)).count() >= 3);
        }
        assert!(providers().iter().all(|p| p.needs_key == !p.key_url.is_empty()));
    }
}
