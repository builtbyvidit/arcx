//! What an AI agent can do. The same short list serves the MCP server and the
//! assistant inside the editor. It is kept small, with plain arguments, so that
//! modest models can use it well.

use crate::studio::{Failure, Studio};
use crate::{catalog, export, skills, templates};
use arcx_core::{anim, ops, project};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;

pub enum Part { Text(String), Jpeg(Vec<u8>) }

pub const GUIDES: &[(&str, &str, &str)] = &[
    ("start", "How a project works, with a complete example", include_str!("../guides/start.md")),
    ("pacing", "How long things stay up, when to cut, rhythm", include_str!("../guides/pacing.md")),
    ("motion", "Entrances, easing, keyframes and restraint", include_str!("../guides/motion.md")),
    ("type", "Titles, sizes, fonts and layout", include_str!("../guides/type.md")),
    ("captions", "Caption styles and where each belongs", include_str!("../guides/captions.md")),
    ("looks", "Colour grading, filters, effects, 3D and templates", include_str!("../guides/looks.md")),
    ("sound", "Voice, music, effects and levels", include_str!("../guides/sound.md")),
    ("shorts", "Vertical video for phones", include_str!("../guides/shorts.md")),
    ("explainer", "Turning a topic or script into a video", include_str!("../guides/explainer.md")),
    ("interview", "Editing a talking-head recording", include_str!("../guides/interview.md")),
    ("more", "Many videos from one project, nested projects, 3D models, web pages as clips", include_str!("../guides/more.md")),
    ("stock", "Finding media and using licences properly", include_str!("../guides/stock.md")),
];

pub fn list() -> Vec<Value> {
    let tool = |name: &str, about: &str, props: Value, need: &[&str]| json!({
        "name": name, "description": about, "inputSchema": {"type": "object", "properties": props, "required": need}
    });
    let ops: String = ops::OPS.iter().map(|(n, d)| format!("\n- {n} {d}")).collect();
    let guides: Vec<&str> = GUIDES.iter().map(|g| g.0).collect();
    vec![
        tool("guide", "Read before a first edit: \"start\" explains the project format with an example. Other topics hold editing advice.", json!({"topic": {"type": "string", "enum": guides}}), &["topic"]),
        tool("get_project", "The project as it is now: size, length, tracks and clips.", json!({}), &[]),
        tool("properties", "Every property of one clip type, with ranges and what can be animated.", json!({"type": {"type": "string", "enum": project::KINDS}}), &["type"]),
        tool("edit", &format!("Change the project. All operations apply together as one undo step, or none do. Operations are objects with \"op\" and the fields shown:{ops}"),
            json!({"label": {"type": "string", "description": "What this does in a few words, shown to the person"}, "ops": {"type": "array", "items": {"type": "object"}}}), &["label", "ops"]),
        tool("choices", "List what can be used: caption looks (design.palette.typeface), effects, colour filters, transitions, entrances, templates and colour sets.", json!({"kind": {"type": "string", "enum": catalog::KINDS}}), &["kind"]),
        tool("add_template", "Add a ready-made title, name plate, chart, quote or overlay as ordinary editable clips. With no id, lists them and their text slots.",
            json!({"id": {"type": "string"}, "t": {"type": "number", "description": "When it starts, in seconds"}, "duration": {"type": "number"}, "palette": {"type": "string"}, "slots": {"type": "object", "description": "Slot name to text"}}), &[]),
        tool("subtitles", "Read an SRT or VTT file from the project folder into captions (src), or write the captions to a file (format).",
            json!({"src": {"type": "string"}, "style": {"type": "string"}, "format": {"type": "string", "enum": ["srt", "vtt", "txt"]}}), &[]),
        tool("look", "See frames of the video. Always look after changing something visible.",
            json!({"times": {"type": "array", "items": {"type": "number"}, "description": "Seconds; up to 12 frames. Left out: 6 spread across the video"}}), &[]),
        tool("review", "Check the edit for unreadable text, gaps, cut-off titles and missing files.", json!({}), &[]),
        tool("list_media", "Pictures, videos and sounds in the project folder.", json!({}), &[]),
        tool("search_stock", "Search free pictures, videos and sounds (Wikimedia Commons, Openverse, NASA, Internet Archive and others).",
            json!({"query": {"type": "string"}, "kind": {"type": "string", "enum": ["image", "video", "audio"]}, "page": {"type": "integer"}}), &["query", "kind"]),
        tool("add_stock", "Download one search result into the project and record its credit.", json!({"item": {"type": "object", "description": "A result from search_stock, unchanged"}}), &["item"]),
        tool("make_sound", "Create a sound file: built-in music, a sound effect, or a spoken voice. Returns its src.",
            json!({"kind": {"type": "string", "enum": ["music", "effect", "voice"]}, "id": {"type": "string", "description": "Music mood, effect id, or voice id"}, "text": {"type": "string", "description": "What the voice says"}, "seconds": {"type": "number"}, "seed": {"type": "integer"}}), &["kind"]),
        tool("list_sounds", "Music moods, sound effects and voices available.", json!({}), &[]),
        tool("transcribe", "Turn speech in a video or sound file into a captions clip. Only uses models already on this computer.",
            json!({"src": {"type": "string"}, "style": {"type": "string"}, "engine": {"type": "string"}, "model": {"type": "string"}, "language": {"type": "string"}}), &["src"]),
        tool("skill", "Run a one-step editing job such as cutting pauses, cutting to the beat or changing the shape. With no id, lists them.", json!({"id": {"type": "string"}, "args": {"type": "object"}}), &[]),
        tool("undo", "Undo the last change.", json!({}), &[]),
        tool("web_clip", "Play an HTML page from the project folder (CSS, GSAP, Three.js, Lottie) and add it as a transparent clip. Needs a browser; prefer ordinary clips.",
            json!({"page": {"type": "string"}, "at": {"type": "number"}, "seconds": {"type": "number"}, "width": {"type": "integer"}, "height": {"type": "integer"}, "still": {"type": "boolean"}}), &["page"]),
        tool("export", "Render the video to a file and check the result. With rows, one video each: name -> value for the project's vars, or clip.property -> value.",
            json!({"from": {"type": "number"}, "to": {"type": "number"}, "rows": {"type": "array", "items": {"type": "object"}}, "format": {"type": "string", "enum": ["mp4", "webm", "mov", "gif", "png", "hls", "wav"]}, "preset": {"type": "string", "enum": ["draft", "standard", "high"]}, "name": {"type": "string"}}), &[]),
    ]
}

