//! The effects in `arcx_core::look`, as operations on a premultiplied layer.
//! Sizes are given relative to a 1080-pixel frame, so a small preview looks
//! like the export. Randomness comes from hashing position and time, never from
//! a generator, so any frame can be drawn alone and always looks the same.

use crate::fx;
use arcx_core::look::Filter;
use tiny_skia::{Color, Pixmap};

/// Where and when an effect is drawn.
#[derive(Clone, Copy)]
pub struct Place {
    /// The picture within the layer: x, y, w, h.
    pub area: (f32, f32, f32, f32),
    /// Layer pixels per pixel of a 1080-line frame.
    pub unit: f32,
    pub t: f32,
}

pub fn noise(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

/// Smooth one-dimensional noise from -1 to 1.
fn sway(t: f32, seed: u32) -> f32 {
    let (i, f) = (t.floor(), t - t.floor());
    let k = f * f * (3.0 - 2.0 * f);
    let at = |n: f32| noise(n as i32 as u32, 7, seed) * 2.0 - 1.0;
    at(i) + (at(i + 1.0) - at(i)) * k
}

/// How far outside its box an effect may draw, in layer pixels.
pub fn spill(kind: &str, amount: f32, unit: f32) -> f32 {
    unit * amount * match kind {
        "aura" => 90.0, "glow" | "dream" | "chroma" | "glitch" | "vhs" => 60.0,
        "wave" | "ripple" | "shake" => 40.0, "smear" | "smearUp" | "zoomBlur" => 160.0, _ => 0.0,
    }
}

#[inline(always)]
fn luma(p: &[u8]) -> f32 { p[0] as f32 * 0.2126 + p[1] as f32 * 0.7152 + p[2] as f32 * 0.0722 }

/// Runs a pixel loop with the wide instructions of processors from 2013 on, or
/// as it is on older ones. The loop must be `#[inline(always)]` for this to help.
#[inline(always)]
pub fn fast<R>(work: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "avx2,fma")]
        unsafe fn wide<R>(work: impl FnOnce() -> R) -> R { work() }
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
            // SAFETY: the processor was just checked for both.
            return unsafe { wide(work) };
        }
    }
    work()
}

/// Changes a layer row by row, one channel at a time, which the compiler turns
/// into wide instructions. `f` gets the row's number and its straight red,
/// green and blue from 0 to 1.
#[inline(always)]
pub fn by_row(layer: &mut Pixmap, mut f: impl FnMut(usize, &mut [f32], &mut [f32], &mut [f32])) {
    let w = layer.width() as usize;
    let mut room = vec![0f32; w * 4];
    fast(#[inline(always)] || for (y, row) in layer.data_mut().chunks_exact_mut(w * 4).enumerate() {
        if row.chunks_exact(4).all(|p| p[3] == 0) { continue; }
        let (r, rest) = room.split_at_mut(w);
        let (g, rest) = rest.split_at_mut(w);
        let (b, a) = rest.split_at_mut(w);
        for ((((px, r), g), b), a) in row.chunks_exact(4).zip(&mut *r).zip(&mut *g).zip(&mut *b).zip(&mut *a) {
            let v = u32::from_le_bytes([px[0], px[1], px[2], px[3]]) as i32;
            *a = (v >> 24 & 255) as f32;
            let part = 1.0 / a.max(1.0);
            (*r, *g, *b) = ((v & 255) as f32 * part, (v >> 8 & 255) as f32 * part, (v >> 16 & 255) as f32 * part);
        }
        f(y, r, g, b);
        for ((((px, r), g), b), a) in row.chunks_exact_mut(4).zip(&*r).zip(&*g).zip(&*b).zip(&*a) {
            // SAFETY: held between 0 and 255, and `max` turns what is not a number into 0.
            let byte = |v: f32| unsafe { (v.max(0.0).min(1.0) * a + 0.5).to_int_unchecked::<i32>() };
            let v = byte(*r) | byte(*g) << 8 | byte(*b) << 16 | (*a as i32) << 24;
            px.copy_from_slice(&v.to_le_bytes());
        }
    });
}

/// Changes each visible pixel's colour. `f` gets the position in the layer and
/// the straight colour from 0 to 1.
#[inline(always)]
pub fn recolor(layer: &mut Pixmap, f: impl Fn(f32, f32, [f32; 3]) -> [f32; 3]) {
    by_row(layer, #[inline(always)] |y, r, g, b| for (((x, r), g), b) in (0i32..).zip(r).zip(g).zip(b) {
        [*r, *g, *b] = f(x as f32 + 0.5, y as f32 + 0.5, [*r, *g, *b]);
    });
}

/// The colour between four pixels, with the edge repeated outside the layer.
#[inline(always)]
pub fn sample(src: &[u8], w: usize, h: usize, x: f32, y: f32) -> [f32; 4] {
    let (x, y) = ((x - 0.5).clamp(0.0, w as f32 - 1.0), (y - 0.5).clamp(0.0, h as f32 - 1.0));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |x: usize, y: usize| &src[(y * w + x) * 4..][..4];
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    std::array::from_fn(|i| {
        let top = a[i] as f32 + (b[i] as f32 - a[i] as f32) * fx;
        let low = c[i] as f32 + (d[i] as f32 - c[i] as f32) * fx;
        top + (low - top) * fy
    })
}

