//! Editing skills: jobs an editor does by hand, done in one step. Each is a
//! single entry in the undo history.

use crate::studio::{Failure, Studio};
use arcx_core::ops;
use arcx_core::project::{Clip, Key, Len, Move, Project, Track};
use serde_json::{json, Value};

type Progress<'a> = &'a mut dyn FnMut(f32, &str);

pub fn list() -> Value {
    let arg = |name: &str, kind: &str, default: Value, doc: &str| json!({"name": name, "type": kind, "default": default, "doc": doc});
    json!([
        {"id": "review", "name": "Review the edit", "about": "Finds text that is too brief, too small or cut off, gaps, missing files and fonts, and missing credits. Changes nothing.", "args": []},
        {"id": "tighten", "name": "Cut the pauses", "about": "Removes silence from a recording and closes the gaps on every track, so captions and overlays stay in time. Music keeps playing.",
         "args": [arg("clip", "clip", json!(null), "The recording"), arg("pause", "number", json!(0.4), "Shortest pause to cut, in seconds"), arg("keep", "number", json!(0.09), "Breath left on each side"), arg("level", "number", json!(-38), "What counts as silence, in dB")]},
        {"id": "fillers", "name": "Cut the ums", "about": "Removes ums, uhs and stumbles found in the captions, on every track.", "args": [arg("clip", "clip", json!(null), "The captions")]},
        {"id": "punch", "name": "Punch in on sentences", "about": "Alternates between the full shot and a closer one at the start of each sentence, like a second camera.",
         "args": [arg("clip", "clip", json!(null), "The video"), arg("captions", "clip", json!(null), "Captions that give the timing"), arg("amount", "number", json!(1.14), "How close")]},
        {"id": "motion", "name": "Move the stills", "about": "Gives each still picture a slow push or drift, varied from one to the next. Leaves animated clips alone.", "args": [arg("amount", "number", json!(0.08), "How far, as a share of the picture")]},
        {"id": "beats", "name": "Cut to the beat", "about": "Moves the cuts on a track onto the beats of the music.",
         "args": [arg("music", "clip", json!(null), "The music"), arg("track", "track", json!(null), "Pictures to retime"), arg("least", "number", json!(1.2), "Shortest shot, in seconds")]},
        {"id": "scenes", "name": "Split at scene changes", "about": "Cuts a video wherever the picture changes, so each shot is its own clip.", "args": [arg("clip", "clip", json!(null), "The video"), arg("sensitivity", "number", json!(0.4), "0 finds only hard cuts, 1 finds almost anything")]},
        {"id": "score", "name": "Add a music bed", "about": "Composes music to the length of the project and dips it under speech.",
         "args": [arg("mood", "mood", json!("calm-piano"), "Kind of music"), arg("volume", "number", json!(0.35), "Level when nobody speaks"), arg("seed", "number", json!(1), "Another number, another tune")]},
        {"id": "reframe", "name": "Change the shape", "about": "Turns wide video into vertical or square and back, resizing titles and moving them with the frame.",
         "args": [arg("shape", "choice:9:16,4:5,1:1,16:9", json!("9:16"), "New shape"), arg("fit", "choice:cover,blur", json!("cover"), "Crop the picture, or show all of it over a blurred copy")]},
        {"id": "slideshow", "name": "Lay out pictures", "about": "Puts every picture in the project folder on the timeline with gentle movement and dissolves.",
         "args": [arg("seconds", "number", json!(3.5), "Time per picture"), arg("folder", "text", json!(""), "Only pictures in this folder")]},
        {"id": "credits", "name": "Add a credits card", "about": "Ends the video with the authors and licences of the stock media used.", "args": [arg("seconds", "number", json!(4), "How long it stays")]}
    ])
}

