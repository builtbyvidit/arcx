//! What there is to choose from, and pictures of it: effects, filters,
//! transitions, entrances, templates and caption looks.

use crate::studio::{Failure, Studio};
use crate::templates;
use arcx_core::{look, project::{self, Project}};
use arcx_draw::{captions, Canvas, Engine};
use serde_json::{json, Value};

const SCENES: [(&str, &str); 2] = [("coast.svg", include_str!("../scenes/coast.svg")), ("city.svg", include_str!("../scenes/city.svg"))];

/// A name made from an id: `slideLeft` becomes "Slide left".
fn title(id: &str) -> String {
    let mut out = String::new();
    for (i, c) in id.chars().enumerate() {
        if i == 0 { out.extend(c.to_uppercase()); } else if c.is_uppercase() { out.push(' '); out.extend(c.to_lowercase()); } else { out.push(c); }
    }
    out
}

/// Id, name and a line about each thing of a kind.
pub fn list(kind: &str) -> Result<Vec<(String, String, String)>, Failure> {
    let plain = |ids: &[&str]| ids.iter().filter(|i| **i != "none").map(|i| (i.to_string(), title(i), String::new())).collect();
    Ok(match kind {
        "effects" => look::EFFECTS.iter().map(|e| (e.id.into(), e.name.into(), e.about.into())).collect(),
        "filters" => look::FILTERS.iter().map(|f| (f.id.into(), f.name.into(), f.about.into())).collect(),
        "transitions" => plain(project::TRANSITIONS),
        "moves" => plain(project::MOVES),
        "templates" => templates::all().iter().map(|t| (t["id"].as_str().unwrap_or("").into(), t["name"].as_str().unwrap_or("").into(), t["about"].as_str().unwrap_or("").into())).collect(),
        "palettes" => captions::PALETTES.iter().map(|p| (p.id.into(), p.name.into(), format!("{} on {}, accent {}", p.ink, p.ground, p.pop))).collect(),
        "typefaces" => captions::FACES.iter().map(|f| (f.id.into(), f.name.into(), String::new())).collect(),
        "styles" => captions::STYLES.iter().map(|s| (s.id.into(), s.name.into(), s.about.into())).collect(),
        "looks" => captions::looks().into_iter().map(|l| (l.id, l.name, String::new())).collect(),
        _ => return Err(format!("there is no list \"{kind}\"; there are: {}", KINDS.join(", ")).into()),
    })
}

pub const KINDS: &[&str] = &["effects", "filters", "transitions", "moves", "templates", "palettes", "typefaces", "styles", "looks"];

/// Every caption look, with the parts it is made of.
pub fn caption_looks(engine: &Engine) -> Value {
    let mut faces = vec![json!({"id": "own", "name": "Its own", "font": ""})];
    faces.extend(captions::FACES.iter().map(|f| json!({"id": f.id, "name": f.name, "font": f.font.split(',').map(str::trim).find(|n| engine.has_font(n)).unwrap_or("")})));
    json!({
        "bases": captions::STYLES.iter().map(|s| json!({"id": s.id, "name": s.name, "about": s.about})).collect::<Vec<_>>(),
        "palettes": templates::palettes(), "faces": faces,
        "looks": captions::looks().into_iter().map(|l| json!({"id": l.id, "name": l.name, "base": l.base, "palette": l.palette, "face": if l.face.is_empty() { "own" } else { l.face }})).collect::<Vec<_>>(),
    })
}

pub fn caption_picture(engine: &Engine, id: &str) -> Result<Vec<u8>, Failure> {
    let style = captions::style(id).ok_or_else(|| Failure::from(format!("there is no caption style \"{id}\"")))?;
    let words: Vec<Value> = "Make every word count".split(' ').enumerate().map(|(i, w)| json!({"t": i as f64 * 0.3, "d": 0.28, "w": w})).collect();
    let p = Project::parse(&json!({"arcx": 1, "width": 720, "height": 450, "background": "linear(160, #5E6B70, #2B3338)", "tracks": [{"clips": [
        {"type": "captions", "duration": 3, "words": words, "style": id, "y": "50%", "size": (style.size * 780.0).min(110.0)}]}]}).to_string())?;
    let mut canvas = Canvas::new(480, 300).ok_or("not enough memory")?;
    engine.draw(&p, u64::MAX, 1.05, &mut canvas);
    crate::jpeg(&canvas.pixmap, 86)
}

