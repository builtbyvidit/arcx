//! Pixel effects on premultiplied RGBA layers.

use crate::effects::fast;
use tiny_skia::{Color, Pixmap, PremultipliedColorU8};

/// A blurred picture kept small. A wide blur leaves no fine detail, so it is
/// done on a shrunken copy, at a fraction of the cost.
pub struct Soft { small: Pixmap, by: usize, w: usize, h: usize }

impl Soft {
    /// Blurs what `pick` makes of each row of `layer`; it gets the row's own
    /// pixels and the place for the new ones. The result has `room` more
    /// pixels on every side, which must be a multiple of four.
    pub fn new(layer: &Pixmap, radius: f32, room: usize, pick: impl Fn(&[u8], &mut [u8])) -> Option<Soft> {
        let by = if radius >= 24.0 { 4 } else if radius >= 8.0 { 2 } else { 1 };
        let own = layer.width() as usize * 4;
        let (w, h) = (layer.width() as usize + 2 * room, layer.height() as usize + 2 * room);
        let mut small = Pixmap::new(w.div_ceil(by) as u32, h.div_ceil(by) as u32)?;
        if by == 1 {
            fast(#[inline(always)] || for (from, to) in layer.data().chunks_exact(own).zip(small.data_mut().chunks_exact_mut(w * 4).skip(room)) { pick(from, &mut to[room * 4..][..own]); });
            bell(&mut small, radius);
        } else {
            shrink(layer, &mut small, by, room, pick);
            boxes(&mut small, radius / by as f32);
        }
        Some(Soft { small, by, w, h })
    }

    /// Gives the blurred rows at full size, top to bottom.
    pub fn rows(&self, mut each: impl FnMut(usize, &[u8])) {
        if self.by == 1 { for (y, row) in self.small.data().chunks_exact(self.w * 4).enumerate() { each(y, row); } }
        else { enlarge(&self.small, self.w, self.h, self.by, each); }
    }
}

pub fn blur(layer: &mut Pixmap, radius: f32) {
    if radius < 8.0 { return bell(layer, radius); }
    let w = layer.width() as usize;
    let Some(soft) = Soft::new(layer, radius, 0, #[inline(always)] |from, to| to.copy_from_slice(from)) else { return };
    let out = layer.data_mut();
    soft.rows(#[inline(always)] |y, row| out[y * w * 4..][..w * 4].copy_from_slice(row));
}

/// Lays one row of pixels over another; `k` is the opacity in 1/256ths.
#[inline(always)]
pub fn over(under: &mut [u8], top: &[u8], k: u16) {
    for (d, s) in under.chunks_mut(32).zip(top.chunks(32)) {
        let (mut all, mut any) = (255u8, 0u8);
        for px in s.chunks_exact(4) { all &= px[3]; any |= px[3]; }
        if any == 0 { continue; }
        if all == 255 && k >= 256 { d.copy_from_slice(s); continue; }
        // The part of what lies under that still shows, for each byte.
        let mut clear = [0u16; 32];
        for (c, px) in clear.chunks_exact_mut(4).zip(s.chunks_exact(4)) { c.fill(255 - ((px[3] as u16 * k) >> 8)); }
        for ((d, s), c) in d.iter_mut().zip(s).zip(&clear) {
            let v = *d as u16 * c + 127;
            *d = (((*s as u16 * k) >> 8) + ((v + (v >> 8) + 1) >> 8)) as u8;
        }
    }
}

/// Lays `layer` into `out` with its corner at `x0, y0`.
pub fn lay(layer: &Pixmap, out: &mut Pixmap, at: (i32, i32), opacity: f32) {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let k = (opacity.clamp(0.0, 1.0) * 256.0).round() as u16;
    let src = layer.data();
    fast(#[inline(always)] || for y in 0..h {
        if let Some((to, from, n)) = overlap(out, w, y, at) { over(&mut out.data_mut()[to..][..n], &src[y * w * 4 + from..][..n], k); }
    });
}

/// Where row `y` of a layer meets the picture: bytes into it, bytes into the row, and how many.
#[inline(always)]
fn overlap(out: &Pixmap, w: usize, y: usize, (x0, y0): (i32, i32)) -> Option<(usize, usize, usize)> {
    let (ow, oh) = (out.width() as i32, out.height() as i32);
    let y = y as i32 + y0;
    let (l, r) = (x0.max(0), (x0 + w as i32).min(ow));
    ((0..oh).contains(&y) && r > l).then(|| ((y * ow + l) as usize * 4, (l - x0) as usize * 4, (r - l) as usize * 4))
}

/// The soft shadow of `layer` when it lies at `at`.
pub fn shadow(layer: &Pixmap, out: &mut Pixmap, at: (i32, i32), radius: f32, color: Color, opacity: f32) {
    let c = color.premultiply().to_color_u8();
    let ink = [c.red(), c.green(), c.blue(), c.alpha()].map(u16::from);
    // A blur reaches about one and a half times its radius.
    let room = (radius * 0.4).ceil() as usize * 4;
    let (w, at) = (layer.width() as usize + 2 * room, (at.0 - room as i32, at.1 - room as i32));
    let k = (opacity.clamp(0.0, 1.0) * 256.0).round() as u16;
    let soft = Soft::new(layer, radius, room, #[inline(always)] |from, to| for (f, t) in from.chunks_exact(4).zip(to.chunks_exact_mut(4)) {
        for c in 0..4 { t[c] = ((ink[c] * f[3] as u16 + 127) / 255) as u8; }
    });
    let Some(soft) = soft else { return };
    soft.rows(#[inline(always)] |y, row| if let Some((to, from, n)) = overlap(out, w, y, at) { over(&mut out.data_mut()[to..][..n], &row[from..][..n], k); });
}

/// A true Gaussian, for blurs so small that its few steps are quick.
fn bell(layer: &mut Pixmap, radius: f32) {
    if radius < 0.4 { return; }
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let sigma = radius / 2.0;
    let reach = (sigma * 2.6).ceil() as usize;
    let raw: Vec<f32> = (0..=2 * reach).map(|n| { let d = n as f32 - reach as f32; (-d * d / (2.0 * sigma * sigma)).exp() }).collect();
    let total: f32 = raw.iter().sum();
    let mut weights: Vec<u16> = raw.iter().map(|v| (v / total * 256.0).round() as u16).collect();
    // They must add up to exactly one, or flat colours would shift.
    let rest: u16 = weights.iter().enumerate().filter(|(n, _)| *n != reach).map(|(_, v)| v).sum();
    weights[reach] = 256 - rest;
    let mut across = vec![0u8; w * h * 4];
    let mut sums = vec![0u16; w * 4];
    // Clear margins, so that every step reads a whole row.
    let mut wide = vec![0u8; (w + 2 * reach) * 4];
    let src = layer.data();
    fast(#[inline(always)] || for (row, out) in src.chunks_exact(w * 4).zip(across.chunks_exact_mut(w * 4)) {
        wide[reach * 4..][..w * 4].copy_from_slice(row);
        sums.fill(128);
        for (n, k) in weights.iter().enumerate() {
            for (s, v) in sums.iter_mut().zip(&wide[n * 4..][..w * 4]) { *s += *v as u16 * k; }
        }
        for (o, s) in out.iter_mut().zip(&sums) { *o = (s >> 8) as u8; }
    });
    fast(#[inline(always)] || for (y, out) in layer.data_mut().chunks_exact_mut(w * 4).enumerate() {
        sums.fill(128);
        for (n, k) in weights.iter().enumerate() {
            let Some(from) = (y + n).checked_sub(reach).filter(|r| *r < h) else { continue };
            for (s, v) in sums.iter_mut().zip(&across[from * w * 4..][..w * 4]) { *s += *v as u16 * k; }
        }
        for (o, s) in out.iter_mut().zip(&sums) { *o = (s >> 8) as u8; }
    });
}