pub fn run(studio: &Studio, id: &str, args: &Value, by: &str, progress: Progress) -> Result<Value, Failure> {
    let all = list();
    let spec = all.as_array().into_iter().flatten().find(|s| s["id"] == id).ok_or_else(|| {
        let ids: Vec<&str> = all.as_array().into_iter().flatten().filter_map(|s| s["id"].as_str()).collect();
        Failure::from(format!("there is no skill \"{id}\"; there are: {}", ids.join(", ")))
    })?;
    let default = |name: &str| spec["args"].as_array().into_iter().flatten().find(|a| a["name"] == name).map_or(Value::Null, |a| a["default"].clone());
    let given = |name: &str| if args[name].is_null() { default(name) } else { args[name].clone() };
    let number = |name: &str, low: f64, high: f64| given(name).as_f64().map(|v| v.clamp(low, high)).ok_or_else(|| Failure::from(format!("\"{name}\" must be a number")));
    let (project, _) = studio.project();
    let clip = |name: &str, kinds: &[&str]| -> Result<&Clip, Failure> { pick(&project, args[name].as_str(), kinds) };

    match id {
        "review" => {
            let found = review(studio, &project);
            Ok(json!({"changed": false, "findings": found, "summary": if found.is_empty() { "No problems found.".into() } else { format!("{} to look at.", count(found.len(), "thing")) }}))
        }
        "tighten" => {
            let c = clip("clip", &["video", "audio"])?;
            progress(0.2, "Listening for pauses");
            let (keep, speed, skip) = (number("keep", 0.0, 1.0)?, c.speed.unwrap_or(1.0), c.trim.unwrap_or(0.0));
            let quiet = arcx_av::silences(&studio.inside(c.src.as_deref().unwrap_or(""))?, number("level", -80.0, -5.0)?, number("pause", 0.1, 10.0)? * speed)?;
            let cuts: Vec<(f64, f64)> = quiet.into_iter().filter_map(|(a, b)| {
                let at = |t: f64| c.start + (t - skip) / speed;
                let (a, b) = (at(a).max(c.start), at(b).min(c.end()));
                // Silence at the very start or end needs no breath on its outer side.
                let (a, b) = (if a <= c.start + 1e-3 { a } else { a + keep }, if b >= c.end() - 1e-3 { b } else { b - keep });
                (b - a > 0.04).then_some((a, b))
            }).collect();
            finish_cut(studio, &project, &cuts, "Cut the pauses", by, "pause")
        }
        "fillers" => {
            let c = clip("clip", &["captions"])?;
            let cuts: Vec<(f64, f64)> = arcx_speech::fillers(c.words.as_deref().unwrap_or(&[])).into_iter()
                .map(|(a, b)| ((c.start + a).max(c.start), (c.start + b).min(c.end()))).filter(|(a, b)| b - a > 0.02).collect();
            finish_cut(studio, &project, &cuts, "Cut the ums", by, "stumble")
        }
        "punch" => {
            let (video, words) = (clip("clip", &["video", "image"])?, clip("captions", &["captions"])?);
            let amount = number("amount", 1.02, 2.0)?;
            let base = video.scale.unwrap_or(1.0) as f64;
            let mut keys = vec![key(0.0, base, "hold")];
            let mut close = false;
            let mut fresh = false;
            let mut last = 0.0;
            for w in words.words.as_deref().unwrap_or(&[]) {
                let t = words.start + w.t - video.start;
                // A change more often than every couple of seconds is tiring to watch.
                if fresh && t - last > 1.8 && t < video.duration - 0.8 { close = !close; keys.push(key(t, if close { base * amount } else { base }, "hold")); last = t; }
                fresh = w.w.trim_end().ends_with(['.', '!', '?', '।', '。']);
            }
            let changes = keys.len() - 1;
            if changes == 0 { return Err("the captions have no sentence breaks inside this video".into()); }
            let mut all = video.keys.clone();
            all.insert("scale".into(), keys);
            studio.edit("Punch in on sentences", by, &[json!({"op": "set", "id": video.id, "props": {"keys": all}})])?;
            done(format!("Added {}.", count(changes, "camera change")))
        }
        "motion" => {
            let amount = number("amount", 0.01, 0.5)?;
            let mut edits = Vec::new();
            for (n, c) in project.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).filter(|c| c.kind == "image" && c.keys.is_empty()).enumerate() {
                edits.push(json!({"op": "set", "id": c.id, "props": {"keys": drift(n, c.duration, c.scale.unwrap_or(1.0) as f64, amount)}}));
            }
            if edits.is_empty() { return Err("there are no still pictures without movement".into()); }
            studio.edit("Move the stills", by, &edits)?;
            done(format!("Gave {} a slow move.", count(edits.len(), "picture")))
        }
        "beats" => {
            let music = clip("music", &["audio"])?;
            let track = match args["track"].as_str() {
                Some(id) => project.tracks.iter().find(|t| t.id == id).ok_or_else(|| Failure::from(format!("there is no track \"{id}\"")))?,
                None => project.tracks.iter().max_by_key(|t| t.clips.iter().filter(|c| matches!(c.kind.as_str(), "image" | "video")).count()).ok_or("the project is empty")?,
            };
            progress(0.2, "Finding the beat");
            let found = arcx_av::beats(&studio.inside(music.src.as_deref().unwrap_or(""))?)?;
            let (speed, skip) = (music.speed.unwrap_or(1.0), music.trim.unwrap_or(0.0));
            let beats: Vec<f64> = found.beats.iter().map(|b| music.start + (b - skip) / speed).filter(|b| *b >= music.start && *b <= music.end()).collect();
            if beats.len() < 4 { return Err("no steady beat was found in that sound".into()); }
            let least = number("least", 0.2, 30.0)?;
            let mut edits = Vec::new();
            let mut clips: Vec<&Clip> = track.clips.iter().filter(|c| c.has_picture()).collect();
            clips.sort_by(|a, b| a.start.total_cmp(&b.start));
            let mut at = clips.first().ok_or("that track has no pictures")?.start;
            for c in &clips {
                let goal = at + c.duration;
                // A video cannot run on past its last frame.
                let most = if c.kind == "video" { at + c.duration + 0.02 } else { f64::INFINITY };
                let end = beats.iter().copied().filter(|b| *b >= at + least && *b <= most).min_by(|a, b| (a - goal).abs().total_cmp(&(b - goal).abs())).unwrap_or(goal);
                edits.push(json!({"op": "set", "id": c.id, "props": {"start": round(at), "duration": round(end - at)}}));
                at = end;
            }
            studio.edit("Cut to the beat", by, &edits)?;
            done(format!("Moved {} onto a {:.0} BPM beat.", count(edits.len(), "clip"), found.bpm))
        }
        "scenes" => {
            let c = clip("clip", &["video"])?;
            progress(0.1, "Looking for scene changes");
            let (speed, skip) = (c.speed.unwrap_or(1.0), c.trim.unwrap_or(0.0));
            let cuts: Vec<f64> = arcx_av::scenes(&studio.inside(c.src.as_deref().unwrap_or(""))?, number("sensitivity", 0.0, 1.0)?)?.into_iter()
                .map(|t| c.start + (t - skip) / speed).filter(|t| *t > c.start + 0.2 && *t < c.end() - 0.2).collect();
            if cuts.is_empty() { return Err("no scene changes were found; try a higher sensitivity".into()); }
            // Working backwards keeps the first part's id valid for the next cut.
            let edits: Vec<Value> = cuts.iter().rev().map(|t| json!({"op": "split", "id": c.id, "t": round(*t)})).collect();
            studio.edit("Split at scene changes", by, &edits)?;
            done(format!("Split the video into {}.", count(cuts.len() + 1, "shot")))
        }
        "score" => {
            let seconds = project.length();
            if seconds < 1.0 { return Err("add something to the timeline first; the music is made to fit it".into()); }
            let mood = given("mood").as_str().unwrap_or("").to_string();
            progress(0.1, "Composing");
            let seed = number("seed", 0.0, 1e9)? as u64;
            let score = arcx_stock::Score { mood: mood.clone(), seconds, bpm: None, seed };
            let made = crate::make(studio, "music", &format!("{mood} {seed}"), |out| arcx_stock::compose(&score, out))?;
            let mut edits = Vec::new();
            if !project.tracks.iter().any(|t| t.id == "music") { edits.push(json!({"op": "addTrack", "id": "music", "name": "Music", "index": 0})); }
            edits.push(json!({"op": "add", "track": "music", "clip": {"type": "audio", "name": format!("Music: {mood}"), "src": made["src"], "start": 0, "duration": round(seconds), "volume": number("volume", 0.0, 2.0)?, "duck": true, "fadeOut": 1.5}}));
            studio.edit("Add a music bed", by, &edits)?;
            done(format!("Added {seconds:.0} seconds of music."))
        }
        "reframe" => {
            let shape = given("shape");
            let (w, h) = match shape.as_str().unwrap_or("") {
                "9:16" => (1080, 1920), "4:5" => (1080, 1350), "1:1" => (1080, 1080), "16:9" => (1920, 1080),
                other => return Err(format!("unknown shape \"{other}\"; use 9:16, 4:5, 1:1 or 16:9").into()),
            };
            let fit = given("fit").as_str().unwrap_or("cover").to_string();
            let next = reframe(&project, w, h, &fit);
            studio.replace("Change the shape", by, next)?;
            done(format!("The project is now {w} x {h}."))
        }
        "slideshow" => {
            let (each, folder) = (number("seconds", 0.5, 60.0)?, args["folder"].as_str().unwrap_or("").trim_matches('/').to_string());
            let files: Vec<String> = studio.media().iter().filter(|m| m["kind"] == "image").filter_map(|m| m["src"].as_str()).filter(|s| folder.is_empty() || s.starts_with(&format!("{folder}/"))).map(String::from).collect();
            if files.is_empty() { return Err("there are no pictures in the project folder yet".into()); }
            let start = project.tracks.iter().find(|t| t.id == "pictures").map_or(0.0, |t| t.clips.iter().map(Clip::end).fold(0.0, f64::max));
            let edits: Vec<Value> = files.iter().enumerate().map(|(n, src)| {
                let mut c = json!({"type": "image", "src": src, "start": round(start + each * n as f64), "duration": each, "keys": drift(n, each, 1.0, 0.08)});
                if n > 0 || start > 0.0 { c["transition"] = json!({"type": "fade", "duration": (each * 0.2).min(0.7)}); }
                json!({"op": "add", "track": "pictures", "clip": c})
            }).collect();
            studio.edit("Lay out pictures", by, &edits)?;
            done(format!("Laid out {}.", count(files.len(), "picture")))
        }
        "credits" => {
            let text = arcx_stock::credits(&project);
            if text.trim().is_empty() { return Err("no stock media that needs a credit is used in this project".into()); }
            let seconds = number("seconds", 1.0, 60.0)?;
            let (short, lines) = (project.width.min(project.height) as f64, text.lines().count().max(1) as f64);
            let size = (short * 0.026).min(project.height as f64 * 0.8 / lines / 1.5);
            studio.edit("Add a credits card", by, &[json!({"op": "add", "track": "credits", "clip": {
                "type": "text", "name": "Credits", "text": text.replace('*', "\\*"), "start": round(project.length()), "duration": seconds,
                "size": round(size), "weight": 400, "lineHeight": 1.5, "w": "82%", "align": "left", "enter": {"type": "fade"}}})])?;
            done("Added a credits card at the end.".into())
        }
        _ => unreachable!("the skill was found in the list"),
    }
}