/// Moves pixels: `f` says where each one is fetched from.
fn remap(layer: &mut Pixmap, f: impl Fn(f32, f32) -> (f32, f32)) {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let src = layer.data().to_vec();
    fast(#[inline(always)] || for (y, row) in layer.data_mut().chunks_exact_mut(w * 4).enumerate() {
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let (sx, sy) = f(x as f32 + 0.5, y as f32 + 0.5);
            let c = sample(&src, w, h, sx, sy);
            // Rounding down keeps colour from passing opacity.
            for i in 0..4 { px[i] = c[i] as u8; }
        }
    });
}

/// Light added on top, as two projectors would.
#[inline(always)]
fn screen(px: &mut [u8], light: [f32; 3], strength: f32) {
    let a = px[3] as f32 / 255.0;
    for c in 0..3 {
        let v = px[c] as f32;
        px[c] = (v + light[c] * strength * (a - v / 255.0).max(0.0)).min(px[3] as f32) as u8;
    }
}

/// Shifts red and blue apart by `d` pixels, which may differ from row to row.
fn split_colour(layer: &mut Pixmap, d: impl Fn(usize) -> i32) {
    let w = layer.width() as usize;
    let mut old = vec![0u8; w * 4];
    for (y, row) in layer.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let d = d(y);
        if d == 0 { continue; }
        old.copy_from_slice(row);
        for x in 0..w {
            let at = |o: i32| (x as i32 + o).clamp(0, w as i32 - 1) as usize * 4;
            let (l, r) = (at(-d), at(d));
            row[x * 4] = old[l];
            row[x * 4 + 2] = old[r + 2];
            row[x * 4 + 3] = old[x * 4 + 3].max(old[l + 3]).max(old[r + 3]);
        }
    }
}

/// Averages along one direction, for streaks.
fn streak(layer: &mut Pixmap, reach: f32, upright: bool) {
    let r = reach as i32;
    if r < 1 { return; }
    let (w, h) = (layer.width() as i32, layer.height() as i32);
    let src = layer.data().to_vec();
    let out = layer.data_mut();
    let (lines, length) = if upright { (w, h) } else { (h, w) };
    let index = |line: i32, n: i32| (if upright { n * w + line } else { line * w + n }) as usize * 4;
    for line in 0..lines {
        let mut sum = [0u32; 4];
        for n in -r..=r { let i = index(line, n.clamp(0, length - 1)); for c in 0..4 { sum[c] += src[i + c] as u32; } }
        for n in 0..length {
            let i = index(line, n);
            for c in 0..4 { out[i + c] = (sum[c] / (2 * r + 1) as u32) as u8; }
            let (old, new) = (index(line, (n - r).max(0)), index(line, (n + r + 1).min(length - 1)));
            for c in 0..4 { sum[c] = sum[c] + src[new + c] as u32 - src[old + c] as u32; }
        }
    }
}

/// Strength of the outlines around each pixel, 0 to about 1.
fn edges(layer: &Pixmap) -> Vec<f32> {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let grey: Vec<f32> = layer.data().chunks_exact(4).map(|p| luma(p) / 255.0).collect();
    let mut out = vec![0.0; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let at = |dx: usize, dy: usize| grey[(y + dy - 1) * w + x + dx - 1];
            let gx = at(2, 0) + 2.0 * at(2, 1) + at(2, 2) - at(0, 0) - 2.0 * at(0, 1) - at(0, 2);
            let gy = at(0, 2) + 2.0 * at(1, 2) + at(2, 2) - at(0, 0) - 2.0 * at(1, 0) - at(2, 0);
            out[y * w + x] = gx.hypot(gy);
        }
    }
    out
}

fn mix(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }
fn mix3(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] { std::array::from_fn(|i| mix(a[i], b[i], k)) }
fn grey(c: [f32; 3]) -> f32 { c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722 }

pub fn filter(layer: &mut Pixmap, f: &Filter, strength: f32) {
    let curve: Vec<f32> = (0..=255).map(|i| ((i as f32 / 255.0).powf(1.0 / f.gamma) - 0.5) * f.contrast + 0.5).collect();
    recolor(layer, |_, _, c| {
        let v = c.map(|v| curve[((v * 255.0 + 0.5) as usize).min(255)]);
        let l = grey(v).clamp(0.0, 1.0);
        let made: [f32; 3] = std::array::from_fn(|i| mix(l, v[i], f.saturation) + f.shadows[i] * (1.0 - l) + f.lights[i] * l);
        mix3(c, made, strength)
    });
}

