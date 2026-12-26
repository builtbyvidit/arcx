//! Draws a project at a moment in time, on the CPU.
//!
//! `Engine` holds what is shared between threads (fonts, pictures). Each thread
//! owns a `Canvas`, which also remembers the unchanged lower layers of its last
//! frame so that only what moves is drawn again.

pub mod captions;
mod chart;
mod effects;
mod fx;
mod grade;
mod images;
pub mod resolve;
mod solid;
mod space;
pub mod text;

use arcx_core::paint::{self, Fill};
use arcx_core::project::{Clip, Project};
use resolve::{Item, Reveal};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use text::{Area, Block, Glyph, Layout, Shape, Side, Span, Typesetter};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pattern,
    Pixmap, PixmapPaint, Rect, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

/// Supplies decoded video frames; the host decides how to decode and cache them.
pub trait Footage: Send + Sync {
    fn size(&self, src: &str) -> Result<(u32, u32), String>;
    fn duration(&self, src: &str) -> Result<f64, String>;
    /// A premultiplied frame of about `w` x `h` at `t` seconds into the file.
    /// `clip` tells apart two clips showing different moments of one file.
    fn frame(&self, clip: &str, src: &str, t: f64, w: u32, h: u32) -> Result<Arc<Pixmap>, String>;
}

pub struct Engine {
    type_: Mutex<Typesetter>,
    images: images::Images,
    footage: Box<dyn Footage>,
    base: PathBuf,
    /// Colour tables by file name.
    luts: Mutex<HashMap<String, Result<Arc<grade::Lut>, String>>>,
    /// 3D bodies and models, by name or file.
    solids: Mutex<HashMap<String, Result<Arc<solid::Mesh>, String>>>,
    /// Projects shown inside this one, by clip: the file, when it was written, and what it holds.
    inner: Mutex<HashMap<String, (String, Option<std::time::SystemTime>, Arc<Project>)>>,
}

/// How deep projects may be nested; more means one contains itself.
const DEEPEST: u32 = 6;
thread_local! { static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }

pub struct Canvas {
    pub pixmap: Pixmap,
    /// Hash of every layer prefix in the last frame.
    last: Vec<u64>,
    under: Option<(u64, Pixmap)>,
    /// Problems met while drawing, such as a missing picture.
    pub warnings: BTreeSet<String>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Option<Canvas> {
        Some(Canvas { pixmap: Pixmap::new(width, height)?, last: Vec::new(), under: None, warnings: BTreeSet::new() })
    }
}

/// Where a clip sits on the frame, in project pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Bounds { pub id: String, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub rotation: f32 }

/// A clip's content, measured and ready to draw in a box from 0,0 to w,h.
struct Content { w: f32, h: f32, body: Body }

enum Body {
    Text { layout: Arc<Layout>, marked: Vec<bool>, pad: f32 },
    Shape(Path),
    Media,
    Solid(Arc<solid::Mesh>),
    Captions(Box<CaptionPage>),
    Chart,
    Nothing,
}

struct CaptionPage {
    layout: Arc<Layout>,
    style: captions::Style,
    page: captions::Page,
    key: Vec<bool>,
    size: f32,
    pad: f32,
}

/// How one word of a text is drawn.
#[derive(Clone, Copy, PartialEq)]
struct Look { alpha: f32, dy: f32, scale: f32, turn: f32, blur: f32, color: Option<Color>, hollow: bool }

impl Default for Look {
    fn default() -> Look { Look { alpha: 1.0, dy: 0.0, scale: 1.0, turn: 0.0, blur: 0.0, color: None, hollow: false } }
}

/// Colour work and effects on a clip at one moment.
struct Finish<'a> {
    grade: grade::Grade,
    filter: Option<&'static arcx_core::look::Filter>,
    mix: f32,
    effects: Vec<(&'a str, f32, Color)>,
    /// Has a mask or a green screen.
    shaped: bool,
}

impl Finish<'_> {
    fn is_plain(&self) -> bool { self.grade.is_neutral() && self.filter.is_none() && self.effects.is_empty() && !self.shaped }
}

struct Ink { fill: Fill, stroke: Option<(Color, f32)> }

impl Engine {
    /// `memory` is the budget for decoded pictures, in bytes.
    pub fn new(base: PathBuf, fonts: Option<PathBuf>, memory: usize, footage: Box<dyn Footage>) -> Engine {
        Engine { type_: Mutex::new(Typesetter::new(fonts.as_deref())), images: images::Images::new(base.clone(), memory), footage, base, luts: Mutex::default(), solids: Mutex::default(), inner: Mutex::default() }
    }

    pub fn fonts(&self) -> Vec<String> { self.type_.lock().expect("fonts").family_names() }
    pub fn has_font(&self, name: &str) -> bool { self.type_.lock().expect("fonts").has_font(name) }
    pub fn forget(&self, src: &str) { self.images.forget(src); self.luts.lock().expect("colour tables").remove(src); self.solids.lock().expect("solids").remove(src); }
    /// Whether a colour table can be used.
    pub fn check_lut(&self, src: &str) -> Result<(), String> { grade::Lut::load(&self.base.join(src)).map(|_| ()) }
    pub fn picture_size(&self, src: &str) -> Result<(u32, u32), String> { self.images.size(src) }
    /// A still picture at a resolution of at least `w` x `h`.
    pub fn picture(&self, src: &str, w: f32, h: f32) -> Result<Arc<Pixmap>, String> { self.images.get(src, w, h) }

    /// Draws the frame at `t`. `rev` must change whenever the project does.
    pub fn draw(&self, project: &Project, rev: u64, t: f64, canvas: &mut Canvas) {
        let scale = canvas.pixmap.width() as f32 / project.width as f32;
        let items = resolve::clips_at(project, t);
        let hashes = resolve::prefix_hashes(&items, project.fps, rev);
        // Layers below the first change since the last frame can be reused.
        let still = hashes.iter().zip(&canvas.last).take_while(|(a, b)| a == b).count();
        let mut from = 0;
        if still > 0 && matches!(&canvas.under, Some((key, _)) if *key == hashes[still - 1]) {
            let (_, under) = canvas.under.as_ref().expect("just matched");
            canvas.pixmap.data_mut().copy_from_slice(under.data());
            from = still;
        } else {
            canvas.pixmap.fill(Color::BLACK);
            self.background(project, &mut canvas.pixmap);
        }
        for (n, item) in items.iter().enumerate().skip(from) {
            if let Err(e) = self.item(project, item, scale, &mut canvas.pixmap) { canvas.warnings.insert(e); }
            // A second identical frame in a row is the sign that keeping a copy pays off.
            if n + 1 == still && still < items.len() {
                match &mut canvas.under {
                    Some((key, p)) => { *key = hashes[n]; p.data_mut().copy_from_slice(canvas.pixmap.data()); }
                    none => *none = Some((hashes[n], canvas.pixmap.clone())),
                }
            }
        }
        canvas.last = hashes;
    }

    /// A project used as a clip, read again when its file changes.
    fn inner(&self, outer: &str, src: &str) -> Result<Arc<Project>, String> {
        let written = std::fs::metadata(self.base.join(src)).and_then(|m| m.modified()).ok();
        if let Some((file, when, p)) = self.inner.lock().expect("inner projects").get(outer) { if file == src && *when == written { return Ok(p.clone()); } }
        let made = Arc::new(arcx_core::project::load_inner(&self.base, src, outer)?);
        self.inner.lock().expect("inner projects").insert(outer.into(), (src.into(), written, made.clone()));
        Ok(made)
    }

    fn inner_frame(&self, outer: &str, src: &str, t: f64, w: f32, h: f32) -> Result<Arc<Pixmap>, String> {
        let p = self.inner(outer, src)?;
        // No sharper than twice its own size, however far a camera moves in.
        let scale = (w / p.width as f32).max(h / p.height as f32).min(2.0);
        let mut out = Pixmap::new((p.width as f32 * scale).ceil().max(1.0) as u32, (p.height as f32 * scale).ceil().max(1.0) as u32).ok_or("inner project too large")?;
        let depth = DEPTH.get();
        if depth >= DEEPEST { return Err(format!("{src} contains itself, or projects are nested too deep")); }
        DEPTH.set(depth + 1);
        self.background(&p, &mut out);
        let t = t.min(p.length() - 0.5 / p.fps).max(0.0);
        let done = resolve::clips_at(&p, t).iter().try_for_each(|i| self.item(&p, i, scale, &mut out));
        DEPTH.set(depth);
        done.map(|_| Arc::new(out))
    }

    fn background(&self, project: &Project, out: &mut Pixmap) {
        let (w, h) = (out.width() as f32, out.height() as f32);
        match paint::parse(&project.background) {
            Some(Fill::Solid(c)) => out.fill(c),
            Some(fill) => if let Some(r) = Rect::from_xywh(0.0, 0.0, w, h) {
                out.fill_rect(r, &shaded(fill.shader(0.0, 0.0, w, h)), Transform::identity(), None);
            },
            None => {}
        }
    }

    pub fn bounds(&self, project: &Project, t: f64) -> Vec<Bounds> {
        resolve::clips_at(project, t).iter().filter_map(|i| {
            let c = self.measure(project, i).ok().filter(|c| c.w > 0.0 && c.h > 0.0)?;
            if !i.space.is_flat() {
                let (x, y, r, b) = plane(project, i, &c, 0.0, 1.0, 0.0, 1.0).bounds(c.w, c.h)?;
                return Some(Bounds { id: i.clip.id.clone(), x, y, w: r - x, h: b - y, rotation: 0.0 });
            }
            let (ax, ay) = anchor(i.clip.anchor.as_deref());
            let (w, h) = (c.w * i.scale, c.h * i.scale);
            // Report the unrotated box around the same centre the picture has.
            let centre = Transform::from_rotate(i.rotation);
            let (dx, dy) = ((0.5 - ax) * w, (0.5 - ay) * h);
            let (cx, cy) = (i.x + centre.sx * dx + centre.kx * dy, i.y + centre.ky * dx + centre.sy * dy);
            Some(Bounds { id: i.clip.id.clone(), x: cx - w / 2.0, y: cy - h / 2.0, w, h, rotation: i.rotation })
        }).collect()
    }