fn done(summary: String) -> Result<Value, Failure> { Ok(json!({"changed": true, "summary": summary})) }
fn count(n: usize, thing: &str) -> String { format!("{n} {thing}{}", if n == 1 { "" } else { "s" }) }
fn round(v: f64) -> f64 { (v * 1e4).round() / 1e4 }
fn key(t: f64, v: f64, ease: &str) -> Key { Key { t: round(t), v: Len::Px(v as f32), ease: ease.into() } }

/// The named clip, or the only sensible one when none is named.
fn pick<'a>(p: &'a Project, id: Option<&str>, kinds: &[&str]) -> Result<&'a Clip, Failure> {
    let all = || p.tracks.iter().flat_map(|t| &t.clips);
    if let Some(id) = id.filter(|i| !i.is_empty()) {
        let c = all().find(|c| c.id == id).ok_or_else(|| Failure::from(format!("there is no clip \"{id}\"")))?;
        return if kinds.contains(&c.kind.as_str()) { Ok(c) } else { Err(format!("\"{id}\" is a {} clip; this needs {}", c.kind, kinds.join(" or ")).into()) };
    }
    let mut fitting: Vec<&Clip> = all().filter(|c| kinds.contains(&c.kind.as_str())).collect();
    fitting.sort_by(|a, b| b.duration.total_cmp(&a.duration));
    match fitting[..] {
        [] => Err(format!("this needs a clip of type {}", kinds.join(" or ")).into()),
        // One clip far longer than the rest is clearly the main one.
        [only] => Ok(only),
        [first, second, ..] if first.duration > second.duration * 2.0 => Ok(first),
        _ => Err(format!("say which clip: {}", fitting.iter().take(12).map(|c| c.id.as_str()).collect::<Vec<_>>().join(", ")).into()),
    }
}