pub fn call(studio: &Studio, name: &str, a: &Value, progress: &mut dyn FnMut(f32, &str)) -> Result<Vec<Part>, Failure> {
    let text = |s: String| Ok(vec![Part::Text(s)]);
    let data = |v: Value| Ok(vec![Part::Text(v.to_string())]);
    let need = |key: &str| a[key].as_str().ok_or_else(|| Failure::from(format!("\"{key}\" is missing")));
    studio.reload_if_touched()?;
    match name {
        "guide" => {
            let topic = need("topic")?;
            let g = GUIDES.iter().find(|g| g.0 == topic).ok_or_else(|| Failure::from(format!("no guide \"{topic}\"; there are: {}", GUIDES.iter().map(|g| g.0).collect::<Vec<_>>().join(", "))))?;
            text(if topic == "start" { format!("{}\n\n{}", g.2, vocabulary()) } else { g.2.into() })
        }
        "get_project" => {
            let (p, _) = studio.project();
            let mut v = serde_json::to_value(&p).map_err(|e| e.to_string())?;
            // Word timings are long and rarely needed; say how many there are.
            for c in v["tracks"].as_array_mut().into_iter().flatten().flat_map(|t| t["clips"].as_array_mut().into_iter().flatten()) {
                if let Some(words) = c["words"].as_array().filter(|w| w.len() > 24) {
                    let said: Vec<&str> = words.iter().filter_map(|w| w["w"].as_str()).collect();
                    c["words"] = json!(format!("{} words: {}", said.len(), said.join(" ")));
                }
            }
            v["length"] = json!(p.length());
            data(v)
        }
        "properties" => data(properties(need("type")?)?),
        "edit" => {
            let list = a["ops"].as_array().ok_or("\"ops\" must be a list")?;
            let before = studio.project().0;
            studio.edit(a["label"].as_str().unwrap_or("Edit"), "agent", list)?;
            data(changed(&before, &studio.project().0))
        }
        "choices" => {
            let all = catalog::list(need("kind")?)?;
            text(all.iter().map(|(id, name, about)| if about.is_empty() { id.clone() } else { format!("{id}: {name}. {about}") }).collect::<Vec<_>>().join(if all.iter().all(|l| l.2.is_empty()) { ", " } else { "\n" }))
        }
        "add_template" => {
            if a["id"].is_null() { return data(templates::list()); }
            let before = studio.project().0;
            templates::apply(studio, a, "agent")?;
            data(changed(&before, &studio.project().0))
        }
        "subtitles" => {
            if let Some(src) = a["src"].as_str() {
                let file = std::fs::read_to_string(studio.inside(src)?).map_err(|e| format!("cannot read {src}: {e}"))?;
                return data(json!({"ok": true, "words": crate::add_subtitles(studio, &file, a["style"].as_str(), "agent")?}));
            }
            let format = a["format"].as_str().unwrap_or("srt");
            let folder = studio.base.join("exports");
            std::fs::create_dir_all(&folder).map_err(|e| format!("cannot write to {}: {e}", folder.display()))?;
            let out = crate::server::free_name(&folder, "captions", format);
            std::fs::write(&out, crate::subtitles(studio, format)?).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
            data(json!({"file": out}))
        }
        "look" => {
            let length = studio.project().0.length();
            if length <= 0.0 { return Err("the project is empty".into()); }
            let times: Vec<f64> = match a["times"].as_array() {
                Some(l) if !l.is_empty() => l.iter().filter_map(Value::as_f64).map(|t| t.clamp(0.0, (length - 0.01).max(0.0))).take(12).collect(),
                _ => (0..6).map(|n| length * (n as f64 + 0.5) / 6.0).collect(),
            };
            let (sheet, warnings) = contact_sheet(studio, &times)?;
            let mut note = format!("Frames, left to right then down, at {} seconds.", times.iter().map(|t| format!("{t:.2}")).collect::<Vec<_>>().join(", "));
            for w in warnings { note += &format!("\nProblem: {w}"); }
            Ok(vec![Part::Jpeg(sheet), Part::Text(note)])
        }
        "review" => data(skills::run(studio, "review", &json!({}), "agent", progress)?),
        "list_media" => data(json!(studio.media())),
        "search_stock" => {
            let q = arcx_stock::Query { text: need("query")?.into(), kind: need("kind")?.into(), provider: None, commercial: true, page: a["page"].as_u64().unwrap_or(1) as u32 };
            let mut found = serde_json::to_value(arcx_stock::search(&q)?).map_err(|e| e.to_string())?;
            if let Some(items) = found["items"].as_array_mut() { items.truncate(12); }
            data(found)
        }
        "add_stock" => {
            let item: arcx_stock::Item = serde_json::from_value(a["item"].clone()).map_err(|e| format!("pass a search result unchanged: {e}"))?;
            data(crate::add_stock(studio, &item, "agent")?)
        }
        "make_sound" => {
            let (id, seed) = (a["id"].as_str().unwrap_or(""), a["seed"].as_u64().unwrap_or(1));
            data(match need("kind")? {
                "music" => {
                    let score = arcx_stock::Score { mood: id.into(), seconds: a["seconds"].as_f64().unwrap_or_else(|| studio.project().0.length().max(15.0)).clamp(4.0, 900.0), bpm: None, seed };
                    crate::make(studio, "music", &format!("{id} {seed}"), |out| arcx_stock::compose(&score, out))?
                }
                "effect" => crate::make(studio, "sounds", &format!("{id} {seed}"), |out| arcx_stock::effect(id, seed, out))?,
                "voice" => { let words = need("text")?; crate::make(studio, "voice", id, |out| arcx_speech::speak(words, id, 1.0, out))? }
                other => return Err(format!("unknown kind \"{other}\"").into()),
            })
        }
        "list_sounds" => data(json!({"moods": arcx_stock::moods(), "effects": arcx_stock::effects(), "voices": arcx_speech::voices()})),
        "transcribe" => {
            let mut args = a.clone();
            // Large downloads are for a person to approve in the editor.
            args["allowDownload"] = json!(false);
            data(crate::transcribe(studio, &args, "agent", progress)?)
        }
        "skill" => match a["id"].as_str() { None => data(skills::list()), Some(id) => data(skills::run(studio, id, &a["args"], "agent", progress)?) },
        "web_clip" => {
            // An agent may only play pages that are part of the project.
            studio.inside(need("page")?)?;
            data(crate::add_page(studio, a, "agent", progress)?)
        }
        "undo" => text(studio.undo("agent")?),
        "export" => {
            let (project, format) = (studio.project().0, a["format"].as_str().unwrap_or("mp4"));
            if format != "wav" && !arcx_av::FORMATS.contains(&format) { return Err(format!("unknown format \"{format}\"").into()); }
            let folder = studio.base.join("exports");
            std::fs::create_dir_all(&folder).map_err(|e| format!("cannot write to {}: {e}", folder.display()))?;
            let stem = crate::server::file_stem(a["name"].as_str().unwrap_or(if project.name.is_empty() { "video" } else { &project.name }));
            let range = (a["from"].is_number() || a["to"].is_number()).then(|| (a["from"].as_f64().unwrap_or(0.0), a["to"].as_f64().unwrap_or(f64::INFINITY)));
            let rows: Vec<_> = a["rows"].as_array().into_iter().flatten().filter_map(Value::as_object).cloned().collect();
            let make = |out| export::Options { preset: a["preset"].as_str().unwrap_or("standard").into(), range, ..export::Options::new(out, format) };
            if rows.is_empty() { return data(studio.export(&make(crate::server::free_name(&folder, &stem, format)), &AtomicBool::new(false), progress)?); }
            data(json!(crate::batch::export(studio, &rows, &make(folder.join(format!("{stem} {{{{n}}}}.{format}"))), &AtomicBool::new(false), progress)?))
        }
        _ => Err(format!("there is no tool \"{name}\"").into()),
    }
}