/// `amount` runs from 0 to 1. Unknown names do nothing; files are checked on loading.
pub fn apply(layer: &mut Pixmap, kind: &str, amount: f32, color: Color, at: Place) {
    if amount <= 0.002 { return; }
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let (ax, ay, aw, ah) = at.area;
    let (cx, cy) = (ax + aw / 2.0, ay + ah / 2.0);
    let (u, t) = (at.unit, at.t);
    let ink = [color.red(), color.green(), color.blue()];
    // Film runs at 24 pictures a second whatever the project does.
    let tick = (t * 24.0).max(0.0) as u32;
    let cell = |size: f32| (size * u).max(1.0);
    match kind {
        "glow" | "dream" => {
            let glows = kind == "glow";
            // Only what is brighter than the middle gives off light.
            let Some(light) = fx::Soft::new(layer, if glows { 44.0 } else { 30.0 } * u, 0, #[inline(always)] |from, to| if glows { bright(from, to) } else { to.copy_from_slice(from) }) else { return };
            let (force, spill) = ((amount * if glows { 1.5 } else { 0.7 } * 256.0) as i32, (amount * 256.0) as i32);
            let data = layer.data_mut();
            light.rows(#[inline(always)] |y, light| for (px, l) in data[y * w * 4..][..w * 4].chunks_exact_mut(4).zip(light.chunks_exact(4)) {
                // Light spreads past the edge of text and cut-outs too.
                let a = (px[3] as i32).max((l[3] as i32 * spill) >> 8);
                for c in 0..3 {
                    let v = px[c] as i32;
                    px[c] = (v + ((l[c] as i32 * force >> 8) * (a - v).max(0) * 257 >> 16)).min(a) as u8;
                }
                px[3] = a as u8;
            });
        }
        "aura" => {
            let mut wide = fx::silhouette(layer, color);
            let mut near = wide.clone();
            fx::blur(&mut wide, 60.0 * amount * u);
            fx::blur(&mut near, 16.0 * amount * u);
            for ((px, a), b) in layer.data_mut().chunks_exact_mut(4).zip(wide.data().chunks_exact(4)).zip(near.data().chunks_exact(4)) {
                let clear = 255 - px[3] as u32;
                let under: [u32; 4] = std::array::from_fn(|c| (a[c] as u32 * 3 / 2 + b[c] as u32).min(255));
                for c in 0..4 { px[c] = (px[c] as u32 + under[c].min(under[3]) * clear / 255).min(255) as u8; }
            }
        }
        "chroma" => { let d = (18.0 * amount * u).round() as i32; split_colour(layer, |_| d.max(1)); }
        "glitch" => {
            let beat = (t * 12.0).max(0.0) as u32;
            // Quiet most of the time, with short violent bursts.
            let force = if noise(beat / 2, 1, 5) < 0.25 + amount * 0.5 { amount } else { amount * 0.12 };
            let band = cell(26.0);
            remap(layer, |x, y| {
                let row = (y / band) as u32;
                (x + if noise(row, beat, 11) < force * 0.6 { (noise(row, beat, 12) - 0.5) * 220.0 * force * u } else { 0.0 }, y)
            });
            let d = (16.0 * force * u).round().max(1.0) as i32;
            split_colour(layer, |y| if noise((y as f32 / band) as u32, beat, 13) < 0.6 { d } else { d / 3 });
        }
        "vhs" => {
            let head = (t * 0.23).fract() * (h as f32 * 1.4);
            remap(layer, |x, y| {
                let near = (1.0 - (y - head).abs() / (46.0 * u)).max(0.0);
                let wobble = sway(y / (60.0 * u) + t * 9.0, 3) * 2.4 + near * near * 46.0 * (noise((y / cell(3.0)) as u32, tick, 4) - 0.3);
                (x + wobble * amount * u, y)
            });
            let d = (9.0 * amount * u).round().max(1.0) as i32;
            split_colour(layer, |_| d);
            let (row, size) = (cell(3.0), cell(2.2));
            recolor(layer, |x, y, c| {
                let l = grey(c);
                let line = if (y / row) as u32 % 2 == 0 { 1.0 } else { 1.0 - 0.18 * amount };
                let n = (noise((x / size / 2.0) as u32, (y / size) as u32, tick) - 0.5) * 0.24 * amount;
                c.map(|v| (mix(l, v, 1.0 - 0.25 * amount) * (1.0 - 0.1 * amount) + 0.06 * amount + n) * line)
            });
        }
        "scanlines" => {
            let row = cell(4.0).max(2.0);
            recolor(layer, |_, y, c| { let k = 0.5 + 0.5 * (y / row * std::f32::consts::TAU).cos(); c.map(|v| v * (1.0 - amount * 0.65 * k)) });
        }
        "grain" => grain(layer, amount * 0.24, cell(1.6), tick),
        "film" => {
            let (jx, jy) = (sway(t * 8.0, 21) * 2.0 * u * amount, sway(t * 11.0, 22) * 4.0 * u * amount);
            remap(layer, |x, y| (x + jx, y + jy));
            let light = 1.0 + (noise(tick, 0, 23) - 0.5) * 0.22 * amount;
            let lines = [1, 2, 3].map(|n| (noise(tick / 5, n, 24) * w as f32, noise(tick / 5, n, 25) < 0.45 * amount));
            recolor(layer, |x, _, c| {
                let l = grey(c);
                let mut v = mix3(c, [l * 1.06, l * 0.98, l * 0.84], 0.65 * amount).map(|v| v * light);
                for (sx, on) in lines { if on && (x - sx).abs() < (0.8 * u).max(0.6) { v = v.map(|v| v + 0.3 * amount); } }
                v
            });
            for n in 0..(14.0 * amount) as u32 {
                let (sx, sy) = (noise(n, tick, 26) * w as f32, noise(n, tick, 27) * h as f32);
                dab(layer, sx, sy, (1.0 + 3.0 * noise(n, tick, 28)) * u, [0.05; 3], 0.8);
            }
            grain(layer, amount * 0.3, cell(1.8), tick);
        }
        "flicker" => { let k = 1.0 - amount * 0.6 * noise((t * 15.0) as u32, 3, 31).powi(2); recolor(layer, |_, _, c| c.map(|v| v * k)); }
        "pixelate" => blocks(layer, cell(6.0 + 74.0 * amount), (ax, ay)),
        "halftone" => {
            let size = cell(6.0 + 14.0 * amount).max(3.0);
            let mut average = layer.clone();
            blocks(&mut average, size, (ax, ay));
            let src = average.data();
            recolor(layer, |x, y, _| {
                let i = ((y as usize).min(h - 1) * w + (x as usize).min(w - 1)) * 4;
                let a = src[i + 3].max(1) as f32;
                let c = [src[i] as f32 / a, src[i + 1] as f32 / a, src[i + 2] as f32 / a];
                let (dx, dy) = (((x - ax) / size).rem_euclid(1.0) - 0.5, ((y - ay) / size).rem_euclid(1.0) - 0.5);
                let dot = (1.0 - grey(c)).max(0.0).sqrt() * 0.72;
                let k = ((dot - dx.hypot(dy)) * size + 0.5).clamp(0.0, 1.0);
                mix3([0.96, 0.94, 0.89], c.map(|v| v * 0.75), k)
            });
        }
        "posterize" => { let steps = (9.0 - 7.0 * amount).round().max(2.0); recolor(layer, |_, _, c| c.map(|v| (v * steps).round() / steps)); }
        "duotone" => {
            let dark = ink.map(|v| v * 0.12);
            let light = mix3(ink, [1.0; 3], 0.55);
            recolor(layer, |_, _, c| {
                let l = grey(c);
                let two = if l < 0.5 { mix3(dark, ink, l * 2.0) } else { mix3(ink, light, l * 2.0 - 1.0) };
                mix3(c, two, (amount * 1.6).min(1.0))
            });
        }
        "tint" => recolor(layer, |_, _, c| { let l = grey(c); mix3(c, ink.map(|v| v * (0.25 + 0.95 * l)), amount) }),
        "invert" => recolor(layer, |_, _, c| mix3(c, c.map(|v| 1.0 - v), (amount * 2.0).min(1.0))),
        "ink" => { let cut = 0.2 + amount * 0.55; recolor(layer, |_, _, c| [((grey(c) - cut) * 9.0 + 0.5).clamp(0.04, 0.96); 3]); }
        "sketch" | "trace" => {
            let lines = edges(layer);
            let paper = kind == "sketch";
            recolor(layer, |x, y, c| {
                let e = (lines[(y as usize).min(h - 1) * w + (x as usize).min(w - 1)] * (0.6 + amount * 2.2)).min(1.0);
                if paper {
                    // Hatching in the darker parts keeps the forms readable.
                    let shade = if (x + y) / cell(5.0) % 2.0 < 0.8 { ((0.42 - grey(c)) * 1.6).clamp(0.0, 0.45) } else { 0.0 };
                    [0.97, 0.955, 0.92].map(|p: f32| p * (1.0 - e.max(shade) * 0.86))
                } else { ink.map(|v| v * e + e * e * 0.35) }
            });
        }
        "emboss" => {
            let src: Vec<f32> = layer.data().chunks_exact(4).map(|p| luma(p) / 255.0).collect();
            let d = cell(1.5) as usize;
            recolor(layer, |x, y, c| {
                let (x, y) = (x as usize, y as usize);
                let a = src[y.saturating_sub(d) * w + x.saturating_sub(d)];
                let b = src[(y + d).min(h - 1) * w + (x + d).min(w - 1)];
                mix3(c, [0.5 + (b - a) * 1.6; 3], (amount * 1.6).min(1.0))
            });
        }
        "sharpen" => {
            let mut soft = layer.clone();
            fx::blur(&mut soft, (3.0 * u).max(2.0));
            for (px, s) in layer.data_mut().chunks_exact_mut(4).zip(soft.data().chunks_exact(4)) {
                for c in 0..3 { px[c] = (px[c] as f32 + (px[c] as f32 - s[c] as f32) * amount * 2.4).clamp(0.0, px[3] as f32) as u8; }
            }
        }
        "fisheye" => {
            let r = aw.hypot(ah) / 2.0;
            remap(layer, |x, y| {
                let (dx, dy) = ((x - cx) / r, (y - cy) / r);
                let k = 1.0 - amount * 0.62 * (1.0 - (dx * dx + dy * dy).min(1.0));
                (cx + dx * k * r, cy + dy * k * r)
            });
        }
        "wave" => remap(layer, |x, y| {
            let s = 26.0 * amount * u;
            (x + (y / (90.0 * u) + t * 2.4).sin() * s, y + (x / (140.0 * u) + t * 1.9).sin() * s * 0.6)
        }),
        "ripple" => remap(layer, |x, y| {
            let (dx, dy) = (x - cx, y - cy);
            let d = dx.hypot(dy).max(1.0);
            let k = (d / (34.0 * u) - t * 7.0).sin() * 14.0 * amount * u / d * (d / (60.0 * u)).min(1.0);
            (x + dx * k, y + dy * k)
        }),
        "swirl" => {
            let r = aw.min(ah) * 0.62;
            remap(layer, |x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let k = (1.0 - dx.hypot(dy) / r).max(0.0);
                let (s, c) = (k * k * amount * 7.0).sin_cos();
                (cx + dx * c - dy * s, cy + dx * s + dy * c)
            });
        }
        "mirror" => remap(layer, |x, y| (if x > cx { 2.0 * cx - x } else { x }, y)),
        "kaleidoscope" => {
            let wedge = std::f32::consts::PI / 6.0;
            // Reflect at the picture's edge instead of running off it.
            let fold = |v: f32, low: f32, size: f32| { let p = ((v - low) / size).rem_euclid(2.0); low + size * if p > 1.0 { 2.0 - p } else { p } };
            remap(layer, |x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let a = (dy.atan2(dx) + amount * 2.0).rem_euclid(wedge * 2.0);
                let a = if a > wedge { wedge * 2.0 - a } else { a };
                let d = dx.hypot(dy);
                (fold(cx + a.cos() * d, ax, aw), fold(cy + a.sin() * d, ay, ah))
            });
        }
        "tiles" => {
            let n = (2.0 + amount * 3.0).round();
            remap(layer, |x, y| (ax + ((x - ax) * n / aw).rem_euclid(1.0) * aw, ay + ((y - ay) * n / ah).rem_euclid(1.0) * ah));
        }
        "zoomBlur" => {
            const STEPS: usize = 14;
            let src = layer.data().to_vec();
            for (y, row) in layer.data_mut().chunks_exact_mut(w * 4).enumerate() {
                for (x, px) in row.chunks_exact_mut(4).enumerate() {
                    let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                    // Starting each pixel at a different point hides the separate copies.
                    let first = noise(x as u32, y as u32, 41);
                    let mut sum = [0u32; 4];
                    for n in 0..STEPS {
                        let k = 1.0 - amount * 0.32 * (n as f32 + first) / STEPS as f32;
                        let (sx, sy) = (((cx + dx * k) as usize).min(w - 1), ((cy + dy * k) as usize).min(h - 1));
                        for (s, v) in sum.iter_mut().zip(&src[(sy * w + sx) * 4..][..4]) { *s += *v as u32; }
                    }
                    for c in 0..4 { px[c] = (sum[c] / STEPS as u32) as u8; }
                }
            }
        }
        "smear" => streak(layer, 110.0 * amount * u, false),
        "smearUp" => streak(layer, 110.0 * amount * u, true),
        "tiltShift" => {
            let mut soft = layer.clone();
            fx::blur(&mut soft, 34.0 * amount * u);
            for (y, (row, s)) in layer.data_mut().chunks_exact_mut(w * 4).zip(soft.data().chunks_exact(w * 4)).enumerate() {
                let k = (((y as f32 - cy).abs() / ah - 0.1) * 5.0).clamp(0.0, 1.0);
                for (v, b) in row.iter_mut().zip(s) { *v = mix(*v as f32, *b as f32, k) as u8; }
            }
            recolor(layer, |_, _, c| { let l = grey(c); c.map(|v| mix(l, v, 1.0 + 0.3 * amount)) });
        }
        "shake" => {
            let s = 34.0 * amount * u;
            let (dx, dy, turn) = (sway(t * 9.0, 51) * s, sway(t * 9.7, 52) * s, sway(t * 7.0, 53) * 0.03 * amount);
            // Slightly closer, so the edges stay out of view.
            let zoom = 1.0 - 0.075 * amount;
            let (sin, cos) = turn.sin_cos();
            remap(layer, |x, y| { let (px, py) = ((x - cx) * zoom, (y - cy) * zoom); (cx + px * cos - py * sin + dx, cy + px * sin + py * cos + dy) });
        }
        "leak" => {
            let (lx, ly) = (ax + aw * (0.02 + 0.16 * sway(t * 0.6, 61)), ay + ah * (0.4 + 0.5 * sway(t * 0.4, 62)));
            let (r, k) = (aw.max(ah) * 0.62, amount * (0.85 + 0.35 * sway(t * 1.3, 63)));
            glow_at(layer, lx, ly, r, ink, k);
            glow_at(layer, ax + aw * 1.02, ay + ah * (0.7 + 0.3 * sway(t * 0.5, 64)), r * 0.6, [1.0, 0.25, 0.3], k * 0.6);
        }
        "spotlight" => {
            let r = aw.min(ah) * 0.42;
            recolor(layer, |x, y, c| { let k = ((((x - cx) / 1.25).hypot(y - cy) - r) / (r * 0.75)).clamp(0.0, 1.0); c.map(|v| v * (1.0 - amount * k * k * (3.0 - 2.0 * k))) });
        }
        "letterbox" => {
            // At full strength the picture is 2.6 times as wide as tall.
            let bar = ((ah - aw / 2.6) / 2.0).max(ah * 0.06) * amount;
            recolor(layer, |_, y, c| if y < ay + bar || y > ay + ah - bar { [0.0; 3] } else { c });
        }
        "snow" => for n in 0..(40.0 + 260.0 * amount) as u32 {
            let near = noise(n, 1, 71);
            let y = (noise(n, 2, 71) + t * (0.08 + 0.16 * near)).fract();
            let x = (noise(n, 3, 71) + sway(t * 0.7 + n as f32, 72) * 0.02 + t * 0.012).rem_euclid(1.0);
            dab(layer, ax + x * aw, ay + (y * 1.06 - 0.03) * ah, (3.0 + 11.0 * near * near) * u, [1.0; 3], 0.55 + 0.45 * near);
        },
        "rain" => for n in 0..(60.0 + 340.0 * amount) as u32 {
            const LEAN: f32 = 0.16;
            let near = noise(n, 1, 81);
            let y = (noise(n, 2, 81) + t * (1.5 + 1.3 * near)).fract() * 1.3 - 0.2;
            let x = (noise(n, 3, 81) + (t * (1.5 + near)).floor() * 0.371).fract() * 1.2;
            let steps = ((50.0 + 110.0 * near) * u / 1.5).max(3.0) as usize;
            let thick = ((1.0 + 2.4 * near) * u).ceil().max(1.0) as usize;
            for s in 0..steps {
                let d = s as f32 * 1.5;
                let (px, py) = (ax + x * aw - (y * ah + d) * LEAN, ay + y * ah + d);
                if px < 0.0 || py < 0.0 || py as usize >= h { continue; }
                for px in (px as usize..px as usize + thick).take_while(|x| *x < w) {
                    screen(&mut layer.data_mut()[(py as usize * w + px) * 4..][..4], [205.0, 220.0, 240.0], (0.16 + 0.44 * near) * s as f32 / steps as f32);
                }
            }
        },
        "motes" => for n in 0..(12.0 + 60.0 * amount) as u32 {
            let near = noise(n, 1, 91);
            let x = (noise(n, 2, 91) + sway(t * 0.16 + n as f32 * 3.1, 92) * 0.09).rem_euclid(1.0);
            let y = (noise(n, 3, 91) - t * 0.018 * (0.4 + near)).rem_euclid(1.0);
            let k = 0.35 + 0.65 * (t * (0.5 + near) + n as f32).sin().abs();
            glow_at(layer, ax + x * aw, ay + y * ah, (10.0 + 60.0 * near * near) * u, ink, k * 0.9);
        },
        "thermal" => {
            const HEAT: [[f32; 3]; 6] = [[0.02, 0.0, 0.16], [0.35, 0.0, 0.55], [0.85, 0.1, 0.4], [0.98, 0.45, 0.08], [1.0, 0.85, 0.2], [1.0, 1.0, 0.92]];
            recolor(layer, |_, _, c| {
                let l = grey(c).clamp(0.0, 0.999) * 5.0;
                mix3(c, mix3(HEAT[l as usize], HEAT[l as usize + 1], l.fract()), (amount * 2.0).min(1.0))
            });
        }
        "night" => {
            let r = aw.min(ah) * 0.56;
            recolor(layer, |x, y, c| {
                let l = grey(c).max(0.0).powf(0.72) * 1.05;
                let edge = 1.0 - (((x - cx).hypot(y - cy) - r) / (r * 0.4)).clamp(0.0, 1.0) * 0.9;
                mix3(c, [l * 0.22 * edge, l * edge, l * 0.34 * edge], (amount * 2.0).min(1.0))
            });
            grain(layer, 0.4 * amount, cell(2.0), tick);
        }
        // Used by the flash transition only.
        "white" => recolor(layer, |_, _, c| mix3(c, [1.0; 3], amount)),
        _ => {}
    }
}