/// Slow camera moves over a still, a different one for each picture in turn.
fn drift(n: usize, seconds: f64, scale: f64, amount: f64) -> Value {
    let zoom = |a: f64, b: f64| json!([{"t": 0, "v": round(scale * a), "ease": "linear"}, {"t": seconds, "v": round(scale * b), "ease": "linear"}]);
    let pan = |a: f64, b: f64| json!([{"t": 0, "v": a, "ease": "linear"}, {"t": seconds, "v": b, "ease": "linear"}]);
    let far = 1.0 + amount;
    match n % 4 {
        0 => json!({"scale": zoom(1.0, far)}),
        1 => json!({"scale": zoom(far, far), "x": pan_percent(amount, false, seconds)}),
        2 => json!({"scale": zoom(far, 1.0)}),
        _ => json!({"scale": zoom(1.0, far), "focusY": pan(0.35, 0.65)}),
    }
}

fn pan_percent(amount: f64, back: bool, seconds: f64) -> Value {
    let reach = amount * 50.0 * 0.95;
    let (a, b) = if back { (50.0 + reach, 50.0 - reach) } else { (50.0 - reach, 50.0 + reach) };
    json!([{"t": 0, "v": format!("{a:.2}%"), "ease": "linear"}, {"t": seconds, "v": format!("{b:.2}%"), "ease": "linear"}])
}

