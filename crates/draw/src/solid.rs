//! Solid things in 3D: built-in bodies and models from files, lit like a
//! product in a photo studio and drawn on the processor.

use crate::effects::fast;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::path::Path;
use tiny_skia::Pixmap;

type V = [f32; 3];
fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn sub(a: V, b: V) -> V { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
#[inline(always)]
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
#[inline(always)]
fn times(a: V, k: f32) -> V { [a[0] * k, a[1] * k, a[2] * k] }
#[inline(always)]
fn unit(a: V) -> V { let l = dot(a, a).sqrt(); if l > 1e-12 { times(a, 1.0 / l) } else { [0.0, 0.0, 1.0] } }

/// Triangles with a direction at every corner. Points fit a box of side 1
/// around the origin, with y down and z towards the viewer.
#[derive(Default)]
pub struct Mesh {
    corners: Vec<(V, V)>,
    /// A colour of its own for each triangle, from the model's file.
    colors: Vec<Option<V>>,
    /// Width, height and depth, the longest being 1.
    pub size: V,
    /// Nothing can be seen of its inside.
    closed: bool,
}

/// Enough for a detailed scan; more would take seconds a frame.
const MOST: usize = 1_500_000;

impl Mesh {
    fn face(&mut self, points: [V; 3], normals: [V; 3], color: Option<V>) {
        self.corners.extend(points.into_iter().zip(normals));
        self.colors.push(color);
    }

    /// A flat triangle of a body around the origin, facing away from it.
    fn flat(&mut self, p: [V; 3]) {
        let n = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        let n = if dot(n, add(add(p[0], p[1]), p[2])) < 0.0 { times(n, -1.0) } else { n };
        self.face(p, [n; 3], None);
    }

    /// Two triangles from four corners in order around the edge.
    fn sheet(&mut self, p: [V; 4], n: Option<[V; 4]>) {
        for i in [[0, 1, 2], [0, 2, 3]] {
            let at = i.map(|k| p[k]);
            match n { Some(n) => self.face(at, i.map(|k| n[k]), None), None => self.flat(at) }
        }
    }

    /// Centres the mesh and scales it so its longest side is 1.
    fn settle(mut self) -> Mesh {
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (p, _) in &self.corners { for i in 0..3 { low[i] = low[i].min(p[i]); high[i] = high[i].max(p[i]); } }
        let size = sub(high, low);
        let k = 1.0 / size.iter().copied().fold(1e-9, f32::max);
        let middle = times(add(low, high), 0.5);
        for (p, _) in &mut self.corners { *p = times(sub(*p, middle), k); }
        self.size = times(size, k);
        self
    }

    /// A body made by turning an outline around the upright axis. Points are
    /// (radius, height) with the direction the surface faces there.
    fn turned(outline: &[((f32, f32), (f32, f32))], steps: usize) -> Mesh {
        let mut m = Mesh::default();
        let at = |r: f32, y: f32, s: usize| { let (sin, cos) = (s as f32 / steps as f32 * TAU).sin_cos(); [r * sin, y, r * cos] };
        for pair in outline.windows(2) {
            let ((a, na), (b, nb)) = (pair[0], pair[1]);
            if a == b { continue; }
            for s in 0..steps {
                m.sheet([at(a.0, a.1, s), at(a.0, a.1, s + 1), at(b.0, b.1, s + 1), at(b.0, b.1, s)],
                    Some([at(na.0, na.1, s), at(na.0, na.1, s + 1), at(nb.0, nb.1, s + 1), at(nb.0, nb.1, s)]));
            }
        }
        m
    }

    /// Stands a turned body up, so that its round side faces the viewer.
    fn facing(mut self) -> Mesh {
        for (p, n) in &mut self.corners { for v in [p, n] { *v = [v[0], -v[2], v[1]]; } }
        self
    }

    /// A flat outline given thickness.
    fn thick(outline: &[(f32, f32)], depth: f32) -> Mesh {
        let (mut m, n, d) = (Mesh::default(), outline.len(), depth / 2.0);
        // Which way each side faces; the outline runs clockwise on the screen.
        let sides: Vec<V> = (0..n).map(|i| { let (a, b) = (outline[i], outline[(i + 1) % n]); unit([b.1 - a.1, a.0 - b.0, 0.0]) }).collect();
        for i in 0..n {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            // Neighbours that bend gently share a direction, so curves look smooth.
            let meet = |other: V| if dot(sides[i], other) > 0.8 { unit(add(sides[i], other)) } else { sides[i] };
            let (na, nb) = (meet(sides[(i + n - 1) % n]), meet(sides[(i + 1) % n]));
            m.sheet([[a.0, a.1, d], [b.0, b.1, d], [b.0, b.1, -d], [a.0, a.1, -d]], Some([na, nb, nb, na]));
            for z in [d, -d] { m.face([[0.0, 0.0, z], [a.0, a.1, z], [b.0, b.1, z]], [[0.0, 0.0, z.signum()]; 3], None); }
        }
        m
    }

    pub fn body(name: &str) -> Mesh {
        const FINE: usize = 72;
        let arc = |from: f32, to: f32, steps: usize, r: f32, x: f32, y: f32| (0..=steps).map(move |i| {
            let (s, c) = (from + (to - from) * i as f32 / steps as f32).sin_cos();
            ((x + r * s, y - r * c), (s, -c))
        });
        let corners = |n: usize, r: f32, from: f32| (0..n).map(|i| { let (s, c) = (from + i as f32 / n as f32 * TAU).sin_cos(); (r * s, -r * c) }).collect::<Vec<_>>();
        let mut mesh = match name {
            "sphere" => Mesh::turned(&arc(0.0, PI, FINE / 2, 0.5, 0.0, 0.0).collect::<Vec<_>>(), FINE),
            "capsule" => Mesh::turned(&arc(0.0, PI / 2.0, 18, 0.25, 0.0, -0.25).chain(arc(PI / 2.0, PI, 18, 0.25, 0.0, 0.25)).collect::<Vec<_>>(), FINE),
            // Rounded rims catch the light, which sharp ones cannot.
            "cylinder" | "coin" => {
                let (r, h, e) = if name == "coin" { (0.5, 0.05, 0.015) } else { (0.4, 0.5, 0.03) };
                let mut o = vec![((0.0, -h), (0.0, -1.0))];
                o.extend(arc(0.0, PI / 2.0, 6, e, r - e, e - h).chain(arc(PI / 2.0, PI, 6, e, r - e, h - e)));
                o.push(((0.0, h), (0.0, 1.0)));
                let m = Mesh::turned(&o, FINE);
                if name == "coin" { m.facing() } else { m }
            }
            "cone" => Mesh::turned(&[((0.0, -0.5), (0.9085, -0.4179)), ((0.46, 0.5), (0.9085, -0.4179)), ((0.46, 0.5), (0.0, 1.0)), ((0.0, 0.5), (0.0, 1.0))], FINE),
            "torus" | "ring" => { let r = if name == "ring" { 0.07 } else { 0.16 }; Mesh::turned(&arc(0.0, TAU, 32, r, 0.5 - r, 0.0).collect::<Vec<_>>(), FINE + 24).facing() }
            "pyramid" => {
                let (mut m, b) = (Mesh::default(), [[-0.5, 0.35, 0.5], [0.5, 0.35, 0.5], [0.5, 0.35, -0.5], [-0.5, 0.35, -0.5]]);
                for i in 0..4 { m.flat([b[i], b[(i + 1) % 4], [0.0, -0.4, 0.0]]); }
                m.sheet(b, None);
                m
            }
            "gem" => {
                let (mut m, n) = (Mesh::default(), 8);
                let at = |r: f32, y: f32, i: usize, half: f32| { let (s, c) = ((i as f32 + half) / n as f32 * TAU).sin_cos(); [r * s, y, r * c] };
                for i in 0..n {
                    let (top, next) = (at(0.28, -0.32, i, 0.0), at(0.28, -0.32, i + 1, 0.0));
                    let (a, b) = (at(0.5, -0.12, i, 0.5), at(0.5, -0.12, i + 1, 0.5));
                    m.flat([[0.0, -0.32, 0.0], top, next]);
                    m.flat([top, a, next]);
                    m.flat([next, a, b]);
                    m.flat([a, b, [0.0, 0.42, 0.0]]);
                }
                m
            }
            "octahedron" | "tetrahedron" | "icosahedron" => {
                let g = (1.0 + 5.0f32.sqrt()) / 2.0;
                let points: Vec<V> = match name {
                    "octahedron" => vec![[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]],
                    "tetrahedron" => vec![[1.0, 1.0, 1.0], [1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, 1.0]],
                    _ => [-1.0, 1.0].iter().flat_map(|a| [-g, g].map(move |b| [[0.0, *a, b], [*a, b, 0.0], [b, 0.0, *a]])).flatten().collect(),
                };
                // Faces are the triples whose points are all neighbours.
                let gap = |a: V, b: V| dot(sub(a, b), sub(a, b));
                let near = points.iter().skip(1).map(|p| gap(points[0], *p)).fold(f32::MAX, f32::min) * 1.01;
                let mut m = Mesh::default();
                for (i, a) in points.iter().enumerate() { for (j, b) in points.iter().enumerate().skip(i + 1) { for c in &points[j + 1..] {
                    if gap(*a, *b) < near && gap(*b, *c) < near && gap(*a, *c) < near { m.flat([*a, *b, *c]); }
                } } }
                m
            }
            "star" => Mesh::thick(&(0..10).map(|i| { let (s, c) = (i as f32 / 10.0 * TAU).sin_cos(); let r = if i % 2 == 0 { 0.5 } else { 0.22 }; (r * s, -r * c) }).collect::<Vec<_>>(), 0.18),
            "heart" => Mesh::thick(&(0..64).map(|i| {
                let (s, c) = (i as f32 / 64.0 * TAU).sin_cos();
                let up = 13.0 * c - 5.0 * (2.0 * c * c - 1.0) - 2.0 * (4.0 * c * c * c - 3.0 * c) - (8.0 * c.powi(4) - 8.0 * c * c + 1.0);
                (s * s * s * 0.5, -up / 32.0)
            }).collect::<Vec<_>>(), 0.24),
            "hexagon" => Mesh::thick(&corners(6, 0.5, 0.0), 0.3),
            _ => {
                // A box whose edges are rounded a little.
                let (mut m, r, steps) = (Mesh::default(), 0.035f32, 5usize);
                let spots: Vec<(f32, f32)> = (0..=steps).map(|i| { let a = (1.0 - i as f32 / steps as f32) * PI / 4.0; (-0.5 + r - r * a.sin(), -a.tan()) })
                    .chain((0..=steps).map(|i| { let a = i as f32 / steps as f32 * PI / 4.0; (0.5 - r + r * a.sin(), a.tan()) })).collect();
                for side in 0..6 {
                    let turn = |v: V| match side { 0 => v, 1 => [-v[0], v[1], -v[2]], 2 => [v[2], v[1], -v[0]], 3 => [-v[2], v[1], v[0]], 4 => [v[0], -v[2], v[1]], _ => [v[0], v[2], -v[1]] };
                    let at = |a: (f32, f32), b: (f32, f32)| {
                        let n = unit([a.1, b.1, 1.0]);
                        let inner = [a.0.clamp(r - 0.5, 0.5 - r), b.0.clamp(r - 0.5, 0.5 - r), 0.5 - r];
                        (turn(add(inner, times(n, r))), turn(n))
                    };
                    for a in spots.windows(2) { for b in spots.windows(2) {
                        let four = [at(a[0], b[0]), at(a[1], b[0]), at(a[1], b[1]), at(a[0], b[1])];
                        m.sheet(four.map(|c| c.0), Some(four.map(|c| c.1)));
                    } }
                }
                m
            }
        }.settle();
        mesh.closed = true;
        mesh
    }

    /// Reads an .obj file with the colours of its .mtl, or an .stl file.
    pub fn load(path: &Path) -> Result<Mesh, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let data = std::fs::read(path).map_err(|e| format!("cannot open {name}: {e}"))?;
        let made = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
            "obj" => obj(&String::from_utf8_lossy(&data), path.parent().unwrap_or(Path::new("."))),
            "stl" => stl(&data),
            _ => return Err(format!("{name} is not a model; use an .obj or .stl file")),
        }.map_err(|e| format!("{name}: {e}"))?;
        if made.colors.is_empty() { return Err(format!("{name} has no surfaces")); }
        Ok(made.settle())
    }
}

