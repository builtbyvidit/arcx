//! Times the drawing of a project without decoding any video.
//! `cargo run --release -p arcx-draw --example speed film.json 3 9 15`

use arcx_draw::{Canvas, Engine, Footage};
use std::sync::Arc;
use tiny_skia::Pixmap;

/// One detailed picture in place of every video.
struct Still(Arc<Pixmap>);
impl Footage for Still {
    fn size(&self, _: &str) -> Result<(u32, u32), String> { Ok((self.0.width(), self.0.height())) }
    fn duration(&self, _: &str) -> Result<f64, String> { Ok(10.0) }
    fn frame(&self, _: &str, _: &str, _: f64, _: u32, _: u32) -> Result<Arc<Pixmap>, String> { Ok(self.0.clone()) }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = std::fs::read_to_string(&args[0]).expect("a project file");
    let project = arcx_core::project::Project::parse(&text).expect("a valid project");
    let data = (0..1920 * 1080u32).flat_map(|i| { let (x, y) = (i % 1920, i / 1920); [(x / 8) as u8, (y / 5) as u8, (x ^ y) as u8, 255] }).collect();
    let still = Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(1920, 1080).expect("a size")).expect("a picture");
    let base = std::path::Path::new(&args[0]).parent().expect("a folder").to_path_buf();
    let engine = Engine::new(base, None, 256 << 20, Box::new(Still(Arc::new(still))));
    let mut canvas = Canvas::new(project.width, project.height).expect("a canvas");
    for t in args[1..].iter().map(|t| t.parse::<f64>().expect("seconds")) {
        engine.draw(&project, 0, t, &mut canvas);
        let began = std::time::Instant::now();
        for n in 1..=10 { engine.draw(&project, 0, t + n as f64 / project.fps, &mut canvas); }
        println!("{t:6.1} s  {:6.1} ms a frame", began.elapsed().as_secs_f64() * 100.0);
    }
}
