//! Draws every effect, filter, transition, mask and some 3D on one photo.
//! `cargo run -p arcx-draw --example looks -- <photo> <second photo> <out dir>`

use arcx_core::{look, project::{Project, TRANSITIONS}};
use arcx_draw::{Canvas, Engine, Footage};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::{Pixmap, PixmapPaint, Transform};

struct NoVideo;
impl Footage for NoVideo {
    fn size(&self, _: &str) -> Result<(u32, u32), String> { Err("no video here".into()) }
    fn duration(&self, _: &str) -> Result<f64, String> { Err("no video here".into()) }
    fn frame(&self, _: &str, _: &str, _: f64, _: u32, _: u32) -> Result<Arc<Pixmap>, String> { Err("no video here".into()) }
}

fn sheet(engine: &Engine, frames: &[(String, Value, f64)], columns: u32, width: u32, out: PathBuf) {
    let mut sheet: Option<Pixmap> = None;
    for (n, (name, tracks, t)) in frames.iter().enumerate() {
        let p = Project::parse(&json!({"arcx": 1, "width": 1920, "height": 1080, "background": "#16191C", "tracks": tracks}).to_string()).unwrap_or_else(|e| panic!("{name}: {e:#?}"));
        let height = width * 9 / 16;
        let mut canvas = Canvas::new(width, height).unwrap();
        let began = std::time::Instant::now();
        engine.draw(&p, n as u64, *t, &mut canvas);
        let _ = began;
        for w in &canvas.warnings { println!("warning: {w}"); }
        let rows = (frames.len() as u32).div_ceil(columns);
        let sheet = sheet.get_or_insert_with(|| Pixmap::new(columns * (width + 6), rows * (height + 6)).unwrap());
        let label = Project::parse(&json!({"arcx": 1, "width": 1920, "height": 1080, "background": "#0000", "tracks": [{"clips": [{"type": "text", "text": name, "x": "3%", "y": "92%", "anchor": "left", "align": "left", "size": 74, "weight": 700, "background": "#000000C0", "padding": 14, "duration": 9}]}]}).to_string()).unwrap();
        let mut tag = Canvas::new(width, height).unwrap();
        engine.draw(&label, 1000 + n as u64, 0.5, &mut tag);
        let (x, y) = ((n as u32 % columns * (width + 6)) as i32, (n as u32 / columns * (height + 6)) as i32);
        for pm in [&canvas.pixmap, &tag.pixmap] { sheet.draw_pixmap(x, y, pm.as_ref(), &PixmapPaint::default(), Transform::identity(), None); }
    }
    sheet.unwrap().save_png(&out).unwrap();
}

fn main() {
    let began = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let (a, b, out) = (&args[1], &args[2], PathBuf::from(&args[3]));
    std::fs::create_dir_all(&out).unwrap();
    let engine = Engine::new(PathBuf::from("."), None, 128 << 20, Box::new(NoVideo));
    let photo = |src: &str| json!({"type": "image", "src": src, "fit": "cover", "w": 1920, "h": 1080, "duration": 4});
    let with = |mut v: Value, extra: Value| { for (k, e) in extra.as_object().unwrap() { v[k] = e.clone(); } v };
    let one = |clip: Value| json!([{"clips": [clip]}]);

    let effects: Vec<_> = look::EFFECTS.iter().map(|e| (e.id.to_string(), if e.id == "aura" {
        json!([{"clips": [photo(a)]}, {"clips": [{"type": "text", "text": "Aura", "size": 420, "weight": 800, "duration": 4, "effects": [{"type": "aura", "amount": 0.7}]}]}])
    } else { one(with(photo(a), json!({"effects": [{"type": e.id, "amount": 0.6}]}))) }, 1.3)).collect();
    sheet(&engine, &effects, 7, 300, out.join("effects.png"));

    let filters: Vec<_> = look::FILTERS.iter().map(|f| (f.id.to_string(), one(with(photo(a), json!({"filter": f.id}))), 1.0)).collect();
    sheet(&engine, &filters, 6, 340, out.join("filters.png"));

    let changes: Vec<_> = TRANSITIONS.iter().map(|k| (k.to_string(), json!([{"clips": [photo(a), with(photo(b), json!({"start": 4, "transition": {"type": k, "duration": 1, "ease": "linear"}}))]}]), 4.38)).collect();
    sheet(&engine, &changes, 6, 340, out.join("transitions.png"));

    let title = |extra: Value| with(json!({"type": "text", "text": "DEPTH", "size": 420, "weight": 900, "fill": "#F2B23E", "duration": 4}), extra);
    let mut deep = vec![
        ("extrude".to_string(), one(title(json!({"extrude": 60}))), 1.0),
        ("extrude + tilt".into(), one(title(json!({"extrude": 110, "tiltY": -38, "tiltX": 14}))), 1.0),
        ("lean back".into(), one(title(json!({"tiltX": 62, "extrude": 40}))), 1.0),
        ("photo tilt + shadow".into(), one(with(photo(a), json!({"w": 1100, "h": 640, "radius": 40, "tiltY": 34, "tiltX": 8, "shadow": "0 40 80 #000000C0"}))), 1.0),
        ("camera".into(), json!([{"clips": [with(photo(b), json!({"z": -600, "scale": 1.4}))]}, {"clips": [title(json!({"z": 300, "extrude": 50}))]}, {"clips": [{"type": "camera", "duration": 4, "tiltY": 24, "x": 1000}]}]), 1.0),
        ("adjust half".into(), json!([{"clips": [photo(a)]}, {"clips": [{"type": "adjust", "duration": 4, "filter": "noir", "opacity": 0.5}]}]), 1.0),
        ("grade".into(), one(with(photo(a), json!({"lift": "#707C90", "gain": "#907F6C", "curve": "0,0 0.25,0.18 0.75,0.84 1,1", "vignette": 0.4}))), 1.0),
        ("shadows up".into(), one(with(photo(a), json!({"shadows": 0.8, "highlights": -0.6}))), 1.0),
    ];
    for m in ["ellipse", "band", "column", "star", "heart"] { deep.push((format!("mask {m}"), one(with(photo(a), json!({"mask": m, "feather": if m == "ellipse" { 0.5 } else { 0.0 }}))), 1.0)); }
    for m in ["flip", "turn", "swing"] { deep.push((format!("enter {m}"), one(title(json!({"enter": {"type": m, "duration": 1}}))), 0.2)); }
    sheet(&engine, &deep, 4, 480, out.join("depth.png"));
    println!("{:.1} s", began.elapsed().as_secs_f64());
}