/// Side of the square of ready-made grain; a power of two.
/// The light a row of pixels gives off: only what is brighter than the middle.
#[inline(always)]
fn bright(from: &[u8], to: &mut [u8]) {
    for (f, t) in from.chunks_exact(4).zip(to.chunks_exact_mut(4)) {
        let l = (f[0] as i32 * 54 + f[1] as i32 * 183 + f[2] as i32 * 19) >> 8;
        let k = ((l - 110) * 596 >> 8).clamp(0, 256);
        for c in 0..4 { t[c] = ((f[c] as i32 * k) >> 8) as u8; }
    }
}

const GRAIN: usize = 512;

/// Two draws make middling values likelier than extremes, as in film.
fn grain_plate() -> &'static [i8] {
    static PLATE: std::sync::OnceLock<Vec<i8>> = std::sync::OnceLock::new();
    PLATE.get_or_init(|| (0..(GRAIN * GRAIN) as u32).map(|i| {
        let (x, y) = (i % GRAIN as u32, i / GRAIN as u32);
        ((noise(x, y, 91) + noise(x, y, 92) - 1.0) * 127.0) as i8
    }).collect())
}

/// Lays the plate over the picture, shifted at random for every tick.
fn grain(layer: &mut Pixmap, strength: f32, size: f32, tick: u32) {
    let plate = grain_plate();
    let w = layer.width() as usize;
    let shift = |n: u32| (noise(tick, n, 93) * GRAIN as f32) as usize;
    let (dx, dy) = (shift(1), shift(2));
    let columns: Vec<u16> = (0..w).map(|x| ((x as f32 / size) as usize + dx) as u16 & (GRAIN - 1) as u16).collect();
    let force = strength / 127.0;
    let mut line = vec![0f32; w];
    let mut shown = usize::MAX;
    by_row(layer, #[inline(always)] |y, r, g, b| {
        let from = ((y as f32 / size) as usize + dy) & (GRAIN - 1);
        if from != shown {
            let plate = &plate[from * GRAIN..][..GRAIN];
            for (n, at) in line.iter_mut().zip(&columns) { *n = plate[*at as usize & (GRAIN - 1)] as f32 * force; }
            shown = from;
        }
        for (((r, g), b), n) in r.iter_mut().zip(g).zip(b).zip(line.iter()) {
            // Strongest in the middle tones.
            let far = grey([*r, *g, *b]) * 2.0 - 1.0;
            let k = n * (1.0 - far * far * 0.6);
            (*r, *g, *b) = (*r + k, *g + k, *b + k);
        }
    });
}

