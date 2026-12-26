//! Colour correction: exposure, tone, colour wheels, curves, colour tables and
//! green screen.

use crate::effects::by_row;
use std::path::Path;
use tiny_skia::{Color, Pixmap};

/// A 3D colour table from a `.cube` file.
#[derive(Debug, PartialEq)]
pub struct Lut { size: usize, data: Vec<[f32; 3]> }

impl Lut {
    pub fn load(path: &Path) -> Result<Lut, String> {
        // The largest table in common use, 65 points a side, is about 8 MB of text.
        if std::fs::metadata(path).map_or(0, |m| m.len()) > 32 << 20 { return Err("the colour table is too large".into()); }
        Lut::parse(&std::fs::read_to_string(path).map_err(|e| format!("cannot read the colour table: {e}"))?)
    }

    pub fn parse(text: &str) -> Result<Lut, String> {
        let (mut size, mut data) = (0usize, Vec::new());
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let mut parts = line.split_whitespace();
            match parts.next() {
                Some("LUT_3D_SIZE") => size = parts.next().and_then(|n| n.parse().ok()).filter(|n| (2..=65).contains(n)).ok_or("the colour table has a size ArcX cannot use (2 to 65)")?,
                Some("LUT_1D_SIZE") => return Err("this is a one-dimensional table; ArcX needs a 3D .cube file".into()),
                Some(first) if first.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') => {
                    let v: Vec<f32> = line.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                    let [r, g, b] = v[..] else { return Err("the colour table has a damaged line".into()) };
                    data.push([r, g, b]);
                }
                _ => {}
            }
        }
        if size == 0 || data.len() != size * size * size { return Err("the colour table is incomplete".into()); }
        Ok(Lut { size, data })
    }

    #[inline(always)]
    fn look(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.size;
        let at = c.map(|v| v.clamp(0.0, 1.0) * (n - 1) as f32);
        let low = at.map(|v| (v as usize).min(n - 2));
        let part = [at[0] - low[0] as f32, at[1] - low[1] as f32, at[2] - low[2] as f32];
        let mut out = [0.0; 3];
        for corner in 0..8 {
            let step = [corner & 1, corner >> 1 & 1, corner >> 2];
            let weight: f32 = (0..3).map(|i| if step[i] == 1 { part[i] } else { 1.0 - part[i] }).product();
            if weight == 0.0 { continue; }
            // Red runs fastest in a .cube file.
            let v = self.data[(low[2] + step[2]) * n * n + (low[1] + step[1]) * n + low[0] + step[0]];
            for i in 0..3 { out[i] += v[i] * weight; }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Grade {
    pub brightness: f32, pub contrast: f32, pub saturation: f32, pub temperature: f32, pub tint: f32, pub vignette: f32,
    pub exposure: f32, pub highlights: f32, pub shadows: f32, pub hue: f32,
    /// Colour wheels as offsets from grey, -0.5 to 0.5 a channel.
    pub lift: [f32; 3], pub gamma: [f32; 3], pub gain: [f32; 3],
    pub curve: Option<Vec<(f32, f32)>>,
    pub lut: Option<std::sync::Arc<Lut>>,
}

/// A smooth curve through the points that never overshoots them.
fn through(points: &[(f32, f32)], x: f32) -> f32 {
    let (first, last) = (points[0], points[points.len() - 1]);
    if x <= first.0 { return first.1; }
    if x >= last.0 { return last.1; }
    let i = points.partition_point(|p| p.0 <= x) - 1;
    let slope = |i: usize| (points[i + 1].1 - points[i].1) / (points[i + 1].0 - points[i].0);
    let tangent = |i: usize| {
        if i == 0 { return slope(0); }
        if i == points.len() - 1 { return slope(i - 1); }
        let (a, b) = (slope(i - 1), slope(i));
        if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
    };
    let ((x0, y0), (x1, y1)) = (points[i], points[i + 1]);
    let (h, t) = (x1 - x0, (x - x0) / (x1 - x0));
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * y0 + (t3 - 2.0 * t2 + t) * h * tangent(i) + (3.0 * t2 - 2.0 * t3) * y1 + (t3 - t2) * h * tangent(i + 1)
}

impl Grade {
    pub fn is_neutral(&self) -> bool { *self == Grade::default() }

    fn table(&self, channel: usize) -> Vec<f32> {
        // Contrast pivots on middle grey; -1 is flat, 1 is three times as steep.
        let slope = if self.contrast >= 0.0 { 1.0 + self.contrast * 2.0 } else { 1.0 + self.contrast };
        let light = 2f32.powf(self.exposure / 2.2);
        let warm = [1.0 + self.temperature * 0.18 + self.tint * 0.06, 1.0 + self.temperature * 0.02 - self.tint * 0.14, 1.0 - self.temperature * 0.18 + self.tint * 0.06][channel];
        let lift = self.lift[channel] * 0.6;
        let bend = 2f32.powf(-self.gamma[channel] * 2.4);
        let gain = 1.0 + self.gain[channel] * 1.4;
        (0..=255).map(|i| {
            let v = i as f32 / 255.0 * light * warm;
            let v = (v * (1.0 - lift) + lift).max(0.0).powf(bend) * gain;
            let v = (v - 0.5) * slope + 0.5 + self.brightness * 0.5;
            self.curve.as_ref().map_or(v, |c| through(c, v))
        }).collect()
    }

    /// Hue and saturation as one step: rows of a 3 x 3 matrix.
    fn turn(&self) -> [[f32; 3]; 3] {
        let (sin, cos) = self.hue.to_radians().sin_cos();
        let sat = 1.0 + self.saturation;
        let image = |v: [f32; 3]| {
            let l = v[0] * 0.2126 + v[1] * 0.7152 + v[2] * 0.0722;
            // A turn in the plane of equal brightness.
            let (cb, cr) = ((v[2] - l) / 1.8556, (v[0] - l) / 1.5748);
            let (cb, cr) = (cb * cos - cr * sin, cb * sin + cr * cos);
            let (r, b) = (l + 1.5748 * cr, l + 1.8556 * cb);
            [r, (l - 0.2126 * r - 0.0722 * b) / 0.7152, b].map(|v| l + (v - l) * sat)
        };
        let (r, g, b) = (image([1.0, 0.0, 0.0]), image([0.0, 1.0, 0.0]), image([0.0, 0.0, 1.0]));
        std::array::from_fn(|i| [r[i], g[i], b[i]])
    }

    /// Grades the picture area `x, y, w, h` (layer pixels) in place.
    pub fn apply(&self, layer: &mut Pixmap, area: (f32, f32, f32, f32)) {
        let tables: [[f32; 256]; 3] = [0, 1, 2].map(|c| self.table(c).try_into().expect("256 steps"));
        let m = self.turn();
        let mixes = self.hue != 0.0 || self.saturation != 0.0;
        let tone = self.highlights != 0.0 || self.shadows != 0.0;
        // Nothing to look up when only the edges get darker.
        let plain = Grade { vignette: 0.0, saturation: 0.0, hue: 0.0, highlights: 0.0, shadows: 0.0, lut: None, ..self.clone() }.is_neutral();
        let (ax, ay, aw, ah) = area;
        let from_middle = |at: f32, start: f32, whole: f32| { let v = (at + 0.5 - start) / whole * 2.0 - 1.0; v * v };
        let across: Vec<f32> = (0..layer.width()).map(|x| from_middle(x as f32, ax, aw)).collect();
        by_row(layer, #[inline(always)] |y, r, g, b| {
            if !plain {
                for (row, table) in [&mut *r, &mut *g, &mut *b].into_iter().zip(&tables) {
                    for v in row { *v = table[(*v * 255.0 + 0.5) as i32 as usize & 255]; }
                }
            }
            if tone {
                for ((r, g), b) in r.iter_mut().zip(&mut *g).zip(&mut *b) {
                    let l = (*r * 0.2126 + *g * 0.7152 + *b * 0.0722).max(0.0).min(1.0);
                    let (high, low) = (((l - 0.45) / 0.55).max(0.0), ((0.55 - l) / 0.55).max(0.0));
                    let k = self.highlights * high * high.sqrt() * 0.45 + self.shadows * low * (1.0 - low * 0.55) * 0.5;
                    (*r, *g, *b) = (*r + k, *g + k, *b + k);
                }
            }
            if mixes {
                for ((r, g), b) in r.iter_mut().zip(&mut *g).zip(&mut *b) {
                    let c = [*r, *g, *b];
                    [*r, *g, *b] = m.map(|m| m[0] * c[0] + m[1] * c[1] + m[2] * c[2]);
                }
            }
            if let Some(lut) = &self.lut {
                for ((r, g), b) in r.iter_mut().zip(&mut *g).zip(&mut *b) { [*r, *g, *b] = lut.look([*r, *g, *b]); }
            }
            if self.vignette > 0.0 {
                let down = from_middle(y as f32, ay, ah);
                for (((r, g), b), across) in r.iter_mut().zip(&mut *g).zip(&mut *b).zip(&across) {
                    let edge = ((across + down) * 0.5).max(0.0).min(1.0);
                    let dim = 1.0 - self.vignette * edge * edge * 0.9;
                    (*r, *g, *b) = (r.max(0.0) * dim, g.max(0.0) * dim, b.max(0.0) * dim);
                }
            }
        });
    }
}

/// Makes a colour transparent and takes its cast off what is left.
pub fn key(layer: &mut Pixmap, color: Color, range: f32) {
    let split = |r: f32, g: f32, b: f32| { let l = r * 0.2126 + g * 0.7152 + b * 0.0722; ((b - l) / 1.8556, (r - l) / 1.5748) };
    let (kb, kr) = split(color.red(), color.green(), color.blue());
    let strength = kb.hypot(kr).max(0.02);
    let (dir_b, dir_r) = (kb / strength, kr / strength);
    // Compare colour only, so shadows on the screen go too.
    let inner = (0.1 + range * 0.9) * strength;
    let outer = inner + strength * 0.35;
    for px in layer.data_mut().chunks_exact_mut(4).filter(|p| p[3] > 0) {
        let a = px[3] as f32;
        let mut c = [px[0] as f32 / a, px[1] as f32 / a, px[2] as f32 / a];
        let (b, r) = split(c[0], c[1], c[2]);
        let keep = (((b - kb).hypot(r - kr) - inner) / (outer - inner)).clamp(0.0, 1.0);
        let cast = (b * dir_b + r * dir_r).max(0.0) * 0.85;
        if cast > 0.0 {
            let l = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
            let (b, r) = (b - dir_b * cast, r - dir_r * cast);
            let (red, blue) = (l + 1.5748 * r, l + 1.8556 * b);
            c = [red, (l - 0.2126 * red - 0.0722 * blue) / 0.7152, blue];
        }
        for i in 0..3 { px[i] = (c[i].clamp(0.0, 1.0) * a * keep) as u8; }
        px[3] = (a * keep).ceil() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(r: u8, g: u8, b: u8) -> Pixmap { let mut p = Pixmap::new(5, 5).unwrap(); p.fill(Color::from_rgba8(r, g, b, 255)); p }
    fn graded(g: Grade, c: (u8, u8, u8)) -> [u8; 3] {
        let mut p = flat(c.0, c.1, c.2);
        g.apply(&mut p, (0.0, 0.0, 5.0, 5.0));
        let v = p.pixel(2, 2).unwrap();
        [v.red(), v.green(), v.blue()]
    }

    #[test]
    fn each_control_does_what_it_says() {
        let c = (200, 100, 50);
        assert_eq!(graded(Grade::default(), c), [200, 100, 50]);
        let g = graded(Grade { saturation: -1.0, ..Default::default() }, c);
        assert!(g[0].abs_diff(g[2]) <= 1);
        assert!(graded(Grade { brightness: 0.3, ..Default::default() }, c)[1] > 100);
        assert!(graded(Grade { exposure: 1.0, ..Default::default() }, (60, 60, 60))[0] > 78);
        let warm = graded(Grade { temperature: 0.5, ..Default::default() }, (120, 120, 120));
        assert!(warm[0] > 120 && warm[2] < 120);
        let (dark, light) = ((30, 30, 30), (225, 225, 225));
        let up = Grade { shadows: 0.8, ..Default::default() };
        assert!(graded(up.clone(), dark)[0] > 45 && graded(up, light)[0] == 225);
        let down = Grade { highlights: -0.8, ..Default::default() };
        assert!(graded(down.clone(), light)[0] < 200 && graded(down, dark)[0] == 30);
        let teal = Grade { lift: [-0.2, 0.0, 0.2], ..Default::default() };
        let v = graded(teal.clone(), dark);
        assert!(v[2] > v[0] + 30, "{v:?}");
        let v = graded(teal, (255, 255, 255));
        assert!(v[2].abs_diff(v[0]) < 6, "lift leaves white alone: {v:?}");
        let turned = graded(Grade { hue: 120.0, ..Default::default() }, (200, 60, 60));
        assert!(turned[0] < turned[1].max(turned[2]), "{turned:?}");
        let s = Grade { curve: arcx_core::look::curve("0,0 0.25,0.15 0.75,0.85 1,1"), ..Default::default() };
        assert!(graded(s.clone(), (64, 64, 64))[0] < 45 && graded(s, (191, 191, 191))[0] > 210);
    }

    #[test]
    fn colour_tables_load_and_apply() {
        let mut text = String::from("TITLE \"swap\"\nLUT_3D_SIZE 3\n");
        for b in 0..3 { for g in 0..3 { for r in 0..3 { text += &format!("{} {} {}\n", b as f32 / 2.0, g as f32 / 2.0, r as f32 / 2.0); } } }
        let lut = std::sync::Arc::new(Lut::parse(&text).unwrap());
        assert_eq!(graded(Grade { lut: Some(lut), ..Default::default() }, (200, 100, 50)), [50, 100, 200]);
        assert!(Lut::parse("LUT_3D_SIZE 3\n0 0 0\n").is_err() && Lut::parse("hello").is_err() && Lut::parse("LUT_3D_SIZE 9999").is_err());
    }

    #[test]
    fn green_screen_removes_green_and_keeps_skin() {
        let green = Color::from_rgba8(30, 200, 60, 255);
        let run = |r, g, b| { let mut p = flat(r, g, b); key(&mut p, green, 0.35); p.pixel(2, 2).unwrap() };
        assert_eq!(run(30, 200, 60).alpha(), 0);
        assert_eq!(run(18, 120, 36).alpha(), 0, "a shadow on the screen");
        let skin = run(222, 170, 140);
        assert!(skin.alpha() == 255 && skin.red().abs_diff(222) < 6);
        assert!(run(20, 20, 24).alpha() > 200, "dark clothes stay");
        let spill = run(170, 190, 150);
        assert!(spill.green() <= 190);
    }
}
