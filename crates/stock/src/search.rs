//! Asks every suitable provider at once and merges what they find.

use crate::cache;
use crate::providers::{Found, Source, SOURCES};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const TIME_LIMIT: Duration = Duration::from_secs(8);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub text: String,
    /// "image", "video" or "audio".
    pub kind: String,
    /// One provider's id, or all of them.
    pub provider: Option<String>,
    /// Leave out works whose licence is unknown or forbids commercial use.
    pub commercial: bool,
    /// Counts from 1.
    pub page: u32,
}

impl Default for Query {
    fn default() -> Query { Query { text: String::new(), kind: "image".into(), provider: None, commercial: false, page: 1 } }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: String,
    /// The provider's id.
    pub provider: String,
    pub kind: String,
    pub title: String,
    pub author: String,
    pub license: String,
    pub license_url: String,
    pub page: String,
    /// A small preview picture; empty for audio.
    pub thumb: String,
    pub url: String,
    /// 0 when the provider does not say; the same goes for duration and bytes.
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub bytes: u64,
    /// False when the licence forbids changing the work, which editing does.
    pub editable: bool,
    /// What the licence asks for or forbids, for the person choosing.
    pub note: String,
}

impl Default for Item {
    fn default() -> Item {
        let s = String::new;
        Item {
            id: s(), provider: s(), kind: s(), title: s(), author: s(), license: "Unknown".into(), license_url: s(), page: s(), thumb: s(), url: s(),
            width: 0, height: 0, duration: 0.0, bytes: 0, editable: true, note: s(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Results {
    pub items: Vec<Item>,
    /// Providers that failed, and anything else worth telling the person.
    pub warnings: Vec<String>,
    pub more: bool,
}

pub fn search(q: &Query) -> Result<Results, String> {
    let q = Query { text: q.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect(), page: q.page.clamp(1, 500), ..q.clone() };
    if q.text.is_empty() { return Err("Type something to search for.".into()); }
    let sources = choose(&q)?;
    let answers = std::thread::scope(|s| {
        let running: Vec<_> = sources.iter().map(|source| s.spawn(|| ask(source, &q))).collect();
        running.into_iter().map(|r| r.join().unwrap_or_else(|_| Err("gave an answer ArcX could not handle".into()))).collect::<Vec<_>>()
    });
    let mut results = Results::default();
    let mut lists = Vec::new();
    for (source, answer) in sources.iter().zip(answers) {
        match answer {
            Ok(page) => { results.more |= page.more; lists.push(page.items); }
            Err(why) => results.warnings.push(format!("{} {why}.", source.name)),
        }
    }
    results.items = interleave(lists);
    if results.items.iter().any(|i| !i.editable) {
        results.warnings.push("Some results are marked \"No derivatives\": their licence does not allow editing.".into());
    }
    Ok(results)
}

/// The providers for a search. Ones that lack a key are skipped, unless asked for by name.
fn choose(q: &Query) -> Result<Vec<&'static Source>, String> {
    if !["image", "video", "audio"].contains(&q.kind.as_str()) {
        return Err(format!("Cannot search for \"{}\". Choose image, video or audio.", q.kind));
    }
    let named = q.provider.as_deref().filter(|p| !p.is_empty() && *p != "all");
    let Some(id) = named else {
        return Ok(SOURCES.iter().filter(|s| s.kinds.contains(&q.kind.as_str()) && (s.key_name.is_empty() || !s.key().is_empty())).collect());
    };
    let Some(source) = SOURCES.iter().find(|s| s.id == id) else {
        return Err(format!("There is no provider \"{id}\". Choose one of: {}.", SOURCES.iter().map(|s| s.id).collect::<Vec<_>>().join(", ")));
    };
    if !source.kinds.contains(&q.kind.as_str()) {
        return Err(format!("{} has no {} search. It offers: {}.", source.name, q.kind, source.kinds.join(", ")));
    }
    if !source.key_name.is_empty() && source.key().is_empty() {
        let about = crate::providers::providers().into_iter().find(|p| p.id == id).map(|p| p.key_url).unwrap_or_default();
        return Err(format!("{} needs your own free key. Get one at {about} and set the environment variable {}.", source.name, source.key_name));
    }
    Ok(vec![source])
}

fn ask(source: &Source, q: &Query) -> Result<Results, String> {
    let name = format!("{}|{}|{}|{}|{}", source.id, q.kind, q.page, q.commercial, q.text.to_lowercase());
    if let Some(kept) = cache::get(&name) { return Ok(kept); }
    let page = (source.ask)(q, &source.key(), Instant::now() + TIME_LIMIT)?;
    let answer = Results { items: rank(page.found, q.commercial), warnings: Vec::new(), more: page.more };
    if !answer.items.is_empty() { cache::put(&name, &answer); }
    Ok(answer)
}

/// Drops what the search excludes, then puts works that can be edited and are
/// large enough for a video first, otherwise keeping the provider's order.
fn rank(found: Vec<Found>, commercial: bool) -> Vec<Item> {
    let mut items: Vec<Item> = found.into_iter().filter(|f| f.commercial || !commercial).map(|f| f.item).collect();
    items.sort_by_key(|i| {
        let short = i.width.min(i.height);
        let size = match short { 1080.. => 0, 0 | 700..=1079 => 1, _ => 2 };
        (!i.editable, if i.kind == "audio" { 0 } else { size })
    });
    items
}

/// One from each provider in turn, without repeats.
fn interleave(lists: Vec<Vec<Item>>) -> Vec<Item> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for _ in 0..longest {
        for item in lists.iter_mut().filter_map(Iterator::next) {
            if seen.insert(item.url.clone()) { out.push(item); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, width: u32, height: u32) -> Item {
        Item { id: id.into(), kind: "image".into(), url: format!("https://e.org/{id}"), width, height, ..Item::default() }
    }

    #[test]
    fn results_take_turns_without_repeats() {
        let merged = interleave(vec![vec![item("a1", 1, 1), item("a2", 1, 1), item("a3", 1, 1)], vec![item("b1", 1, 1), item("a2", 1, 1)], vec![]]);
        assert_eq!(merged.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["a1", "b1", "a2", "a3"]);
    }

    #[test]
    fn usable_sizes_come_first_and_commercial_filters() {
        let found = |i: Item, commercial| Found { item: i, commercial };
        let list = || vec![found(item("tiny", 300, 200), true), found(item("nc", 4000, 3000), false), found(item("hd", 1920, 1080), true),
            found(Item { editable: false, ..item("nd", 1920, 1080) }, true), found(item("unsaid", 0, 0), true)];
        let ids = |v: Vec<Item>| v.into_iter().map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(ids(rank(list(), false)), ["nc", "hd", "unsaid", "tiny", "nd"]);
        assert_eq!(ids(rank(list(), true)), ["hd", "unsaid", "tiny", "nd"]);
    }

    #[test]
    fn unusable_searches_explain_themselves() {
        let q = |kind: &str, provider: &str| Query { text: "x".into(), kind: kind.into(), provider: Some(provider.into()), ..Query::default() };
        assert!(search(&Query::default()).unwrap_err().contains("Type something"));
        assert!(search(&q("model", "")).unwrap_err().contains("image, video or audio"));
        assert!(search(&q("image", "nowhere")).unwrap_err().contains("commons"));
        assert!(search(&q("video", "openverse")).unwrap_err().contains("image, audio"));
        if std::env::var("PEXELS_API_KEY").is_err() {
            assert!(search(&q("image", "pexels")).unwrap_err().contains("PEXELS_API_KEY"));
        }
    }

    #[test]
    fn items_travel_as_camel_case_and_tolerate_gaps() {
        let text = serde_json::to_string(&item("a", 1, 2)).unwrap();
        assert!(text.contains("\"licenseUrl\"") && text.contains("\"editable\":true"));
        let back: Item = serde_json::from_str(r#"{"id": "z", "url": "https://e.org/z"}"#).unwrap();
        assert_eq!((back.license.as_str(), back.editable), ("Unknown", true));
    }

    fn live(provider: &str, kind: &str) -> Vec<Item> {
        let r = search(&Query { text: "volcano".into(), kind: kind.into(), provider: Some(provider.into()), commercial: true, page: 1 }).unwrap();
        println!("{provider} {kind}: {} items, more: {}, warnings: {:?}", r.items.len(), r.more, r.warnings);
        for i in r.items.iter().take(4) {
            println!("  {}x{} {:.0}s {} KB | {} | {} | {} | {}", i.width, i.height, i.duration, i.bytes / 1024, i.title, i.author, i.license, i.url);
        }
        assert!(!r.items.is_empty());
        assert!(r.items.iter().all(|i| i.url.starts_with("https://") && !i.license.contains("NC") && i.license != "Unknown"));
        r.items
    }

    fn live_download(provider: &str, kind: &str) {
        let items = live(provider, kind);
        // The smallest known file keeps the check light.
        let item = items.iter().min_by_key(|i| (i.bytes == 0, i.bytes, i.duration as u64)).unwrap();
        let dir = crate::text::test_dir(&format!("live-{provider}-{kind}"));
        let got = crate::fetch(item, &dir);
        println!("  downloaded: {got:?} {:?}", got.as_ref().ok().and_then(|g| std::fs::metadata(&g.file).ok()).map(|m| m.len()));
        std::fs::remove_dir_all(&dir).unwrap();
        got.unwrap();
    }

    #[test]
    #[ignore = "needs the network"]
    fn live_commons() { live_download("commons", "image"); live("commons", "video"); live("commons", "audio"); }

    #[test]
    #[ignore = "needs the network; Openverse allows ten searches a day"]
    fn live_openverse() { live_download("openverse", "image"); live_download("openverse", "audio"); }

    #[test]
    #[ignore = "needs the network"]
    fn live_nasa() { live_download("nasa", "image"); live("nasa", "video"); live("nasa", "audio"); }

    #[test]
    #[ignore = "needs the network"]
    fn live_archive() { live_download("archive", "image"); live("archive", "video"); live("archive", "audio"); }

    #[test]
    #[ignore = "needs the network"]
    fn live_together() {
        let start = Instant::now();
        let r = search(&Query { text: "volcano".into(), kind: "video".into(), commercial: true, ..Query::default() }).unwrap();
        println!("{} items in {:.1} s from {:?}, warnings {:?}", r.items.len(), start.elapsed().as_secs_f64(),
            r.items.iter().take(6).map(|i| i.provider.as_str()).collect::<Vec<_>>(), r.warnings);
        assert!(start.elapsed().as_secs_f64() < 10.0);
    }
}
