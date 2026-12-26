//! Depth: tilted clips, a movable camera, and the perspective that joins them.

use crate::effects::sample;
use tiny_skia::Pixmap;

/// Where the camera is, in project pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View { pub x: f32, pub y: f32, pub z: f32, pub scale: f32, pub rotation: f32, pub tilt: (f32, f32) }

/// How a clip is placed in depth. All zero means it lies flat on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Space {
    /// Degrees around the clip's own anchor: leaning back, turned right.
    pub tilt: (f32, f32),
    pub z: f32,
    /// Degrees around the middle of the frame, and how far behind it the axis lies.
    pub turn: (f32, f32),
    pub axis: f32,
    pub view: Option<View>,
}

/// Distance from the eye to the screen: a moderate, undistorted lens.
pub fn focal(fw: f32, fh: f32) -> f32 { fw.max(fh) * 1.4 }

pub fn lean(v: [f32; 3], (back, right): (f32, f32)) -> [f32; 3] {
    let ((sx, cx), (sy, cy)) = (back.to_radians().sin_cos(), right.to_radians().sin_cos());
    let [x, y, z] = v;
    let (y, z) = (y * cx - z * sx, y * sx + z * cx);
    [x * cy + z * sy, y, z * cy - x * sy]
}

impl Space {
    pub fn is_flat(&self) -> bool {
        self.tilt == (0.0, 0.0) && self.turn == (0.0, 0.0) && self.view.is_none_or(|v| v.tilt == (0.0, 0.0))
    }

    /// Turns an offset from the anchor into a point relative to the middle of
    /// the screen, with z towards the viewer.
    pub fn place(&self, fw: f32, fh: f32, at: (f32, f32), offset: [f32; 3]) -> [f32; 3] {
        let mut v = lean(offset, self.tilt);
        v = [v[0] + at.0 - fw / 2.0, v[1] + at.1 - fh / 2.0, v[2] + self.z];
        if self.turn != (0.0, 0.0) {
            v[2] += self.axis;
            v = lean(v, self.turn);
            v[2] -= self.axis;
        }
        if let Some(c) = self.view {
            v = [v[0] - (c.x - fw / 2.0), v[1] - (c.y - fh / 2.0), v[2]];
            let (s, k) = (-c.rotation).to_radians().sin_cos();
            v = [v[0] * k - v[1] * s, v[0] * s + v[1] * k, v[2]];
            v = lean(v, c.tilt);
            v = [v[0] * c.scale, v[1] * c.scale, v[2] + c.z];
        }
        v
    }
}

/// Maps the plane of a layer to the screen: a 3 x 3 matrix, row by row.
#[derive(Clone, Copy, Debug)]
pub struct Plane([f32; 9]);

impl Plane {
    /// From three points of the plane: the layer's origin and the points one
    /// pixel along its two sides. `zoom` is output pixels per project pixel.
    pub fn new(origin: [f32; 3], right: [f32; 3], down: [f32; 3], fw: f32, fh: f32, zoom: f32) -> Plane {
        let f = focal(fw, fh);
        let (a, b) = ([0, 1, 2].map(|i| right[i] - origin[i]), [0, 1, 2].map(|i| down[i] - origin[i]));
        let w = [-a[2] / f, -b[2] / f, 1.0 - origin[2] / f];
        let row = |i: usize, half: f32| [0, 1, 2].map(|n| ([a[i], b[i], origin[i]][n] + half * w[n]) * zoom);
        let (x, y) = (row(0, fw / 2.0), row(1, fh / 2.0));
        Plane([x[0], x[1], x[2], y[0], y[1], y[2], w[0], w[1], w[2]])
    }