/// Averages squares of `by` pixels of what `pick` makes of each row. What lies
/// outside the layer counts as clear, and there is `room` for more of that around it.
fn shrink(from: &Pixmap, to: &mut Pixmap, by: usize, room: usize, pick: impl Fn(&[u8], &mut [u8])) {
    let (w, sw) = (from.width() as usize, to.width() as usize);
    let half = (by * by / 2) as u16;
    let shift = (by * by).trailing_zeros();
    let mut line = vec![0u8; w * 4];
    let mut tall = vec![0u16; sw * by * 4];
    let src = from.data();
    fast(#[inline(always)] || for (y, out) in to.data_mut().chunks_exact_mut(sw * 4).enumerate() {
        // Down first, where whole rows can be added at once.
        let rows = (y * by).saturating_sub(room)..((y + 1) * by).saturating_sub(room).min(from.height() as usize);
        if rows.is_empty() { continue; }
        tall.fill(0);
        for row in src[rows.start * w * 4..rows.end * w * 4].chunks_exact(w * 4) {
            pick(row, &mut line);
            for (t, v) in tall[room * 4..].iter_mut().zip(&line) { *t += *v as u16; }
        }
        for (px, group) in out.chunks_exact_mut(4).zip(tall.chunks_exact(by * 4)) {
            let mut sum = [half; 4];
            for v in group.chunks_exact(4) { for c in 0..4 { sum[c] += v[c]; } }
            for c in 0..4 { px[c] = (sum[c] >> shift) as u8; }
        }
    });
}

