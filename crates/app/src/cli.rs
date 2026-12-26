//! Editing from a terminal, one plain command at a time. Each is turned into
//! the same operations the editor and agents use, and is one undo step.

use crate::studio::{media_kind, Failure, Studio};
use crate::{server, Args};
use arcx_core::project::{self, Clip, Ty};
use serde_json::{json, Map, Value};
use std::path::Path;

pub const HELP: &str = "\
  arcx list <project.json>                             the timeline, with clip ids
  arcx add <project.json> <type> [text|file|number] [name=value ...]
           [--at SECONDS] [--for SECONDS] [--track ID]
  arcx set <project.json> <clip> <name=value ...>      name= on its own clears it
  arcx move <project.json> <clip> <seconds> [--track ID]
  arcx trim <project.json> <clip> <start> <end>
  arcx split <project.json> <clip> <seconds>
  arcx rm <project.json> <clip ...> [--ripple]         --ripple closes the gap
  arcx undo <project.json>       arcx redo <project.json>
  arcx template <project.json> <id> [--palette ID] [--at SECONDS] [--for SECONDS] [slot=text ...]
  arcx subtitles <project.json> <file.srt|file.vtt> [--style ID]     read, or write if it does not exist
";

/// Values people type often, in a short form: `enter=rise:0.5`,
/// `effects=glow:0.6,grain`, `curve`, and keyframes as `scale@2=1.2:outQuart`.
fn value(name: &str, text: &str) -> Result<Value, Failure> {
    if text.is_empty() { return Ok(Value::Null); }
    let field = project::FIELDS.iter().find(|f| f.name == name);
    let json = || serde_json::from_str::<Value>(text).ok();
    let number = |s: &str| s.parse::<f64>().map_err(|_| Failure::from(format!("\"{s}\" in {name}={text} is not a number")));
    Ok(match field.map(|f| f.ty) {
        // Text stays text even if it looks like a number.
        Some(Ty::Str | Ty::Paint | Ty::Shadow | Ty::One(_) | Ty::Curve) => json!(text.replace("\\n", "\n")),
        Some(Ty::Move(_)) if !text.starts_with('{') => {
            let mut parts = text.split(':');
            let mut v = json!({"type": parts.next()});
            if let Some(d) = parts.next() { v["duration"] = json!(number(d)?); }
            if let Some(e) = parts.next() { v["ease"] = json!(e); }
            v
        }
        Some(Ty::Effects) if !text.starts_with('[') => json!(text.split(',').map(|e| {
            let mut parts = e.trim().split(':');
            let mut v = json!({"type": parts.next()});
            if let Some(a) = parts.next() { v["amount"] = json!(number(a)?); }
            if let Some(c) = parts.next() { v["color"] = json!(c); }
            Ok(v)
        }).collect::<Result<Vec<_>, Failure>>()?),
        Some(Ty::Data) if !text.starts_with('[') => crate::templates::data(text)?,
        _ => json().unwrap_or_else(|| json!(text)),
    })
}

/// Turns `name=value` words into properties, adding to the keyframes `clip` already has.
fn properties(words: &[&str], clip: Option<&Clip>) -> Result<Map<String, Value>, Failure> {
    let mut out = Map::new();
    let mut keys = clip.map_or(json!({}), |c| serde_json::to_value(&c.keys).expect("plain data"));
    for w in words {
        let (name, text) = w.split_once('=').ok_or_else(|| Failure::from(format!("write \"{w}\" as name=value")))?;
        let Some((name, t)) = name.split_once('@') else { out.insert(name.into(), value(name, text)?); continue };
        let t: f64 = t.parse().map_err(|_| Failure::from(format!("\"{t}\" in {w} is not a time")))?;
        let list = &mut keys[name];
        if !list.is_array() { *list = json!([]); }
        let list = list.as_array_mut().expect("made above");
        list.retain(|k| (k["t"].as_f64().unwrap_or(-1.0) - t).abs() > 1e-6);
        if !text.is_empty() {
            let (v, ease) = text.split_once(':').map_or((text, None), |(v, e)| (v, Some(e)));
            let mut key = json!({"t": t, "v": value(name, v)?});
            if let Some(e) = ease { key["ease"] = json!(e); }
            list.push(key);
            list.sort_by(|a, b| a["t"].as_f64().unwrap_or(0.0).total_cmp(&b["t"].as_f64().unwrap_or(0.0)));
        }
        if list.is_empty() { keys.as_object_mut().expect("an object").remove(name); }
        out.insert("keys".into(), keys.clone());
    }
    Ok(out)
}