/// Files have y up; the screen has it down.
fn upright(v: V) -> V { [v[0], -v[1], v[2]] }

/// Which way a triangle from a file faces. Its corners run anticlockwise seen
/// from outside, and turning the y axis over reverses that.
fn outward(p: [V; 3]) -> V { unit(cross(sub(p[2], p[0]), sub(p[1], p[0]))) }

fn obj(text: &str, folder: &Path) -> Result<Mesh, String> {
    let (mut points, mut normals, mut m): (Vec<V>, Vec<V>, _) = (Vec::new(), Vec::new(), Mesh::default());
    let (mut colors, mut color): (HashMap<String, V>, _) = (HashMap::new(), None);
    let mut bare = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace();
        let three = |words: std::str::SplitWhitespace| -> Result<V, String> {
            let v: Vec<f32> = words.take(3).filter_map(|w| w.parse().ok()).filter(|v: &f32| v.is_finite()).collect();
            v.try_into().map_err(|_| format!("line {} does not have three numbers", n + 1))
        };
        match words.next() {
            Some("v") => points.push(upright(three(words)?)),
            Some("vn") => normals.push(upright(three(words)?)),
            Some("mtllib") => {
                let file = line.trim_start()[6..].trim();
                // Only a plain name beside the model is read.
                let plain = Path::new(file).file_name().is_some_and(|f| f == file);
                if let Some(t) = plain.then(|| std::fs::read_to_string(folder.join(file)).ok()).flatten() {
                    let mut name = String::new();
                    for l in t.lines().map(str::trim) {
                        if let Some(own) = l.strip_prefix("newmtl ") { name = own.trim().into(); }
                        if let Some(Ok(c)) = l.strip_prefix("Kd ").map(|c| three(c.split_whitespace())) { colors.insert(name.clone(), c); }
                    }
                }
            }
            Some("usemtl") => color = colors.get(line.trim_start()[6..].trim()).copied(),
            Some("f") => {
                let find = |word: Option<&str>, len: usize| -> Option<Result<usize, String>> {
                    let i: i64 = word.filter(|w| !w.is_empty())?.parse().ok()?;
                    let at = if i < 0 { len as i64 + i } else { i - 1 };
                    Some(if (0..len as i64).contains(&at) { Ok(at as usize) } else { Err(format!("line {} uses a point that is not there", n + 1)) })
                };
                let ring = words.map(|w| {
                    let mut parts = w.split('/');
                    let p = find(parts.next(), points.len()).ok_or_else(|| format!("line {} is damaged", n + 1))??;
                    let at = find(parts.nth(1), normals.len()).transpose()?;
                    Ok((p, at))
                }).collect::<Result<Vec<_>, String>>()?;
                for i in 1..ring.len().saturating_sub(1) {
                    let t = [ring[0], ring[i], ring[i + 1]];
                    let own = t.iter().map(|c| c.1.map(|n| unit(normals[n]))).collect::<Option<Vec<_>>>();
                    if own.is_none() { bare.push((m.colors.len(), t.map(|c| c.0))); }
                    let at = t.map(|c| points[c.0]);
                    m.face(at, own.map_or([outward(at); 3], |v| [v[0], v[1], v[2]]), color);
                }
                if m.colors.len() > MOST { return Err(format!("it has more than {MOST} triangles; simplify it first")); }
            }
            _ => {}
        }
    }
    // Without directions of its own, a surface is smooth where it bends gently.
    let mut around: HashMap<usize, Vec<V>> = HashMap::new();
    for (face, at) in &bare { for p in at { around.entry(*p).or_default().push(m.corners[face * 3].1); } }
    for (face, at) in &bare {
        let flat = m.corners[face * 3].1;
        for (k, p) in at.iter().enumerate() {
            let sum = around[p].iter().filter(|n| dot(**n, flat) > 0.75).fold([0.0; 3], |s, n| add(s, *n));
            m.corners[face * 3 + k].1 = unit(sum);
        }
    }
    Ok(m)
}