const FRAMES: usize = 8;

/// Eight moments of one thing in a row, as a JPEG 1280 pixels wide. The fourth
/// shows it best, for use as a still.
pub fn strip(studio: &Studio, kind: &str, id: &str) -> Result<Vec<u8>, Failure> {
    let folder = studio.scratch()?.join("scenes");
    for (name, svg) in SCENES {
        if folder.join(name).exists() { continue; }
        std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(folder.join(name), svg)).map_err(|e| format!("cannot write to {}: {e}", folder.display()))?;
    }
    let known = |all: &str| if list(all)?.iter().any(|l| l.0 == id) { Ok(()) } else { Err(Failure::from(format!("there is no {kind} \"{id}\""))) };
    let scene = |n: usize| json!({"type": "image", "src": format!(".arcx/scenes/{}", SCENES[n].0), "duration": 60});
    let word = |text: &str| json!({"type": "text", "text": text, "size": 220, "weight": 700, "font": "Segoe UI Variable Display, Segoe UI, Helvetica Neue, Arial", "duration": 60});
    let tracks = |clips: Vec<Value>| json!(clips.into_iter().map(|c| json!({"clips": [c]})).collect::<Vec<_>>());
    let (content, times): (Value, [f64; FRAMES]) = match kind {
        "effect" => {
            known("effects")?;
            let effects = json!([{"type": id, "amount": 1}]);
            // This one lights up edges, so it needs something with edges.
            let clips = if id == "aura" { let mut w = word("Glow"); w["effects"] = effects; vec![scene(1), w] } else { let mut s = scene(0); s["effects"] = effects; vec![s] };
            (tracks(clips), std::array::from_fn(|n| 0.2 + n as f64 * 0.17))
        }
        "filter" => {
            known("filters")?;
            let mut s = scene(0);
            s["filter"] = json!(id);
            s["keys"] = json!({"mix": [{"t": 0, "v": 0}, {"t": 0.3, "v": 1}, {"t": 1.2, "v": 1}, {"t": 1.5, "v": 0}]});
            (tracks(vec![s]), std::array::from_fn(|n| n as f64 * 0.2))
        }
        "transition" => {
            known("transitions")?;
            let (mut a, mut b) = (scene(0), scene(1));
            a["duration"] = json!(1);
            b["start"] = json!(1);
            b["transition"] = json!({"type": id, "duration": 1});
            (json!([{"clips": [a, b]}]), std::array::from_fn(|n| 0.44 + n as f64 * 0.16))
        }
        "move" => {
            known("moves")?;
            let mut w = word("ArcX moves");
            w["enter"] = json!({"type": id, "duration": 1});
            (tracks(vec![w]), std::array::from_fn(|n| 0.04 + n as f64 * 0.15))
        }
        "template" => {
            let (id, palette) = id.split_once('.').unwrap_or((id, ""));
            let clips = templates::build(&studio.engine, id, palette, &Value::Null, (1920, 1080), None)?;
            let long = clips.iter().map(|c| c["start"].as_f64().unwrap_or(0.0) + c["duration"].as_f64().unwrap_or(0.0)).fold(0.0, f64::max);
            let mut ground = scene(1);
            ground["brightness"] = json!(-0.12);
            (tracks(std::iter::once(ground).chain(clips).collect()), std::array::from_fn(|n| long * (n as f64 + 0.6) / FRAMES as f64))
        }
        _ => return Err(format!("there are no pictures of \"{kind}\"").into()),
    };
    let p = Project::parse(&json!({"arcx": 1, "width": 1920, "height": 1080, "background": "linear(150, #3A4650, #1B2127)", "tracks": content}).to_string())?;
    let (w, h) = (160, 90);
    let mut row = tiny_skia::Pixmap::new(w * FRAMES as u32, h).ok_or("not enough memory")?;
    // Drawn at twice the size, so small lettering stays legible.
    let mut canvas = Canvas::new(w * 2, h * 2).ok_or("not enough memory")?;
    let half = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
    for (n, t) in times.into_iter().enumerate() {
        studio.engine.draw(&p, u64::MAX - 1, t, &mut canvas);
        row.draw_pixmap(0, 0, canvas.pixmap.as_ref(), &half, tiny_skia::Transform::from_row(0.5, 0.0, 0.0, 0.5, (n as u32 * w) as f32, 0.0), None);
    }
    crate::jpeg(&row, 82)
}