/// The reverse of `shrink`, smooth between the points: gives rows `w` pixels wide.
#[inline(always)]
fn enlarge(from: &Pixmap, w: usize, h: usize, by: usize, each: impl FnMut(usize, &[u8])) {
    if by == 4 { spread::<4, 16>(from, w, h, each) } else { spread::<2, 8>(from, w, h, each) }
}

#[inline(always)]
fn spread<const BY: usize, const BYTES: usize>(from: &Pixmap, w: usize, h: usize, mut each: impl FnMut(usize, &[u8])) {
    let (sw, sh) = (from.width() as usize, from.height() as usize);
    let src = from.data();
    let whole = 2 * BY as u16;
    let shift = (whole * whole).trailing_zeros();
    let half = whole * whole / 2;
    // One small pixel more on each side, so that every group of output pixels
    // lies between two neighbours and is made the same way.
    let mut line = vec![0u16; (sw + 2) * 4];
    let mut row = vec![0u8; (sw + 1) * BYTES];
    let near: [u16; BYTES] = std::array::from_fn(|n| whole - 2 * (n / 4) as u16 - 1);
    fast(#[inline(always)] || for y in 0..h {
        // The place between two small rows, in 1/(2 * BY)ths.
        let at = (2 * y + 1 + BY) as i32 - 2 * BY as i32;
        let (row_at, k) = (at.div_euclid(whole as i32), at.rem_euclid(whole as i32) as u16);
        let small = |n: i32| &src[(n.max(0) as usize).min(sh - 1) * sw * 4..][..sw * 4];
        for ((l, t), b) in line[4..].iter_mut().zip(small(row_at)).zip(small(row_at + 1)) { *l = *t as u16 * (whole - k) + *b as u16 * k; }
        line.copy_within(4..8, 0);
        line.copy_within(sw * 4..sw * 4 + 4, sw * 4 + 4);
        for (group, pair) in row.chunks_exact_mut(BYTES).zip(line.windows(8).step_by(4)) {
            for n in 0..BYTES { group[n] = ((pair[n & 3] * near[n] + pair[4 + (n & 3)] * (whole - near[n]) + half) >> shift) as u8; }
        }
        each(y, &row[BY / 2 * 4..][..w * 4]);
    });
}