fn stl(data: &[u8]) -> Result<Mesh, String> {
    let mut m = Mesh::default();
    // STL models usually stand with z up and face away along y.
    let stand = |v: V| [v[0], -v[2], -v[1]];
    let mut lay = |p: [V; 3]| { let p = p.map(stand); m.face(p, [outward(p); 3], None); };
    let count = data.get(80..84).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if count > 0 && data.len() == 84 + count * 50 {
        if count > MOST { return Err(format!("it has more than {MOST} triangles; simplify it first")); }
        for t in data[84..].chunks_exact(50) {
            let v = |n: usize| std::array::from_fn(|i| { let b = &t[12 + n * 12 + i * 4..]; f32::from_le_bytes([b[0], b[1], b[2], b[3]]) });
            let p = [v(0), v(1), v(2)];
            if p.iter().flatten().any(|v: &f32| !v.is_finite()) { return Err("it has points that are not numbers".into()); }
            lay(p);
        }
        return Ok(m);
    }
    let text = String::from_utf8_lossy(data);
    let numbers: Vec<f32> = text.lines().filter_map(|l| l.trim().strip_prefix("vertex")).flat_map(|l| l.split_whitespace().filter_map(|v| v.parse().ok())).filter(|v: &f32| v.is_finite()).collect();
    if numbers.len() / 9 > MOST { return Err(format!("it has more than {MOST} triangles; simplify it first")); }
    for t in numbers.chunks_exact(9) { lay([[t[0], t[1], t[2]], [t[3], t[4], t[5]], [t[6], t[7], t[8]]]); }
    Ok(m)
}

