//! Still pictures: decoded once, shrunk to about the size they are shown at,
//! and dropped again when the cache is full. A 24-megapixel photo costs a few
//! megabytes here instead of a hundred.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use tiny_skia::{Pixmap, Transform};

type Loaded = Result<Arc<Pixmap>, String>;

enum Slot { Loading, Ready { image: Loaded, used: u64 } }

pub struct Images {
    base: PathBuf,
    budget: usize,
    state: Mutex<State>,
    ready: Condvar,
    /// Loads the system fonts the first time an SVG with text needs them.
    fonts: resvg::usvg::FontdbResolver,
}

#[derive(Default)]
struct State { slots: HashMap<(String, u32, u32), Slot>, sizes: HashMap<String, Result<(u32, u32), String>>, clock: u64 }

impl Images {
    pub fn new(base: PathBuf, budget: usize) -> Images {
        Images { base, budget, state: Mutex::default(), ready: Condvar::new(), fonts: resvg::usvg::FontdbResolver::system() }
    }

    /// Forgets a file, for when it changed on disk.
    pub fn forget(&self, src: &str) {
        let mut s = self.state.lock().expect("image cache");
        s.sizes.remove(src);
        s.slots.retain(|k, v| k.0 != src || matches!(v, Slot::Loading));
    }

    /// The picture's own size, upright.
    pub fn size(&self, src: &str) -> Result<(u32, u32), String> {
        if let Some(hit) = self.state.lock().expect("image cache").sizes.get(src) { return hit.clone(); }
        let path = self.base.join(src);
        let size = if is_svg(&path) { self.svg(&path).map(|t| (t.size().width().ceil() as u32, t.size().height().ceil() as u32)) } else { raster_size(&path) }
            .map_err(|e| format!("{src}: {e}"));
        self.state.lock().expect("image cache").sizes.insert(src.into(), size.clone());
        size
    }

    /// The whole picture at a resolution of at least `w` x `h` where the
    /// original has it. Several threads asking for the same one share the work.
    pub fn get(&self, src: &str, w: f32, h: f32) -> Loaded {
        let (iw, ih) = self.size(src)?;
        let svg = is_svg(Path::new(src));
        let need = (w / iw as f32).max(h / ih as f32).max(1.0 / iw.min(ih).max(1) as f32);
        // Steps of a quarter keep a slow zoom from decoding a new copy per frame.
        let step = 1.25f32.powi(need.log(1.25).ceil() as i32);
        let scale = if svg { step.min(4096.0 / iw.max(ih) as f32) } else if step > 0.8 { 1.0 } else { step };
        let size = (((iw as f32 * scale).round() as u32).max(1), ((ih as f32 * scale).round() as u32).max(1));
        let key = (src.to_string(), size.0, size.1);

        let mut state = self.state.lock().expect("image cache");
        loop {
            state.clock += 1;
            let now = state.clock;
            match state.slots.get_mut(&key) {
                Some(Slot::Ready { image, used }) => { *used = now; return image.clone(); }
                Some(Slot::Loading) => state = self.ready.wait(state).expect("image cache"),
                None => break,
            }
        }
        state.slots.insert(key.clone(), Slot::Loading);
        drop(state);

        let path = self.base.join(src);
        let made = if svg { self.draw_svg(&path, size) } else { decode(&path, size) };
        let made = made.map(Arc::new).map_err(|e| format!("{src}: {e}"));
        let mut state = self.state.lock().expect("image cache");
        state.clock += 1;
        let used = state.clock;
        state.slots.insert(key, Slot::Ready { image: made.clone(), used });
        self.trim(&mut state);
        self.ready.notify_all();
        made
    }

    fn trim(&self, state: &mut State) {
        let bytes = |s: &Slot| match s { Slot::Ready { image: Ok(p), .. } => p.data().len(), _ => 0 };
        let mut total: usize = state.slots.values().map(bytes).sum();
        while total > self.budget && state.slots.len() > 1 {
            let oldest = state.slots.iter().filter_map(|(k, s)| match s { Slot::Ready { used, .. } => Some((*used, k.clone())), _ => None }).min();
            let Some((_, key)) = oldest else { break };
            total -= state.slots.remove(&key).map_or(0, |s| bytes(&s));
        }
    }

    fn svg(&self, path: &Path) -> Result<resvg::usvg::Tree, String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let options = resvg::usvg::Options::default();
        let mut resolvers = resvg::usvg::Resolvers::default();
        // A downloaded SVG must not be able to pull in other files.
        resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
        resolvers.font = &self.fonts;
        resvg::usvg::Tree::from_data(&data, &options, &resolvers).map_err(|e| format!("not a readable SVG ({e})"))
    }

    fn draw_svg(&self, path: &Path, (w, h): (u32, u32)) -> Result<Pixmap, String> {
        let tree = self.svg(path)?;
        let mut out = Pixmap::new(w, h).ok_or("picture has no size")?;
        let scale = Transform::from_scale(w as f32 / tree.size().width(), h as f32 / tree.size().height());
        resvg::render(&tree, scale, &mut out.as_mut());
        Ok(out)
    }
}

fn is_svg(path: &Path) -> bool { path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) }

fn open(path: &Path) -> Result<impl image::ImageDecoder, String> {
    image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?
        .into_decoder().map_err(|e| format!("not a readable picture ({e})"))
}

fn raster_size(path: &Path) -> Result<(u32, u32), String> {
    use image::{metadata::Orientation::*, ImageDecoder};
    let mut decoder = open(path)?;
    let (w, h) = decoder.dimensions();
    let turned = matches!(decoder.orientation(), Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH));
    Ok(if turned { (h, w) } else { (w, h) })
}

fn decode(path: &Path, (w, h): (u32, u32)) -> Result<Pixmap, String> {
    use image::ImageDecoder;
    let mut decoder = open(path)?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(|e| format!("not a readable picture ({e})"))?;
    picture.apply_orientation(orientation);
    let mut rgba = picture.into_rgba8();
    for px in rgba.pixels_mut() {
        let a = px[3] as u32;
        if a < 255 { for c in 0..3 { px[c] = ((px[c] as u32 * a + 127) / 255) as u8; } }
    }
    // Resizing after premultiplying keeps transparent edges clean.
    if rgba.dimensions() != (w, h) { rgba = image::imageops::resize(&rgba, w, h, image::imageops::FilterType::Triangle); }
    let size = tiny_skia::IntSize::from_wh(w, h).ok_or("picture has no size")?;
    Pixmap::from_vec(rgba.into_raw(), size).ok_or_else(|| "picture has an odd size".into())
}