    /// Screen position of a layer pixel, or nothing when it is behind the eye.
    pub fn at(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let m = &self.0;
        let w = m[6] * x + m[7] * y + m[8];
        (w > 0.04).then(|| ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w))
    }

    fn inverse(&self) -> Option<[f32; 9]> {
        let m = self.0.map(|v| v as f64);
        let c = |a: usize, b: usize, d: usize, e: usize| m[a] * m[e] - m[b] * m[d];
        let (p, q, r) = (c(4, 5, 7, 8), c(3, 5, 6, 8), c(3, 4, 6, 7));
        let det = m[0] * p - m[1] * q + m[2] * r;
        if det.abs() < 1e-7 { return None; }
        Some([p, -c(1, 2, 7, 8), c(1, 2, 4, 5), -q, c(0, 2, 6, 8), -c(0, 2, 3, 5), r, -c(0, 1, 6, 7), c(0, 1, 3, 4)].map(|v| (v / det) as f32))
    }

    /// Screen box of a layer of this size: left, top, right, bottom.
    pub fn bounds(&self, w: f32, h: f32) -> Option<(f32, f32, f32, f32)> {
        let corners = [self.at(0.0, 0.0)?, self.at(w, 0.0)?, self.at(0.0, h)?, self.at(w, h)?];
        let fold = |pick: fn(&(f32, f32)) -> f32, f: fn(f32, f32) -> f32| corners.iter().map(pick).reduce(f).expect("four corners");
        Some((fold(|c| c.0, f32::min), fold(|c| c.1, f32::min), fold(|c| c.0, f32::max), fold(|c| c.1, f32::max)))
    }
}

/// Draws `src` onto the plane, over what `out` already holds. `from` is where
/// `out` starts on the screen.
pub fn warp(src: &Pixmap, plane: &Plane, out: &mut Pixmap, from: (i32, i32)) {
    let Some(back) = plane.inverse() else { return };
    let Some((l, t, r, b)) = plane.bounds(src.width() as f32, src.height() as f32) else { return };
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let (w, h) = (out.width() as i32, out.height() as i32);
    let (x0, x1) = ((l.floor() as i32 - from.0).clamp(0, w), (r.ceil() as i32 - from.0).clamp(0, w));
    let (y0, y1) = ((t.floor() as i32 - from.1).clamp(0, h), (b.ceil() as i32 - from.1).clamp(0, h));
    let find = |x: f32, y: f32| {
        let w = back[6] * x + back[7] * y + back[8];
        ((back[0] * x + back[1] * y + back[2]) / w, (back[3] * x + back[4] * y + back[5]) / w)
    };
    // Where the picture is squeezed, one sample a pixel would shimmer.
    let (mx, my) = ((l + r) / 2.0, (t + b) / 2.0);
    let (c, dx, dy) = (find(mx, my), find(mx + 1.0, my), find(mx, my + 1.0));
    let squeeze = (dx.0 - c.0).hypot(dx.1 - c.1).max((dy.0 - c.0).hypot(dy.1 - c.1));
    let spots: &[(f32, f32)] = if squeeze > 1.35 { &[(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] } else { &[(0.0, 0.0)] };
    let data = src.data();
    let share = 1.0 / spots.len() as f32;
    // Well inside the picture every sample has four neighbours.
    let (right, low) = (sw as f32 - 0.51, sh as f32 - 0.51);
    crate::effects::fast(#[inline(always)] || for y in y0..y1 {
        let row = &mut out.data_mut()[(y * w) as usize * 4..][..w as usize * 4];
        for start in (x0..x1).step_by(8) {
            let mut at = [([0.0f32; 8], [0.0f32; 8]); 4];
            let mut inner = true;
            for ((ox, oy), (sx, sy)) in spots.iter().zip(&mut at) {
                let py = (y + from.1) as f32 + 0.5 + oy;
                for i in 0..8 {
                    let px = (start + from.0) as f32 + i as f32 + 0.5 + ox;
                    let part = 1.0 / (back[6] * px + back[7] * py + back[8]);
                    sx[i] = (back[0] * px + back[1] * py + back[2]) * part;
                    sy[i] = (back[3] * px + back[4] * py + back[5]) * part;
                }
                // A straight line stays straight, so its ends speak for the middle.
                for i in [0, 7] { inner &= sx[i] >= 0.51 && sx[i] <= right && sy[i] >= 0.51 && sy[i] <= low; }
            }
            let at = &at[..spots.len()];
            for i in 0..(x1 - start).min(8) as usize {
                let d = &mut row[(start as usize + i) * 4..][..4];
                if inner {
                    let v = match at {
                        [(sx, sy)] => between(data, sw, sx[i], sy[i]),
                        _ => {
                            let (mut rb, mut ag) = (0x0002_0002, 0x0002_0002);
                            for (sx, sy) in at { let v = between(data, sw, sx[i], sy[i]); rb += v & EVEN; ag += v >> 8 & EVEN; }
                            rb >> 2 & EVEN | (ag >> 2 & EVEN) << 8
                        }
                    };
                    match v >> 24 {
                        0 => {}
                        255 => d.copy_from_slice(&v.to_le_bytes()),
                        a => for (d, s) in d.iter_mut().zip(v.to_le_bytes()) { *d = s + ((*d as u32 * (255 - a) + 127) / 255) as u8; },
                    }
                    continue;
                }
                let mut sum = [0.0f32; 4];
                for (sx, sy) in at {
                    let (sx, sy) = (sx[i], sy[i]);
                    // Fade across the last half pixel so the edge is smooth.
                    let inside = (sx + 0.5).min(sy + 0.5).min(sw as f32 + 0.5 - sx).min(sh as f32 + 0.5 - sy).clamp(0.0, 1.0);
                    if inside <= 0.0 { continue; }
                    for (s, v) in sum.iter_mut().zip(sample(data, sw, sh, sx, sy)) { *s += v * inside; }
                }
                let s = sum.map(|v| v * share);
                if s[3] < 0.5 { continue; }
                let clear = 1.0 - s[3] / 255.0;
                let a = (s[3] + d[3] as f32 * clear + 0.5).min(255.0) as u8;
                for c in 0..3 { d[c] = ((s[c] + d[c] as f32 * clear + 0.5) as u8).min(a); }
                d[3] = a;
            }
        }
    });
}