    fn item(&self, project: &Project, i: &Item, scale: f32, out: &mut Pixmap) -> Result<(), String> {
        let look = self.look(i)?;
        if i.clip.kind == "adjust" { self.adjust(project, i, &look, scale, out); return Ok(()); }
        let content = self.measure(project, i)?;
        if content.w <= 0.0 || content.h <= 0.0 { return Ok(()); }
        // Shapes and distortions follow a turned clip only if it is drawn upright first.
        let turned = i.rotation % 360.0 != 0.0 && (i.clip.mask.is_some() || look.effects.iter().any(|e| e.0 != "white"));
        if let Body::Solid(mesh) = &content.body { return self.solid(project, i, mesh, &content, &look, scale, out); }
        if !i.space.is_flat() || turned { return self.item_in_space(project, i, &content, &look, scale, out); }

        let (ax, ay) = anchor(i.clip.anchor.as_deref());
        let ts = Transform::from_scale(scale, scale)
            .pre_translate(i.x, i.y)
            .pre_concat(Transform::from_rotate(i.rotation))
            .pre_scale(i.scale, i.scale)
            .pre_translate(-ax * content.w, -ay * content.h);
        let shadow = i.clip.shadow.as_deref().and_then(paint::shadow);
        let blend = blend(i.clip.blend.as_deref());
        let plain = i.opacity >= 0.998 && i.blur < 0.3 && i.wipe >= 1.0 && i.window.is_none() && i.uncover.is_none()
            && shadow.is_none() && blend == BlendMode::SourceOver && look.is_plain() && depth(i) <= 0.0;
        if plain { return self.paint(project, i, &content, ts, out); }

        // Everything else goes through a layer no larger than the clip.
        let margin = margin(project, i, &look, scale);
        let corners = [(0.0, 0.0), (content.w, 0.0), (0.0, content.h), (content.w, content.h)].map(|(x, y)| {
            (ts.sx * x + ts.kx * y + ts.tx, ts.ky * x + ts.sy * y + ts.ty)
        });
        let span = |pick: fn(&(f32, f32)) -> f32| { let v = corners.iter().map(pick); (v.clone().fold(f32::MAX, f32::min), v.fold(f32::MIN, f32::max)) };
        let ((left, right), (top, bottom)) = (span(|p| p.0), span(|p| p.1));
        let (mut x0, mut x1, mut y0, mut y1) = (left - margin, right + margin, top - margin, bottom + margin);
        if let Some((x, y, w, h)) = i.window {
            (x0, x1) = (x0.max(x * scale), x1.min((x + w) * scale));
            (y0, y1) = (y0.max(y * scale), y1.min((y + h) * scale));
        }
        // Blurs and distortions need what lies just outside the frame too.
        let reach = cast(i.clip, scale) + if i.blur >= 0.3 || !look.effects.is_empty() { margin } else { 0.0 };
        let (x0, y0) = (x0.max(-reach).round() as i32, y0.max(-reach).round() as i32);
        let (x1, y1) = (x1.min(out.width() as f32 + reach).round() as i32, y1.min(out.height() as f32 + reach).round() as i32);
        if x1 <= x0 || y1 <= y0 { return Ok(()); }
        let mut layer = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32).ok_or("layer too large")?;
        self.paint(project, i, &content, ts.post_translate(-x0 as f32, -y0 as f32), &mut layer)?;
        let area = (left - x0 as f32, top - y0 as f32, (right - left).max(1.0), (bottom - top).max(1.0));
        self.finish(project, i, &look, &mut layer, area, scale);
        if depth(i) > 0.0 { thicken(i, &mut layer, depth(i) * scale * i.scale); }
        self.lay(i, layer, (x0, y0), scale, out);
        Ok(())
    }

    fn mesh(&self, c: &Clip) -> Result<Arc<solid::Mesh>, String> {
        let name = c.src.as_deref().or(c.body.as_deref()).unwrap_or("cube");
        if let Some(known) = self.solids.lock().expect("solids").get(name) { return known.clone(); }
        let made = if c.src.is_some() { solid::Mesh::load(&self.base.join(name)) } else { Ok(solid::Mesh::body(name)) }.map(Arc::new);
        self.solids.lock().expect("solids").insert(name.into(), made.clone());
        made
    }

    /// Draws a 3D body straight into the scene.
    #[allow(clippy::too_many_arguments)]
    fn solid(&self, project: &Project, i: &Item, mesh: &solid::Mesh, content: &Content, look: &Finish, scale: f32, out: &mut Pixmap) -> Result<(), String> {
        let (fw, fh) = (project.width as f32, project.height as f32);
        let (ax, ay) = anchor(i.clip.anchor.as_deref());
        let k = (content.w / mesh.size[0].max(1e-3)).min(content.h / mesh.size[1].max(1e-3)) * i.scale;
        let shift = [(0.5 - ax) * content.w * i.scale, (0.5 - ay) * content.h * i.scale];
        let (sin, cos) = i.rotation.to_radians().sin_cos();
        // A body turns on its own upright axis first and leans after that, like
        // something on a turntable.
        let (spin, stand) = ((0.0, i.space.tilt.1), space::Space { tilt: (i.space.tilt.0, 0.0), ..i.space });
        let place = |p: [f32; 3]| {
            let p = space::lean(p, spin);
            let (x, y) = (p[0] * k + shift[0], p[1] * k + shift[1]);
            stand.place(fw, fh, (i.x, i.y), [x * cos - y * sin, x * sin + y * cos, p[2] * k])
        };
        let focal = space::focal(fw, fh);
        // The screen box of the body's own box, or the whole frame when part
        // of it is behind the eye.
        let half = mesh.size.map(|v| v / 2.0);
        let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for n in 0..8 {
            let v = place([0, 1, 2].map(|a| if n >> a & 1 == 0 { -half[a] } else { half[a] }));
            let near = 1.0 - v[2] / focal;
            if near < 0.05 { (l, t, r, b) = (0.0, 0.0, fw, fh); break; }
            let (x, y) = (v[0] / near + fw / 2.0, v[1] / near + fh / 2.0);
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
        }
        let margin = margin(project, i, look, scale).ceil();
        // What lies just outside the frame can still throw a shadow into it.
        let reach = margin + cast(i.clip, scale).ceil();
        let (x0, y0) = ((l * scale - margin).max(-reach).floor() as i32, (t * scale - margin).max(-reach).floor() as i32);
        let (x1, y1) = ((r * scale + margin).min(out.width() as f32 + reach).ceil() as i32, (b * scale + margin).min(out.height() as f32 + reach).ceil() as i32);
        if x1 <= x0 || y1 <= y0 { return Ok(()); }
        let mut layer = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32).ok_or("layer too large")?;
        let color = i.clip.fill.as_deref().and_then(paint::color).unwrap_or(Color::from_rgba8(232, 232, 236, 255));
        let look3d = solid::Look { color: [color.red(), color.green(), color.blue()], material: i.clip.material.as_deref().unwrap_or("plastic"), room: surroundings(&project.background) };
        solid::draw(mesh, &look3d, &place, focal, (fw / 2.0, fh / 2.0), scale, (x0, y0), &mut layer);
        self.finish(project, i, look, &mut layer, (l * scale - x0 as f32, t * scale - y0 as f32, ((r - l) * scale).max(1.0), ((b - t) * scale).max(1.0)), scale);
        self.lay(i, layer, (x0, y0), scale, out);
        Ok(())
    }

    /// Puts a finished layer into the picture, over its shadow.
    fn lay(&self, i: &Item, mut layer: Pixmap, (x0, y0): (i32, i32), scale: f32, out: &mut Pixmap) {
        if let Some((kind, p)) = i.uncover { effects::uncover(&mut layer, (x0, y0), (out.width() as f32, out.height() as f32), kind, p); }
        if let Some(s) = i.clip.shadow.as_deref().and_then(paint::shadow) {
            let at = (x0 + (s.dx * scale).round() as i32, y0 + (s.dy * scale).round() as i32);
            fx::shadow(&layer, out, at, s.blur * scale, s.color, i.opacity);
        }
        match blend(i.clip.blend.as_deref()) {
            BlendMode::SourceOver => fx::lay(&layer, out, (x0, y0), i.opacity),
            blend_mode => out.draw_pixmap(x0, y0, layer.as_ref(), &PixmapPaint { opacity: i.opacity, blend_mode, quality: FilterQuality::Nearest }, Transform::identity(), None),
        }
    }

    /// Draws a clip upright, then lays it on its plane in the scene.
    fn item_in_space(&self, project: &Project, i: &Item, content: &Content, look: &Finish, scale: f32, out: &mut Pixmap) -> Result<(), String> {
        let margin = margin(project, i, look, scale).ceil();
        // Enough detail for the size it is seen at, within reason.
        let seen = plane(project, i, content, 0.0, 1.0, 0.0, scale).bounds(content.w, content.h)
            .map_or(1.0, |(l, t, r, b)| ((r - l) / (content.w * scale)).max((b - t) / (content.h * scale)));
        let most = (2.5 * out.width() as f32 * out.height() as f32 / (content.w * content.h)).sqrt();
        let k = (scale * seen.max(i.scale * 0.5)).min(most).max(0.01);
        let (w, h) = (content.w * k + margin * 2.0, content.h * k + margin * 2.0);
        let mut layer = Pixmap::new(w.ceil() as u32, h.ceil() as u32).ok_or("layer too large")?;
        self.paint(project, i, content, Transform::from_scale(k, k).post_translate(margin, margin), &mut layer)?;
        self.finish(project, i, look, &mut layer, (margin, margin, content.w * k, content.h * k), scale);

        let at = |deep: f32| plane(project, i, content, margin, k, deep, scale);
        let (lw, lh) = (layer.width() as f32, layer.height() as f32);
        let front = at(0.0);
        let Some(mut seen) = front.bounds(lw, lh) else { return Ok(()) };
        let deep = depth(i) * i.scale;
        if deep > 0.0 { if let Some(b) = at(deep).bounds(lw, lh) { seen = (seen.0.min(b.0), seen.1.min(b.1), seen.2.max(b.2), seen.3.max(b.3)); } }
        let reach = cast(i.clip, scale).ceil();
        let (x0, y0) = (seen.0.floor().max(-reach) as i32, seen.1.floor().max(-reach) as i32);
        let (x1, y1) = (seen.2.ceil().min(out.width() as f32 + reach) as i32, seen.3.ceil().min(out.height() as f32 + reach) as i32);
        if x1 <= x0 || y1 <= y0 { return Ok(()); }
        let mut flat = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32).ok_or("layer too large")?;
        if deep > 0.0 {
            let side = fx::silhouette(&layer, side_color(i.clip));
            let far = [(0.0, 0.0), (lw, 0.0), (0.0, lh), (lw, lh)].iter().filter_map(|(x, y)| {
                let (a, b) = (front.at(*x, *y)?, at(deep).at(*x, *y)?);
                Some((a.0 - b.0).hypot(a.1 - b.1))
            }).fold(0.0, f32::max);
            // Close enough together to read as one solid side.
            let steps = (far / 1.2).ceil().clamp(1.0, 48.0) as usize;
            for n in (1..=steps).rev() { space::warp(&side, &at(deep * n as f32 / steps as f32), &mut flat, (x0, y0)); }
        }
        space::warp(&layer, &front, &mut flat, (x0, y0));
        self.lay(i, flat, (x0, y0), scale, out);
        Ok(())
    }

    /// Everything done to a clip's pixels before it joins the picture.
    fn finish(&self, project: &Project, i: &Item, look: &Finish, layer: &mut Pixmap, area: (f32, f32, f32, f32), scale: f32) {
        let c = i.clip;
        if let Some(color) = c.key.as_deref().and_then(paint::color) { grade::key(layer, color, c.at("keyRange", i.t, c.key_range, 0.35, 1.0)); }
        self.color(project, i, look, layer, area, scale);
        if let Some(m) = &c.mask { effects::mask(layer, area, m, c.at("feather", i.t, c.feather, 0.0, 1.0)); }
        if i.wipe < 1.0 { fx::wipe(layer, area.0, area.2, i.wipe, (area.2 * 0.04).clamp(1.0, 40.0)); }
        if i.blur >= 0.3 { fx::blur(layer, i.blur * scale); }
    }

    fn color(&self, project: &Project, i: &Item, look: &Finish, layer: &mut Pixmap, area: (f32, f32, f32, f32), scale: f32) {
        if !look.grade.is_neutral() { look.grade.apply(layer, area); }
        if let Some(f) = look.filter { effects::filter(layer, f, look.mix); }
        let unit = scale * project.width.min(project.height) as f32 / 1080.0;
        // Timed from the project, so an effect runs on smoothly across a cut.
        let place = effects::Place { area, unit, t: (i.clip.start + i.t) as f32 };
        for (kind, amount, color) in &look.effects { effects::apply(layer, kind, *amount, *color, place); }
    }

    /// Changes the picture so far.
    fn adjust(&self, project: &Project, i: &Item, look: &Finish, scale: f32, out: &mut Pixmap) {
        if look.is_plain() && i.blur < 0.3 { return; }
        let area = (0.0, 0.0, out.width() as f32, out.height() as f32);
        let before = (i.opacity < 0.998).then(|| out.clone());
        self.color(project, i, look, out, area, scale);
        if i.blur >= 0.3 { fx::blur(out, i.blur * scale); }
        if let Some(b) = before {
            let k = (i.opacity * 256.0) as i32;
            for (n, o) in out.data_mut().iter_mut().zip(b.data()) { *n = (*o as i32 + (((*n as i32 - *o as i32) * k) >> 8)) as u8; }
        }
    }

    fn look<'a>(&self, i: &'a Item) -> Result<Finish<'a>, String> {
        let c = i.clip;
        let at = |name: &str, v: Option<f32>| c.at(name, i.t, v, 0.0, 1.0);
        let wheel = |v: &Option<String>| v.as_deref().and_then(paint::color).map_or([0.0; 3], |c| {
            // 8-bit grey is 128, not exactly a half.
            [c.red(), c.green(), c.blue()].map(|v| if (v - 0.5).abs() < 0.003 { 0.0 } else { v - 0.5 })
        });
        let lut = match &c.lut {
            None => None,
            Some(src) => Some({
                let known = self.luts.lock().expect("colour tables").get(src).cloned();
                known.unwrap_or_else(|| {
                    let made = grade::Lut::load(&self.base.join(src)).map(Arc::new).map_err(|e| format!("{src}: {e}"));
                    self.luts.lock().expect("colour tables").insert(src.clone(), made.clone());
                    made
                })?
            }),
        };
        let mix = c.at("mix", i.t, c.mix, 1.0, 1.0).clamp(0.0, 1.0);
        let own = c.effects.iter().flatten().map(|e| {
            let given = e.color.as_deref().or_else(|| arcx_core::look::effect(&e.kind).map(|k| k.color)).and_then(paint::color);
            (e.kind.as_str(), e.amount * mix, given.unwrap_or(Color::WHITE))
        });
        Ok(Finish {
            grade: grade::Grade {
                brightness: at("brightness", c.brightness), contrast: at("contrast", c.contrast), saturation: at("saturation", c.saturation),
                temperature: at("temperature", c.temperature), tint: at("tint", c.tint), vignette: at("vignette", c.vignette), exposure: at("exposure", c.exposure),
                highlights: at("highlights", c.highlights), shadows: at("shadows", c.shadows), hue: at("hue", c.hue),
                lift: wheel(&c.lift), gamma: wheel(&c.gamma), gain: wheel(&c.gain), curve: c.curve.as_deref().and_then(arcx_core::look::curve), lut,
            },
            filter: c.filter.as_deref().and_then(arcx_core::look::filter).filter(|_| mix > 0.0), mix,
            effects: own.chain(i.extra.iter().map(|(k, a)| (*k, *a, Color::WHITE))).filter(|e| e.1 > 0.002).collect(),
            shaped: c.mask.is_some() || c.key.is_some(),
        })
    }

    fn layout(&self, block: &Block) -> Arc<Layout> { self.type_.lock().expect("fonts").layout(block) }

    fn span(&self, c: &Clip, text: String, size: f32, tag: usize) -> Span {
        let font = c.font.clone().map_or_else(|| DEFAULT_FONT.into(), |f| format!("{f}, {DEFAULT_FONT}"));
        Span { text, font, size, weight: c.weight.unwrap_or(600), italic: c.italic == Some(true), tracking: c.tracking.unwrap_or(0.0), tag }
    }

    fn measure(&self, project: &Project, i: &Item) -> Result<Content, String> {
        let c = i.clip;
        let (fw, fh) = (project.width as f32, project.height as f32);
        let unit = fw.min(fh) / 1080.0;
        let side = |name: &str, v: &Option<arcx_core::project::Len>, whole: f32| {
            (v.is_some() || c.keys.contains_key(name)).then(|| c.at(name, i.t, v.as_ref().map(|v| v.px(whole)), 0.0, whole).max(0.0))
        };
        let (w, h) = (side("w", &c.w, fw), side("h", &c.h, fh));
        let size = c.at("size", i.t, c.size, 72.0 * unit, 1.0).max(1.0);
        Ok(match c.kind.as_str() {
            "text" | "number" => {
                let pad = c.padding.unwrap_or(if c.background.is_some() { size * 0.35 } else { 0.0 });
                let source = if c.kind == "number" { counted(c, i.t) } else { c.text.clone().unwrap_or_default() };
                let source = if c.uppercase == Some(true) { source.to_uppercase() } else { source };
                let words = text::words(&source);
                let block = Block {
                    spans: words.iter().enumerate().map(|(n, (s, _))| self.span(c, s.clone(), size, n)).collect(),
                    // Unwrapped text still stops at the frame's safe area.
                    width: w.map(|w| (w - pad * 2.0).max(1.0)),
                    align: Side::parse(c.align.as_deref()),
                    line_height: c.line_height.unwrap_or(1.15),
                };
                let mut layout = self.layout(&block);
                if w.is_none() && layout.width > fw * 0.9 {
                    layout = self.layout(&Block { width: Some(fw * 0.9), ..block });
                }
                let marked = words.iter().map(|w| w.1).collect();
                Content { w: w.unwrap_or(layout.width + pad * 2.0), h: h.unwrap_or(layout.height + pad * 2.0), body: Body::Text { layout, marked, pad } }
            }
            "shape" => {
                let line = c.shape.as_deref() == Some("line");
                let (w, h) = (w.unwrap_or(if line { 600.0 } else { 400.0 } * unit), h.unwrap_or(if line { 0.0 } else { 400.0 * unit }));
                let path = outline(c, i.t, w, h)?;
                if c.shape.as_deref() == Some("path") && c.w.is_none() && c.h.is_none() {
                    let b = path.bounds();
                    return Ok(Content { w: b.width().max(1.0), h: b.height().max(1.0), body: Body::Shape(path.transform(Transform::from_translate(-b.x(), -b.y())).ok_or("shape is empty")?) });
                }
                Content { w: w.max(1.0), h: h.max(1.0), body: Body::Shape(path) }
            }
            "image" | "video" | "project" => {
                let (w, h) = match (w, h) {
                    (Some(w), Some(h)) => (w, h),
                    (None, None) => (fw, fh),
                    (one, other) => {
                        let (iw, ih) = self.media_size(c)?;
                        let ratio = iw as f32 / ih.max(1) as f32;
                        one.map_or_else(|| (other.unwrap_or(fh) * ratio, other.unwrap_or(fh)), |w| (w, w / ratio))
                    }
                };
                Content { w, h, body: Body::Media }
            }
            "model" => {
                let mesh = self.mesh(c)?;
                let whole = fw.min(fh) * 0.5;
                let (w, h) = (w.or(h).unwrap_or(whole), h.or(w).unwrap_or(whole));
                Content { w, h, body: Body::Solid(mesh) }
            }
            "captions" => self.caption_page(project, i, w),
            "chart" => Content { w: w.unwrap_or(fw * 0.7), h: h.unwrap_or(fh * 0.55), body: Body::Chart },
            _ => Content { w: 0.0, h: 0.0, body: Body::Nothing },
        })
    }

    fn media_size(&self, c: &Clip) -> Result<(u32, u32), String> {
        let src = c.src.as_deref().unwrap_or("");
        match c.kind.as_str() {
            "video" => self.footage.size(src),
            "project" => self.inner(&c.id, src).map(|p| (p.width, p.height)),
            _ => self.images.size(src),
        }
    }

    fn paint(&self, project: &Project, i: &Item, content: &Content, ts: Transform, out: &mut Pixmap) -> Result<(), String> {
        let c = i.clip;
        match &content.body {
            Body::Nothing | Body::Solid(_) => {}
            Body::Shape(path) => paint_shape(c, i.t, path, content, ts, out),
            Body::Media => self.paint_media(i, content, ts, out)?,
            Body::Chart => self.paint_chart(c, i.t, content, ts, out),
            Body::Captions(page) => self.paint_captions(project, i, page, content, ts, out),
            Body::Text { layout, marked, pad } => {
                if let Some(fill) = c.background.as_deref().and_then(paint::parse) {
                    let r = c.at("radius", i.t, c.radius, 0.0, 1.0);
                    fill_box(out, Area { x: 0.0, y: 0.0, w: content.w, h: content.h }, r, &fill, ts);
                }
                let top = (content.h - pad * 2.0 - layout.height) / 2.0;
                let ink = Ink {
                    fill: c.fill.as_deref().and_then(paint::parse).unwrap_or(Fill::Solid(Color::WHITE)),
                    stroke: c.stroke.as_deref().and_then(paint::color).map(|s| (s, c.at("strokeWidth", i.t, c.stroke_width, 4.0, 1.0))),
                };
                let highlight = c.highlight.as_deref().and_then(paint::color);
                let count = marked.len().max(1);
                let look = |tag: usize| {
                    let mut l = Look { color: highlight.filter(|_| marked.get(tag) == Some(&true)), ..Default::default() };
                    if let Some((Reveal::Words, t, d)) = i.reveal { settle(&mut l, stagger(t, d, tag, count), 0.45); }
                    l
                };
                let letters = layout.glyphs.len().max(1);
                let glyph_look = |n: usize| match i.reveal {
                    Some((Reveal::Letters, t, d)) => Look { alpha: if n as f32 + 0.5 < t / d * letters as f32 { 1.0 } else { 0.0 }, ..Default::default() },
                    Some((Reveal::LettersRise, t, d)) => { let mut l = Look::default(); settle(&mut l, stagger(t, d, n, letters), 0.5); l }
                    Some((Reveal::LettersDrop, t, d)) => {
                        let age = stagger(t, d, n, letters);
                        let k = arcx_core::anim::ease("bounce", age / 0.6);
                        Look { alpha: if age <= 0.0 { 0.0 } else { (age / 0.12).min(1.0) }, dy: -1.1 * (1.0 - k), ..Default::default() }
                    }
                    _ => Look::default(),
                };
                draw_text(out, layout, &ink, ts.pre_translate(*pad, pad + top), &look, i.reveal.filter(|r| r.0 != Reveal::Words).map(|_| &glyph_look as &dyn Fn(usize) -> Look));
            }
        }
        Ok(())
    }

    fn paint_media(&self, i: &Item, content: &Content, ts: Transform, out: &mut Pixmap) -> Result<(), String> {
        let c = i.clip;
        let src = c.src.as_deref().unwrap_or("");
        let (iw, ih) = self.media_size(c)?;
        let (iw, ih) = (iw as f32, ih as f32);
        let (w, h) = (content.w, content.h);
        let (cover, contain) = ((w / iw).max(h / ih), (w / iw).min(h / ih));
        let zoom = ts.sx.hypot(ts.ky);
        let radius = c.at("radius", i.t, c.radius, 0.0, 1.0);
        let focus = (c.at("focusX", i.t, c.focus_x, 0.5, 1.0), c.at("focusY", i.t, c.focus_y, 0.5, 1.0));
        let picture = |kx: f32, ky: f32| {
            let (pw, ph) = (iw * kx * zoom, ih * ky * zoom);
            if c.kind != "image" {
                let skip = c.trim.unwrap_or(0.0);
                let mut t = i.t * c.speed.unwrap_or(1.0);
                if c.r#loop == Some(true) {
                    let whole = if c.kind == "video" { self.footage.duration(src)? } else { self.inner(&c.id, src)?.length() } - skip;
                    if whole > 0.05 { t %= whole; }
                }
                let t = skip + t;
                if c.kind == "project" { return self.inner_frame(&c.id, src, t, pw, ph); }
                self.footage.frame(&c.id, src, t, pw.ceil() as u32, ph.ceil() as u32)
            } else { self.images.get(src, pw, ph) }
        };
        let place = |out: &mut Pixmap, p: &Pixmap, area: Area, x: f32, y: f32, pw: f32, ph: f32| {
            let fit = Transform::from_row(pw / p.width() as f32, 0.0, 0.0, ph / p.height() as f32, x, y);
            let total = ts.pre_concat(fit);
            if let Some(whole) = (radius <= 0.0).then(|| whole_pixels(area, ts, out)).flatten() {
                return fx::stretch(p, out, (total.sx, total.sy), (total.tx, total.ty), whole, None);
            }
            let Some(path) = rounded(area, radius) else { return };
            if let Some((mask, whole)) = upright_mask(&path, area, ts, out) {
                return fx::stretch(p, out, (total.sx, total.sy), (total.tx, total.ty), whole, Some(mask.data()));
            }
            // At actual size on whole pixels there is nothing to interpolate.
            let exact = (total.sx - 1.0).abs() < 1e-3 && (total.sy - 1.0).abs() < 1e-3 && total.kx.abs() + total.ky.abs() < 1e-5
                && (total.tx - total.tx.round()).abs() < 0.02 && (total.ty - total.ty.round()).abs() < 0.02;
            let quality = if exact { FilterQuality::Nearest } else { FilterQuality::Bilinear };
            out.fill_path(&path, &shaded(Pattern::new(p.as_ref(), SpreadMode::Pad, quality, 1.0, fit)), FillRule::Winding, ts, None);
        };
        let whole = Area { x: 0.0, y: 0.0, w, h };
        match c.fit.as_deref().unwrap_or("cover") {
            "fill" => { let p = picture(w / iw, h / ih)?; place(out, &p, whole, 0.0, 0.0, w, h); }
            fit @ ("contain" | "blur") => {
                let p = picture(contain, contain)?;
                if fit == "blur" {
                    // Blurring a thumbnail looks the same as blurring the frame and costs almost nothing.
                    let small = 48.0 / w.max(h);
                    if let Some(mut back) = Pixmap::new((w * small).ceil().max(2.0) as u32, (h * small).ceil().max(2.0) as u32) {
                        let k = cover * small * iw / p.width() as f32;
                        let at = Transform::from_row(k, 0.0, 0.0, k, (w * small - iw * cover * small) / 2.0, (h * small - ih * cover * small) / 2.0);
                        back.draw_pixmap(0, 0, p.as_ref().as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, at, None);
                        fx::blur(&mut back, 5.0);
                        for px in back.data_mut().chunks_exact_mut(4) { for v in &mut px[..3] { *v = (*v as u32 * 150 / 255) as u8; } }
                        place(out, &back, whole, 0.0, 0.0, w, h);
                    }
                }
                let (pw, ph) = (iw * contain, ih * contain);
                let (x, y) = ((w - pw) / 2.0, (h - ph) / 2.0);
                place(out, &p, Area { x, y, w: pw, h: ph }, x, y, pw, ph);
            }
            _ => {
                let p = picture(cover, cover)?;
                let (pw, ph) = (iw * cover, ih * cover);
                place(out, &p, whole, (w - pw) * focus.0, (h - ph) * focus.1, pw, ph);
            }
        }
        Ok(())
    }

    fn caption_page(&self, project: &Project, i: &Item, width: Option<f32>) -> Content {
        let none = Content { w: 0.0, h: 0.0, body: Body::Nothing };
        let c = i.clip;
        let words = c.words.as_deref().unwrap_or(&[]);
        let style = c.style.as_deref().and_then(captions::style).unwrap_or(captions::STYLES[0]);
        let (fw, fh) = (project.width as f32, project.height as f32);
        let limit = c.max_words.map_or(style.max_words, |m| m as usize).max(1);
        let pages = captions::pages(words, limit, limit * 9 + 6);
        let Some(page) = pages.iter().find(|p| i.t >= p.start - 1e-6 && i.t < p.end) else { return none };
        let shown = &words[page.first..=page.last];
        let key = captions::key_words(shown);
        let duet = style.emphasis == captions::Emphasis::Duet && shown.len() > 1;
        let mut size = c.at("size", i.t, c.size, style.size * fw.min(fh), 1.0);
        let pad = c.padding.unwrap_or(if style.panel.is_some() || c.background.is_some() { size * 0.45 } else { 0.0 });
        let room = width.unwrap_or(fw * 0.84) - pad * 2.0;
        let upper = c.uppercase.unwrap_or(style.upper);
        let stack = style.emphasis == captions::Emphasis::Stack && shown.len() > 1;
        let build = |size: f32, wide: &[f32]| {
            let mut spans = Vec::new();
            for (n, word) in shown.iter().enumerate() {
                let stressed = key[n];
                let big = if duet && stressed { 1.75 } else if style.emphasis == captions::Emphasis::Grow && stressed && shown.len() > 1 { 1.18 } else if let Some(w) = wide.get(n).filter(|w| **w > 0.0) { w.recip() } else { 1.0 };
                let mut text = captions::shown(word, upper);
                if duet && stressed && n > 0 { spans.push(Span { text: "\n".into(), size, ..blank(n) }); }
                if n + 1 < shown.len() { text.push(if stack || duet && stressed { '\n' } else { ' ' }); }
                spans.push(Span {
                    text,
                    font: c.font.clone().map_or_else(|| style.font.into(), |f| format!("{f}, {}", style.font)),
                    size: size * big,
                    weight: c.weight.unwrap_or(style.weight),
                    italic: c.italic.unwrap_or(style.emphasis == captions::Emphasis::Italic && stressed),
                    tracking: c.tracking.unwrap_or(style.tracking),
                    tag: n,
                });
            }
            spans
        };
        // In a stack each word is as wide as the middle one, within reason.
        let mut wide_words = Vec::new();
        if stack {
            let widths: Vec<f32> = build(size, &[]).into_iter().map(|s| self.layout(&Block { spans: vec![Span { text: s.text.trim().into(), ..s }], width: None, align: Side::Left, line_height: 1.0 }).width).collect();
            let target = widths.iter().copied().fold(0.0, f32::max).max(size * 3.2).min(room);
            wide_words = widths.iter().map(|w| (w / target).clamp(0.38, 2.0)).collect();
        }
        let block = |size: f32, width: Option<f32>| Block { spans: build(size, &wide_words), width, align: if style.bar && c.align.is_none() { Side::Left } else { Side::parse(c.align.as_deref()) }, line_height: c.line_height.unwrap_or(style.leading) };
        // Shrink until the longest word fits, so no word is ever split.
        let widest = |size: f32| {
            let all = block(size, None);
            all.spans.into_iter().map(|s| self.layout(&Block { spans: vec![Span { text: s.text.trim().into(), ..s }], width: None, align: Side::Left, line_height: 1.0 }).width).fold(0.0, f32::max)
        };
        let wide = widest(size);
        if wide > room { size *= room / wide * 0.985; }
        else if style.id == "solo" && c.size.is_none() { size *= (room / wide.max(1.0)).min(1.3); }
        let natural = self.layout(&block(size, None));
        // Wrap to the natural width when it fits; the panel then hugs the text.
        let layout = if natural.width <= room { natural } else { self.layout(&block(size, Some(room))) };
        Content {
            w: layout.width + pad * 2.0, h: layout.height + pad * 1.3,
            body: Body::Captions(Box::new(CaptionPage { layout, style, page: page.clone(), key, size, pad })),
        }
    }

    fn paint_captions(&self, project: &Project, i: &Item, p: &CaptionPage, content: &Content, ts: Transform, out: &mut Pixmap) {
        use captions::{Emphasis, Spoken};
        let (c, s) = (i.clip, &p.style);
        let words = &c.words.as_deref().unwrap_or(&[])[p.page.first..=p.page.last];
        // Without a position of its own, a caption goes where its style wants it.
        let tall = project.height > project.width;
        let ts = if c.y.is_none() && !c.keys.contains_key("y") {
            ts.pre_translate(0.0, project.height as f32 * (if tall { s.y.0 } else { s.y.1 } - 0.5) / i.scale.max(0.01))
        } else { ts };
        let color = |own: &Option<String>, fallback: &str| own.as_deref().and_then(paint::color).or_else(|| paint::color(fallback)).unwrap_or(Color::WHITE);
        let (fill, highlight) = (color(&c.fill, s.fill), color(&c.highlight, s.highlight));
        let t = i.t;
        let age = (t - p.page.start) as f32;
        let hollow_width = s.stroke.map_or(0.03, |v| v.1) * p.size;

        let panel = c.background.as_deref().or(s.panel).and_then(paint::parse);
        let r = c.radius.unwrap_or(p.size * s.radius);
        let tiles = s.spoken == Spoken::Tiles;
        if let Some(panel) = panel.as_ref().filter(|_| !tiles) {
            if s.strips {
                for (n, (top, h)) in p.layout.lines.iter().enumerate() {
                    let ends = p.layout.glyphs.iter().filter(|g| g.line == n && !matches!(&g.shape, Shape::Outline(p) if p.is_empty()));
                    let (l, r2) = ends.fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(g.x), r.max(g.x + g.advance)));
                    if r2 <= l { continue; }
                    let k = arcx_core::anim::ease("outQuart", (age - n as f32 * 0.06) / 0.22);
                    let air = p.size * 0.3;
                    fill_box(out, Area { x: p.pad + l - air, y: p.pad * 0.65 + top + h * 0.04, w: (r2 - l + air * 2.0) * k, h: h * 0.92 }, r, panel, ts);
                }
            } else { fill_box(out, Area { x: 0.0, y: 0.0, w: content.w, h: content.h }, r, panel, ts); }
        }
        if s.bar {
            let k = arcx_core::anim::ease("outQuart", age / 0.25);
            let x = if panel.is_some() { p.pad * 0.35 } else { -p.size * 0.5 };
            fill_box(out, Area { x, y: content.h * (1.0 - k) / 2.0, w: p.size * 0.17, h: content.h * k }, 0.0, &Fill::Solid(highlight), ts);
        }
        let ts = ts.pre_translate(p.pad, p.pad * 0.65);
        let current = words.iter().rposition(|w| w.t <= t).unwrap_or(0);
        let since = |n: usize| (t - words[n].t) as f32;

        let marked = Fill::Solid(highlight);
        // Decoration behind the words.
        match s.spoken {
            Spoken::Slide => {
                let area = |n: usize| p.layout.tag_areas(n).first().copied().map(|a| self.hug(&p.layout, n, a, p.size));
                if let Some(to) = area(current) {
                    let from = current.checked_sub(1).and_then(area).filter(|f| (f.y - to.y).abs() < 1.0).unwrap_or(to);
                    let k = arcx_core::anim::ease("outQuart", since(current) / 0.16);
                    let mix = |a: f32, b: f32| a + (b - a) * k;
                    let a = Area { x: mix(from.x, to.x), y: to.y, w: mix(from.w, to.w), h: to.h };
                    fill_box(out, a, p.size * 0.16, &Fill::Solid(highlight), ts);
                }
            }
            Spoken::Marker => {
                for n in 0..=current {
                    let k = arcx_core::anim::ease("inOut", since(n) / (words[n].d as f32).clamp(0.12, 0.4));
                    for a in p.layout.tag_areas(n) {
                        let a = self.hug(&p.layout, n, a, p.size);
                        let stroke = Area { x: a.x, y: a.y + a.h * 0.42, w: a.w * k, h: a.h * 0.44 };
                        fill_box(out, stroke, p.size * 0.05, &Fill::Solid(highlight), ts);
                    }
                }
            }
            Spoken::Underline => {
                if let Some(a) = p.layout.tag_areas(current).first().map(|a| self.hug(&p.layout, current, *a, p.size)) {
                    let k = arcx_core::anim::ease("out", since(current) / 0.2);
                    let base = p.layout.glyphs.iter().find(|g| g.tag == current).map_or(a.y + a.h * 0.8, |g| g.y);
                    let line = Area { x: a.x + p.size * 0.12, y: base + p.size * 0.1, w: (a.w - p.size * 0.24) * k, h: p.size * 0.12 };
                    fill_box(out, line, p.size * 0.05, &Fill::Solid(highlight), ts);
                }
            }
            Spoken::Tiles => {
                let face = panel.unwrap_or(Fill::Solid(captions::on(fill)));
                for n in (0..=current).filter(|n| words[*n].t <= t) {
                    let k = arcx_core::anim::ease("spring", since(n) / 0.35).max(0.0);
                    for a in p.layout.tag_areas(n) {
                        let a = self.hug(&p.layout, n, a, p.size);
                        let (w, h) = ((a.w - p.size * 0.06) * k, a.h * 0.86 * k);
                        let tile = Area { x: a.x + (a.w - w) / 2.0, y: a.y + (a.h - h) / 2.0, w, h };
                        fill_box(out, tile, r, if n == current { &marked } else { &face }, ts);
                    }
                }
            }
            _ => {}
        }

        let look = |n: usize| {
            let (age_of_word, said) = (since(n), t >= words[n].t);
            let mut l = Look::default();
            match s.spoken {
                Spoken::Still => l.alpha = (age / 0.1).clamp(0.0, 1.0),
                Spoken::Tint => {
                    l.alpha = (age / 0.07 + 0.35).clamp(0.0, 1.0);
                    if n == current && said { l.color = Some(highlight); }
                    if s.id == "punch" && n == current && said { l.scale = 1.0 + 0.10 * (1.0 - arcx_core::anim::ease("out", age_of_word / 0.18)); }
                }
                Spoken::Sweep | Spoken::Marker => l.alpha = (age / 0.1).clamp(0.0, 1.0),
                Spoken::Slide => {
                    l.alpha = (age / 0.07 + 0.3).clamp(0.0, 1.0);
                    if n == current && said { l.color = Some(captions::on(highlight)); }
                }
                Spoken::Tiles => {
                    if !said { l.alpha = 0.0; }
                    l.scale = arcx_core::anim::ease("spring", age_of_word / 0.35).max(0.01);
                    if n == current { l.color = Some(captions::on(highlight)); }
                }
                Spoken::Underline => {
                    l.alpha = (age / 0.1).clamp(0.0, 1.0);
                    if n == current && said { l.color = Some(highlight); }
                }
                Spoken::Drop => {
                    l.alpha = if said { (age_of_word / 0.08).min(1.0) } else { 0.0 };
                    l.dy = -0.9 * (1.0 - arcx_core::anim::ease("bounce", age_of_word / 0.5));
                }
                Spoken::Dim => l.alpha = 0.28 + 0.72 * arcx_core::anim::ease("out", age_of_word / 0.18),
                Spoken::Wave => {
                    l.alpha = (age / 0.12).clamp(0.0, 1.0);
                    let k = (1.0 - (age_of_word - 0.18).abs() / 0.36).max(0.0);
                    l.dy = -0.24 * k * k * (3.0 - 2.0 * k);
                    if n == current && said { l.color = Some(highlight); }
                }
                Spoken::Pop => {
                    if !said { l.alpha = 0.0; }
                    let k = arcx_core::anim::ease("spring", age_of_word / 0.4);
                    l.scale = (0.4 + 0.6 * k).max(0.01);
                    // Alternate tilts look hand-lettered; plain styles stay level.
                    if s.stroke.is_some() { l.turn = if n % 2 == 0 { -3.2 } else { 2.6 }; }
                }
                Spoken::Arrive => {
                    if !said { l.alpha = 0.0; }
                    else if s.id == "solo" { l.scale = 1.0 + 0.14 * (1.0 - arcx_core::anim::ease("outQuart", age_of_word / 0.16)); }
                    else { settle(&mut l, age_of_word, 0.24); l.dy *= 0.45; }
                }
                Spoken::FillIn => l.hollow = !said,
                Spoken::Focus => {
                    let k = arcx_core::anim::ease("out", age_of_word / 0.42);
                    l.alpha = k; l.blur = (1.0 - k) * 9.0 / 62.0 * p.size;
                }
                Spoken::Type => {}
            }
            if p.key[n] && !matches!(s.emphasis, Emphasis::None) && s.spoken != Spoken::Tint && l.color.is_none() { l.color = Some(highlight); }
            l
        };
        let typed: usize = p.layout.glyphs.iter().scan((usize::MAX, 0usize), |(tag, n), g| {
            *n = if g.tag == *tag { *n + 1 } else { 0 };
            *tag = g.tag;
            let letters = p.layout.glyphs.iter().filter(|o| o.tag == g.tag).count().max(1);
            Some(since(g.tag) >= words[g.tag].d.min(0.35) as f32 * *n as f32 / letters as f32)
        }).filter(|v| *v).count();
        let letter = |n: usize| Look { alpha: if n < typed { 1.0 } else { 0.0 }, ..Default::default() };
        let per_letter: Option<&dyn Fn(usize) -> Look> = if s.spoken == Spoken::Type { Some(&letter) } else { None };

        let stroke = match (&c.stroke, s.stroke) {
            (Some(own), _) => paint::color(own).map(|v| (v, c.stroke_width.unwrap_or(p.size * 0.12))),
            (None, Some((v, w))) if s.spoken != Spoken::FillIn => paint::color(v).map(|v| (v, w * p.size)),
            _ => None,
        };
        let ink = Ink { fill: Fill::Solid(fill), stroke: stroke.or(if s.spoken == Spoken::FillIn { Some((fill, hollow_width)) } else { None }) };
        let words_on = |out: &mut Pixmap, ts: Transform| {
            draw_text(out, &p.layout, &ink, ts, &look, per_letter);
            if s.spoken == Spoken::Sweep {
                for n in 0..=current {
                    let k = ((t - words[n].t) / words[n].d.max(0.05)).clamp(0.0, 1.0) as f32;
                    sweep(out, &p.layout, n, k, highlight, look(n).alpha, ts);
                }
            }
        };
        match s.shadow.filter(|_| c.shadow.is_none()) {
            Some((dy, blur, tint)) if !(tiles && blur > 0.0) => {
                // The shadow is drawn from the words themselves so it follows every move they make.
                let zoom = ts.sx.hypot(ts.ky);
                let m = (blur * p.size * 1.6 + (dy + s.cast) * p.size + p.size * 0.6) * zoom;
                let (x0, y0) = ((ts.tx - m).floor().max(0.0), (ts.ty - m).floor().max(0.0));
                let x1 = (ts.tx + p.layout.width * zoom + m).ceil().min(out.width() as f32);
                let y1 = (ts.ty + p.layout.height * zoom + m).ceil().min(out.height() as f32);
                if x1 <= x0 || y1 <= y0 || ts.kx != 0.0 { return words_on(out, ts); }
                let Some(mut layer) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else { return };
                words_on(&mut layer, ts.post_translate(-x0, -y0));
                let (x0, y0, tint) = (x0 as i32, y0 as i32, paint::color(tint).unwrap_or(Color::BLACK));
                let soft = blur * p.size * zoom;
                if s.glow && blur > 0.0 {
                    // A tube is brightest close to the glass.
                    for _ in 0..2 { fx::shadow(&layer, out, (x0, y0), soft * 0.28, tint, 1.0); }
                    fx::shadow(&layer, out, (x0, y0), soft, tint, 1.0);
                }
                let at = (x0 + (s.cast * p.size * zoom).round() as i32, y0 + (dy * p.size * zoom).round() as i32);
                fx::shadow(&layer, out, at, soft, tint, 1.0);
                fx::lay(&layer, out, (x0, y0), 1.0);
            }
            _ => words_on(out, ts),
        }
        if s.spoken == Spoken::Type && (typed < p.layout.glyphs.len() || (t * 2.0) as i64 % 2 == 0) {
            let (x, line) = match typed.checked_sub(1).map(|n| &p.layout.glyphs[n]) { Some(g) => (g.x + g.advance, g.line), None => (0.0, 0) };
            if let Some((top, h)) = p.layout.lines.get(line) {
                fill_box(out, Area { x: x + p.size * 0.08, y: top + h * 0.16, w: p.size * 0.5, h: h * 0.68 }, 0.0, &Fill::Solid(highlight), ts);
            }
        }
    }

    /// A word's box without its trailing space, with a little air around it.
    fn hug(&self, layout: &Layout, tag: usize, a: Area, size: f32) -> Area {
        let ink = layout.glyphs.iter().filter(|g| g.tag == tag && matches!(&g.shape, Shape::Outline(p) if !p.is_empty()));
        let right = ink.map(|g| g.x + g.advance).fold(a.x, f32::max);
        let air = size * 0.14;
        Area { x: a.x - air, y: a.y + a.h * 0.04, w: right - a.x + air * 2.0, h: a.h * 0.92 }
    }
}