/// How a surface answers light.
#[derive(Clone, Copy)]
struct Surface { diffuse: f32, mirror: f32, tinted: bool, gloss: f32, sheen: f32, clear: f32, glow: f32 }

fn surface(name: &str) -> Surface {
    let s = Surface { diffuse: 1.0, mirror: 0.0, tinted: false, gloss: 0.0, sheen: 0.0, clear: 0.0, glow: 0.0 };
    match name {
        "matte" => s,
        "clay" => Surface { sheen: 0.35, ..s },
        "satin" => Surface { mirror: 0.12, gloss: 0.3, ..s },
        "metal" => Surface { diffuse: 0.18, mirror: 0.95, tinted: true, gloss: 0.55, ..s },
        "chrome" => Surface { diffuse: 0.0, mirror: 1.0, tinted: true, gloss: 1.0, ..s },
        "glass" => Surface { diffuse: 0.25, mirror: 0.35, gloss: 1.0, clear: 0.8, ..s },
        "neon" => Surface { diffuse: 0.1, glow: 0.95, sheen: 0.6, ..s },
        // Plastic: colour below a clear, shiny skin.
        _ => Surface { mirror: 0.18, gloss: 0.85, ..s },
    }
}

/// The studio, seen in one direction: a bright softbox above on the left, a
/// long strip on the right, a pale floor and a dark room. `gloss` sharpens it.
/// Gives the light of the room, which has a colour, and of the lamps.
#[inline(always)]
fn studio(d: V, gloss: f32) -> (f32, f32) {
    let soft = 1.02 - gloss;
    let step = |v: f32, edge: f32| ((v - edge) / soft + 0.5).clamp(0.0, 1.0);
    let sky = 0.18 + 0.34 * (0.5 - d[1] * 0.5);
    let floor = 0.22 * step(d[1], 0.35);
    let window = step(dot(d, [-0.48, -0.66, 0.58]), 0.80) * 1.35;
    let strip = step(d[0], 0.62) * step(0.86 - d[0], 0.0) * step(0.55 - d[1].abs(), 0.0) * step(d[2], 0.0) * 0.75;
    (sky + floor, window + strip)
}

