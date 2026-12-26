//! Text shaping and layout. Glyphs are kept as outlines, so text can grow,
//! rotate and be stroked without going soft, and one cached outline serves
//! every size.

use cosmic_text::{
    fontdb, Align, Attrs, Buffer, CacheKey, CacheKeyFlags, Command, Family, FeatureTag, FontFeatures,
    FontSystem, Metrics, Shaping, Stretch, Style, SwashCache, Weight, Wrap,
};
use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::{Path, PathBuilder, Pixmap, Transform};

/// Outlines are extracted once at this size and scaled when drawn.
const MASTER: f32 = 256.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    /// Families in order of preference; the first one installed is used.
    pub font: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    /// Extra space between letters, in em.
    pub tracking: f32,
    /// Caller's tag, usually a word index.
    pub tag: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub spans: Vec<Span>,
    pub width: Option<f32>,
    pub align: Side,
    pub line_height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side { Left, Center, Right }

impl Side {
    pub fn parse(s: Option<&str>) -> Side {
        match s { Some("left") => Side::Left, Some("right") => Side::Right, _ => Side::Center }
    }
}

#[derive(Clone)]
pub enum Shape {
    Outline(Arc<Path>),
    /// Colour glyphs such as emoji have no outline.
    Bitmap(Arc<Pixmap>, f32, f32),
}

#[derive(Clone)]
pub struct Glyph {
    pub shape: Shape,
    pub x: f32,
    pub y: f32,
    /// Scale from the stored outline to the laid-out size.
    pub scale: f32,
    pub advance: f32,
    pub tag: usize,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

#[derive(Clone, Default)]
pub struct Layout {
    pub glyphs: Vec<Glyph>,
    pub width: f32,
    pub height: f32,
    pub lines: Vec<(f32, f32)>,
}

impl Layout {
    /// The box around every glyph carrying `tag`, one per line it spans.
    pub fn tag_areas(&self, tag: usize) -> Vec<Area> {
        let mut out: Vec<(usize, Area)> = Vec::new();
        for g in self.glyphs.iter().filter(|g| g.tag == tag) {
            let (top, height) = self.lines[g.line];
            match out.last_mut() {
                Some((line, a)) if *line == g.line => {
                    let right = (a.x + a.w).max(g.x + g.advance);
                    a.x = a.x.min(g.x);
                    a.w = right - a.x;
                }
                _ => out.push((g.line, Area { x: g.x, y: top, w: g.advance, h: height })),
            }
        }
        out.into_iter().map(|(_, a)| a).collect()
    }
}

pub struct Typesetter {
    fonts: FontSystem,
    outlines: HashMap<(cosmic_text::fontdb::ID, u16, u16, bool), Option<Arc<Path>>>,
    layouts: HashMap<String, Arc<Layout>>,
    faces: HashMap<(String, u16, bool), Option<Face>>,
}

#[derive(Clone)]
struct Face { family: String, weight: u16, stretch: Stretch, style: Style, slant: bool }

/// Whether a font file has adjustable weights.
fn is_variable(data: &[u8], index: u32) -> bool {
    let long = |at: usize| data.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let start = if data.starts_with(b"ttcf") { long(12 + index as usize * 4).unwrap_or(0) } else { 0 };
    let tables = data.get(start + 4..start + 6).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]) as usize);
    (0..tables).any(|n| data.get(start + 12 + n * 16..start + 16 + n * 16) == Some(b"fvar"))
}

impl Typesetter {
    pub fn new(extra_fonts: Option<&std::path::Path>) -> Typesetter {
        let mut fonts = FontSystem::new();
        if let Some(dir) = extra_fonts { fonts.db_mut().load_fonts_dir(dir); }
        Typesetter { fonts, outlines: HashMap::new(), layouts: HashMap::new(), faces: HashMap::new() }
    }