/// Draws `src` scaled and moved, without rotation, into the box `x0, y0, x1, y1`
/// of `out`. Much quicker than the general path, and video needs it every frame.
/// `cover` says how much of each pixel of the box shows, for rounded corners.
pub fn stretch(src: &Pixmap, out: &mut Pixmap, scale: (f32, f32), from: (f32, f32), area: (usize, usize, usize, usize), cover: Option<&[u8]>) {
    let (sw, sh, w) = (src.width() as usize, src.height() as usize, out.width() as usize);
    let (x0, y0, x1, y1) = area;
    let place = |n: usize, scale: f32, from: f32, most: usize| {
        let at = ((n as f32 + 0.5 - from) / scale - 0.5).clamp(0.0, most as f32);
        let low = (at as usize).min(most);
        (low, (low + 1).min(most), ((at - low as f32) * 128.0 + 0.5) as u16)
    };
    let columns: Vec<(usize, usize, u16)> = (x0..x1).map(|x| { let (a, b, k) = place(x, scale.0, from.0, sw - 1); (a * 4, b * 4, k) }).collect();
    let Some((first, last)) = columns.first().zip(columns.last()).map(|(a, b)| (a.0, b.1 + 4)) else { return };
    let mut line = vec![0u16; sw * 4];
    let data = src.data();
    fast(#[inline(always)] || for (y, row) in out.data_mut().chunks_exact_mut(w * 4).enumerate().take(y1).skip(y0) {
        let (a, b, k) = place(y, scale.1, from.1, sh - 1);
        let (top, low) = (&data[a * sw * 4..][first..last], &data[b * sw * 4..][first..last]);
        for ((l, t), b) in line[first..last].iter_mut().zip(top).zip(low) { *l = *t as u16 * (128 - k) + *b as u16 * k; }
        let dst = &mut row[x0 * 4..x1 * 4];
        // Rows that show in full, nearly all of them, take the quick way.
        let shown = cover.map(|c| &c[(y - y0) * (x1 - x0)..][..x1 - x0]).filter(|c| c.iter().any(|v| *v < 255));
        let Some(shown) = shown else {
            for (px, at) in dst.chunks_exact_mut(4).zip(&columns) { put(px, blend_of(&line, at)); }
            continue;
        };
        for ((px, at), k) in dst.chunks_exact_mut(4).zip(&columns).zip(shown) { put(px, blend_of(&line, at).map(|v| (v * *k as u32 + 127) / 255)); }
    });
}

/// The colour at a place between two pixels of a line that is already mixed from two rows.
#[inline(always)]
fn blend_of(line: &[u16], (a, b, k): &(usize, usize, u16)) -> [u32; 4] {
    let (a, b): (&[u16], &[u16]) = (&line[*a..*a + 4], &line[*b..*b + 4]);
    std::array::from_fn(|c| (a[c] as u32 * (128 - k) as u32 + b[c] as u32 * *k as u32 + (1 << 13)) >> 14)
}

#[inline(always)]
fn put(px: &mut [u8], v: [u32; 4]) {
    if v[3] == 255 { for c in 0..4 { px[c] = v[c] as u8; } }
    else { for c in 0..4 { px[c] = (v[c] + (px[c] as u32 * (255 - v[3]) + 127) / 255).min(255) as u8; } }
}

/// Three box blurs in a row. Cost does not depend on the radius.
fn boxes(layer: &mut Pixmap, radius: f32) {
    if radius < 0.4 { return; }
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    // Box widths whose combined variance matches a Gaussian of sigma = radius / 2.
    let sigma = radius / 2.0;
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let mut low = ideal.floor() as usize;
    if low % 2 == 0 { low = low.saturating_sub(1); }
    let low = low.max(1);
    let l = low as f32;
    let small = ((12.0 * sigma * sigma - 3.0 * l * l - 12.0 * l - 9.0) / (-4.0 * l - 4.0)).round() as i32;
    let mut other = vec![0u8; w * h * 4];
    let steps = [0, 1, 2].map(|pass| (if pass < small { low } else { low + 2 }) / 2);
    // Down the columns whole rows are added at once. The picture is laid on its
    // side for the other direction, and turned back after it.
    fast(#[inline(always)] || for (w, h) in [(w, h), (h, w)] {
        for r in steps.into_iter().filter(|r| *r > 0) {
            box_down(layer.data(), &mut other, w * 4, h, r);
            layer.data_mut().copy_from_slice(&other);
        }
        turn(layer.data(), &mut other, w, h);
        layer.data_mut().copy_from_slice(&other);
    });
}

/// Replaces every byte by the mean of the `2 * r + 1` above and below it.
#[inline(always)]
fn box_down(src: &[u8], dst: &mut [u8], row: usize, h: usize, r: usize) {
    let scale = (1u32 << 22) / (2 * r as u32 + 1);
    let line = |y: usize| &src[y * row..][..row];
    // Half a step from the start, so that the result is rounded.
    let mut sums = vec![r as u32; row];
    for y in 0..=r.min(h - 1) { for (s, v) in sums.iter_mut().zip(line(y)) { *s += *v as u32; } }
    for (y, out) in dst.chunks_exact_mut(row).enumerate() {
        for (o, s) in out.iter_mut().zip(&sums) { *o = ((s * scale) >> 22) as u8; }
        if y + r + 1 < h { for (s, v) in sums.iter_mut().zip(line(y + r + 1)) { *s += *v as u32; } }
        if y >= r { for (s, v) in sums.iter_mut().zip(line(y - r)) { *s -= *v as u32; } }
    }
}