/// A corner on the screen: where, how deep, and its direction in the room.
#[derive(Clone, Copy)]
struct Seen { x: f32, y: f32, w: f32, n: V }

/// `room` is the colour of the surroundings, which shiny things reflect.
pub struct Look<'a> { pub color: V, pub material: &'a str, pub room: V }

/// Samples to a pixel, along each side.
const FINE: usize = 2;

/// A triangle on the screen, ready to give its direction at any point.
struct Face { corners: [Seen; 3], b: (f32, f32), c: (f32, f32), color: V }

impl Face {
    /// Nothing if the triangle is seen exactly edge on.
    fn new([a, b, c]: [Seen; 3], color: V) -> Option<Face> {
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.abs() < 1e-6 || !area.is_finite() { return None; }
        let k = 1.0 / area;
        Some(Face { b: ((c.y - a.y) * k, (a.x - c.x) * k), c: ((a.y - b.y) * k, (b.x - a.x) * k), corners: [a, b, c], color })
    }

    /// How much each corner counts at a point; one is negative outside.
    #[inline(always)]
    fn shares(&self, x: f32, y: f32) -> [f32; 3] {
        let (x, y) = (x - self.corners[0].x, y - self.corners[0].y);
        let (b, c) = (x * self.b.0 + y * self.b.1, x * self.c.0 + y * self.c.1);
        [1.0 - b - c, b, c]
    }