/// Every other byte of a pixel, so that two channels can be worked on at once.
const EVEN: u32 = 0x00FF_00FF;

/// `sample` in whole numbers, for places with four neighbours.
#[inline(always)]
fn between(data: &[u8], w: usize, x: f32, y: f32) -> u32 {
    let (x, y) = (((x - 0.5) * 256.0 + 0.5) as i32 as u32, ((y - 0.5) * 256.0 + 0.5) as i32 as u32);
    let (kx, ky) = (x & 255, y & 255);
    let i = ((y >> 8) as usize * w + (x >> 8) as usize) * 4;
    let pair = |i: usize| { let p = u64::from_le_bytes(data[i..i + 8].try_into().expect("two pixels")); (p as u32, (p >> 32) as u32) };
    let mix = |a: u32, b: u32, k: u32| {
        let even = ((a & EVEN) * (256 - k) + (b & EVEN) * k + 0x0080_0080) >> 8 & EVEN;
        let odd = ((a >> 8 & EVEN) * (256 - k) + (b >> 8 & EVEN) * k + 0x0080_0080) & !EVEN;
        even | odd
    };
    let ((a, b), (c, d)) = (pair(i), pair(i + w * 4));
    mix(mix(a, b, kx), mix(c, d, kx), ky)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color;

    fn plane(space: &Space) -> Plane {
        let p = |x: f32, y: f32| space.place(200.0, 100.0, (100.0, 50.0), [x - 100.0, y - 50.0, 0.0]);
        Plane::new(p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0), 200.0, 100.0, 1.0)
    }

    #[test]
    fn a_flat_plane_changes_nothing() {
        let mut src = Pixmap::new(200, 100).unwrap();
        for (i, v) in src.data_mut().iter_mut().enumerate() { *v = if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 }; }
        let mut out = Pixmap::new(200, 100).unwrap();
        warp(&src, &plane(&Space::default()), &mut out, (0, 0));
        assert!(src.data().iter().zip(out.data()).all(|(a, b)| a.abs_diff(*b) <= 1));
    }

    #[test]
    fn nearer_edges_are_longer() {
        let turned = plane(&Space { tilt: (0.0, 40.0), ..Default::default() });
        let side = |x: f32| turned.at(x, 100.0).unwrap().1 - turned.at(x, 0.0).unwrap().1;
        assert!(side(0.0) > 105.0 && side(200.0) < 95.0, "turned right, the left edge is nearer");
        let leaning = plane(&Space { tilt: (40.0, 0.0), ..Default::default() });
        let row = |y: f32| leaning.at(200.0, y).unwrap().0 - leaning.at(0.0, y).unwrap().0;
        assert!(row(0.0) < 195.0 && row(100.0) > 205.0, "leaning back, the top is farther");
    }

    #[test]
    fn it_never_draws_what_is_edge_on_or_behind() {
        let mut src = Pixmap::new(200, 100).unwrap();
        src.fill(Color::WHITE);
        for space in [Space { tilt: (0.0, 90.0), ..Default::default() }, Space { z: 5000.0, ..Default::default() }] {
            let mut out = Pixmap::new(200, 100).unwrap();
            warp(&src, &plane(&space), &mut out, (0, 0));
            assert!(out.data().iter().filter(|v| **v > 0).count() < 200 * 4 * 3, "{space:?}");
        }
    }
}