    pub fn family_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.fonts.db().faces().filter_map(|f| f.families.first()).map(|f| f.0.clone()).collect();
        names.sort_unstable_by_key(|n| n.to_lowercase());
        names.dedup();
        names
    }

    /// The installed face closest to what was asked for, from the first family
    /// of a comma-separated list that exists. Shaping only accepts an exact
    /// match, and would otherwise change to another typeface without a word.
    fn face(&mut self, list: &str, weight: u16, italic: bool) -> Option<Face> {
        let key = (list.to_string(), weight, italic);
        if let Some(hit) = self.faces.get(&key) { return hit.clone(); }
        let db = self.fonts.db();
        let found = list.split(',').map(str::trim).filter(|n| !n.is_empty()).find_map(|want| {
            let named = db.faces().filter(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(want)));
            let distance = |f: &&fontdb::FaceInfo| {
                let any_weight = db.with_face_data(f.id, is_variable).unwrap_or(false);
                let off = if any_weight { 0 } else { f.weight.0.abs_diff(weight) };
                ((f.style != Style::Normal) != italic, f.stretch != Stretch::Normal, off)
            };
            let f = named.min_by_key(distance)?;
            let name = f.families.iter().find(|(n, _)| n.eq_ignore_ascii_case(want))?.0.clone();
            let any_weight = db.with_face_data(f.id, is_variable).unwrap_or(false);
            Some(Face { family: name, weight: if any_weight { weight } else { f.weight.0 }, stretch: f.stretch, style: f.style, slant: italic && f.style == Style::Normal })
        });
        self.faces.insert(key, found.clone());
        found
    }

    pub fn has_font(&mut self, name: &str) -> bool { self.face(name, 400, false).is_some() }

    pub fn layout(&mut self, block: &Block) -> Arc<Layout> {
        let key = format!("{block:?}");
        if let Some(hit) = self.layouts.get(&key) { return hit.clone(); }
        // Counters and animated sizes make many one-off layouts; start over
        // rather than let them pile up.
        if self.layouts.len() >= 512 { self.layouts.clear(); }
        let made = Arc::new(self.balanced(block));
        self.layouts.insert(key, made.clone());
        made
    }

    /// Wrapped text with lines of similar length, so no word is left alone on
    /// the last line. The number of lines stays the same.
    fn balanced(&mut self, block: &Block) -> Layout {
        let full = self.build(block, Wrap::WordOrGlyph);
        let Some(width) = block.width.filter(|_| (2..=5).contains(&full.lines.len())) else { return full };
        let mut best = full;
        let (mut low, mut high) = (width * 0.3, width);
        for _ in 0..6 {
            let mid = (low + high) / 2.0;
            let tried = self.build(&Block { width: Some(mid), ..block.clone() }, Wrap::Word);
            let fits = tried.lines.len() == best.lines.len() && tried.glyphs.iter().all(|g| g.x > -1.0 && g.x + g.advance <= mid + 1.0);
            if fits { high = mid; best = tried; } else { low = mid; }
        }
        let spare = width - best.width;
        let shift = match block.align { Side::Left => 0.0, Side::Center => spare / 2.0, Side::Right => spare };
        for g in &mut best.glyphs { g.x += shift; }
        best.width = width;
        best
    }

    fn build(&mut self, block: &Block, wrap: Wrap) -> Layout {
        let largest = block.spans.iter().map(|s| s.size).fold(1.0, f32::max);
        let faces: Vec<Option<Face>> = block.spans.iter().map(|s| self.face(&s.font, s.weight, s.italic)).collect();
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(largest, largest * block.line_height));
        buffer.set_wrap(wrap);
        buffer.set_size(block.width, None);
        let align = match block.align { Side::Left => Align::Left, Side::Center => Align::Center, Side::Right => Align::Right };
        let default = Attrs::new();
        let spans = block.spans.iter().zip(&faces).enumerate().map(|(i, (s, face))| {
            let mut features = FontFeatures::new();
            features.enable(FeatureTag::new(b"tnum"));
            let mut attrs = Attrs::new()
                .family(face.as_ref().map_or(Family::SansSerif, |f| Family::Name(&f.family)))
                .weight(Weight(face.as_ref().map_or(s.weight, |f| f.weight)))
                .stretch(face.as_ref().map_or(Stretch::Normal, |f| f.stretch))
                .style(face.as_ref().map_or(if s.italic { Style::Italic } else { Style::Normal }, |f| f.style))
                .cache_key_flags(if face.as_ref().is_some_and(|f| f.slant) { CacheKeyFlags::FAKE_ITALIC } else { CacheKeyFlags::empty() })
                .metrics(Metrics::new(s.size, s.size * block.line_height))
                .font_features(features)
                .metadata(i);
            if s.tracking != 0.0 { attrs = attrs.letter_spacing(s.tracking); }
            (s.text.as_str(), attrs)
        });
        // An alignment needs a width, so unwrapped text is aligned below.
        buffer.set_rich_text(spans, &default, Shaping::Advanced, block.width.map(|_| align));
        buffer.shape_until_scroll(&mut self.fonts, false);

        struct Raw { x: f32, y: f32, advance: f32, span: usize, line: usize, font: cosmic_text::fontdb::ID, glyph: u16, weight: u16, size: f32, slant: bool }
        let mut raw = Vec::new();
        let mut lines = Vec::new();
        let mut widths = Vec::new();
        for (line, run) in buffer.layout_runs().enumerate() {
            lines.push((run.line_top, run.line_height));
            widths.push(run.line_w);
            for g in run.glyphs {
                raw.push(Raw {
                    x: g.x + g.font_size * g.x_offset,
                    y: run.line_y + g.y - g.font_size * g.y_offset,
                    advance: g.w, span: g.metadata, line, font: g.font_id, glyph: g.glyph_id,
                    weight: g.font_weight.0, size: g.font_size,
                    slant: g.cache_key_flags.contains(CacheKeyFlags::FAKE_ITALIC),
                });
            }
        }
        let widest = widths.iter().copied().fold(0.0, f32::max);
        let width = block.width.unwrap_or(widest);
        let height = lines.last().map_or(0.0, |(top, h)| top + h);
        let shift = |line: usize| match (block.width, block.align) {
            (None, Side::Center) => (widest - widths[line]) / 2.0,
            (None, Side::Right) => widest - widths[line],
            _ => 0.0,
        };
        let glyphs = raw.into_iter().filter_map(|r| {
            let shape = self.shape(r.font, r.glyph, r.weight, r.slant, r.size)?;
            let scale = if matches!(shape, Shape::Outline(_)) { r.size / MASTER } else { 1.0 };
            Some(Glyph { shape, x: r.x + shift(r.line), y: r.y, scale, advance: r.advance, tag: block.spans[r.span].tag, line: r.line })
        }).collect();
        Layout { glyphs, width, height, lines }
    }

    fn shape(&mut self, font: cosmic_text::fontdb::ID, glyph: u16, weight: u16, slant: bool, size: f32) -> Option<Shape> {
        let flags = CacheKeyFlags::DISABLE_HINTING | if slant { CacheKeyFlags::FAKE_ITALIC } else { CacheKeyFlags::empty() };
        let known = self.outlines.get(&(font, glyph, weight, slant)).cloned();
        let outline = match known {
            Some(hit) => hit,
            None => {
                let (key, _, _) = CacheKey::new(font, glyph, MASTER, (0.0, 0.0), Weight(weight), flags);
                let path = SwashCache::new().get_outline_commands_uncached(&mut self.fonts, key).and_then(|c| to_path(&c)).map(Arc::new);
                self.outlines.insert((font, glyph, weight, slant), path.clone());
                path
            }
        };
        if let Some(path) = outline { return Some(Shape::Outline(path)); }
        let (key, _, _) = CacheKey::new(font, glyph, size, (0.0, 0.0), Weight(weight), flags);
        let image = SwashCache::new().get_image_uncached(&mut self.fonts, key)?;
        if !matches!(image.content, cosmic_text::SwashContent::Color) { return None; }
        let mut pixmap = Pixmap::new(image.placement.width, image.placement.height)?;
        for (out, px) in pixmap.pixels_mut().iter_mut().zip(image.data.chunks_exact(4)) {
            *out = tiny_skia::ColorU8::from_rgba(px[0], px[1], px[2], px[3]).premultiply();
        }
        Some(Shape::Bitmap(Arc::new(pixmap), image.placement.left as f32, -image.placement.top as f32))
    }
}