fn blocks(layer: &mut Pixmap, size: f32, from: (f32, f32)) {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let cuts = |start: f32, end: usize| {
        let mut v = vec![0usize];
        let mut at = start.rem_euclid(size);
        while (at as usize) < end { if at as usize > *v.last().expect("not empty") { v.push(at as usize); } at += size; }
        v.push(end);
        v
    };
    let (xs, ys) = (cuts(from.0, w), cuts(from.1, h));
    let data = layer.data_mut();
    for y in ys.windows(2) {
        for x in xs.windows(2) {
            let mut sum = [0u64; 4];
            for r in y[0]..y[1] { for px in data[(r * w + x[0]) * 4..(r * w + x[1]) * 4].chunks_exact(4) { for c in 0..4 { sum[c] += px[c] as u64; } } }
            let n = ((y[1] - y[0]) * (x[1] - x[0])).max(1) as u64;
            let flat = sum.map(|s| (s / n) as u8);
            for r in y[0]..y[1] { for px in data[(r * w + x[0]) * 4..(r * w + x[1]) * 4].chunks_exact_mut(4) { px.copy_from_slice(&flat); } }
        }
    }
}

/// Runs `f` for each pixel within `r` of a point, with the distance as a share of `r`.
fn around(layer: &mut Pixmap, x: f32, y: f32, r: f32, mut f: impl FnMut(&mut [u8], f32)) {
    let (w, h) = (layer.width() as f32, layer.height() as f32);
    let (x0, x1) = ((x - r).max(0.0) as usize, (x + r + 1.0).clamp(0.0, w) as usize);
    let (y0, y1) = ((y - r).max(0.0) as usize, (y + r + 1.0).clamp(0.0, h) as usize);
    if x1 <= x0 { return; }
    let width = w as usize;
    for py in y0..y1 {
        for (n, px) in layer.data_mut()[(py * width + x0) * 4..(py * width + x1) * 4].chunks_exact_mut(4).enumerate() {
            let d = ((x0 + n) as f32 + 0.5 - x).hypot(py as f32 + 0.5 - y) / r;
            if d < 1.0 { f(px, d); }
        }
    }
}