fn changed(before: &project::Project, after: &project::Project) -> Value {
    let ids = |p: &project::Project| p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.clone()).collect::<Vec<_>>();
    let old = ids(before);
    let fresh: Vec<String> = ids(after).into_iter().filter(|i| !old.contains(i)).collect();
    json!({"ok": true, "newClips": fresh, "length": after.length(), "next": "look at the frames you changed"})
}

pub fn properties(kind: &str) -> Result<Value, Failure> {
    if !project::KINDS.contains(&kind) { return Err(format!("unknown clip type \"{kind}\"; there are: {}", project::KINDS.join(", ")).into()); }
    let mut out = serde_json::Map::new();
    for f in project::FIELDS.iter().filter(|f| f.applies_to(kind)) {
        let range = match f.ty {
            project::Ty::Num(a, b) => format!(" ({a} to {b})"),
            project::Ty::One(o) | project::Ty::Move(o) => format!(" [{}]", o.join(", ")),
            _ => String::new(),
        };
        out.insert(f.name.into(), json!(format!("{}{range}{}", f.doc, if f.animates { ". Can be animated in keys" } else { "" })));
    }
    if kind == "captions" { out.insert("style".into(), json!(arcx_draw::captions::STYLES.iter().map(|s| (s.id.to_string(), json!(s.about))).collect::<serde_json::Map<_, _>>())); }
    Ok(json!({"type": kind, "always": "id, type, start, duration, keys", "properties": out}))
}