/// Swaps rows and columns, a small square at a time so that it stays in the cache.
#[inline(always)]
fn turn(src: &[u8], dst: &mut [u8], w: usize, h: usize) {
    for top in (0..h).step_by(16) {
        for left in (0..w).step_by(16) {
            for y in top..(top + 16).min(h) {
                let row = &src[(y * w + left) * 4..][..(w - left).min(16) * 4];
                for (n, px) in row.chunks_exact(4).enumerate() { dst[((left + n) * h + y) * 4..][..4].copy_from_slice(px); }
            }
        }
    }
}

/// A new layer holding the silhouette of `layer` in one colour.
pub fn silhouette(layer: &Pixmap, color: Color) -> Pixmap {
    let mut out = layer.clone();
    let c = color.premultiply().to_color_u8();
    let part = |v: u8, a: u32| ((v as u32 * a + 127) / 255) as u8;
    for px in out.pixels_mut() {
        let a = px.alpha() as u32;
        *px = PremultipliedColorU8::from_rgba(part(c.red(), a), part(c.green(), a), part(c.blue(), a), part(c.alpha(), a))
            .unwrap_or(PremultipliedColorU8::TRANSPARENT);
    }
    out
}

/// Keeps only the columns from the left up to `amount` (0 to 1) of the area,
/// with a soft edge.
pub fn wipe(layer: &mut Pixmap, x: f32, w: f32, amount: f32, feather: f32) {
    let edge = x - feather + (w + feather) * amount;
    let width = layer.width() as usize;
    let keep: Vec<u32> = (0..width).map(|i| (((edge + feather - i as f32) / feather.max(1.0)).clamp(0.0, 1.0) * 256.0) as u32).collect();
    for row in layer.data_mut().chunks_exact_mut(width * 4) {
        for (px, k) in row.chunks_exact_mut(4).zip(&keep) {
            if *k < 256 { for v in px { *v = ((*v as u32 * k) >> 8) as u8; } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_goes_over_the_picture_as_it_should() {
        let mut out = Pixmap::new(40, 3).unwrap();
        out.fill(Color::from_rgba8(200, 100, 0, 255));
        let mut layer = Pixmap::new(37, 5).unwrap();
        for (n, px) in layer.data_mut().chunks_exact_mut(4).enumerate() { let a = [0, 255, 128][n / 9 % 3]; px.copy_from_slice(&[0, a / 2, a, a]); }
        let before = out.clone();
        for (at, opacity) in [((-3, -1), 1.0), ((10, 1), 0.5)] {
            let (mut quick, mut slow) = (before.clone(), before.clone());
            lay(&layer, &mut quick, at, opacity);
            slow.draw_pixmap(at.0, at.1, layer.as_ref(), &tiny_skia::PixmapPaint { opacity, ..Default::default() }, Default::default(), None);
            assert!(quick.data().iter().zip(slow.data()).all(|(a, b)| a.abs_diff(*b) <= 2), "{at:?} {opacity}");
        }
    }

    #[test]
    fn blur_spreads_but_keeps_the_total() {
        let mut p = Pixmap::new(81, 61).unwrap();
        p.fill_rect(tiny_skia::Rect::from_xywh(30.0, 20.0, 20.0, 20.0).unwrap(), &tiny_skia::Paint::default(), Default::default(), None);
        let total = |p: &Pixmap| p.pixels().iter().map(|c| c.alpha() as u64).sum::<u64>() as f64;
        let before = total(&p);
        blur(&mut p, 12.0);
        assert!((total(&p) / before - 1.0).abs() < 0.02, "{} {}", before, total(&p));
        assert!(p.pixel(27, 30).unwrap().alpha() > 10, "spreads outward");
        assert!(p.pixel(31, 30).unwrap().alpha() < 200, "softens the edge");
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
        let (l, r) = (p.pixel(28, 30).unwrap().alpha() as i32, p.pixel(51, 30).unwrap().alpha() as i32);
        assert!((l - r).abs() <= 2, "symmetric: {l} {r}");
    }
}
