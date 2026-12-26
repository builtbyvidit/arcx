//! Draws the caption designs and measures how different their looks are.
//! `cargo run -p arcx-draw --example captions -- <out dir>`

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

fn project(style: &str) -> Project {
    let words: Vec<Value> = "Most people think gravity pulls things down.".split(' ').enumerate().map(|(i, w)| json!({"t": i as f64 * 0.32, "d": 0.3, "w": w})).collect();
    Project::parse(&json!({"arcx": 1, "width": 1080, "height": 720, "background": "linear(200, #58717C, #23303A, #8A6A52)",
        "tracks": [{"clips": [{"type": "captions", "duration": 9, "words": words, "style": style, "y": "50%"}]}]}).to_string()).unwrap()
}

fn draw(engine: &Engine, id: &str, t: f64, w: u32, rev: u64) -> Pixmap {
    let mut c = Canvas::new(w, w * 2 / 3).unwrap();
    engine.draw(&project(id), rev, t, &mut c);
    for m in &c.warnings { println!("warning: {id}: {m}"); }
    c.pixmap
}

fn sheet(cells: Vec<Pixmap>, columns: u32, out: PathBuf) {
    let (w, h) = (cells[0].width() + 6, cells[0].height() + 6);
    let mut sheet = Pixmap::new(columns * w, (cells.len() as u32).div_ceil(columns) * h).unwrap();
    for (n, c) in cells.iter().enumerate() {
        sheet.draw_pixmap((n as u32 % columns * w) as i32, (n as u32 / columns * h) as i32, c.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    sheet.save_png(out).unwrap();
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output folder"));
    let engine = Engine::new(PathBuf::from("."), None, 64 << 20, Box::new(NoVideo));
    sheet(captions::STYLES.iter().enumerate().map(|(n, s)| draw(&engine, s.id, 1.05, 330, n as u64)).collect(), 6, out.join("designs.png"));
    let looks = captions::looks();
    sheet((0..48).map(|n| { let l = &looks[(n * 71 + 5) % looks.len()]; draw(&engine, &l.id, 1.05, 240, 100 + n as u64) }).collect(), 8, out.join("spread.png"));

    let began = std::time::Instant::now();
    let small: Vec<Pixmap> = std::thread::scope(|s| {
        let jobs: Vec<_> = looks.chunks(looks.len().div_ceil(6)).enumerate().map(|(k, part)| { let engine = &engine; s.spawn(move || part.iter().enumerate().map(|(n, l)| {
            // Three moments one above the other, since many looks differ only while a word is said.
            let mut all = Pixmap::new(240, 480).unwrap();
            for (row, t) in [0.8, 1.5, 2.0].into_iter().enumerate() { all.draw_pixmap(0, row as i32 * 160, draw(engine, &l.id, t, 240, (k * 1000 + n + 1000) as u64).as_ref(), &PixmapPaint::default(), Transform::identity(), None); }
            all
        }).collect::<Vec<_>>()) }).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    println!("{} looks drawn in {:.1} s", small.len(), began.elapsed().as_secs_f64());
    // How much of the lettering changes between two looks, at three moments.
    let blank = { let mut p = Pixmap::new(240, 480).unwrap(); for row in 0..3 { p.draw_pixmap(0, row * 160, draw(&engine, "clean", 8.5, 240, 1).as_ref(), &PixmapPaint::default(), Transform::identity(), None); } p };
    let differ = |a: &[u8], b: &[u8]| (0..3).any(|c| a[c].abs_diff(b[c]) > 24);
    let inked: Vec<Vec<u32>> = small.iter().map(|p| p.data().chunks_exact(4).zip(blank.data().chunks_exact(4)).enumerate().filter(|(_, (a, b))| differ(a, b)).map(|(n, _)| n as u32).collect()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut close: Vec<(u32, &str, &str)> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..8).map(|_| s.spawn(|| {
            let mut found = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= small.len() { return found; }
                let a = small[i].data();
                for j in 0..i {
                    let b = small[j].data();
                    let changed = inked[i].iter().step_by(2).filter(|n| { let at = **n as usize * 4; differ(&a[at..at + 4], &b[at..at + 4]) }).count();
                    let share = (changed * 200 / inked[i].len().max(1)) as u32;
                    if share < 12 { found.push((share, looks[i].id.as_str(), looks[j].id.as_str())); }
                }
            }
        })).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    close.sort();
    let mut twins: Vec<&str> = close.iter().map(|c| c.1).collect();
    twins.sort(); twins.dedup();
    println!("{} pairs change less than 12% of the lettering; {} looks are clearly different from all before them", close.len(), looks.len() - twins.len());
    for (n, a, b) in close.iter().take(200) { println!("{n:>4}%  {a}  {b}"); }
}