    #[inline(always)]
    fn direction(&self, x: f32, y: f32) -> V {
        let (k, c) = (self.shares(x, y), &self.corners);
        let k = [k[0] * c[0].w, k[1] * c[1].w, k[2] * c[2].w];
        unit([0, 1, 2].map(|i| k[0] * c[0].n[i] + k[1] * c[1].n[i] + k[2] * c[2].n[i]))
    }

    /// Marks the samples where this triangle is the nearest so far.
    fn mark(&self, name: u32, w: usize, h: usize, near: &mut [(f32, u32)]) {
        let [a, b, c] = self.corners;
        let (left, right) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
        let (top, low) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
        if right < 0.0 || low < 0.0 || left > w as f32 || top > h as f32 { return; }
        let (x0, x1) = ((left - 0.5).ceil().max(0.0) as usize, (right + 0.5).floor().clamp(0.0, w as f32) as usize);
        let (y0, y1) = ((top - 0.5).ceil().max(0.0) as usize, (low + 0.5).floor().clamp(0.0, h as f32) as usize);
        if x0 >= x1 { return; }
        for y in y0..y1 {
            for (x, spot) in (x0..x1).zip(&mut near[y * w + x0..y * w + x1]) {
                let k = self.shares(x as f32 + 0.5, y as f32 + 0.5);
                if k[0] < 0.0 || k[1] < 0.0 || k[2] < 0.0 { continue; }
                let depth = k[0] * a.w + k[1] * b.w + k[2] * c.w;
                if depth > spot.0 { *spot = (depth, name); }
            }
        }
    }
}