/// Font outlines point up; the canvas points down.
fn to_path(commands: &[Command]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for c in commands {
        match c {
            Command::MoveTo(p) => b.move_to(p.x, -p.y),
            Command::LineTo(p) => b.line_to(p.x, -p.y),
            Command::QuadTo(c, p) => b.quad_to(c.x, -c.y, p.x, -p.y),
            Command::CurveTo(c1, c2, p) => b.cubic_to(c1.x, -c1.y, c2.x, -c2.y, p.x, -p.y),
            Command::Close => b.close(),
        }
    }
    b.finish()
}

impl Glyph {
    pub fn transform(&self) -> Transform {
        Transform::from_row(self.scale, 0.0, 0.0, self.scale, self.x, self.y)
    }
}

/// Splits `Some *marked* text` into words tagged by index, and says which
/// words were marked. `\*` is a plain asterisk.
pub fn words(text: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let (mut word, mut marked, mut word_marked) = (String::new(), false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'*') => { word.push('*'); chars.next(); }
            '*' => { marked = !marked; }
            c if c.is_whitespace() => {
                word.push(c);
                if !chars.peek().is_some_and(|n| n.is_whitespace()) {
                    out.push((std::mem::take(&mut word), word_marked));
                    word_marked = false;
                }
            }
            c => { word_marked |= marked; word.push(c); }
        }
    }
    if !word.is_empty() { out.push((word, word_marked)); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str, width: Option<f32>) -> Block {
        Block {
            spans: vec![Span { text: text.into(), font: "Arial".into(), size: 40.0, weight: 400, italic: false, tracking: 0.0, tag: 0 }],
            width, align: Side::Center, line_height: 1.2,
        }
    }

    #[test]
    fn finds_marked_words() {
        let w = words("Make it *really good* now \\*ok\\*");
        assert_eq!(w, [("Make ", false), ("it ", false), ("really ", true), ("good ", true), ("now ", false), ("*ok*", false)].map(|(s, m)| (s.to_string(), m)));
        assert_eq!(words("a\n\nb").len(), 2);
        assert!(words("").is_empty());
    }

    #[test]
    fn wraps_and_measures() {
        let mut t = Typesetter::new(None);
        let one = t.layout(&block("Hello there world", None));
        assert_eq!(one.lines.len(), 1);
        assert!(one.width > 200.0 && one.width < 400.0, "{}", one.width);
        let three = t.layout(&block("Hello there world", Some(130.0)));
        assert_eq!(three.lines.len(), 3);
        assert!(three.glyphs.iter().all(|g| g.x >= -1.0 && g.x + g.advance <= 131.0));
        assert!(Arc::ptr_eq(&one, &t.layout(&block("Hello there world", None))), "layouts are cached");
    }

    #[test]
    fn no_word_is_left_alone() {
        let mut t = Typesetter::new(None);
        let text = "Most people think gravity pulls things down.";
        let one = t.layout(&block(text, None)).width;
        let l = t.layout(&block(text, Some(one * 0.9)));
        let end = |n: usize| l.glyphs.iter().filter(|g| g.line == n).map(|g| g.x + g.advance).fold(0.0, f32::max);
        let from = |n: usize| l.glyphs.iter().filter(|g| g.line == n).map(|g| g.x).fold(f32::MAX, f32::min);
        assert_eq!((l.lines.len(), l.width), (2, one * 0.9));
        assert!((end(1) - from(1)) > (end(0) - from(0)) * 0.6);
    }

    /// Asking for a weight or slant a family lacks must not change the typeface.
    #[test]
    fn keeps_the_typeface_at_any_weight() {
        let mut t = Typesetter::new(None);
        for name in ["Impact", "Arial Rounded MT Bold", "Rockwell", "Arial Narrow", "Georgia", "Segoe Script"] {
            if !t.has_font(name) { continue; }
            for (weight, italic) in [(100, false), (400, false), (700, false), (900, true)] {
                let mut b = block("Agj", None);
                b.spans[0] = Span { font: name.into(), weight, italic, ..b.spans[0].clone() };
                t.layout(&b);
                let face = t.face(name, weight, italic).unwrap();
                let font = t.fonts.db().faces().find(|f| f.families.iter().any(|(n, _)| n == name) && f.weight.0 == face.weight && f.style == face.style).expect(name).id;
                assert!(t.outlines.keys().any(|k| k.0 == font), "{name} {weight} was drawn with another font");
            }
        }
    }

    #[test]
    fn shapes_other_scripts() {
        let mut t = Typesetter::new(None);
        for text in ["गुरुत्वाकर्षण", "مرحبا بالعالم", "你好，世界"] {
            let l = t.layout(&block(text, None));
            assert!(!l.glyphs.is_empty(), "{text} has no glyphs");
        }
    }
}
