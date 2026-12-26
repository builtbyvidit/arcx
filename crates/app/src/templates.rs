//! Ready-made pieces: titles, name plates, charts, overlays. A template is plain
//! data in `templates/templates.json`; adding one makes ordinary clips that can
//! be edited like any other.

use crate::studio::{Failure, Studio};
use arcx_core::{paint, project::Project};
use arcx_draw::{captions::{self, Palette, PALETTES}, Engine};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

/// Sizes in the file are for a frame whose shorter side is this long.
const SIDE: f64 = 1080.0;

const FONTS: &[(&str, &str)] = &[
    ("$sans", "Segoe UI Variable Display, Segoe UI, Helvetica Neue, Inter, Arial"), ("$heavy", "Segoe UI Black, Arial Black, Inter, Arial"),
    ("$poster", "Impact, Haettenschweiler, Anton, Arial Narrow"), ("$serif", "Georgia, Palatino Linotype, Times New Roman"),
    ("$typed", "Courier New, Courier, Consolas"), ("$mono", "Cascadia Mono, Consolas, Menlo, DejaVu Sans Mono"),
    ("$hand", "Segoe Print, Ink Free, Bradley Hand ITC, Comic Sans MS"), ("$script", "Segoe Script, Brush Script MT, Lucida Handwriting"),
    ("$narrow", "Bahnschrift, DIN Alternate, Roboto Condensed, Arial Narrow"),
];

pub fn all() -> &'static [Value] {
    static LIST: OnceLock<Vec<Value>> = OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str(include_str!("../templates/templates.json")).expect("the built-in templates are valid"))
}

fn slots(t: &Value) -> impl Iterator<Item = (&str, &str, &str)> {
    t["slots"].as_array().into_iter().flatten().map(|s| (s[0].as_str().unwrap_or(""), s[1].as_str().unwrap_or(""), s[2].as_str().unwrap_or("")))
}