/// Runs the command if it is one of these.
pub fn run(a: &Args, open: &dyn Fn() -> Result<Studio, Failure>) -> Result<Option<String>, Failure> {
    let command = a.plain.first().copied().unwrap_or("");
    if !["list", "add", "set", "move", "trim", "split", "rm", "undo", "redo", "template", "subtitles"].contains(&command) { return Ok(None); }
    let studio = open()?;
    let time = |n: usize, what: &str| -> Result<f64, Failure> { let s = a.at(n, what)?; s.parse().map_err(|_| format!("{what} must be a number of seconds, not \"{s}\"").into()) };
    let one = |label: &str, op: Value| studio.edit(label, "you", &[op]);
    let done = match command {
        "list" => return Ok(Some(timeline(&studio))),
        "add" => add(&studio, a)?,
        "set" => {
            let id = a.at(2, "the clip")?;
            a.at(3, "name=value")?;
            let project = studio.project().0;
            let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id);
            one(&format!("Change {id}"), json!({"op": "set", "id": id, "props": properties(&a.plain[3..], clip)?}))?;
            format!("Changed {id}")
        }
        "move" => {
            let (id, start) = (a.at(2, "the clip")?, time(3, "the new start")?);
            let mut op = json!({"op": "move", "id": id, "start": start});
            if let Some(t) = a.get("track") { op["track"] = json!(t); }
            one(&format!("Move {id}"), op)?;
            format!("Moved {id} to {start} seconds")
        }
        "trim" => {
            let (id, start, end) = (a.at(2, "the clip")?, time(3, "the start")?, time(4, "the end")?);
            one(&format!("Trim {id}"), json!({"op": "trim", "id": id, "start": start, "end": end}))?;
            format!("{id} now runs from {start} to {end} seconds")
        }
        "split" => {
            let (id, t) = (a.at(2, "the clip")?, time(3, "where to cut")?);
            one(&format!("Split {id}"), json!({"op": "split", "id": id, "t": t}))?;
            format!("Split {id} at {t} seconds")
        }
        "rm" => {
            a.at(2, "the clip")?;
            let ids = &a.plain[2..];
            one(&format!("Delete {}", ids.join(", ")), json!({"op": "remove", "ids": ids, "ripple": a.has("ripple")}))?;
            format!("Deleted {}", ids.join(", "))
        }
        "undo" => studio.undo("you")?,
        "redo" => studio.redo("you")?,
        "template" => {
            let id = a.at(2, "the template")?;
            let slots: Map<String, Value> = a.plain[3..].iter().map(|w| w.split_once('=').map(|(k, v)| (k.to_string(), json!(v.replace("\\n", "\n")))).ok_or_else(|| Failure::from(format!("write \"{w}\" as slot=text")))).collect::<Result<_, _>>()?;
            let mut v = json!({"id": id, "palette": a.get("palette").unwrap_or(""), "t": a.number("at", 0.0)?, "slots": slots});
            if a.has("for") { v["duration"] = json!(a.number("for", 0.0)?); }
            crate::templates::apply(&studio, &v, "you")?;
            format!("Added {id}")
        }
        _ => {
            let file = Path::new(a.at(2, "the subtitle file")?);
            if file.exists() {
                let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
                let n = crate::add_subtitles(&studio, &text, a.get("style"), "you")?;
                format!("Added {n} words as captions")
            } else {
                let format = file.extension().and_then(|e| e.to_str()).unwrap_or("srt").to_lowercase();
                std::fs::write(file, crate::subtitles(&studio, &format)?).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
                format!("Wrote {}", file.display())
            }
        }
    };
    Ok(Some(done))
}

fn add(studio: &Studio, a: &Args) -> Result<String, Failure> {
    let kind = a.at(2, "the clip type")?;
    let project = studio.project().0;
    let (content, rest) = match a.plain.get(3) { Some(w) if !is_property(w) => (Some(*w), &a.plain[4..]), _ => (None, a.plain.get(3..).unwrap_or(&[])) };
    let mut clip = properties(rest, None)?;
    let at = a.number("at", 0.0)?;
    let mut long = match kind { "image" | "chart" => 5.0, _ => 3.0 };
    if let Some(c) = content {
        match kind {
            "text" => { clip.insert("text".into(), json!(c.replace("\\n", "\n"))); }
            "number" => { clip.insert("to".into(), value("to", c)?); }
            "shape" => { clip.insert("shape".into(), json!(c)); }
            "chart" => { clip.insert("data".into(), value("data", c)?); }
            "image" | "video" | "audio" | "project" => { clip.insert("src".into(), json!(bring(studio, c)?)); }
            "model" if project::BODIES.contains(&c) => { clip.insert("body".into(), json!(c)); }
            "model" => { clip.insert("src".into(), json!(bring(studio, c)?)); }
            _ => return Err(format!("\"{kind}\" takes no text; write \"{c}\" as name=value").into()),
        }
    }
    if let Some(src) = clip.get("src").and_then(Value::as_str) {
        if kind == "project" { long = crate::studio::load(&studio.inside(src)?)?.length(); }
        else if !matches!(kind, "image" | "model") { long = studio.entry(src, None)?["duration"].as_f64().filter(|d| *d > 0.0).unwrap_or(long) - clip.get("trim").and_then(Value::as_f64).unwrap_or(0.0); }
    }
    clip.insert("type".into(), json!(kind));
    clip.insert("start".into(), json!(at));
    clip.insert("duration".into(), json!((a.number("for", long)? * 1000.0).round() / 1000.0));
    // Pictures go under titles, and sound has tracks of its own.
    let home = match kind { "audio" => "sound", "video" | "image" | "project" => "pictures", "captions" => "captions", "camera" | "adjust" => "camera", _ => "titles" };
    let track = a.get("track").map_or_else(|| {
        let end = at + clip["duration"].as_f64().unwrap_or(0.0);
        let free = |id: &str| project.tracks.iter().find(|t| t.id == id).is_none_or(|t| t.clips.iter().all(|c| c.start >= end - 1e-6 || c.end() <= at + 1e-6));
        std::iter::once(home.to_string()).chain((2..).map(|n| format!("{home}{n}"))).find(|id| free(id)).expect("endless range")
    }, String::from);
    studio.edit(&format!("Add {kind}"), "you", &[json!({"op": "add", "track": track, "clip": clip})])?;
    let old: Vec<&str> = project.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.as_str()).collect();
    let fresh = studio.project().0.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.clone()).find(|i| !old.contains(&i.as_str())).unwrap_or_default();
    Ok(format!("Added {fresh} on track {track}"))
}