fn vocabulary() -> String {
    let ids = |kind: &str| catalog::list(kind).unwrap_or_default().into_iter().map(|l| l.0).collect::<Vec<_>>().join(", ");
    format!("Clip types: {}.\nEntrances and exits: {}.\nTransitions: {}.\nEases: {}, or bezier(x1,y1,x2,y2).\nCaption styles: {}. Add a colour set and typeface as in \"duet.lagoon.serif\"; choices(looks) lists them all.\nEffects: {}.\nColour filters: {}.\nTemplates for add_template: {}.\nColour sets: {}.",
        project::KINDS.join(", "), project::MOVES.join(", "), project::TRANSITIONS.join(", "), anim::EASES.join(", "),
        ids("styles"), ids("effects"), ids("filters"), ids("templates"), ids("palettes"))
}

/// Frames side by side in one picture, which costs a model far less than one each.
pub fn contact_sheet(studio: &Studio, times: &[f64]) -> Result<(Vec<u8>, Vec<String>), Failure> {
    let p = studio.project().0;
    let columns = match (times.len(), p.width > p.height) { (1, _) => 1, (n, true) => n.min(3), (n, false) => n.min(6) } as u32;
    let width = if times.len() == 1 { 960.min(p.width) } else { (1500 / columns).min(640) } & !1;
    let rows = (times.len() as u32).div_ceil(columns);
    let mut sheet: Option<(tiny_skia::Pixmap, u32)> = None;
    let mut warnings = Vec::new();
    for (n, t) in times.iter().enumerate() {
        let (frame, _, mut w) = studio.frame(*t, width)?;
        warnings.append(&mut w);
        if sheet.is_none() {
            let mut s = tiny_skia::Pixmap::new(columns * (width + 6) - 6, rows * (frame.height() + 6) - 6).ok_or("too many frames")?;
            s.fill(tiny_skia::Color::from_rgba8(128, 128, 128, 255));
            sheet = Some((s, frame.height()));
        }
        let (s, h) = sheet.as_mut().expect("made above");
        s.draw_pixmap((n as u32 % columns * (width + 6)) as i32, (n as u32 / columns * (*h + 6)) as i32, frame.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
    }
    warnings.sort();
    warnings.dedup();
    Ok((crate::jpeg(&sheet.ok_or("no frames")?.0, 80)?, warnings))
}