/// Draws the mesh into `out`, whose corner is at `from` on the screen. `place`
/// turns a point of the mesh into the scene, in project pixels around the
/// middle of the screen; `focal` is the distance from the eye to the screen.
#[allow(clippy::too_many_arguments)]
pub fn draw(mesh: &Mesh, look: &Look, place: &dyn Fn(V) -> V, focal: f32, middle: (f32, f32), zoom: f32, from: (i32, i32), out: &mut Pixmap) {
    let (w, h) = (out.width() as usize * FINE, out.height() as usize * FINE);
    let k = zoom * FINE as f32;
    let (ox, oy) = (from.0 as f32 * FINE as f32, from.1 as f32 * FINE as f32);
    // `place` only turns, scales and moves, so four points say all it does.
    let origin = place([0.0; 3]);
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| sub(place(a), origin));
    let turn = |v: V| add(add(times(axes[0], v[0]), times(axes[1], v[1])), times(axes[2], v[2]));
    let see = |(p, n): &(V, V)| {
        let v = add(turn(*p), origin);
        let near = 1.0 - v[2] / focal;
        (near > 0.05).then(|| Seen { x: (v[0] / near + middle.0) * k - ox, y: (v[1] / near + middle.1) * k - oy, w: 1.0 / near, n: unit(turn(*n)) })
    };
    let s = surface(look.material);
    let eye = [middle.0 * k - ox, middle.1 * k - oy, focal * k];
    // Glass shows its far wall through the near one.
    let layers: &[bool] = if s.clear > 0.0 { &[true, false] } else { &[false] };
    let mut near = vec![(0f32, 0u32); w * h];
    for &back in layers {
        near.fill((0.0, 0));
        let mut faces = Vec::with_capacity(mesh.colors.len());
        for (corners, own) in mesh.corners.chunks_exact(3).zip(&mesh.colors) {
            let [Some(a), Some(b), Some(c)] = [see(&corners[0]), see(&corners[1]), see(&corners[2])] else { continue };
            // From the middle of the triangle to the eye, against where it faces.
            let to_eye = [eye[0] - (a.x + b.x + c.x) / 3.0, eye[1] - (a.y + b.y + c.y) / 3.0, eye[2]];
            let facing = dot(add(add(a.n, b.n), c.n), unit(to_eye));
            // On a round body the corners at the outline may face away a little.
            let hidden = if s.clear > 0.0 { (facing < 0.0) != back } else { mesh.closed && facing < -0.5 };
            if hidden { continue; }
            if let Some(f) = Face::new([a, b, c], own.unwrap_or(look.color)) { faces.push(f); }
        }
        fast(#[inline(always)] || for (n, f) in faces.iter().enumerate() { f.mark(n as u32 + 1, w, h, &mut near); });
        fast(#[inline(always)] || light(&faces, &near, w, look.room, &s, eye, back, out));
    }
}

/// Lights what `near` says is visible. A pixel inside one smooth surface is
/// lit once; where surfaces meet, every sample is.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn light(faces: &[Face], near: &[(f32, u32)], w: usize, room: V, s: &Surface, eye: V, back: bool, out: &mut Pixmap) {
    const ALL: usize = FINE * FINE;
    let row = out.width() as usize;
    for (y, line) in out.data_mut().chunks_exact_mut(row * 4).enumerate() {
        for (x, px) in line.chunks_exact_mut(4).enumerate() {
            let at = |i: usize| near[(y * FINE + i / FINE) * w + x * FINE + i % FINE].1 as usize;
            let names = [at(0), at(1), at(2), at(3)];
            if names == [0; ALL] { continue; }
            let point = |i: usize| ((x * FINE + i % FINE) as f32 + 0.5, (y * FINE + i / FINE) as f32 + 0.5);
            let shaded = |n: V, (px, py): (f32, f32), color: V| {
                let v = unit([eye[0] - px, eye[1] - py, eye[2]]);
                shade(if dot(n, v) < 0.0 { times(n, -1.0) } else { n }, v, color, room, s)
            };
            let mut sum = [0f32; 4];
            let whole = names.iter().all(|n| *n > 0).then(|| {
                let n: [V; ALL] = std::array::from_fn(|i| { let p = point(i); faces[names[i] - 1].direction(p.0, p.1) });
                let one = n[1..].iter().all(|v| dot(*v, n[0]) > 0.985) && names[1..].iter().all(|m| faces[m - 1].color == faces[names[0] - 1].color);
                one.then(|| unit(add(add(n[0], n[1]), add(n[2], n[3]))))
            }).flatten();
            if let Some(n) = whole {
                let p = point(0);
                sum = shaded(n, (p.0 + 0.5, p.1 + 0.5), faces[names[0] - 1].color);
            } else {
                for (i, name) in names.iter().enumerate().filter(|(_, n)| **n > 0) {
                    let (p, f) = (point(i), &faces[name - 1]);
                    let c = shaded(f.direction(p.0, p.1), p, f.color);
                    for k in 0..4 { sum[k] += c[k] / ALL as f32; }
                }
            }
            // The near wall of glass goes over the far one.
            if s.clear > 0.0 && !back { let keep = (1.0 - sum[3]) / 255.0; for k in 0..4 { sum[k] += px[k] as f32 * keep; } }
            let a = (sum[3] * 255.0 + 0.5).min(255.0);
            for k in 0..3 { px[k] = (sum[k] * 255.0 + 0.5).min(a) as u8; }
            px[3] = a as u8;
        }
    }
}