/// `size=40` or `scale@2=1`, but not a sentence that has an equals sign in it.
fn is_property(word: &str) -> bool {
    word.split_once('=').is_some_and(|(k, _)| { let k = k.split('@').next().unwrap_or(""); k == "keys" || project::FIELDS.iter().any(|f| f.name == k) })
}

/// The `src` of a file, copied into the project folder if it is elsewhere.
fn bring(studio: &Studio, file: &str) -> Result<String, Failure> {
    let tidy = file.replace('\\', "/");
    if studio.inside(&tidy).is_ok() { return Ok(tidy); }
    let from = Path::new(file);
    if !from.is_file() { return Err(format!("there is no file \"{file}\"").into()); }
    if let (Ok(full), Ok(base)) = (from.canonicalize(), studio.base.canonicalize()) {
        if let Ok(rel) = full.strip_prefix(base) { return Ok(rel.to_string_lossy().replace('\\', "/")); }
    }
    let model = from.extension().is_some_and(|e| e.eq_ignore_ascii_case("obj") || e.eq_ignore_ascii_case("stl"));
    if media_kind(from).is_none() && !model { return Err(format!("\"{file}\" is not a picture, video or sound file ArcX can use").into()); }
    let folder = studio.base.join("media");
    std::fs::create_dir_all(&folder).map_err(|e| format!("cannot write to {}: {e}", folder.display()))?;
    let to = server::free_name(&folder, &server::file_stem(&from.file_stem().unwrap_or_default().to_string_lossy()), &from.extension().unwrap_or_default().to_string_lossy().to_lowercase());
    std::fs::copy(from, &to).map_err(|e| format!("cannot copy {file}: {e}"))?;
    Ok(format!("media/{}", to.file_name().unwrap_or_default().to_string_lossy()))
}

fn timeline(studio: &Studio) -> String {
    let p = studio.project().0;
    let mut out = format!("{}  {} x {}, {} fps, {:.2} seconds\n", if p.name.is_empty() { "Untitled" } else { &p.name }, p.width, p.height, p.fps, p.length());
    // Top track first, as in the editor.
    for t in p.tracks.iter().rev() {
        let state: String = [(t.hidden, " hidden"), (t.muted, " muted"), (t.locked, " locked")].iter().filter(|s| s.0).map(|s| s.1).collect();
        out += &format!("\n{}{}{state}\n", t.id, if t.name.is_empty() || t.name == t.id { String::new() } else { format!(" ({})", t.name) });
        for c in &t.clips {
            let what = c.text.clone().or(c.src.clone()).or(c.name.clone())
                .or_else(|| c.words.as_ref().map(|w| w.iter().take(8).map(|w| w.w.as_str()).collect::<Vec<_>>().join(" ")))
                .unwrap_or_default().replace('\n', " / ");
            out += &format!("  {:>8.2} to {:>8.2}  {:<14} {}\n", c.start, c.end(), c.id, what.chars().take(60).collect::<String>());
        }
    }
    out.trim_end().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_forms_become_properties() {
        let p = properties(&["text=100", "size=90", "enter=rise:0.5", "effects=glow:0.6,grain", "x=50%", "opacity=", "scale@0=1", "scale@2=1.2:outQuart", "data=Tea: 1, Coffee: 2"], None).unwrap();
        assert_eq!(Value::Object(p), json!({"text": "100", "size": 90, "enter": {"type": "rise", "duration": 0.5}, "effects": [{"type": "glow", "amount": 0.6}, {"type": "grain"}],
            "x": "50%", "opacity": null, "keys": {"scale": [{"t": 0.0, "v": 1}, {"t": 2.0, "v": 1.2, "ease": "outQuart"}]}, "data": [{"label": "Tea", "value": 1.0}, {"label": "Coffee", "value": 2.0}]}));
        assert!(properties(&["size"], None).is_err());
        assert!(is_property("size=4") && is_property("x@1=2") && !is_property("E=mc2"));
    }
}
