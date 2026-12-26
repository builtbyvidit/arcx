//! Attribution text to paste under a finished video.

use arcx_core::project::{Credit, Project};

/// One line for each stock work that a clip uses, in the order they appear.
/// Empty when nothing needs a credit.
pub fn credits(project: &Project) -> String {
    let mut clips: Vec<_> = project.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.src.as_deref().map(|src| (c.start, src))).collect();
    clips.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut lines: Vec<String> = Vec::new();
    for (_, src) in clips {
        let credit = project.credits.get(src).or_else(|| project.credits.iter().find(|(k, _)| same_file(k, src)).map(|(_, c)| c));
        if let Some(line) = credit.map(line).filter(|l| !l.is_empty() && !lines.contains(l)) { lines.push(line); }
    }
    lines.join("\n")
}

/// "media\a.jpg", "./media/a.jpg" and "media/a.jpg" are one file.
fn same_file(a: &str, b: &str) -> bool {
    let tidy = |s: &str| { let s = s.replace('\\', "/"); s.trim_start_matches("./").to_string() };
    tidy(a) == tidy(b)
}

fn line(c: &Credit) -> String {
    let one = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (title, author, source, page) = (one(&c.title), one(&c.author), one(&c.source), one(&c.page));
    if [&title, &author, &source, &page].iter().all(|s| s.is_empty()) { return String::new(); }
    let mut out = if title.is_empty() { "Untitled".into() } else { format!("\"{}\"", title.replace('"', "'")) };
    if !author.is_empty() { out += &format!(" by {author}"); }
    if !source.is_empty() && !author.contains(&source) { out += &format!(", from {source}"); }
    let (license, url) = (one(&c.license), one(&c.license_url));
    out += &match (license.as_str(), url.as_str()) {
        ("" | "Unknown", _) => ". Licence: unknown".to_string(),
        (name, "") => format!(". Licence: {name}"),
        (name, url) => format!(". Licence: {name} ({url})"),
    };
    if !page.is_empty() { out += &format!(". {page}"); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_used_files_once_each_in_order() {
        let lava = json!({"title": "Lava\nflow", "author": "Taro Taylor", "license": "CC BY 2.0", "licenseUrl": "https://creativecommons.org/licenses/by/2.0/", "source": "Wikimedia Commons", "page": "https://commons.wikimedia.org/wiki/File:Lava.jpg"});
        let p = json!({"arcx": 1, "width": 64, "height": 64, "tracks": [
            {"clips": [{"type": "image", "src": "media/lava.jpg", "start": 5, "duration": 1}, {"type": "image", "src": "media/lava-2.jpg", "start": 9, "duration": 1}, {"type": "image", "src": "media/own.jpg", "duration": 1}]},
            {"clips": [{"type": "audio", "src": "media/wind.mp3", "start": 1, "duration": 9}]}],
            "credits": {"media/lava.jpg": lava, "media\\lava-2.jpg": lava,
                "media/wind.mp3": {"title": "Wind", "author": "", "license": "", "source": "Freesound", "page": ""},
                "media/unused.jpg": {"title": "Unused", "author": "X", "license": "CC0", "source": "Pexels", "page": ""}}});
        let p = Project::parse(&p.to_string()).unwrap();
        assert_eq!(credits(&p), "\"Wind\", from Freesound. Licence: unknown\n\"Lava flow\" by Taro Taylor, from Wikimedia Commons. Licence: CC BY 2.0 (https://creativecommons.org/licenses/by/2.0/). https://commons.wikimedia.org/wiki/File:Lava.jpg");
    }

    #[test]
    fn nothing_to_credit() {
        let p = Project::parse(r#"{"arcx": 1, "width": 64, "height": 64}"#).unwrap();
        assert_eq!(credits(&p), "");
    }
}