/// A small soft dot of colour.
fn dab(layer: &mut Pixmap, x: f32, y: f32, r: f32, color: [f32; 3], alpha: f32) {
    around(layer, x, y, r.max(0.8), |px, d| {
        let k = alpha * ((1.0 - d) * 2.5).min(1.0);
        for c in 0..3 { px[c] = mix(px[c] as f32, color[c] * px[3] as f32, k) as u8; }
    });
}

fn glow_at(layer: &mut Pixmap, x: f32, y: f32, r: f32, color: [f32; 3], k: f32) {
    let light = color.map(|v| v * 255.0);
    around(layer, x, y, r, |px, d| { let f = (1.0 - d) * (1.0 - d); screen(px, light, (f * k).clamp(0.0, 1.0)); });
}

/// Fades every pixel by `shown`, given its position in the layer.
fn cover(layer: &mut Pixmap, shown: impl Fn(f32, f32) -> f32) {
    let w = layer.width() as usize;
    for (y, row) in layer.data_mut().chunks_exact_mut(w * 4).enumerate() {
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let k = (shown(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0) * 256.0) as u32;
            if k < 256 { for v in px { *v = ((*v as u32 * k) >> 8) as u8; } }
        }
    }
}

/// Uncovers part of a layer during a transition. `from` is the layer's place on
/// the frame and `frame` the frame's size, in pixels; `p` runs from 0 to 1.
pub fn uncover(layer: &mut Pixmap, from: (i32, i32), frame: (f32, f32), kind: &str, p: f32) {
    let (fw, fh) = frame;
    let unit = fw.min(fh) / 1080.0;
    let (cx, cy) = (fw / 2.0, fh / 2.0);
    let soft = (3.0 * unit).max(1.0);
    let edge = |d: f32| (d / soft + 0.5).clamp(0.0, 1.0);
    let diagonal = fw.hypot(fh) / 2.0;
    cover(layer, |x, y| {
        let (x, y) = (x + from.0 as f32, y + from.1 as f32);
        match kind {
            "wipeLeft" => edge(x - fw * (1.0 - p)), "wipeRight" => edge(fw * p - x),
            "wipeUp" => edge(y - fh * (1.0 - p)), "wipeDown" => edge(fh * p - y),
            "diagonal" => edge((fw + fh) * p - x - y),
            "circle" => edge(diagonal * 1.01 * p - (x - cx).hypot(y - cy)),
            "clock" => {
                let turn = ((x - cx).atan2(cy - y) / std::f32::consts::TAU).rem_euclid(1.0);
                if p >= 1.0 { 1.0 } else { edge((p - turn) * std::f32::consts::TAU * (x - cx).hypot(y - cy).max(1.0)) }
            }
            "split" => edge(fw / 2.0 * p * 1.01 - (x - cx).abs()),
            "blinds" => { let slat = fw / 9.0; if p >= 1.0 { 1.0 } else { edge(slat * p - x.rem_euclid(slat)) } }
            "blocks" => { let s = fw.max(fh) / 14.0; (p * 1.25 - noise((x / s) as u32, (y / s) as u32, 3)) * 5.0 }
            "dissolve" => { let s = (2.0 * unit).max(1.0); (p * 1.1 - noise((x / s) as u32, (y / s) as u32, 9)) * 12.0 }
            _ => 1.0,
        }
    });
}

