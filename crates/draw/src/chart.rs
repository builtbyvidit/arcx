//! Charts that build themselves in. Labels sit next to what they describe, so
//! there is no legend to decode and no grid to look past.

use crate::text::{Area, Block, Side};
use crate::{draw_text, fill_box, Content, Engine, Ink, Look};
use arcx_core::anim::ease;
use arcx_core::paint::{self, Fill};
use arcx_core::project::Clip;
use tiny_skia::{Color, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Shader, Stroke, Transform};

/// Used for the slices of a donut when the data brings no colours.
const SERIES: &[&str] = &["#F2B23E", "#4FA3A5", "#D9694A", "#8C7AA9", "#7FA650", "#C8C2B4"];

fn number(v: f64) -> String {
    let digits = if v.fract().abs() < 1e-9 || v.abs() >= 1000.0 { 0 } else if v.abs() >= 10.0 { 1 } else { 2 };
    let s = format!("{:.*}", digits, v.abs());
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    let (whole, rest) = s.split_once('.').map_or((s.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    let mut out = String::new();
    for (i, d) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 { out.push(','); }
        out.push(d);
    }
    format!("{}{out}{rest}", if v < 0.0 { "-" } else { "" })
}

impl Engine {
    pub(crate) fn paint_chart(&self, c: &Clip, t: f64, content: &Content, ts: Transform, out: &mut Pixmap) {
        let data = c.data.as_deref().unwrap_or(&[]);
        if data.is_empty() { return; }
        let (w, h) = (content.w, content.h);
        let ink = c.fill.as_deref().and_then(paint::color).unwrap_or(Color::WHITE);
        let accent = c.highlight.as_deref().unwrap_or(SERIES[0]);
        let size = c.size.unwrap_or(h.min(w) * 0.062);
        let n = data.len();
        // Each mark starts a little after the one before it.
        let grown = |i: usize| ease("outQuart", (t as f32 - 0.7 * i as f32 / n as f32) / 0.8);
        let fill = |i: usize, own_series: bool| {
            let s = data[i].color.as_deref().unwrap_or(if own_series { SERIES[i % SERIES.len()] } else { accent });
            paint::parse(s).unwrap_or(Fill::Solid(ink))
        };
        let label = |out: &mut Pixmap, text: String, x: f32, y: f32, side: Side, weight: u16, alpha: f32| -> f32 {
            let mut span = self.span(c, text, size, 0);
            span.weight = c.weight.unwrap_or(weight);
            let l = self.layout(&Block { spans: vec![span], width: None, align: Side::Left, line_height: 1.0 });
            let dx = match side { Side::Left => 0.0, Side::Center => l.width / 2.0, Side::Right => l.width };
            let look = |_: usize| Look { alpha, ..Default::default() };
            draw_text(out, &l, &Ink { fill: Fill::Solid(ink), stroke: None }, ts.pre_translate(x - dx, y - l.height / 2.0), &look, None);
            l.width
        };
        let measure = |text: &str| self.layout(&Block { spans: vec![self.span(c, text.into(), size, 0)], width: None, align: Side::Left, line_height: 1.0 }).width;
        let top = data.iter().map(|d| d.value).fold(0.0, f64::max).max(1e-12);

        match c.chart.as_deref().unwrap_or("column") {
            "bar" => {
                let names = data.iter().map(|d| measure(&d.label)).fold(0.0, f32::max).min(w * 0.4);
                let values = data.iter().map(|d| measure(&number(d.value))).fold(0.0, f32::max);
                let (row, gap) = (h / n as f32, size * 0.6);
                let room = (w - names - values - gap * 2.0).max(1.0);
                for (i, d) in data.iter().enumerate() {
                    let (k, y) = (grown(i), row * (i as f32 + 0.5));
                    let thick = (row * 0.56).min(size * 1.9);
                    label(out, d.label.clone(), names, y, Side::Right, 500, k.min(1.0));
                    let len = room * (d.value.max(0.0) / top) as f32 * k;
                    if len > 0.0 { fill_box(out, Area { x: names + gap, y: y - thick / 2.0, w: len, h: thick }, thick * 0.1, &fill(i, false), ts); }
                    label(out, number(d.value * k as f64), names + gap * 1.6 + len, y, Side::Left, 700, k.min(1.0));
                }
            }
            "line" => {
                let low = data.iter().map(|d| d.value).fold(f64::INFINITY, f64::min).min(top);
                let base = if low >= 0.0 && low < top * 0.5 { 0.0 } else { low - (top - low) * 0.15 };
                let (plot_top, plot_h) = (size * 1.8, h - size * 3.6);
                let inset = data.iter().map(|d| measure(&d.label)).fold(0.0, f32::max) / 2.0;
                let step = (w - inset * 2.0) / (n - 1).max(1) as f32;
                let at = |i: usize| (inset + step * i as f32, plot_top + plot_h * (1.0 - ((data[i].value - base) / (top - base).max(1e-12)) as f32));
                let travel = ease("inOut", t as f32 / 1.4) * (n - 1) as f32;
                let mut b = PathBuilder::new();
                let first = at(0);
                b.move_to(first.0, first.1);
                let mut tip = first;
                for i in 1..n {
                    let part = (travel - (i - 1) as f32).clamp(0.0, 1.0);
                    if part <= 0.0 { break; }
                    let (a, z) = (at(i - 1), at(i));
                    tip = (a.0 + (z.0 - a.0) * part, a.1 + (z.1 - a.1) * part);
                    b.line_to(tip.0, tip.1);
                }
                let color = paint::color(accent).unwrap_or(ink);
                let paint = Paint { shader: Shader::SolidColor(color), anti_alias: true, ..Default::default() };
                if let Some(path) = b.finish() {
                    let stroke = Stroke { width: size * 0.16, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                    out.stroke_path(&path, &paint, &stroke, ts, None);
                }
                if let Some(dot) = PathBuilder::from_circle(tip.0, tip.1, size * 0.24) { out.fill_path(&dot, &paint, Default::default(), ts, None); }
                // Label what matters: every date if they fit, and the first, last and highest values.
                let every = ((inset * 2.0 + size) / step.max(1.0)).ceil().max(1.0) as usize;
                let peak = (0..n).max_by(|a, b| data[*a].value.total_cmp(&data[*b].value)).unwrap_or(0);
                for i in 0..n {
                    let shown = ((travel - i as f32) * 2.0 + 1.0).clamp(0.0, 1.0);
                    if i % every == 0 { label(out, data[i].label.clone(), at(i).0, h - size * 0.7, Side::Center, 500, shown * 0.75); }
                    if i == 0 || i == n - 1 || i == peak { label(out, number(data[i].value), at(i).0, at(i).1 - size * 0.95, Side::Center, 700, shown); }
                }
            }
            "donut" => {
                let total: f64 = data.iter().map(|d| d.value.max(0.0)).sum::<f64>().max(1e-12);
                let r = (h / 2.0).min(w * 0.3) - size * 0.2;
                let (cx, cy, thick) = (r + size * 0.2, h / 2.0, r * 0.36);
                let sweep = ease("inOut", t as f32 / 1.2) as f64;
                let mut from = 0.0f64;
                for (i, d) in data.iter().enumerate() {
                    let share = d.value.max(0.0) / total;
                    let to = (from + share).min(sweep);
                    if to > from {
                        let steps = ((to - from) * 180.0).ceil().max(2.0) as usize;
                        let mut b = PathBuilder::new();
                        // A hairline between slices keeps neighbours apart.
                        let trim = if n > 1 { 0.003 } else { 0.0 };
                        for s in 0..=steps {
                            let a = (from + trim + (to - from - trim * 2.0).max(0.0) * s as f64 / steps as f64) as f32 * std::f32::consts::TAU;
                            let (x, y) = (cx + a.sin() * (r - thick / 2.0), cy - a.cos() * (r - thick / 2.0));
                            if s == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
                        }
                        if let Some(path) = b.finish() {
                            let paint = Paint { shader: fill(i, true).shader(0.0, 0.0, w, h), anti_alias: true, ..Default::default() };
                            out.stroke_path(&path, &paint, &Stroke { width: thick, ..Default::default() }, ts, None);
                        }
                    }
                    let (row, k) = (size * 1.7, ((sweep - from) / share.max(1e-6)).clamp(0.0, 1.0) as f32);
                    let (x, y) = (r * 2.0 + size * 1.8, cy + (i as f32 - (n - 1) as f32 / 2.0) * row);
                    let mut chip = fill(i, true);
                    if let Fill::Solid(c) = &mut chip { c.apply_opacity(k); }
                    fill_box(out, Area { x, y: y - size * 0.35, w: size * 0.7, h: size * 0.7 }, size * 0.12, &chip, ts);
                    let used = label(out, format!("{:.0}%", share * 100.0), x + size * 1.1, y, Side::Left, 700, k);
                    label(out, d.label.clone(), x + size * 1.5 + used, y, Side::Left, 500, k * 0.85);
                    from += share;
                }
            }
            _ => {
                let (slot, foot, head) = (w / n as f32, size * 1.7, size * 1.6);
                let room = (h - foot - head).max(1.0);
                for (i, d) in data.iter().enumerate() {
                    let (k, x) = (grown(i), slot * (i as f32 + 0.5));
                    let wide = (slot * 0.62).min(size * 4.0);
                    let tall = room * (d.value.max(0.0) / top) as f32 * k;
                    if tall > 0.0 { fill_box(out, Area { x: x - wide / 2.0, y: head + room - tall, w: wide, h: tall }, wide * 0.05, &fill(i, false), ts); }
                    label(out, number(d.value * k as f64), x, head + room - tall - size * 0.75, Side::Center, 700, k.min(1.0));
                    label(out, d.label.clone(), x, h - size * 0.7, Side::Center, 500, k.min(1.0) * 0.8);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::number;

    #[test]
    fn numbers_read_naturally() {
        let cases = [(1234567.0, "1,234,567"), (12.5, "12.5"), (3.0, "3"), (0.257, "0.26"), (-1200.4, "-1,200"), (0.5, "0.5"), (100.0, "100")];
        for (v, s) in cases { assert_eq!(number(v), s); }
    }
}
