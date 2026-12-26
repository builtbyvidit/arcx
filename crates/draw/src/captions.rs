//! Caption styles. A style decides typography, how words are grouped, and what
//! happens to each word before, while and after it is spoken.

use arcx_core::project::Word;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spoken {
    /// The whole phrase is shown and the current word changes colour.
    Tint,
    /// Colour runs through each word as it is said.
    Sweep,
    /// Words appear as they are said and stay.
    Arrive,
    /// A filled box slides from word to word.
    Slide,
    /// A highlighter stroke is drawn behind the current word.
    Marker,
    /// Outlined until spoken, then filled.
    FillIn,
    /// Words sharpen out of a blur.
    Focus,
    /// Typed letter by letter with a cursor.
    Type,
    /// Nothing changes; the phrase simply appears.
    Still,
    /// Every word sits on a tile of its own, which appears with it.
    Tiles,
    /// A line is drawn beneath the current word.
    Underline,
    /// Words fall into the line and bounce.
    Drop,
    /// Unspoken words are faint and light up.
    Dim,
    /// The phrase rolls like a wave as it is said.
    Wave,
    /// Words burst in oversized and slightly turned.
    Pop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Emphasis {
    None,
    /// The key words of a phrase go on their own line, larger, in the highlight colour.
    Duet,
    /// The key words switch to italic in the highlight colour.
    Italic,
    /// Key words grow in place.
    Grow,
    /// One word to a line, each as wide as the others.
    Stack,
    /// Key words take the highlight colour and nothing else.
    Tint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub font: &'static str,
    pub weight: u16,
    /// Relative to the shorter side of the frame.
    pub size: f32,
    pub upper: bool,
    pub tracking: f32,
    pub leading: f32,
    pub fill: &'static str,
    pub highlight: &'static str,
    pub stroke: Option<(&'static str, f32)>,
    /// Drop shadow: offset and blur relative to the size, and colour.
    pub shadow: Option<(f32, f32, &'static str)>,
    pub panel: Option<&'static str>,
    pub max_words: usize,
    /// Centre line as a fraction of the frame height: (vertical video, wide video).
    pub y: (f32, f32),
    pub spoken: Spoken,
    pub emphasis: Emphasis,
    /// Corner of the panel, relative to the size.
    pub radius: f32,
    /// The panel follows each line instead of framing the whole phrase.
    pub strips: bool,
    /// The shadow is light in the highlight colour.
    pub glow: bool,
    /// Sideways part of the shadow, relative to the size.
    pub cast: f32,
    /// Ranged left, with an upright bar in the highlight colour.
    pub bar: bool,
    /// Typefaces its looks come in besides its own, from `FACES`.
    pub faces: [&'static str; 2],
}

/// What a design is unless it says otherwise.
const PLAIN: Style = Style {
    id: "", name: "", about: "", font: SANS, weight: 600, size: 0.06, upper: false, tracking: 0.0, leading: 1.1, fill: "#FFFFFF", highlight: "#FFFFFF",
    stroke: None, shadow: None, panel: None, max_words: 6, y: (0.64, 0.82), spoken: Spoken::Still, emphasis: Emphasis::None,
    radius: 0.22, strips: false, glow: false, cast: 0.0, bar: false, faces: ["serif", "poster"],
};

const SLAB: &str = "Rockwell Extra Bold, Rockwell, Roboto Slab, Cambria, Georgia";
const ROUND: &str = "Arial Rounded MT Bold, Berlin Sans FB, Nunito, Trebuchet MS, Arial";
const COMIC: &str = "Comic Sans MS, Comic Neue, Trebuchet MS";
const SCRIPT: &str = "Segoe Script, Brush Script MT, Lucida Handwriting, Ink Free";
const TYPED: &str = "Courier New, Courier Prime, Courier, Consolas";
const SANS: &str = "Segoe UI Variable Display, Segoe UI, Helvetica Neue, Inter, Arial";
const GROTESK: &str = "Bahnschrift, DIN Alternate, Roboto Condensed, Arial Narrow";
const HEAVY: &str = "Segoe UI Black, Arial Black, Inter, Arial";
const POSTER: &str = "Impact, Haettenschweiler, Anton, Arial Narrow";
const SERIF: &str = "Georgia, Palatino Linotype, Times New Roman";
const BOOK: &str = "Palatino Linotype, Book Antiqua, Palatino, Georgia";
const MONO: &str = "Cascadia Mono, Consolas, Menlo, DejaVu Sans Mono";
const HAND: &str = "Segoe Print, Ink Free, Bradley Hand ITC, Comic Sans MS";

pub const STYLES: &[Style] = &[
    Style { id: "duet", name: "Duet", about: "Small lead-in, large key words in colour, set tight",
        font: SANS, weight: 600, size: 0.062, upper: false, tracking: -0.035, leading: 0.92, fill: "#FFFFFF", highlight: "#F0A868",
        stroke: None, shadow: Some((0.02, 0.35, "#00000090")), panel: None, max_words: 5, y: (0.60, 0.76), spoken: Spoken::Arrive, emphasis: Emphasis::Duet, faces: ["poster", "serif"], ..PLAIN },
    Style { id: "clean", name: "Clean", about: "Quiet subtitles for interviews and lessons",
        font: SANS, weight: 600, size: 0.046, upper: false, tracking: -0.01, leading: 1.2, fill: "#FFFFFF", highlight: "#FFFFFF",
        stroke: None, shadow: Some((0.03, 0.3, "#000000B0")), panel: None, max_words: 9, y: (0.70, 0.88), spoken: Spoken::Still, emphasis: Emphasis::None, faces: ["slab", "grotesk"], ..PLAIN },
    Style { id: "sweep", name: "Sweep", about: "Colour runs through the line in time with the voice",
        font: SANS, weight: 700, size: 0.066, upper: false, tracking: -0.02, leading: 1.1, fill: "#FFFFFF", highlight: "#5CE1C2",
        stroke: None, shadow: Some((0.03, 0.28, "#000000A0")), panel: None, max_words: 6, y: (0.64, 0.82), spoken: Spoken::Sweep, emphasis: Emphasis::None, faces: ["poster", "slab"], ..PLAIN },
    Style { id: "punch", name: "Punch", about: "Heavy capitals, current word jumps in colour",
        font: HEAVY, weight: 900, size: 0.084, upper: true, tracking: -0.03, leading: 1.0, fill: "#FFFFFF", highlight: "#FFD60A",
        stroke: Some(("#000000", 0.15)), shadow: Some((0.05, 0.0, "#000000")), panel: None, max_words: 3, y: (0.62, 0.78), spoken: Spoken::Tint, emphasis: Emphasis::Grow, faces: ["poster", "comic"], ..PLAIN },
    Style { id: "block", name: "Block", about: "A solid box glides from word to word",
        font: SANS, weight: 800, size: 0.07, upper: false, tracking: -0.02, leading: 1.25, fill: "#FFFFFF", highlight: "#E5383B",
        stroke: None, shadow: Some((0.02, 0.2, "#00000090")), panel: None, max_words: 4, y: (0.64, 0.82), spoken: Spoken::Slide, emphasis: Emphasis::None, faces: ["poster", "serif"], ..PLAIN },
    Style { id: "solo", name: "Solo", about: "One word at a time, as large as it can be",
        font: POSTER, weight: 400, size: 0.17, upper: true, tracking: 0.0, leading: 1.0, fill: "#FFFFFF", highlight: "#FF4D2E",
        stroke: None, shadow: Some((0.02, 0.2, "#00000080")), panel: None, max_words: 1, y: (0.55, 0.60), spoken: Spoken::Arrive, emphasis: Emphasis::Grow, faces: ["slab", "serif"], ..PLAIN },
    Style { id: "editorial", name: "Editorial", about: "Serif sentences with italic key words",
        font: SERIF, weight: 400, size: 0.064, upper: false, tracking: -0.01, leading: 1.15, fill: "#FBF7EF", highlight: "#F2C879",
        stroke: None, shadow: Some((0.02, 0.35, "#000000A0")), panel: None, max_words: 7, y: (0.62, 0.80), spoken: Spoken::Arrive, emphasis: Emphasis::Italic, faces: ["book", "slab"], ..PLAIN },
    Style { id: "marker", name: "Marker", about: "A highlighter stroke under each spoken word",
        font: BOOK, weight: 700, size: 0.066, upper: false, tracking: -0.01, leading: 1.25, fill: "#1B1B1B", highlight: "#FFE14D",
        stroke: None, shadow: None, panel: Some("#FFFFFFF2"), max_words: 6, y: (0.66, 0.84), spoken: Spoken::Marker, emphasis: Emphasis::None, radius: 0.12, faces: ["hand", "slab"], ..PLAIN },
    Style { id: "outline", name: "Outline", about: "Hollow capitals that fill as they are said",
        font: GROTESK, weight: 700, size: 0.088, upper: true, tracking: 0.01, leading: 1.0, fill: "#FFFFFF", highlight: "#FFFFFF",
        stroke: Some(("#FFFFFF", 0.035)), shadow: Some((0.0, 0.25, "#00000080")), panel: None, max_words: 4, y: (0.62, 0.80), spoken: Spoken::FillIn, emphasis: Emphasis::None, faces: ["poster", "slab"], ..PLAIN },
    Style { id: "focus", name: "Focus", about: "Words sharpen out of a blur; calm and cinematic",
        font: "Segoe UI Variable Display Light, Segoe UI Light, Helvetica Neue, Arial", weight: 300, size: 0.062, upper: false, tracking: 0.0, leading: 1.2, fill: "#FFFFFF", highlight: "#FFFFFF",
        stroke: None, shadow: Some((0.0, 0.4, "#000000A0")), panel: None, max_words: 6, y: (0.58, 0.78), spoken: Spoken::Focus, emphasis: Emphasis::None, faces: ["serif", "grotesk"], ..PLAIN },
    Style { id: "terminal", name: "Terminal", about: "Typed monospace with a cursor, for code and tech",
        font: MONO, weight: 400, size: 0.044, upper: false, tracking: 0.0, leading: 1.35, fill: "#D7F5E3", highlight: "#4ADE80",
        stroke: None, shadow: None, panel: Some("#0B0F0DE6"), max_words: 8, y: (0.70, 0.86), spoken: Spoken::Type, emphasis: Emphasis::None, faces: ["grotesk", "slab"], ..PLAIN },
    Style { id: "bulletin", name: "Bulletin", about: "News-style bar with the current word lit",
        font: GROTESK, weight: 600, size: 0.05, upper: false, tracking: 0.0, leading: 1.2, fill: "#FFFFFF", highlight: "#FFC93C",
        stroke: None, shadow: None, panel: Some("#0D1B2AEB"), max_words: 8, y: (0.74, 0.90), spoken: Spoken::Tint, emphasis: Emphasis::None, faces: ["serif", "heavy"], ..PLAIN },
    Style { id: "notebook", name: "Notebook", about: "Handwritten, for lessons and whiteboard videos",
        font: HAND, weight: 700, size: 0.06, upper: false, tracking: 0.0, leading: 1.2, fill: "#22304A", highlight: "#D7263D",
        stroke: Some(("#FFFFFF", 0.16)), shadow: None, panel: None, max_words: 6, y: (0.70, 0.86), spoken: Spoken::Arrive, emphasis: Emphasis::Grow, faces: ["comic", "mono"], ..PLAIN },
    Style { id: "whisper", name: "Whisper", about: "Small, widely spaced capitals for film and travel",
        font: SANS, weight: 500, size: 0.03, upper: true, tracking: 0.22, leading: 1.6, fill: "#FFFFFF", highlight: "#FFFFFF",
        stroke: None, shadow: Some((0.0, 0.6, "#000000B0")), panel: None, max_words: 7, y: (0.80, 0.90), spoken: Spoken::Focus, emphasis: Emphasis::None, faces: ["serif", "mono"], ..PLAIN },
    Style { id: "pill", name: "Pill", about: "Soft rounded capsule, current word tinted",
        font: SANS, weight: 700, size: 0.054, upper: false, tracking: -0.015, leading: 1.2, fill: "#101418", highlight: "#7A3FF2",
        panel: Some("#FFFFFFF5"), max_words: 5, y: (0.70, 0.86), spoken: Spoken::Tint, radius: 0.95, faces: ["comic", "serif"], ..PLAIN },
    Style { id: "tile", name: "Tile", about: "Each word on its own tile, like a word game",
        font: HEAVY, weight: 900, size: 0.062, upper: true, tracking: 0.0, leading: 1.42, fill: "#1A1A1A", highlight: "#FFC247",
        panel: Some("#FFFFFF"), max_words: 4, y: (0.64, 0.82), spoken: Spoken::Tiles, radius: 0.14, faces: ["slab", "mono"], ..PLAIN },
    Style { id: "neon", name: "Neon", about: "Glass-tube letters that glow as they switch on",
        font: ROUND, weight: 400, size: 0.078, upper: false, tracking: 0.01, leading: 1.15, fill: "#FFFFFF", highlight: "#FF3DA5",
        shadow: Some((0.0, 0.42, "#FF3DA5")), max_words: 4, y: (0.60, 0.78), spoken: Spoken::Dim, glow: true, faces: ["script", "grotesk"], ..PLAIN },
    Style { id: "comic", name: "Comic", about: "Loud comic-book lettering that bursts in",
        font: COMIC, weight: 700, size: 0.088, upper: true, tracking: -0.01, leading: 1.0, fill: "#FFE938", highlight: "#FF5A36",
        stroke: Some(("#141414", 0.14)), shadow: Some((0.09, 0.0, "#141414")), cast: 0.07, max_words: 3, y: (0.60, 0.78), spoken: Spoken::Pop, emphasis: Emphasis::Grow, faces: ["poster", "heavy"], ..PLAIN },
    Style { id: "stack", name: "Stack", about: "A poster block: one word a line, all equally wide",
        font: POSTER, weight: 400, size: 0.125, upper: true, tracking: 0.0, leading: 0.96, fill: "#FFFFFF", highlight: "#FF5B2E",
        shadow: Some((0.02, 0.2, "#00000080")), max_words: 4, y: (0.54, 0.56), spoken: Spoken::Arrive, emphasis: Emphasis::Stack, faces: ["slab", "heavy"], ..PLAIN },
    Style { id: "underline", name: "Underline", about: "A quick line is drawn beneath the word being said",
        font: SERIF, weight: 700, size: 0.066, upper: false, tracking: -0.015, leading: 1.3, fill: "#FFFFFF", highlight: "#FF7A59",
        shadow: Some((0.02, 0.3, "#000000A0")), max_words: 5, y: (0.64, 0.82), spoken: Spoken::Underline, faces: ["sans", "poster"], ..PLAIN },
    Style { id: "typewriter", name: "Typewriter", about: "Struck on a slip of paper, letter by letter",
        font: TYPED, weight: 700, size: 0.048, upper: false, tracking: 0.0, leading: 1.35, fill: "#2A2622", highlight: "#B3261E",
        panel: Some("#F4EEDFF7"), max_words: 7, y: (0.70, 0.86), spoken: Spoken::Type, radius: 0.04, faces: ["serif", "hand"], ..PLAIN },
    Style { id: "karaoke", name: "Sing-along", about: "The whole line waits, faint, and lights up word by word",
        font: SANS, weight: 800, size: 0.07, upper: false, tracking: -0.02, leading: 1.15, fill: "#FFFFFF", highlight: "#FFFFFF",
        shadow: Some((0.02, 0.35, "#00000090")), max_words: 7, y: (0.60, 0.80), spoken: Spoken::Dim, faces: ["serif", "poster"], ..PLAIN },
    Style { id: "drop", name: "Drop", about: "Words fall in and settle with a bounce",
        font: ROUND, weight: 700, size: 0.076, upper: false, tracking: -0.01, leading: 1.1, fill: "#FFFFFF", highlight: "#39D98A",
        stroke: Some(("#0C2B1E", 0.11)), max_words: 4, y: (0.62, 0.80), spoken: Spoken::Drop, emphasis: Emphasis::Grow, faces: ["heavy", "slab"], ..PLAIN },
    Style { id: "aside", name: "Aside", about: "Ranged left beside a slim bar, for documentaries",
        font: SANS, weight: 600, size: 0.046, upper: false, tracking: -0.01, leading: 1.25, fill: "#FFFFFF", highlight: "#F2B23E",
        shadow: Some((0.03, 0.3, "#000000A8")), max_words: 8, y: (0.72, 0.84), spoken: Spoken::Arrive, emphasis: Emphasis::Tint, bar: true, faces: ["serif", "grotesk"], ..PLAIN },
    Style { id: "retro", name: "Retro", about: "Seventies lettering with a solid coloured shade",
        font: SLAB, weight: 800, size: 0.084, upper: false, tracking: -0.02, leading: 1.05, fill: "#FFF1D6", highlight: "#E4572E",
        shadow: Some((0.075, 0.0, "#E4572E")), cast: 0.075, glow: true, max_words: 4, y: (0.60, 0.78), spoken: Spoken::Arrive, faces: ["poster", "script"], ..PLAIN },
    Style { id: "strip", name: "Strip", about: "Every line on its own hard-edged band",
        font: GROTESK, weight: 700, size: 0.06, upper: true, tracking: 0.005, leading: 1.38, fill: "#FFFFFF", highlight: "#FFD23F",
        panel: Some("#111111"), max_words: 6, y: (0.68, 0.84), spoken: Spoken::Tint, strips: true, radius: 0.0, faces: ["mono", "heavy"], ..PLAIN },
    Style { id: "burst", name: "Burst", about: "Clean words that pop up one after another",
        font: SANS, weight: 800, size: 0.08, upper: false, tracking: -0.03, leading: 1.02, fill: "#FFFFFF", highlight: "#4CC9F0",
        shadow: Some((0.03, 0.22, "#000000A0")), max_words: 4, y: (0.62, 0.80), spoken: Spoken::Pop, emphasis: Emphasis::Grow, faces: ["poster", "slab"], ..PLAIN },
    Style { id: "wave", name: "Wave", about: "The line rolls gently as each word is said",
        font: ROUND, weight: 700, size: 0.07, upper: false, tracking: 0.0, leading: 1.2, fill: "#FFFFFF", highlight: "#7BDFF2",
        shadow: Some((0.03, 0.25, "#00000090")), max_words: 5, y: (0.64, 0.82), spoken: Spoken::Wave, faces: ["script", "heavy"], ..PLAIN },
];

/// A colour set. `ink` and `pop` go on pictures; `ground` is what they stand on.
pub struct Palette { pub id: &'static str, pub name: &'static str, pub ink: &'static str, pub pop: &'static str, pub soft: &'static str, pub ground: &'static str }

const fn p(id: &'static str, name: &'static str, ink: &'static str, pop: &'static str, soft: &'static str, ground: &'static str) -> Palette { Palette { id, name, ink, pop, soft, ground } }

pub const PALETTES: &[Palette] = &[
    p("ember", "Ember", "#FFE4CC", "#FF6B2C", "#FF9A6B", "#5E1F08"),
    p("lagoon", "Lagoon", "#D6FBF3", "#1FD1B8", "#74E8D4", "#054347"),
    p("citrus", "Citrus", "#FAFFDB", "#D3F21B", "#D8FF4F", "#33420A"),
    p("orchid", "Orchid", "#FFDDF4", "#F04FC4", "#FF94DC", "#560F50"),
    p("cobalt", "Cobalt", "#DCE8FF", "#4B86FF", "#8DB4FF", "#0C2F80"),
    p("brass", "Brass", "#F8E4B4", "#D8A23A", "#F0CF6E", "#4A3209"),
    p("cherry", "Cherry", "#FFFFFF", "#F0284A", "#FF6F85", "#650619"),
    p("lilac", "Lilac", "#E8DDFF", "#A583FF", "#C6ABFF", "#341F70"),
    p("paper", "Paper", "#1D1B18", "#C8401F", "#4A453D", "#FBF6EA"),
    p("mono", "Mono", "#FFFFFF", "#A8A8A8", "#C9C9C9", "#0A0A0A"),
];

pub struct Face { pub id: &'static str, pub name: &'static str, pub font: &'static str, pub weight: u16, pub scale: f32 }

const fn f(id: &'static str, name: &'static str, font: &'static str, weight: u16, scale: f32) -> Face { Face { id, name, font, weight, scale } }

/// `scale` evens out how large each typeface looks at the same size.
pub const FACES: &[Face] = &[
    f("sans", "Sans", SANS, 700, 1.0), f("grotesk", "Narrow", GROTESK, 600, 1.06), f("heavy", "Heavy", HEAVY, 900, 0.92), f("poster", "Poster", POSTER, 400, 1.14),
    f("serif", "Serif", SERIF, 700, 1.0), f("book", "Bookish", BOOK, 400, 1.06), f("slab", "Slab", SLAB, 700, 1.0), f("mono", "Typed", MONO, 600, 0.86),
    f("hand", "Handwritten", HAND, 700, 0.96), f("comic", "Comic", COMIC, 700, 0.96), f("script", "Script", SCRIPT, 700, 1.0),
];

/// A design, or one of its looks: `design.palette` or `design.palette.typeface`.
pub fn style(id: &str) -> Option<Style> {
    let mut parts = id.split('.');
    let base = parts.next()?;
    let mut s = *STYLES.iter().find(|s| s.id == base)?;
    if let Some(name) = parts.next() { recolour(&mut s, PALETTES.iter().find(|p| p.id == name)?); }
    if let Some(name) = parts.next() {
        let face = FACES.iter().find(|f| f.id == name).filter(|f| s.faces.contains(&f.id))?;
        (s.font, s.weight, s.size) = (face.font, face.weight, s.size * face.scale);
        // Script and lower-case hands are unreadable in capitals or set tight.
        if face.id == "script" { (s.upper, s.tracking) = (false, 0.0); }
    }
    parts.next().is_none().then_some(s)
}

fn recolour(s: &mut Style, p: &Palette) {
    let one_colour = s.fill == s.highlight;
    let light = p.id == "paper";
    s.fill = if one_colour { p.soft } else { p.ink };
    s.highlight = if one_colour { p.soft } else { p.pop };
    if s.panel.is_some() || light && s.stroke.is_none() && !s.glow { s.panel = Some(p.ground); }
    if s.spoken == Spoken::FillIn { s.stroke = s.stroke.map(|(_, w)| (s.fill, w)); if light { s.panel = Some(p.ground); } }
    else if s.stroke.is_some() { s.stroke = s.stroke.map(|(_, w)| (p.ground, w)); }
    if s.spoken == Spoken::Marker {
        // A highlighter is only legible under dark text on a light page.
        (s.fill, s.panel) = if light { (p.ink, Some(p.ground)) } else { (p.ground, Some(p.ink)) };
    }
    if s.glow { s.shadow = s.shadow.map(|(y, blur, _)| (y, blur, p.pop)); }
    else if s.cast > 0.0 { s.shadow = s.shadow.map(|(y, blur, _)| (y, blur, p.ground)); }
    else if light { s.shadow = None; }
    // Dark ink needs a light face when only a coloured shade stands behind it.
    if light && s.glow { s.fill = p.ground; }
}

pub struct CaptionLook { pub id: String, pub name: String, pub base: &'static str, pub palette: &'static str, pub face: &'static str }

/// Colour sets a design shows too little of to tell from one of the others,
/// measured by `examples/captions.rs`. They still work, but are not listed.
const ALIKE: &[(&str, &[&str])] = &[
    ("aside", &["brass", "cobalt", "lilac", "mono"]), ("bulletin", &["brass"]), ("drop", &["brass"]), ("editorial", &["ember", "citrus", "cobalt", "lilac", "mono"]),
    ("marker", &["brass", "mono"]), ("notebook", &["brass"]), ("pill", &["brass"]), ("stack", &["brass", "cobalt", "lilac", "mono"]),
    ("strip", &["brass"]), ("terminal", &["brass"]), ("typewriter", &["brass"]), ("whisper", &["brass", "cherry"]),
];

/// Every design in the palettes that suit it, in its own and other typefaces.
pub fn looks() -> Vec<CaptionLook> {
    let mut out = Vec::new();
    for s in STYLES {
        let alike = ALIKE.iter().find(|a| a.0 == s.id).map_or(&[][..], |a| a.1);
        for p in PALETTES.iter().filter(|p| !alike.contains(&p.id)) {
            out.push(CaptionLook { id: format!("{}.{}", s.id, p.id), name: format!("{} {}", p.name, s.name), base: s.id, palette: p.id, face: "" });
            for f in s.faces.iter().filter_map(|f| FACES.iter().find(|x| x.id == *f)) {
                out.push(CaptionLook { id: format!("{}.{}.{}", s.id, p.id, f.id), name: format!("{} {}, {}", p.name, s.name, f.name.to_lowercase()), base: s.id, palette: p.id, face: f.id });
            }
        }
    }
    out
}

/// Black or white, whichever reads better on a colour.
pub fn on(c: tiny_skia::Color) -> tiny_skia::Color {
    let l = c.red() * 0.299 + c.green() * 0.587 + c.blue() * 0.114;
    if l > 0.55 { tiny_skia::Color::from_rgba8(18, 18, 18, 255) } else { tiny_skia::Color::WHITE }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// Indices into the clip's words.
    pub first: usize,
    pub last: usize,
    pub start: f64,
    pub end: f64,
}

/// Groups words into phrases that are shown together. Breaks at sentence ends
/// and pauses first, then at commas, then at the word limit, and avoids leaving
/// a single short word behind.
pub fn pages(words: &[Word], max_words: usize, max_chars: usize) -> Vec<Page> {
    let mut out: Vec<Page> = Vec::new();
    let mut first = 0;
    while first < words.len() {
        let mut last = first;
        let mut chars = words[first].w.trim().chars().count();
        while last + 1 < words.len() && last - first + 1 < max_words {
            let (here, next) = (&words[last], &words[last + 1]);
            let ends = |set: &str| here.w.trim_end().ends_with(|c: char| set.contains(c));
            if ends(".!?…。！？।") || next.t - (here.t + here.d) > 0.55 { break; }
            if ends(",;:—،，、") && (last - first + 1) * 2 >= max_words { break; }
            chars += 1 + next.w.trim().chars().count();
            if chars > max_chars { break; }
            last += 1;
        }
        let rest = words.len() - last - 1;
        if rest == 1 && max_words > 3 && last - first >= 3 && words[last + 1].w.trim().chars().count() <= 4 { last -= 1; }
        out.push(Page { first, last, start: words[first].t, end: words[last].t + words[last].d });
        first = last + 1;
    }
    // Hold each phrase until the next, but not through a real pause.
    for i in 0..out.len() {
        let next = out.get(i + 1).map_or(f64::INFINITY, |p| p.start);
        out[i].end = (out[i].end + 0.5).min(next).max(out[i].start + 0.05);
    }
    out
}

/// Words that carry no meaning on their own and should not be emphasised.
const FILLER: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "been", "but", "by", "can", "could", "did", "do", "does", "for", "from",
    "had", "has", "have", "he", "her", "his", "how", "i", "if", "in", "into", "is", "it", "its", "just", "like", "me", "my",
    "of", "on", "or", "our", "she", "so", "some", "than", "that", "the", "their", "them", "then", "there", "these", "they",
    "this", "to", "up", "us", "very", "was", "we", "were", "what", "when", "which", "who", "will", "with", "would", "you",
    "your", "i'm", "it's", "that's", "don't", "about", "because", "really",
];

/// Picks the words of a phrase worth stressing: ones the author marked with
/// asterisks, otherwise numbers, otherwise the weightiest word near the end.
pub fn key_words(words: &[Word]) -> Vec<bool> {
    let marked: Vec<bool> = words.iter().map(|w| { let t = w.w.trim(); t.len() > 2 && t.starts_with('*') }).collect();
    if marked.contains(&true) { return marked; }
    let bare = |w: &Word| w.w.trim().trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let score = |(i, w): (usize, &Word)| -> i32 {
        let b = bare(w);
        if b.is_empty() || FILLER.contains(&b.as_str()) { return 0; }
        let length = b.chars().count().min(12) as i32;
        length * 2 + i as i32 + if b.chars().any(|c| c.is_ascii_digit()) { 30 } else { 0 }
    };
    let scores: Vec<i32> = words.iter().enumerate().map(score).collect();
    let best = scores.iter().copied().max().unwrap_or(0);
    let pick = if best > 0 { scores.iter().rposition(|s| *s == best) } else { None };
    (0..words.len()).map(|i| Some(i) == pick).collect()
}

/// The word as shown, without emphasis marks.
pub fn shown(word: &Word, upper: bool) -> String {
    let t = word.w.trim();
    let t = if t.len() > 2 && t.starts_with('*') { t.replace('*', "") } else { t.to_string() };
    if upper { t.to_uppercase() } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(text: &str) -> Vec<Word> {
        text.split(' ').enumerate().map(|(i, w)| Word { t: i as f64 * 0.3, d: 0.28, w: w.into() }).collect()
    }

    #[test]
    fn every_word_is_on_exactly_one_page() {
        let words = say("So here is the thing. Most people never finish, because they start with the wrong question entirely and");
        for max in 1..=9 {
            let pages = pages(&words, max, 40);
            let mut next = 0;
            for p in &pages {
                assert_eq!(p.first, next);
                assert!(p.last >= p.first && p.last - p.first < max && p.end > p.start);
                next = p.last + 1;
            }
            assert_eq!(next, words.len());
            assert!(pages.windows(2).all(|w| w[0].end <= w[1].start + 1e-9), "phrases never overlap");
        }
    }

    #[test]
    fn breaks_at_sentence_ends() {
        let words = say("This is one. Now two");
        assert_eq!(pages(&words, 6, 60)[0].last, 2);
    }

    #[test]
    fn stresses_meaning_not_grammar() {
        let pick = |s: &str| { let w = say(s); let k = key_words(&w); w.into_iter().zip(k).filter(|(_, k)| *k).map(|(w, _)| w.w).collect::<Vec<_>>() };
        assert_eq!(pick("I think that gravity is"), ["gravity"]);
        assert_eq!(pick("about 40 percent of"), ["40"]);
        assert_eq!(pick("I *think* that gravity"), ["*think*"]);
        assert!(pick("of the").is_empty());
    }

    fn light(c: &str) -> f32 {
        let c = arcx_core::paint::color(c).unwrap();
        let v = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
        v(c.red()) * 0.2126 + v(c.green()) * 0.7152 + v(c.blue()) * 0.0722
    }

    #[test]
    fn every_look_is_unique_valid_and_readable() {
        let all = looks();
        assert!(all.len() + STYLES.len() > 750);
        let mut seen = std::collections::HashSet::new();
        for id in STYLES.iter().map(|s| s.id.to_string()).chain(all.iter().map(|l| l.id.clone())) {
            let s = style(&id).unwrap_or_else(|| panic!("{id}"));
            assert!(seen.insert(format!("{s:?}")), "{id} repeats another look");
            for c in [Some(s.fill), Some(s.highlight), s.stroke.map(|v| v.0), s.shadow.map(|v| v.2), s.panel].into_iter().flatten() {
                assert!(arcx_core::paint::color(c).is_some(), "{id} {c}");
            }
            // Text on a panel of its own must meet the usual contrast for reading.
            if let Some(panel) = s.panel {
                let (a, b) = (light(s.fill).max(light(panel)), light(s.fill).min(light(panel)));
                assert!((a + 0.05) / (b + 0.05) > 4.5, "{id}: text on its panel");
            }
        }
        for bad in ["", "punch.nope", "punch.ember.nope", "punch.ember.serif", "punch.ember.poster.x", "nope"] { assert!(style(bad).is_none(), "{bad}"); }
    }
}