fn finish_cut(studio: &Studio, project: &Project, cuts: &[(f64, f64)], label: &str, by: &str, thing: &str) -> Result<Value, Failure> {
    if cuts.is_empty() { return Ok(json!({"changed": false, "summary": format!("No {thing}s to cut.")})); }
    let next = cut(project, cuts)?;
    let saved = project.length() - next.length();
    studio.replace(label, by, next)?;
    done(format!("Cut {}, {saved:.1} seconds in all.", count(cuts.len(), thing)))
}

/// Music under a scene should play on through a cut, not jump with it.
fn is_bed(c: &Clip) -> bool { c.kind == "audio" && c.duck == Some(true) }

/// Takes stretches of time out of the whole project.
pub fn cut(project: &Project, ranges: &[(f64, f64)]) -> Result<Project, Failure> {
    let mut merged: Vec<(f64, f64)> = Vec::new();
    let mut sorted = ranges.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (a, b) in sorted {
        match merged.last_mut() { Some(last) if a <= last.1 + 1e-6 => last.1 = last.1.max(b), _ => merged.push((a, b)) }
    }
    let mut p = project.clone();
    for (a, b) in merged.iter().rev().copied() {
        for t in [b, a] {
            let edits: Vec<Value> = p.tracks.iter().flat_map(|k| &k.clips).filter(|c| !is_bed(c) && c.start < t - 2e-3 && c.end() > t + 2e-3)
                .map(|c| json!({"op": "split", "id": c.id, "t": t})).collect();
            p = ops::apply(&p, &edits)?;
        }
        let gap = b - a;
        for track in &mut p.tracks {
            track.clips.retain(|c| is_bed(c) || !(c.start >= a - 3e-3 && c.end() <= b + 3e-3));
            for c in track.clips.iter_mut().filter(|c| c.start >= b - 3e-3) { c.start = round(c.start - gap); }
        }
        if let Some(d) = &mut p.duration { *d = round((*d - gap).max(0.1)); }
    }
    // The bed ends with the picture it was made for.
    let was = project.tracks.iter().flat_map(|t| &t.clips).filter(|c| !is_bed(c)).map(Clip::end).fold(0.0, f64::max);
    let now = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| !is_bed(c)).map(Clip::end).fold(0.0, f64::max);
    for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| is_bed(c)) {
        if c.end() > was - 0.5 && now > c.start + 0.1 { c.duration = round(c.duration - (was - now)); }
    }
    Ok(p)
}

