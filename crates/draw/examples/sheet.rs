//! Draws sample frames for looking at. `cargo run -p arcx-draw --example sheet -- <out dir>`

use arcx_core::project::Project;
use arcx_draw::{captions, Canvas, Engine, Footage};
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

fn sheet(engine: &Engine, frames: &[(Value, f64)], columns: u32, width: u32, out: PathBuf) {
    let mut sheet: Option<Pixmap> = None;
    for (n, (value, t)) in frames.iter().enumerate() {
        let p = Project::parse(&value.to_string()).unwrap_or_else(|e| panic!("{e:#?}"));
        let height = width * p.height / p.width;
        let mut canvas = Canvas::new(width, height).unwrap();
        engine.draw(&p, n as u64, *t, &mut canvas);
        for w in &canvas.warnings { println!("warning: {w}"); }
        let rows = (frames.len() as u32).div_ceil(columns);
        let sheet = sheet.get_or_insert_with(|| Pixmap::new(columns * (width + 8), rows * (height + 8)).unwrap());
        let (x, y) = (n as u32 % columns * (width + 8), n as u32 / columns * (height + 8));
        sheet.draw_pixmap(x as i32, y as i32, canvas.pixmap.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    sheet.unwrap().save_png(&out).unwrap();
    println!("{}", out.display());
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output folder"));
    std::fs::create_dir_all(&out).unwrap();
    let engine = Engine::new(PathBuf::from("."), None, 128 << 20, Box::new(NoVideo));

    let words: Vec<Value> = "Most people think gravity pulls things down. It bends the space around them."
        .split(' ').enumerate().map(|(i, w)| json!({"t": i as f64 * 0.32, "d": 0.3, "w": w})).collect();
    let frames: Vec<(Value, f64)> = captions::STYLES.iter().map(|s| (json!({
        "arcx": 1, "width": 1080, "height": 1350, "background": "linear(200, #58717C, #23303A, #8A6A52)",
        "tracks": [{"clips": [{"type": "captions", "duration": 9, "words": words, "style": s.id, "y": "50%"}]}]}), 1.42)).collect();
    sheet(&engine, &frames, 5, 360, out.join("captions.png"));

    let wide = |clips: Value, t: f64| (json!({"arcx": 1, "width": 1920, "height": 1080, "background": "#16191C", "tracks": [{"clips": clips}]}), t);
    let data = json!([{"label": "2021", "value": 18}, {"label": "2022", "value": 27}, {"label": "2023", "value": 24}, {"label": "2024", "value": 41}, {"label": "2025", "value": 63}]);
    let chart = |kind: &str, t: f64| wide(json!([{"type": "chart", "chart": kind, "data": data, "duration": 5}]), t);
    let title = |enter: &str, t: f64| wide(json!([{"type": "text", "text": "Every orbit is\na *controlled* fall", "size": 150, "highlight": "#F2B23E", "tracking": -0.03, "lineHeight": 1.05, "duration": 4, "enter": {"type": enter}}]), t);
    let frames = vec![
        chart("bar", 4.0), chart("column", 0.6), chart("line", 4.0), chart("donut", 4.0),
        title("rise", 0.12), title("words", 0.35), title("letters", 0.45), title("typewriter", 0.6),
        title("blur", 0.15), title("wipe", 0.3), title("pop", 0.1), title("fade", 2.0),
        wide(json!([{"type": "number", "to": 1284500, "prefix": "$", "size": 260, "weight": 800, "duration": 4, "fill": "linear(90, #F2B23E, #D9694A)"}]), 3.0),
        wide(json!([{"type": "shape", "shape": "star", "x": "25%", "w": 420, "h": 420, "fill": "#F2B23E", "shadow": "0 24 48 #000000C0", "rotation": 12, "duration": 4},
                    {"type": "shape", "shape": "rect", "x": "52%", "w": 420, "h": 420, "radius": 60, "stroke": "#4FA3A5", "strokeWidth": 18, "draw": 0.6, "duration": 4},
                    {"type": "shape", "shape": "path", "path": "M10 80 C 40 10, 65 10, 95 80 S 150 150, 180 80", "x": "80%", "w": 420, "h": 300, "stroke": "#D9694A", "strokeWidth": 14, "duration": 4}]), 1.0),
        wide(json!([{"type": "text", "text": "गुरुत्वाकर्षण 🌍 重力", "size": 170, "duration": 4, "background": "#F2B23E", "fill": "#16191C", "radius": 24}]), 1.0),
        wide(json!([{"type": "text", "text": "Outlined", "size": 300, "weight": 900, "stroke": "#000000", "strokeWidth": 14, "blur": 0, "opacity": 0.8, "duration": 4, "rotation": -6}]), 1.0),
    ];
    sheet(&engine, &frames, 4, 640, out.join("elements.png"));
}