const DEFAULT_FONT: &str = "Segoe UI Variable Display, Segoe UI, Helvetica Neue, Inter, Arial, DejaVu Sans";

fn blank(tag: usize) -> Span { Span { text: String::new(), font: DEFAULT_FONT.into(), size: 1.0, weight: 400, italic: false, tracking: 0.0, tag } }

/// How long ago piece `n` of `count` started, when all start within `d` seconds.
fn stagger(t: f32, d: f32, n: usize, count: usize) -> f32 { t - d * 0.6 * n as f32 / count as f32 }

/// A piece of text easing up into its place.
fn settle(l: &mut Look, age: f32, length: f32) {
    let k = arcx_core::anim::ease("outQuart", age / length);
    l.alpha *= if age <= 0.0 { 0.0 } else { (k * 1.5).min(1.0) };
    l.dy += 0.55 * (1.0 - k);
}

fn shaded(shader: Shader<'_>) -> Paint<'_> { Paint { shader, anti_alias: true, ..Default::default() } }

fn anchor(name: Option<&str>) -> (f32, f32) {
    let n = name.unwrap_or("center").to_lowercase();
    let pick = |low: &str, high: &str| if n.contains(low) { 0.0 } else if n.contains(high) { 1.0 } else { 0.5 };
    (pick("left", "right"), pick("top", "bottom"))
}

fn blend(name: Option<&str>) -> BlendMode {
    match name {
        Some("multiply") => BlendMode::Multiply, Some("screen") => BlendMode::Screen, Some("overlay") => BlendMode::Overlay,
        Some("add") => BlendMode::Plus, Some("softLight") => BlendMode::SoftLight, _ => BlendMode::SourceOver,
    }
}

/// The average colour behind everything, which shiny bodies reflect.
fn surroundings(background: &str) -> [f32; 3] {
    let colors = match paint::parse(background) { Some(Fill::Solid(c)) => vec![c], Some(Fill::Linear(_, c) | Fill::Radial(c)) => c, None => return [0.5; 3] };
    let k = 1.0 / colors.len().max(1) as f32;
    colors.iter().fold([0.0; 3], |s, c| [s[0] + c.red() * k, s[1] + c.green() * k, s[2] + c.blue() * k])
}

/// Room a clip needs around its box, in output pixels.
fn margin(project: &Project, i: &Item, look: &Finish, scale: f32) -> f32 {
    let (c, k) = (i.clip, scale * i.scale);
    let unit = scale * project.width.min(project.height) as f32 / 1080.0;
    // Letters and strokes reach past their box; pictures never do.
    let ink = if matches!(c.kind.as_str(), "image" | "video" | "project" | "model") { 0.0 } else { c.stroke_width.unwrap_or(0.0) * k + c.size.unwrap_or(64.0) * 0.4 * k };
    let spill = look.effects.iter().map(|e| effects::spill(e.0, e.1, unit)).fold(0.0, f32::max);
    ink + spill + i.blur * scale * 1.6 + depth(i) * k + 2.0
}

/// How far a clip's shadow reaches, in output pixels.
fn cast(c: &Clip, scale: f32) -> f32 {
    c.shadow.as_deref().and_then(paint::shadow).map_or(0.0, |s| (s.dx.abs().max(s.dy.abs()) + s.blur * 1.6) * scale)
}

/// Thickness in project pixels, before the clip's own scale.
fn depth(i: &Item) -> f32 { i.clip.at("extrude", i.t, i.clip.extrude, 0.0, 1.0).max(0.0) }

fn side_color(c: &Clip) -> Color {
    if let Some(own) = c.extrude_color.as_deref().and_then(paint::color) { return own; }
    let face = c.fill.as_deref().map_or(Some(Color::WHITE), paint::color).unwrap_or(Color::from_rgba8(110, 110, 110, 255));
    Color::from_rgba(face.red() * 0.5, face.green() * 0.5, face.blue() * 0.52, 1.0).unwrap_or(Color::BLACK)
}

/// Sides for a clip that faces the viewer, seen from the upper left.
fn thicken(i: &Item, layer: &mut Pixmap, deep: f32) {
    let side = fx::silhouette(layer, side_color(i.clip));
    let mut out = Pixmap::new(layer.width(), layer.height()).expect("same size as the layer");
    let steps = (deep * 0.72).round().max(1.0) as i32;
    for n in (1..=steps).rev() { out.draw_pixmap(n, n, side.as_ref(), &PixmapPaint::default(), Transform::identity(), None); }
    out.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    *layer = out;
}

/// The plane of a layer that shows the clip at `k` pixels per unit with a
/// border of `margin`, `deep` project pixels behind the clip's face.
fn plane(project: &Project, i: &Item, content: &Content, margin: f32, k: f32, deep: f32, zoom: f32) -> space::Plane {
    let (fw, fh) = (project.width as f32, project.height as f32);
    let (ax, ay) = anchor(i.clip.anchor.as_deref());
    let turn = Transform::from_rotate(i.rotation);
    let at = |x: f32, y: f32| {
        let (dx, dy) = (((x - margin) / k - ax * content.w) * i.scale, ((y - margin) / k - ay * content.h) * i.scale);
        i.space.place(fw, fh, (i.x, i.y), [turn.sx * dx + turn.kx * dy, turn.ky * dx + turn.sy * dy, -deep])
    };
    space::Plane::new(at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), fw, fh, zoom)
}