fn reframe(project: &Project, w: u32, h: u32, fit: &str) -> Project {
    let mut p = project.clone();
    let (kx, ky) = (w as f32 / p.width as f32, h as f32 / p.height as f32);
    let k = w.min(h) as f32 / p.width.min(p.height) as f32;
    // Hundredths of a pixel, so there and back gives the same number.
    let by = |n: f32, k: f32| (n * k * 100.0).round() / 100.0;
    let px = |v: &mut Option<Len>, k: f32| if let Some(Len::Px(n)) = v { *n = by(*n, k); };
    for c in p.tracks.iter_mut().flat_map(|t: &mut Track| &mut t.clips) {
        px(&mut c.x, kx); px(&mut c.y, ky);
        let media = matches!(c.kind.as_str(), "image" | "video");
        // Boxes keep their proportions; text columns follow the new width.
        px(&mut c.w, if c.kind == "text" { kx } else { k }); px(&mut c.h, k);
        for (name, keys) in &mut c.keys {
            let f = match name.as_str() { "x" => kx, "y" => ky, "w" | "h" | "size" | "strokeWidth" | "radius" | "blur" => k, _ => continue };
            for key in keys { if let Len::Px(v) = &mut key.v { *v = by(*v, f); } }
        }
        for v in [&mut c.size, &mut c.stroke_width, &mut c.radius, &mut c.padding, &mut c.blur].into_iter().flatten() { *v = by(*v, k); }
        if media && c.w.is_none() && c.h.is_none() { c.fit = if fit == "blur" { Some("blur".into()) } else { c.fit.take().filter(|f| f != "blur") }; }
    }
    (p.width, p.height) = (w, h);
    p
}