/// Keeps the part of a clip inside a shape that fits its box.
pub fn mask(layer: &mut Pixmap, area: (f32, f32, f32, f32), kind: &str, feather: f32) {
    let (ax, ay, aw, ah) = area;
    let (cx, cy) = (ax + aw / 2.0, ay + ah / 2.0);
    let r = aw.min(ah) / 2.0;
    let soft = (feather * r).max(1.2);
    // Distance inside the shape in pixels, measured inward so nothing is cut off.
    let edge = |d: f32| { let k = (d / soft).clamp(0.0, 1.0); if soft < 2.0 { k } else { k * k * (3.0 - 2.0 * k) } };
    cover(layer, |x, y| {
        let (dx, dy) = (x - cx, y - cy);
        match kind {
            "ellipse" => { let (nx, ny) = (dx / (aw / 2.0), dy / (ah / 2.0)); edge((1.0 - nx.hypot(ny)) * r) }
            "band" => edge(ah * 0.25 - dy.abs()),
            "column" => edge(aw * 0.25 - dx.abs()),
            "star" => {
                let wedge = std::f32::consts::PI / 5.0;
                let a = (dx.atan2(-dy)).rem_euclid(wedge * 2.0);
                let a = if a > wedge { wedge * 2.0 - a } else { a };
                // One side of a point runs from the tip to the notch.
                let (px, py) = (dx.hypot(dy) * a.sin(), dx.hypot(dy) * a.cos());
                let (nx, ny) = (r * 0.45 * wedge.sin(), r * 0.45 * wedge.cos());
                let length = nx.hypot(r - ny);
                edge(((r - py) * nx - px * (r - ny)) / length)
            }
            "heart" => {
                let (hx, hy) = (dx.abs() / r * 1.18, (0.12 - dy / r) * 1.12);
                let v = hx * hx + hy * hy - 1.0;
                edge(-(v * v * v - hx * hx * hy * hy * hy).cbrt() * r * 0.5)
            }
            _ => 1.0,
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcx_core::look::{EFFECTS, FILTERS};

    fn picture() -> Pixmap {
        let mut p = Pixmap::new(192, 108).unwrap();
        for (i, px) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 192, i / 192);
            let a = if x < 20 { 0u32 } else if x < 40 { 128 } else { 255 };
            for (c, v) in [(x * 255 / 192) as u32, (y * 255 / 108) as u32, ((x / 16 + y / 16) % 2 * 200) as u32, 255].into_iter().enumerate() { px[c] = (v * a / 255) as u8; }
        }
        p
    }

    /// Every effect must do something, repeat exactly, and never leave a colour
    /// brighter than its own opacity, which the compositor would misread.
    #[test]
    fn effects_are_visible_repeatable_and_valid() {
        let place = |t: f32| Place { area: (0.0, 0.0, 192.0, 108.0), unit: 0.1, t };
        let mut wrong = Vec::new();
        for e in EFFECTS {
            let color = arcx_core::paint::color(e.color).unwrap_or(Color::WHITE);
            let run = |amount: f32, t: f32| { let mut p = picture(); apply(&mut p, e.id, amount, color, place(t)); p };
            let made = run(0.8, 1.3);
            let mut check = |ok: bool, what: &str| if !ok { wrong.push(format!("{} {what}", e.id)) };
            check(made.data() != picture().data(), "does nothing");
            check(made.data() == run(0.8, 1.3).data(), "differs between runs");
            check(run(0.0, 1.3).data() == picture().data(), "is not off at 0");
            check(made.data().chunks_exact(4).all(|p| p[..3].iter().all(|v| *v <= p[3])), "breaks premultiplied colour");
            let changes = (1..12).any(|n| run(0.8, 1.3 + n as f32 * 0.17).data() != made.data());
            check(changes == e.moves, "is marked wrongly as moving or still");
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn filters_differ_and_keep_opacity() {
        let looks: Vec<Vec<u8>> = FILTERS.iter().map(|f| { let mut p = picture(); filter(&mut p, f, 1.0); p.take() }).collect();
        for (i, a) in looks.iter().enumerate() {
            assert!(a.iter().skip(3).step_by(4).eq(picture().data().iter().skip(3).step_by(4)));
            for (j, b) in looks[..i].iter().enumerate() {
                let far = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u64).sum::<u64>() as f64 / a.len() as f64;
                assert!(far > 1.2, "{} and {} look alike ({far:.2})", FILTERS[i].id, FILTERS[j].id);
            }
        }
    }

    #[test]
    fn uncovering_starts_empty_and_ends_whole() {
        let share = |l: &Pixmap| l.pixels().iter().map(|c| c.alpha() as f64).sum::<f64>() / (255.0 * 192.0 * 108.0);
        for kind in ["wipeLeft", "wipeRight", "wipeUp", "wipeDown", "diagonal", "circle", "clock", "split", "blinds", "blocks", "dissolve"] {
            let run = |p: f32| { let mut l = Pixmap::new(192, 108).unwrap(); l.fill(Color::WHITE); uncover(&mut l, (0, 0), (192.0, 108.0), kind, p); share(&l) };
            assert!(run(0.0) < 0.02 && run(1.0) > 0.98, "{kind}: {} to {}", run(0.0), run(1.0));
            assert!((0.1..0.9).contains(&run(0.5)), "{kind}: {} half way", run(0.5));
        }
        for kind in ["ellipse", "band", "column", "star", "heart"] {
            let mut l = Pixmap::new(192, 108).unwrap();
            l.fill(Color::WHITE);
            mask(&mut l, (0.0, 0.0, 192.0, 108.0), kind, 0.0);
            assert!((0.1..0.9).contains(&share(&l)), "{kind}: {}", share(&l));
            assert!(l.pixel(96, 54).unwrap().alpha() > 250 && l.pixel(1, 1).unwrap().alpha() < 5, "{kind}");
        }
    }
}