#[inline(always)]
fn shade(n: V, v: V, color: V, tint: V, s: &Surface) -> [f32; 4] {
    let facing = dot(n, v).clamp(0.0, 1.0);
    let edge = 1.0 - facing;
    let edge = edge * edge * edge * edge * edge;
    let key = dot(n, [-0.48, -0.66, 0.58]).max(0.0);
    let fill = dot(n, [0.82, 0.10, 0.56]).max(0.0);
    // Light from the room itself: more from above than from the floor.
    let room = 0.30 - n[1] * 0.12;
    let light = (key * 0.88 + fill * 0.22 + room) * s.diffuse + s.glow;
    let away = 2.0 * dot(n, v);
    let r = [away * n[0] - v[0], away * n[1] - v[1], away * n[2] - v[2]];
    let (dim, lamps) = if s.gloss > 0.0 { studio(r, s.gloss) } else { (0.0, 0.0) };
    let share = s.mirror + (1.0 - s.mirror) * edge * s.gloss;
    let mirror = share * (dim + lamps);
    let rim = s.sheen * (1.0 - facing) * (1.0 - facing);
    let alpha = if s.clear > 0.0 { (1.0 - s.clear + mirror * 0.8 + edge).min(1.0) } else { 1.0 };
    let mut out = [0.0, 0.0, 0.0, alpha];
    for i in 0..3 {
        let mirror = share * (dim * (0.35 + 1.3 * tint[i]) + lamps);
        // Metal deepens in colour where it reflects the dark of the room.
        let deep = color[i] * (1.0 - 0.55 * (1.0 - mirror).max(0.0) * (1.0 - color[i]));
        let shine = if s.tinted { mirror * (deep + (1.0 - deep) * edge) } else { mirror };
        out[i] = color[i] * light * (if s.clear > 0.0 { 0.5 } else { 1.0 }) + shine + rim * (0.4 + 0.6 * color[i]);
    }
    // Too bright rolls off towards white, all channels together, so that the
    // colour does not shift on the way.
    let most = out[0].max(out[1]).max(out[2]);
    if most > 0.8 {
        let held = 0.8 + 0.2 * (1.0 - 1.0 / (1.0 + (most - 0.8) * 4.0));
        let (k, white) = (held / most, (most - held) * 0.35);
        for v in &mut out[..3] { *v = *v * k + white; }
    }
    for v in &mut out[..3] { *v = v.min(alpha); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcx_core::project::{BODIES, MATERIALS};

    fn picture(mesh: &Mesh, material: &str) -> Pixmap {
        let mut out = Pixmap::new(120, 120).unwrap();
        draw(mesh, &Look { color: [0.9, 0.3, 0.1], material, room: [0.5; 3] }, &|p| times(p, 100.0), 400.0, (60.0, 60.0), 1.0, (0, 0), &mut out);
        out
    }

    #[test]
    fn every_body_is_closed_centred_and_visible() {
        for name in BODIES {
            let m = Mesh::body(name);
            assert_eq!(m.corners.len(), m.colors.len() * 3);
            assert!((m.size.iter().copied().fold(0.0, f32::max) - 1.0).abs() < 1e-4, "{name}");
            assert!(m.corners.iter().all(|(p, n)| p.iter().all(|v| v.abs() <= 0.5001) && (dot(*n, *n) - 1.0).abs() < 1e-2), "{name}");
            let p = picture(&m, "plastic");
            let solid = p.data().chunks_exact(4).filter(|p| p[3] == 255).count();
            assert!(solid > 1200, "{name} covers {solid} pixels");
            assert_eq!(p.pixel(1, 1).unwrap().alpha(), 0, "{name}");
        }
    }

    #[test]
    fn the_light_comes_from_the_upper_left() {
        let p = picture(&Mesh::body("sphere"), "matte");
        let bright = |x: u32, y: u32| p.pixel(x, y).unwrap().red();
        assert!(bright(42, 38) > bright(78, 82) + 40, "{} {}", bright(42, 38), bright(78, 82));
        for m in MATERIALS { assert!(picture(&Mesh::body("sphere"), m).pixel(60, 60).unwrap().alpha() > 40, "{m}"); }
        assert!(picture(&Mesh::body("sphere"), "glass").pixel(60, 60).unwrap().alpha() < 200);
    }

    #[test]
    fn models_load_from_files() {
        let dir = std::env::temp_dir().join(format!("arcx-solid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mtl"), "newmtl red\nKd 1 0 0\n").unwrap();
        let cube = "mtllib a.mtl\nv 0 0 0\nv 2 0 0\nv 2 1 0\nv 0 1 0\nv 0 0 -1\nv 2 0 -1\nv 2 1 -1\nv 0 1 -1\nusemtl red\nf 1 2 3 4\nf 6 5 8 7\nf 5 1 4 8\nf 2 6 7 3\nf 4 3 7 8\nf -4 -3 2 1\n";
        std::fs::write(dir.join("a.obj"), cube).unwrap();
        let m = Mesh::load(&dir.join("a.obj")).unwrap();
        assert_eq!((m.colors.len(), m.colors[0], m.size), (12, Some([1.0, 0.0, 0.0]), [1.0, 0.5, 0.5]));
        let front = picture(&m, "matte");
        let p = front.pixel(60, 60).unwrap();
        assert!(p.red() > 120 && p.green() < 60, "{p:?}");
        std::fs::write(dir.join("a.stl"), "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 0 1\nendloop\nendfacet\nendsolid").unwrap();
        assert_eq!(Mesh::load(&dir.join("a.stl")).unwrap().colors.len(), 1);
        for (name, text) in [("b.obj", "v 0 0 0\nf 1 2 3"), ("c.obj", ""), ("d.obj", "v 0 0\n"), ("e.txt", "x"), ("f.stl", "nothing")] {
            std::fs::write(dir.join(name), text).unwrap();
            assert!(Mesh::load(&dir.join(name)).is_err(), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