fn review(studio: &Studio, p: &Project) -> Vec<Value> {
    let mut out = Vec::new();
    let mut add = |level: &str, clip: Option<&Clip>, t: f64, problem: String, fix: &str| {
        out.push(json!({"level": level, "clip": clip.map(|c| &c.id), "t": round(t), "problem": problem, "fix": fix}));
    };
    let (fw, fh) = (p.width as f32, p.height as f32);
    let clips: Vec<&Clip> = p.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips).filter(|c| c.hidden != Some(true)).collect();
    if clips.is_empty() { add("problem", None, 0.0, "The timeline is empty.".into(), "Add a clip."); return out; }
    let mut styles: Vec<&str> = Vec::new();
    for c in &clips {
        if let Some(src) = &c.src { if studio.inside(src).is_err() { add("problem", Some(c), c.start, format!("The file {src} is missing."), "Put it back or choose another."); } }
        if let Some(font) = &c.font { if !font.split(',').any(|f| studio.engine.has_font(f)) { add("warning", Some(c), c.start, format!("The font {font} is not installed, so another is used."), "Pick an installed font."); } }
        if let Some(Move { kind, .. }) = &c.transition { if !styles.contains(&kind.as_str()) { styles.push(kind); } }
        if let Some(style) = c.style.as_deref().filter(|s| arcx_draw::captions::style(s).is_none()) { add("warning", Some(c), c.start, format!("There is no caption style \"{style}\", so a plain one is used."), "Pick one from the list of styles."); }
        if c.kind == "text" {
            let words = c.text.as_deref().unwrap_or("").split_whitespace().count();
            let need = (words as f64 * 0.32 + 0.5).max(1.2);
            if c.duration < need { add("warning", Some(c), c.start, format!("{} on screen for {:.1} seconds is hard to read.", count(words, "word"), c.duration), &format!("Keep it up for {need:.1} seconds or cut words.")); }
            let share = c.size.unwrap_or(fw.min(fh) / 15.0) * c.scale.unwrap_or(1.0) / fw.min(fh);
            if share < 0.024 { add("warning", Some(c), c.start, "This text is too small to read on a phone.".into(), "Use at least 2.5% of the frame's shorter side."); }
        }
        if c.has_picture() && c.kind != "captions" && c.duration < 0.25 { add("warning", Some(c), c.start, format!("This clip lasts {:.2} seconds and will look like a glitch.", c.duration), "Lengthen or delete it."); }
        // Look at the settled state, between the entrance and the exit.
        if matches!(c.kind.as_str(), "text" | "number" | "captions" | "chart") {
            let t = c.start + c.duration * 0.55;
            if let Some(b) = studio.engine.bounds(p, t).into_iter().find(|b| b.id == c.id) {
                if b.x < -1.0 || b.y < -1.0 || b.x + b.w > fw + 1.0 || b.y + b.h > fh + 1.0 { add("problem", Some(c), t, "Part of this is outside the frame.".into(), "Make it smaller or move it in."); }
                else if b.x < fw * 0.03 || b.x + b.w > fw * 0.97 || b.y < fh * 0.03 || b.y + b.h > fh * 0.97 { add("note", Some(c), t, "This sits very close to the edge.".into(), "Leave 5% of the frame clear around text."); }
                if fh > fw && b.y + b.h > fh * 0.86 && c.kind != "chart" { add("note", Some(c), t, "Phone apps cover the bottom of vertical video.".into(), "Keep words above 80% of the height."); }
            }
        }
    }
    if styles.len() > 2 { add("note", None, 0.0, format!("{} different transitions are used.", styles.len()), "Choose one or two and otherwise cut."); }
    let mut spans: Vec<(f64, f64)> = clips.iter().filter(|c| c.has_picture()).map(|c| (c.start, c.end())).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut until = 0.0;
    for (a, b) in spans {
        if a > until + 0.04 { add("warning", None, until, format!("Nothing is on screen from {until:.2} to {a:.2} seconds."), "Close the gap or put something there."); }
        until = f64::max(until, b);
    }
    if p.length() > until + 0.1 { add("note", None, until, "Sound goes on after the last picture.".into(), "Fade the sound or hold the last picture."); }
    let speech = clips.iter().any(|c| c.kind == "captions" || c.kind == "video") || p.tracks.iter().any(|t| t.name.eq_ignore_ascii_case("voice"));
    for c in clips.iter().filter(|c| c.kind == "audio" && speech) {
        let bed = c.name.as_deref().unwrap_or("").to_lowercase().contains("music") || p.tracks.iter().any(|t| t.name.eq_ignore_ascii_case("music") && t.clips.iter().any(|o| o.id == c.id));
        if bed && c.duck != Some(true) && c.volume.unwrap_or(1.0) > 0.3 { add("note", Some(c), c.start, "This music may drown the voice.".into(), "Turn on duck."); }
    }
    for (src, credit) in &p.credits {
        let used = clips.iter().find(|c| c.src.as_ref() == Some(src));
        if let Some(c) = used { if credit.license.contains("ND") || credit.license.contains("NC") || credit.license == "Unknown" { add("warning", Some(c), c.start, format!("{src} has the licence \"{}\".", credit.license), "Check that you may use it this way."); } }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk() -> Project {
        let words: Vec<Value> = (0..10).map(|i| json!({"t": i, "d": 0.5, "w": format!("w{i}")})).collect();
        Project::parse(&json!({"arcx": 1, "width": 1920, "height": 1080, "tracks": [
            {"id": "v", "clips": [{"id": "video1", "type": "video", "src": "a.mp4", "start": 0, "duration": 10}]},
            {"id": "c", "clips": [{"id": "captions1", "type": "captions", "start": 0, "duration": 10, "words": words}]},
            {"id": "m", "clips": [{"id": "audio1", "type": "audio", "src": "m.wav", "start": 0, "duration": 10, "duck": true}]}]}).to_string()).unwrap()
    }

    #[test]
    fn cutting_time_keeps_every_track_in_step() {
        let p = cut(&talk(), &[(2.6, 2.9), (5.6, 6.8), (6.5, 6.9)]).unwrap();
        let gone = 0.3 + 1.3;
        assert!((p.length() - (10.0 - gone)).abs() < 1e-3, "{}", p.length());
        assert_eq!(p.tracks[2].clips.len(), 1, "music is not cut");
        // Each word must still be heard at the moment it is shown.
        for c in &p.tracks[1].clips {
            for w in c.words.as_deref().unwrap() {
                let t = c.start + w.t;
                let v = p.tracks[0].clips.iter().find(|v| t >= v.start - 1e-3 && t < v.end()).unwrap();
                let source = v.trim.unwrap_or(0.0) + t - v.start;
                assert!((source - w.w[1..].parse::<f64>().unwrap()).abs() < 5e-3, "{} at {source}", w.w);
            }
        }
        let mut last = 0.0;
        for v in &p.tracks[0].clips { assert!((v.start - last).abs() < 2e-3); last = v.end(); }
    }

    #[test]
    fn reframing_there_and_back_restores_sizes() {
        let p = Project::parse(&json!({"arcx": 1, "width": 1920, "height": 1080, "tracks": [{"clips": [
            {"type": "text", "text": "Hi", "x": 960, "y": 200, "size": 100, "duration": 2}, {"type": "image", "src": "a.png", "duration": 2}]}]}).to_string()).unwrap();
        let tall = reframe(&p, 1080, 1920, "blur");
        assert_eq!((tall.tracks[0].clips[0].x.clone(), tall.tracks[0].clips[0].size), (Some(Len::Px(540.0)), Some(100.0)));
        assert_eq!(tall.tracks[0].clips[1].fit.as_deref(), Some("blur"));
        let back = reframe(&tall, 1920, 1080, "cover");
        assert_eq!(back, p);
    }

    #[test]
    fn the_only_clip_of_a_kind_needs_no_name() {
        let p = talk();
        assert_eq!(pick(&p, None, &["video"]).unwrap().id, "video1");
        assert!(pick(&p, Some("video1"), &["audio"]).is_err());
        assert!(pick(&p, None, &["chart"]).is_err());
    }
}
