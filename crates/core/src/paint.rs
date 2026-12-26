//! Colours and gradients as they are written in a project file.

use tiny_skia::{Color, GradientStop, LinearGradient, Point, RadialGradient, Shader, SpreadMode, Transform};

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Solid(Color),
    /// CSS angle: 0 points up, 90 points right.
    Linear(f32, Vec<Color>),
    Radial(Vec<Color>),
}

const NAMED: &[(&str, u32)] = &[
    ("black", 0x000000), ("white", 0xffffff), ("red", 0xff0000), ("green", 0x008000),
    ("lime", 0x00ff00), ("blue", 0x0000ff), ("yellow", 0xffff00), ("cyan", 0x00ffff),
    ("magenta", 0xff00ff), ("orange", 0xffa500), ("pink", 0xffc0cb), ("purple", 0x800080),
    ("gray", 0x808080), ("grey", 0x808080), ("silver", 0xc0c0c0), ("navy", 0x000080),
    ("teal", 0x008080), ("maroon", 0x800000), ("olive", 0x808000), ("gold", 0xffd700),
    ("coral", 0xff7f50), ("tomato", 0xff6347), ("crimson", 0xdc143c), ("beige", 0xf5f5dc),
    ("ivory", 0xfffff0), ("brown", 0xa52a2a), ("indigo", 0x4b0082), ("violet", 0xee82ee),
];

/// `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, a colour name, or `transparent`.
pub fn color(s: &str) -> Option<Color> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.is_ascii() { return None; }
        let wide: String = if hex.len() <= 4 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
        let full = match wide.len() { 6 => wide + "ff", 8 => wide, _ => return None };
        let v = u32::from_str_radix(&full, 16).ok()?;
        let [r, g, b, a] = v.to_be_bytes();
        return Some(Color::from_rgba8(r, g, b, a));
    }
    let name = s.to_ascii_lowercase();
    if name == "transparent" { return Some(Color::TRANSPARENT); }
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, v)| {
        let [_, r, g, b] = v.to_be_bytes();
        Color::from_rgba8(r, g, b, 255)
    })
}

pub fn parse(s: &str) -> Option<Fill> {
    let s = s.trim();
    let args = |name: &str| s.strip_prefix(name)?.trim_start().strip_prefix('(')?.strip_suffix(')');
    let colors = |parts: &mut dyn Iterator<Item = &str>| -> Option<Vec<Color>> {
        parts.map(color).collect::<Option<Vec<_>>>().filter(|c| c.len() >= 2)
    };
    if let Some(inner) = args("linear") {
        let mut parts = inner.split(',');
        let angle = parts.next()?.trim().trim_end_matches("deg").parse::<f32>().ok().filter(|a| a.is_finite())?;
        return Some(Fill::Linear(angle, colors(&mut parts)?));
    }
    if let Some(inner) = args("radial") { return Some(Fill::Radial(colors(&mut inner.split(','))?)); }
    color(s).map(Fill::Solid)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow { pub dx: f32, pub dy: f32, pub blur: f32, pub color: Color }

/// `"dx dy blur color"`, in project pixels.
pub fn shadow(s: &str) -> Option<Shadow> {
    let mut parts = s.splitn(4, char::is_whitespace);
    let mut next = || parts.next()?.trim_end_matches("px").parse::<f32>().ok().filter(|v| v.is_finite());
    let (dx, dy, blur) = (next()?, next()?, next()?);
    Some(Shadow { dx, dy, blur: blur.clamp(0.0, 400.0), color: color(parts.next()?)? })
}

impl Fill {
    /// A shader covering the box `x, y, w, h`.
    pub fn shader(&self, x: f32, y: f32, w: f32, h: f32) -> Shader<'static> {
        let stops = |colors: &[Color]| -> Vec<GradientStop> {
            let last = (colors.len() - 1) as f32;
            colors.iter().enumerate().map(|(i, c)| GradientStop::new(i as f32 / last, *c)).collect()
        };
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        match self {
            Fill::Solid(c) => Shader::SolidColor(*c),
            Fill::Linear(angle, colors) => {
                let (sin, cos) = angle.to_radians().sin_cos();
                let half = (w * sin.abs() + h * cos.abs()) / 2.0;
                LinearGradient::new(
                    Point::from_xy(cx - sin * half, cy + cos * half),
                    Point::from_xy(cx + sin * half, cy - cos * half),
                    stops(colors), SpreadMode::Pad, Transform::identity(),
                ).unwrap_or(Shader::SolidColor(colors[0]))
            }
            Fill::Radial(colors) => {
                let center = Point::from_xy(cx, cy);
                RadialGradient::new(center, 0.0, center, w.hypot(h) / 2.0, stops(colors), SpreadMode::Pad, Transform::identity())
                    .unwrap_or(Shader::SolidColor(colors[0]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_way_of_writing_a_colour() {
        let red = Color::from_rgba8(255, 0, 0, 255);
        for s in ["#f00", "#ff0000", "#ff0000ff", "red", " RED "] { assert_eq!(color(s), Some(red), "{s}"); }
        assert_eq!(color("#ff000080").unwrap().to_color_u8().alpha(), 128);
        for s in ["", "#", "#12", "#ggg", "#éé", "reddish", "#1234567"] { assert_eq!(color(s), None, "{s}"); }
    }

    #[test]
    fn reads_gradients() {
        assert!(matches!(parse("linear(90, #000, #fff)"), Some(Fill::Linear(a, c)) if a == 90.0 && c.len() == 2));
        assert!(matches!(parse("radial(red, blue, #fff)"), Some(Fill::Radial(c)) if c.len() == 3));
        for s in ["linear(90, #000)", "linear(#000, #fff)", "radial()", "linear(90, #000, nope)"] {
            assert_eq!(parse(s), None, "{s}");
        }
    }
}