pub fn list() -> Value {
    json!({
        "templates": all().iter().map(|t| json!({"id": t["id"], "name": t["name"], "group": t["group"], "about": t["about"], "duration": t["duration"],
            "slots": slots(t).map(|(id, label, default)| json!({"id": id, "label": label, "default": default})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "palettes": palettes(),
    })
}

pub fn palettes() -> Vec<Value> { PALETTES.iter().map(|p| json!({"id": p.id, "name": p.name, "colors": [p.ink, p.pop, p.ground]})).collect() }

fn light(c: [f32; 3]) -> f32 {
    let v = c.map(|x| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) });
    v[0] * 0.2126 + v[1] * 0.7152 + v[2] * 0.0722
}

fn rgb(hex: &str) -> [f32; 3] { paint::color(hex).map_or([1.0; 3], |c| [c.red(), c.green(), c.blue()]) }

/// `color` moved towards `other` until it can be read on `ground`.
fn legible(color: &str, ground: &str, other: &str) -> String {
    let (from, to, under) = (rgb(color), rgb(other), light(rgb(ground)));
    let mixed = (0..=10).map(|n| { let k = n as f32 / 10.0; [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * k) })
        .find(|c| { let l = light(*c); (l.max(under) + 0.05) / (l.min(under) + 0.05) >= 4.0 }).unwrap_or(to);
    let [r, g, b] = mixed.map(|v| (v * 255.0).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

struct Filling<'a> { palette: &'a Palette, words: Vec<(String, String)>, w: f64, h: f64, unit: f64, total: f64, end: f64 }

impl Filling<'_> {
    fn colour(&self, name: &str) -> Option<String> {
        let p = self.palette;
        let dark_ink = light(rgb(p.ink)) < 0.3;
        // Over a picture, and on a page, light and dark swap roles in a light palette.
        let (page, page_text) = if dark_ink { (p.ground, p.ink) } else { (p.ink, p.ground) };
        Some(match name {
            "$ink" => p.ink.into(), "$pop" => p.pop.into(), "$soft" => p.soft.into(), "$ground" => p.ground.into(),
            "$accent" => legible(p.pop, p.ground, p.ink), "$bare" => page.into(),
            "$soft-light" => if dark_ink { p.ground } else { p.soft }.into(),
            "$page" => page.into(), "$pagetext" => page_text.into(), "$pagepop" => legible(p.pop, page, page_text),
            "$on" => if captions::on(paint::color(p.pop)?) == tiny_skia::Color::WHITE { "#FFFFFF" } else { "#121212" }.into(),
            _ => return None,
        })
    }

    fn text(&self, s: &str) -> String {
        if let Some(c) = self.colour(s) { return c; }
        let mut out = s.to_string();
        for (id, said) in &self.words { out = out.replace(&format!("{{{id}}}"), said); }
        for (short, full) in FONTS { out = out.replace(short, full); }
        out
    }

    fn value(&self, field: &str, v: &Value) -> Value {
        let round = |n: f64| json!((n * 100.0).round() / 100.0);
        let sized = matches!(field, "x" | "y" | "w" | "h" | "size" | "strokeWidth" | "radius" | "padding" | "blur" | "extrude" | "z");
        match v {
            Value::Number(n) if sized => round(n.as_f64().unwrap_or(0.0) * self.unit),
            // "50%+120": a share of the frame, then a distance.
            Value::String(s) if sized => {
                let Some((share, more)) = s.split_once('%') else { return v.clone() };
                if more.is_empty() { return v.clone(); }
                let whole = if matches!(field, "x" | "w") { self.w } else { self.h };
                round(share.parse::<f64>().unwrap_or(0.0) / 100.0 * whole + more.parse::<f64>().unwrap_or(0.0) * self.unit)
            }
            Value::String(s) if field == "draw" => json!(number(self.text(s).trim_end_matches('%')).unwrap_or(0.0) / 100.0),
            Value::String(s) if field == "shadow" => {
                let parts: Vec<String> = s.split(' ').map(|p| p.parse::<f64>().map_or_else(|_| p.to_string(), |n| format!("{}", (n * self.unit * 10.0).round() / 10.0))).collect();
                json!(parts.join(" "))
            }
            Value::String(s) => json!(self.text(s)),
            other => other.clone(),
        }
    }

    /// Keys near the end stay near the end when a template is made longer.
    fn time(&self, t: f64) -> f64 { if t > self.total * 0.8 { t + self.end - self.total } else { t } }

    fn clip(&self, from: &Value) -> Result<Option<Value>, Failure> {
        let mut out = Map::new();
        let start = self.time(from["start"].as_f64().unwrap_or(0.0));
        for (k, v) in from.as_object().into_iter().flatten() {
            match k.as_str() {
                "fit" | "group" | "run" | "start" | "duration" => {}
                "enter" | "exit" => { out.insert(k.clone(), json!({"type": v[0], "duration": v[1]})); }
                "effects" => { out.insert(k.clone(), v.as_array().into_iter().flatten().map(|e| { let mut e = e.clone(); if let Some(c) = e["color"].as_str() { e["color"] = json!(self.text(c)); } e }).collect()); }
                "data" => { out.insert(k.clone(), data(&self.text(v.as_str().unwrap_or("")))?); }
                "to" => { let said = self.text(v.as_str().unwrap_or("")); out.insert(k.clone(), json!(number(&said).ok_or_else(|| Failure::from(format!("\"{said}\" is not a number")))?)); }
                "keys" => {
                    let keys: Map<String, Value> = v.as_object().into_iter().flatten().map(|(prop, list)| {
                        let list: Vec<Value> = list.as_array().into_iter().flatten().map(|key| {
                            let mut one = json!({"t": self.time(key[0].as_f64().unwrap_or(0.0)), "v": self.value(prop, &key[1])});
                            if key[2].is_string() { one["ease"] = key[2].clone(); }
                            one
                        }).collect();
                        (prop.clone(), json!(list))
                    }).collect();
                    out.insert(k.clone(), json!(keys));
                }
                _ => { out.insert(k.clone(), self.value(k, v)); }
            }
        }
        if from["to"].is_string() && self.text(from["to"].as_str().unwrap_or("")).contains('.') { out.insert("decimals".into(), json!(1)); }
        for empty in ["prefix", "suffix"] { if out.get(empty) == Some(&json!("")) { out.remove(empty); } }
        if out.get("text").is_some_and(|t| t.as_str().is_some_and(|t| t.trim().is_empty())) { return Ok(None); }
        out.insert("start".into(), json!(start));
        out.insert("duration".into(), json!(from["duration"].as_f64().unwrap_or(self.end - start)));
        Ok(Some(Value::Object(out)))
    }
}

fn number(s: &str) -> Option<f64> { s.replace([',', ' ', '\u{a0}'], "").parse().ok().filter(|n: &f64| n.is_finite()) }

/// "Sleep: 7.5, Work: 8" as chart data.
pub fn data(s: &str) -> Result<Value, Failure> {
    let rows: Option<Vec<Value>> = s.split([',', '\n', ';']).filter(|p| !p.trim().is_empty()).map(|p| {
        let (label, v) = p.rsplit_once(':')?;
        Some(json!({"label": label.trim(), "value": number(v.trim())?}))
    }).collect();
    rows.filter(|r| !r.is_empty()).map(|r| json!(r)).ok_or_else(|| "write the numbers like \"Tea: 12, Coffee: 30\"".into())
}

/// The clips of a template for a frame of this size, bottom layer first, timed from 0.
pub fn build(engine: &Engine, id: &str, palette: &str, given: &Value, size: (u32, u32), duration: Option<f64>) -> Result<Vec<Value>, Failure> {
    let ids = || all().iter().filter_map(|t| t["id"].as_str()).collect::<Vec<_>>().join(", ");
    let t = all().iter().find(|t| t["id"] == id).ok_or_else(|| Failure::from(format!("there is no template \"{id}\"; there are: {}", ids())))?;
    let palette = PALETTES.iter().find(|p| p.id == palette || palette.is_empty())
        .ok_or_else(|| Failure::from(format!("there is no colour set \"{palette}\"; there are: {}", PALETTES.iter().map(|p| p.id).collect::<Vec<_>>().join(", "))))?;
    for k in given.as_object().into_iter().flatten().map(|(k, _)| k) {
        if !slots(t).any(|s| s.0 == k) { return Err(format!("\"{id}\" has no text called \"{k}\"; it has: {}", slots(t).map(|s| s.0).collect::<Vec<_>>().join(", ")).into()); }
    }
    let words = slots(t).map(|(id, _, default)| (id.to_string(), match &given[id] { Value::String(s) => s.clone(), Value::Number(n) => n.to_string(), _ => default.to_string() })).collect();
    let total = t["duration"].as_f64().unwrap_or(4.0);
    let (w, h) = (size.0 as f64, size.1 as f64);
    let f = Filling { palette, words, w, h, unit: w.min(h) / SIDE, total, end: duration.unwrap_or(total).clamp(1.0, 3600.0).max(total * 0.5) };
    let mut out = Vec::new();
    for from in t["clips"].as_array().into_iter().flatten() {
        let Some(mut clip) = f.clip(from)? else { continue };
        if from["fit"] == true { fit(engine, &mut clip, size); }
        if from["run"] == true {
            // Text running past leaves exactly when the last word is gone.
            if let (Some(long), Some(last)) = (natural(engine, &clip, size), clip["keys"]["x"].as_array_mut().and_then(|k| k.last_mut())) { last["v"] = json!(-long.ceil()); }
        }
        if from["group"] == true { swing(&mut clip, &t["groupMove"], &f); }
        out.push(clip);
    }
    Ok(out)
}

/// Shrinks a line of text until it fits its width.
fn fit(engine: &Engine, clip: &mut Value, size: (u32, u32)) {
    let room = match &clip["w"] { Value::Number(n) => n.as_f64().unwrap_or(0.0), Value::String(s) => s.trim_end_matches('%').parse::<f64>().unwrap_or(100.0) / 100.0 * size.0 as f64, _ => return };
    let Some(natural) = natural(engine, clip, size) else { return };
    if natural > room * 0.97 { clip["size"] = json!((clip["size"].as_f64().unwrap_or(64.0) * room * 0.97 / natural * 10.0).floor() / 10.0); }
}

/// How wide the text of a clip is on one line.
fn natural(engine: &Engine, clip: &Value, size: (u32, u32)) -> Option<f64> {
    let mut alone = json!({"type": "text", "duration": 1});
    for k in ["text", "font", "size", "weight", "tracking", "uppercase", "italic"] { if !clip[k].is_null() { alone[k] = clip[k].clone(); } }
    // Measured small in a wide frame, where nothing wraps, then scaled up.
    let size_asked = alone["size"].as_f64()?;
    alone["size"] = json!(10);
    let p = Project::parse(&json!({"arcx": 1, "width": 7680, "height": size.1, "tracks": [{"clips": [alone]}]}).to_string()).ok()?;
    engine.bounds(&p, 0.5).first().map(|b| b.w as f64 * size_asked / 10.0)
}

/// Turns and scales one clip of a group about the middle of the frame.
fn swing(clip: &mut Value, how: &Value, f: &Filling) {
    let px = |v: &Value, whole: f64| match v { Value::Number(n) => n.as_f64().unwrap_or(0.0), Value::String(s) => s.trim_end_matches('%').parse::<f64>().unwrap_or(50.0) / 100.0 * whole, _ => whole / 2.0 };
    let (dx, dy) = (px(&clip["x"], f.w) - f.w / 2.0, px(&clip["y"], f.h) - f.h / 2.0);
    let along = |name: &str, p: f64| { let k = &how[name]; let (a, b) = (k[0][1].as_f64().unwrap_or(0.0), k[1][1].as_f64().unwrap_or(0.0)); a + (b - a) * arcx_core::anim::ease(k[1][2].as_str().unwrap_or("out"), p as f32) as f64 };
    let length = how["rotation"][1][0].as_f64().unwrap_or(0.7);
    let tidy = |v: f64| (v * 1000.0).round() / 1000.0;
    let mut keys = json!({"x": [], "y": [], "rotation": [], "scale": []});
    const STEPS: usize = 18;
    for n in 0..=STEPS {
        let p = n as f64 / STEPS as f64;
        let (turn, scale) = (along("rotation", p), along("scale", p));
        let (s, c) = turn.to_radians().sin_cos();
        for (name, v) in [("x", f.w / 2.0 + (dx * c - dy * s) * scale), ("y", f.h / 2.0 + (dx * s + dy * c) * scale), ("rotation", turn), ("scale", scale)] {
            keys[name].as_array_mut().expect("made above").push(json!({"t": tidy(length * p), "v": tidy(v), "ease": "linear"}));
        }
    }
    clip["keys"] = keys;
    clip["exit"] = json!({"type": how["exit"][0], "duration": how["exit"][1]});
}

/// Puts a template on the timeline, on tracks of its own, as one undo step.
pub fn apply(studio: &Studio, a: &Value, by: &str) -> Result<(), Failure> {
    let id = a["id"].as_str().ok_or("say which template with \"id\"")?;
    let project = studio.project().0;
    let at = a["t"].as_f64().or(a["at"].as_f64()).unwrap_or(0.0).max(0.0);
    let clips = build(&studio.engine, id, a["palette"].as_str().unwrap_or(""), &a["slots"], (project.width, project.height), a["duration"].as_f64())?;
    let span = |c: &Value| { let s = c["start"].as_f64().unwrap_or(0.0); (s, s + c["duration"].as_f64().unwrap_or(0.0)) };
    let end = clips.iter().map(|c| span(c).1).fold(0.0, f64::max);
    // A clip needs a track above everything it shares a moment with.
    let mut lanes: Vec<usize> = Vec::new();
    for (n, c) in clips.iter().enumerate() {
        let (s, e) = span(c);
        lanes.push((0..n).filter(|m| { let (a, b) = span(&clips[*m]); a < e - 1e-6 && s < b - 1e-6 }).map(|m| lanes[m] + 1).max().unwrap_or(0));
    }
    let need = lanes.iter().max().map_or(0, |m| m + 1);
    let free = |t: &&arcx_core::project::Track| t.id.starts_with("graphics") && !t.locked && t.clips.iter().all(|c| c.start >= at + end - 1e-6 || c.end() <= at + 1e-6);
    let mut tracks: Vec<String> = project.tracks.iter().filter(free).map(|t| t.id.clone()).take(need).collect();
    let mut ops = Vec::new();
    let name = all().iter().find(|t| t["id"] == id).and_then(|t| t["name"].as_str()).unwrap_or(id);
    let mut next = 1;
    while tracks.len() < need {
        let id = loop { let id = format!("graphics{next}"); next += 1; if project.tracks.iter().all(|t| t.id != id) && !tracks.contains(&id) { break id; } };
        ops.push(json!({"op": "addTrack", "id": id, "name": format!("Graphics {}", id.trim_start_matches("graphics"))}));
        tracks.push(id);
    }
    for (mut clip, lane) in clips.into_iter().zip(lanes) {
        clip["start"] = json!(((clip["start"].as_f64().unwrap_or(0.0) + at) * 1000.0).round() / 1000.0);
        ops.push(json!({"op": "add", "track": tracks[lane], "clip": clip}));
    }
    studio.edit(&format!("Add {}", name.to_lowercase()), by, &ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct None_;
    impl arcx_draw::Footage for None_ {
        fn size(&self, _: &str) -> Result<(u32, u32), String> { Err("none".into()) }
        fn duration(&self, _: &str) -> Result<f64, String> { Err("none".into()) }
        fn frame(&self, _: &str, _: &str, _: f64, _: u32, _: u32) -> Result<std::sync::Arc<tiny_skia::Pixmap>, String> { Err("none".into()) }
    }

    fn engine() -> Engine { Engine::new(std::env::temp_dir(), None, 16 << 20, Box::new(None_)) }

    /// Every template in every colour set and frame shape must make a project
    /// that is valid, says what was asked and keeps its words inside the frame.
    #[test]
    fn every_template_fits_every_frame() {
        let engine = engine();
        let mut faults = Vec::new();
        for t in all() {
            let id = t["id"].as_str().unwrap();
            for size in [(1920, 1080), (1080, 1920), (1080, 1080), (640, 360)] {
                for palette in PALETTES {
                    if size != (1920, 1080) && palette.id != "ember" { continue; }
                    let clips = match build(&engine, id, palette.id, &Value::Null, size, None) { Ok(c) => c, Err(f) => { faults.push(format!("{id} {}: {}", palette.id, f.text())); continue } };
                    let long = t["duration"].as_f64().unwrap();
                    let said = json!(clips).to_string();
                    if FONTS.iter().any(|f| said.contains(f.0)) || said.contains("\"$p") || said.contains("\"$i") || slots(t).any(|s| said.contains(&format!("{{{}}}", s.0))) { faults.push(format!("{id}: something was left unfilled in {said}")); }
                    let tracks: Vec<Value> = clips.iter().map(|c| json!({"clips": [c]})).collect();
                    let p = match Project::parse(&json!({"arcx": 1, "width": size.0, "height": size.1, "tracks": tracks}).to_string()) { Ok(p) => p, Err(i) => { faults.push(format!("{id} {} {size:?}: {}", palette.id, Failure::from(i).text())); continue } };
                    if (p.length() - long).abs() > 0.01 { faults.push(format!("{id} lasts {} seconds, not {long}", p.length())); }
                    if palette.id != "ember" { continue; }
                    let words: Vec<&str> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(c.kind.as_str(), "text" | "number" | "chart") && !c.keys.contains_key("x") && c.effects.is_none()).map(|c| c.id.as_str()).collect();
                    for b in engine.bounds(&p, long * 0.55).iter().filter(|b| words.contains(&b.id.as_str())) {
                        if b.x < -2.0 || b.y < -2.0 || b.x + b.w > size.0 as f32 + 2.0 || b.y + b.h > size.1 as f32 + 2.0 { faults.push(format!("{id} {size:?}: {} is outside the frame: {:.0},{:.0} {:.0}x{:.0}", b.id, b.x, b.y, b.w, b.h)); }
                    }
                }
            }
        }
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    #[test]
    fn slots_take_text_numbers_and_data() {
        let e = engine();
        assert_eq!(data("Tea: 1,200\nCoffee: 3").unwrap_err().text(), "write the numbers like \"Tea: 12, Coffee: 30\"");
        assert_eq!(data("Tea: 12, Coffee: 3.5").unwrap(), json!([{"label": "Tea", "value": 12.0}, {"label": "Coffee", "value": 3.5}]));
        assert!(build(&e, "nothing", "", &Value::Null, (640, 360), None).unwrap_err().text().contains("headline"));
        assert!(build(&e, "headline", "nothing", &Value::Null, (640, 360), None).unwrap_err().text().contains("ember"));
        assert!(build(&e, "headline", "", &json!({"wrong": "x"}), (640, 360), None).unwrap_err().text().contains("title"));
        let clips = build(&e, "headline", "", &json!({"title": "A river"}), (640, 360), Some(9.0)).unwrap();
        assert!(json!(clips).to_string().contains("A river"));
        assert!(clips.iter().all(|c| (c["start"].as_f64().unwrap() + c["duration"].as_f64().unwrap() - 9.0).abs() < 1e-6), "it lasts as long as asked");
    }
}