/// The text of a counter at `t`, with thousands separators.
fn counted(c: &Clip, t: f64) -> String {
    let (from, to) = (c.from.unwrap_or(0.0), c.to.unwrap_or(0.0));
    let p = arcx_core::anim::ease("outExpo", (t / resolve::count_length(c)) as f32) as f64;
    let digits = c.decimals.unwrap_or(0) as usize;
    let v = format!("{:.*}", digits, (from + (to - from) * p).abs());
    let (whole, rest) = v.split_once('.').map_or((v.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    let grouped: String = whole.chars().enumerate().flat_map(|(i, d)| {
        let comma = i > 0 && (whole.len() - i) % 3 == 0;
        comma.then_some(',').into_iter().chain([d])
    }).collect();
    let sign = if from + (to - from) * p < 0.0 && v.chars().any(|d| ('1'..='9').contains(&d)) { "-" } else { "" };
    format!("{}{sign}{grouped}{rest}{}", c.prefix.as_deref().unwrap_or(""), c.suffix.as_deref().unwrap_or(""))
}

pub(crate) fn rounded(a: Area, radius: f32) -> Option<Path> {
    let rect = Rect::from_xywh(a.x, a.y, a.w, a.h)?;
    let r = radius.min(a.w / 2.0).min(a.h / 2.0);
    if r <= 0.1 { return Some(PathBuilder::from_rect(rect)); }
    // Control points for a quarter circle.
    let k = r * 0.447_715;
    let (l, t, rr, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + r, t);
    p.line_to(rr - r, t); p.cubic_to(rr - k, t, rr, t + k, rr, t + r);
    p.line_to(rr, b - r); p.cubic_to(rr, b - k, rr - k, b, rr - r, b);
    p.line_to(l + r, b); p.cubic_to(l + k, b, l, b - k, l, b - r);
    p.line_to(l, t + r); p.cubic_to(l, t + k, l + k, t, l + r, t);
    p.close();
    p.finish()
}

pub(crate) fn fill_box(out: &mut Pixmap, a: Area, radius: f32, fill: &Fill, ts: Transform) {
    if let Some(path) = rounded(a, radius) {
        out.fill_path(&path, &shaded(fill.shader(a.x, a.y, a.w, a.h)), FillRule::Winding, ts, None);
    }
}

fn outline(c: &Clip, t: f64, w: f32, h: f32) -> Result<Path, String> {
    let spokes = |points: usize, inner: Option<f32>| {
        let n = if inner.is_some() { points * 2 } else { points };
        let mut b = PathBuilder::new();
        for i in 0..n {
            let r = match inner { Some(k) if i % 2 == 1 => k, _ => 1.0 };
            let (sin, cos) = (std::f32::consts::TAU * i as f32 / n as f32).sin_cos();
            let (x, y) = (w / 2.0 * (1.0 + sin * r), h / 2.0 * (1.0 - cos * r));
            if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
        }
        b.close();
        b.finish()
    };
    let points = c.points.unwrap_or(5) as usize;
    match c.shape.as_deref().unwrap_or("rect") {
        "ellipse" => Rect::from_xywh(0.0, 0.0, w, h).and_then(PathBuilder::from_oval),
        "line" => { let mut b = PathBuilder::new(); b.move_to(0.0, 0.0); b.line_to(w, h); b.finish() }
        "polygon" => spokes(points, None),
        "star" => spokes(points, Some(0.45)),
        "path" => {
            let path = svg_path(c.path.as_deref().unwrap_or(""))?;
            let b = path.bounds();
            if c.w.is_none() && c.h.is_none() { Some(path) } else {
                let k = (w / b.width().max(1e-3)).min(h / b.height().max(1e-3));
                path.transform(Transform::from_row(k, 0.0, 0.0, k, (w - b.width() * k) / 2.0 - b.x() * k, (h - b.height() * k) / 2.0 - b.y() * k))
            }
        }
        _ => rounded(Area { x: 0.0, y: 0.0, w, h }, c.at("radius", t, c.radius, 0.0, 1.0)),
    }.ok_or_else(|| "shape has no size".into())
}

fn svg_path(d: &str) -> Result<Path, String> {
    use svgtypes::SimplePathSegment as S;
    let mut b = PathBuilder::new();
    for s in svgtypes::SimplifyingPathParser::from(d) {
        match s.map_err(|e| format!("path data: {e}"))? {
            S::MoveTo { x, y } => b.move_to(x as f32, y as f32),
            S::LineTo { x, y } => b.line_to(x as f32, y as f32),
            S::CurveTo { x1, y1, x2, y2, x, y } => b.cubic_to(x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32),
            S::Quadratic { x1, y1, x, y } => b.quad_to(x1 as f32, y1 as f32, x as f32, y as f32),
            S::ClosePath => b.close(),
        }
    }
    b.finish().ok_or_else(|| "path data draws nothing".into())
}

/// How much of each pixel a path covers, in the box of `out` it touches, when nothing is turned.
fn upright_mask(path: &Path, a: Area, ts: Transform, out: &Pixmap) -> Option<(tiny_skia::Mask, (usize, usize, usize, usize))> {
    if ts.kx.abs() + ts.ky.abs() > 1e-5 || ts.sx <= 0.0 || ts.sy <= 0.0 { return None; }
    let (l, r) = ((a.x * ts.sx + ts.tx).floor().max(0.0), ((a.x + a.w) * ts.sx + ts.tx).ceil().min(out.width() as f32));
    let (t, b) = ((a.y * ts.sy + ts.ty).floor().max(0.0), ((a.y + a.h) * ts.sy + ts.ty).ceil().min(out.height() as f32));
    if r <= l || b <= t { return None; }
    let mut mask = tiny_skia::Mask::new((r - l) as u32, (b - t) as u32)?;
    mask.fill_path(path, FillRule::Winding, true, ts.post_translate(-l, -t));
    Some((mask, (l as usize, t as usize, r as usize, b as usize)))
}

/// The pixels a box covers, if it is upright and no visible edge of it falls
/// within a pixel.
fn whole_pixels(a: Area, ts: Transform, out: &Pixmap) -> Option<(usize, usize, usize, usize)> {
    if ts.kx.abs() + ts.ky.abs() > 1e-5 || ts.sx <= 0.0 || ts.sy <= 0.0 { return None; }
    let edge = |v: f32, most: u32| {
        let near = v.clamp(0.0, most as f32);
        ((near - near.round()).abs() < 0.02).then_some(near.round() as usize)
    };
    let (x0, x1) = (edge(a.x * ts.sx + ts.tx, out.width())?, edge((a.x + a.w) * ts.sx + ts.tx, out.width())?);
    let (y0, y1) = (edge(a.y * ts.sy + ts.ty, out.height())?, edge((a.y + a.h) * ts.sy + ts.ty, out.height())?);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

fn paint_shape(c: &Clip, t: f64, path: &Path, content: &Content, ts: Transform, out: &mut Pixmap) {
    let line = c.shape.as_deref() == Some("line");
    let stroke = c.stroke.as_deref().or(if line { c.fill.as_deref().or(Some("white")) } else { None }).and_then(paint::parse);
    let fill = c.fill.as_deref().and_then(paint::parse).or(if stroke.is_none() { Some(Fill::Solid(Color::WHITE)) } else { None });
    if let Some(fill) = fill.filter(|_| !line) {
        out.fill_path(path, &shaded(fill.shader(0.0, 0.0, content.w, content.h)), FillRule::Winding, ts, None);
    }
    if let Some(ink) = stroke {
        let width = c.at("strokeWidth", t, c.stroke_width, 6.0, 1.0);
        let part = c.at("draw", t, c.draw, 1.0, 1.0).clamp(0.0, 1.0);
        if part <= 0.0 || width <= 0.0 { return; }
        let mut stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        if part < 1.0 {
            let full = path_length(path).max(0.1);
            stroke.dash = StrokeDash::new(vec![full * part, full * 2.0], 0.0);
        }
        out.stroke_path(path, &shaded(ink.shader(0.0, 0.0, content.w, content.h)), &stroke, ts, None);
    }
}

fn path_length(path: &Path) -> f32 {
    use tiny_skia::PathSegment::*;
    let (mut at, mut start, mut total) = (tiny_skia::Point::zero(), tiny_skia::Point::zero(), 0.0);
    let mut curve = |from: tiny_skia::Point, f: &dyn Fn(f32) -> (f32, f32)| {
        let mut last = (from.x, from.y);
        for n in 1..=24 { let p = f(n as f32 / 24.0); total += (p.0 - last.0).hypot(p.1 - last.1); last = p; }
    };
    for s in path.segments() {
        match s {
            MoveTo(p) => { at = p; start = p; }
            LineTo(p) => { let a = at; curve(a, &|k| (a.x + (p.x - a.x) * k, a.y + (p.y - a.y) * k)); at = p; }
            QuadTo(c, p) => { let a = at; curve(a, &|k| { let i = 1.0 - k; (i * i * a.x + 2.0 * i * k * c.x + k * k * p.x, i * i * a.y + 2.0 * i * k * c.y + k * k * p.y) }); at = p; }
            CubicTo(c, d, p) => { let a = at; curve(a, &|k| { let i = 1.0 - k; let (q, r, s, u) = (i * i * i, 3.0 * i * i * k, 3.0 * i * k * k, k * k * k); (q * a.x + r * c.x + s * d.x + u * p.x, q * a.y + r * c.y + s * d.y + u * p.y) }); at = p; }
            Close => { let (a, p) = (at, start); curve(a, &|k| (a.x + (p.x - a.x) * k, a.y + (p.y - a.y) * k)); at = p; }
        }
    }
    total
}

/// Draws a layout. `word` gives the look of each word; `letter`, when present,
/// is combined with it for each glyph.
pub(crate) fn draw_text(out: &mut Pixmap, layout: &Layout, ink: &Ink, ts: Transform, word: &dyn Fn(usize) -> Look, letter: Option<&dyn Fn(usize) -> Look>) {
    let mut looks: Vec<(usize, Look, Area)> = Vec::new();
    let mut soft = Vec::new();
    for g in &layout.glyphs {
        if !looks.iter().any(|(t, _, _)| *t == g.tag) {
            let l = word(g.tag);
            if l.blur > 0.3 && l.alpha > 0.0 { soft.push((g.tag, l)); }
            looks.push((g.tag, l, layout.tag_areas(g.tag).first().copied().unwrap_or(Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 })));
        }
    }
    let gradient = !matches!(ink.fill, Fill::Solid(_));
    let state = |n: usize, g: &Glyph| -> (Look, Transform) {
        let (_, l, a) = looks.iter().find(|(t, _, _)| *t == g.tag).expect("every tag was visited");
        let mut l = *l;
        if let Some(f) = letter { let e = f(n); l.alpha *= e.alpha; l.dy += e.dy; }
        let line = layout.lines[g.line].1;
        let (cx, cy) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
        let at = ts.pre_translate(0.0, l.dy * line).pre_translate(cx, cy).pre_concat(Transform::from_rotate(l.turn)).pre_scale(l.scale, l.scale).pre_translate(-cx, -cy);
        (l, at)
    };
    let draw = |out: &mut Pixmap, ts_shift: (f32, f32), only: Option<usize>| {
        // Variable fonts build letters from overlapping pieces. Hollow letters show
        // only the part of the outline outside the letter, which hides the joins.
        let mut outside: Option<Mask> = None;
        for (n, g) in layout.glyphs.iter().enumerate() {
            let (l, at) = state(n, g);
            let Shape::Outline(path) = &g.shape else { continue };
            if !l.hollow || l.alpha <= 0.003 || only.is_some_and(|t| t != g.tag) { continue; }
            if outside.is_none() { outside = Mask::new(out.width(), out.height()); }
            if let Some(m) = &mut outside { m.fill_path(path, FillRule::Winding, true, at.post_translate(ts_shift.0, ts_shift.1).pre_concat(g.transform())); }
        }
        if let Some(m) = &mut outside { m.invert(); }
        // All outlines go down before any fill, so no letter's outline covers its neighbour.
        for stroked in [true, false] {
            for (n, g) in layout.glyphs.iter().enumerate() {
                let (l, at) = state(n, g);
                if l.alpha <= 0.003 || only.is_some_and(|t| t != g.tag) || (only.is_none() && l.blur > 0.3) { continue; }
                let at = at.post_translate(ts_shift.0, ts_shift.1).pre_concat(g.transform());
                match &g.shape {
                    Shape::Outline(path) if stroked => if let Some((color, width)) = ink.stroke {
                        if l.hollow || !matches!(&ink.fill, Fill::Solid(f) if *f == color) {
                            // Half of a centred stroke is hidden by the letter itself.
                            let width = width * if l.hollow { 1.4 } else { 2.0 } / g.scale;
                            let stroke = Stroke { width, line_join: LineJoin::Round, ..Default::default() };
                            out.stroke_path(path, &shaded(Shader::SolidColor(fade(color, l.alpha))), &stroke, at, if l.hollow { outside.as_ref() } else { None });
                        }
                    },
                    Shape::Outline(path) => {
                        if l.hollow { continue; }
                        let shader = match (&ink.fill, l.color) {
                            (_, Some(c)) => Shader::SolidColor(fade(c, l.alpha)),
                            (Fill::Solid(c), None) => Shader::SolidColor(fade(*c, l.alpha)),
                            // Gradients run across the whole text, so undo the glyph's own transform.
                            (fill, None) => {
                                let mut s = fill.shader(0.0, 0.0, layout.width, layout.height);
                                if let Some(back) = g.transform().invert() { s.transform(back); }
                                s.apply_opacity(l.alpha);
                                s
                            }
                        };
                        out.fill_path(path, &shaded(shader), FillRule::Winding, at, None);
                    }
                    Shape::Bitmap(p, dx, dy) if !stroked => {
                        out.draw_pixmap(0, 0, p.as_ref().as_ref(), &PixmapPaint { opacity: l.alpha, quality: FilterQuality::Bilinear, ..Default::default() }, at.pre_translate(*dx, *dy), None);
                    }
                    Shape::Bitmap(..) => {}
                }
            }
        }
    };
    debug_assert!(!gradient || layout.width > 0.0);
    draw(out, (0.0, 0.0), None);
    let zoom = ts.sx.hypot(ts.ky);
    for (tag, l) in soft {
        for a in layout.tag_areas(tag) {
            let m = (l.blur * 1.6 + a.h * 0.3) * zoom;
            let (px, py) = (ts.sx * a.x + ts.kx * a.y + ts.tx, ts.ky * a.x + ts.sy * a.y + ts.ty);
            let (x0, y0) = ((px - m).floor(), (py - m).floor());
            let Some(mut layer) = Pixmap::new((a.w * zoom + m * 2.0).ceil().max(1.0) as u32, (a.h * zoom + m * 2.0).ceil().max(1.0) as u32) else { continue };
            draw(&mut layer, (-x0, -y0), Some(tag));
            fx::blur(&mut layer, l.blur * zoom);
            fx::lay(&layer, out, (x0 as i32, y0 as i32), 1.0);
        }
    }
}

fn fade(c: Color, alpha: f32) -> Color { let mut c = c; c.apply_opacity(alpha.clamp(0.0, 1.0)); c }

/// Colours the first `part` of a word, cutting cleanly through letters.
fn sweep(out: &mut Pixmap, layout: &Layout, tag: usize, part: f32, color: Color, alpha: f32, ts: Transform) {
    for a in layout.tag_areas(tag) {
        if part <= 0.0 { continue; }
        let edge = a.x + a.w * part;
        for g in layout.glyphs.iter().filter(|g| g.tag == tag && g.x < edge) {
            let Shape::Outline(path) = &g.shape else { continue };
            let at = ts.pre_concat(g.transform());
            let share = ((edge - g.x) / g.advance.max(0.01)).min(1.0);
            let shader = if share >= 1.0 { Shader::SolidColor(fade(color, alpha)) } else {
                let b = path.bounds();
                let cut = g.advance / g.scale * share;
                let stops = vec![
                    tiny_skia::GradientStop::new(0.0, fade(color, alpha)), tiny_skia::GradientStop::new(1.0, fade(color, 0.0)),
                ];
                tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(cut - 1.0, b.top()), tiny_skia::Point::from_xy(cut + 1.0, b.top()), stops, SpreadMode::Pad, Transform::identity())
                    .unwrap_or(Shader::SolidColor(fade(color, alpha)))
            };
            out.fill_path(path, &shaded(shader), FillRule::Winding, at, None);
        }
    }
}

#[cfg(test)]
mod speed {
    use super::*;

    /// `cargo test --release -p arcx-draw speed -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn steps_of_a_full_hd_frame() {
        let data = (0..1920 * 1080u32).flat_map(|i| { let (x, y) = (i % 1920, i / 1920); [(x / 8) as u8, (y / 5) as u8, (x ^ y) as u8, 255] }).collect();
        let src = Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(1920, 1080).unwrap()).unwrap();
        let mut out = src.clone();
        let time = |name: &str, f: &mut dyn FnMut()| {
            let once = |f: &mut dyn FnMut()| { let t = std::time::Instant::now(); f(); t.elapsed().as_secs_f64() * 1e3 };
            println!("{name:<28}{:6.1} ms", (0..15).map(|_| once(f)).fold(f64::MAX, f64::min));
        };
        let whole = (0.0, 0.0, 1920.0, 1080.0);
        let place = effects::Place { area: whole, unit: 1.0, t: 1.0 };
        time("new layer", &mut || { std::hint::black_box(Pixmap::new(1920, 1080)); });
        time("stretch", &mut || fx::stretch(&src, &mut out, (1.1, 1.1), (-96.0, -54.0), (0, 0, 1920, 1080), None));
        time("grade", &mut || grade::Grade { contrast: 0.2, saturation: 0.25, temperature: 0.3, ..Default::default() }.apply(&mut out, whole));
        time("grade with tones", &mut || grade::Grade { contrast: 0.2, highlights: 0.25, shadows: 0.3, ..Default::default() }.apply(&mut out, whole));
        time("vignette", &mut || grade::Grade { vignette: 0.4, ..Default::default() }.apply(&mut out, whole));
        for r in [4.0, 24.0, 60.0] { time(&format!("blur {r}"), &mut || fx::blur(&mut out, r)); }
        for kind in ["grain", "glow", "chroma", "duotone"] { time(kind, &mut || effects::apply(&mut out, kind, 0.5, Color::from_rgba8(255, 107, 44, 255), place)); }
        time("shadow", &mut || fx::shadow(&src, &mut out, (0, 30), 60.0, Color::BLACK, 1.0));
        time("lay on top", &mut || fx::lay(&src, &mut out, (0, 0), 1.0));
        time("lay on top, half clear", &mut || fx::lay(&src, &mut out, (0, 0), 0.5));
        let plane = space::Plane::new([-960.0, -540.0, 0.0], [-959.0, -540.0, -0.3], [-960.0, -539.0, 0.0], 1920.0, 1080.0, 1.0);
        time("lay in space", &mut || space::warp(&src, &plane, &mut out, (0, 0)));
    }
}
