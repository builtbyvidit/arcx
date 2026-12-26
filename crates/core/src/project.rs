//! The project file: what an agent writes, a person edits, and the engine draws.
//!
//! `FIELDS` is the single source of truth for clip properties. Validation, the
//! agent reference and the editor's inspector are all generated from it.

use crate::anim;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const KINDS: &[&str] =
    &["text", "shape", "image", "video", "audio", "captions", "chart", "number", "camera", "adjust", "project", "model"];
/// 3D bodies a model clip can show without a file, and what they can be made of.
pub const BODIES: &[&str] = &["cube", "sphere", "cylinder", "cone", "torus", "ring", "capsule", "pyramid", "gem", "coin", "star", "heart", "hexagon", "octahedron", "tetrahedron", "icosahedron"];
pub const MATERIALS: &[&str] = &["plastic", "matte", "clay", "satin", "metal", "chrome", "glass", "neon"];
pub const MOVES: &[&str] = &[
    "none", "fade", "rise", "drop", "slideLeft", "slideRight", "grow", "shrink", "pop", "wipe",
    "blur", "flip", "turn", "swing", "stamp", "spin", "typewriter", "words", "letters", "letterDrop",
];
pub const TRANSITIONS: &[&str] =
    &["fade", "dip", "flash", "dissolve", "blur", "wipeLeft", "wipeRight", "wipeUp", "wipeDown", "diagonal", "circle", "clock",
    "split", "blinds", "blocks", "pushLeft", "pushRight", "pushUp", "pushDown", "coverLeft", "coverUp", "whipLeft", "whipRight",
    "zoom", "zoomOut", "spin", "pixelate", "glitch", "flip", "cube"];
/// Ids of `look::FILTERS`, in the same order.
pub const FILTERS: &[&str] = &[
    "daylight", "harbour", "amber", "fjord", "attic", "matte", "noir", "silver", "parchment", "bleach", "rosewater", "moss", "dusk", "arcade", "crossed", "sherbet", "desert", "cellar", "postcard", "overcast", "candle", "chrome", "seventies", "moonlit",
];
pub const ANCHORS: &[&str] = &[
    "center", "top", "bottom", "left", "right", "topLeft", "topRight", "bottomLeft", "bottomRight",
];
pub const BLENDS: &[&str] = &["normal", "multiply", "screen", "overlay", "add", "softLight"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// Format version.
    pub arcx: u32,
    #[serde(default)]
    pub name: String,
    pub width: u32,
    pub height: u32,
    #[serde(default = "fps30")]
    pub fps: f64,
    #[serde(default = "black")]
    pub background: String,
    /// Values for the `{{name}}` blanks in texts, colours and file names.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub vars: Map<String, Value>,
    /// Fixed length in seconds. Left out, the project ends with its last clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// Drawn in order: later tracks sit on top of earlier ones.
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// Where each stock file came from, keyed by its `src`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub credits: BTreeMap<String, Credit>,
}

fn fps30() -> f64 { 30.0 }
fn black() -> String { "#000000".into() }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub muted: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub locked: bool,
    pub clips: Vec<Clip>,
}

fn is_false(b: &bool) -> bool { !*b }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Credit {
    pub title: String,
    pub author: String,
    pub license: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license_url: String,
    pub source: String,
    pub page: String,
}

/// A distance in pixels, or a percentage of the frame such as `"50%"`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Len {
    Px(f32),
    Text(String),
}

impl Len {
    pub fn px(&self, whole: f32) -> f32 {
        match self {
            Len::Px(v) => *v,
            Len::Text(s) => match s.trim().strip_suffix('%') {
                Some(p) => p.trim().parse::<f32>().unwrap_or(0.0) / 100.0 * whole,
                None => s.trim().trim_end_matches("px").parse().unwrap_or(0.0),
            },
        }
    }
}

/// One keyframe. `t` counts from the start of the clip.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Key {
    pub t: f64,
    pub v: Len,
    #[serde(default = "ease_default", skip_serializing_if = "is_ease_default")]
    pub ease: String,
}

fn ease_default() -> String { "inOut".into() }
fn is_ease_default(s: &str) -> bool { s == "inOut" }

/// How a clip arrives, leaves, or takes over from the clip before it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Move {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Word {
    pub t: f64,
    pub d: f64,
    pub w: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Datum {
    pub label: String,
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// One entry in a clip's stack of effects; see `look::EFFECTS`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Effect {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default = "half")]
    pub amount: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

fn half() -> f32 { 0.5 }

macro_rules! clip {
    ($($name:ident : $ty:ty),* $(,)?) => {
        #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
        #[serde(rename_all = "camelCase", default)]
        pub struct Clip {
            pub id: String,
            #[serde(rename = "type")]
            pub kind: String,
            pub start: f64,
            pub duration: f64,
            $(#[serde(skip_serializing_if = "Option::is_none")] pub $name: Option<$ty>,)*
            #[serde(skip_serializing_if = "BTreeMap::is_empty")]
            pub keys: BTreeMap<String, Vec<Key>>,
        }
    };
}

clip! {
    name: String, hidden: bool,
    x: Len, y: Len, w: Len, h: Len, anchor: String,
    scale: f32, rotation: f32, tilt_x: f32, tilt_y: f32, z: f32, extrude: f32, extrude_color: String,
    filter: String, effects: Vec<Effect>, mix: f32, mask: String, feather: f32, opacity: f32, blend: String, blur: f32, shadow: String,
    enter: Move, exit: Move, transition: Move,
    text: String, font: String, size: f32, weight: u16, italic: bool, align: String,
    line_height: f32, tracking: f32, uppercase: bool, highlight: String,
    fill: String, stroke: String, stroke_width: f32, background: String, padding: f32, radius: f32,
    body: String, material: String,
    shape: String, path: String, points: u32, draw: f32,
    src: String, fit: String, focus_x: f32, focus_y: f32, trim: f64, speed: f64, r#loop: bool,
    brightness: f32, contrast: f32, saturation: f32, temperature: f32, vignette: f32,
    exposure: f32, highlights: f32, shadows: f32, tint: f32, hue: f32, lift: String, gamma: String, gain: String,
    curve: String, lut: String, key: String, key_range: f32,
    volume: f32, fade_in: f64, fade_out: f64, duck: bool,
    words: Vec<Word>, style: String, max_words: u32,
    chart: String, data: Vec<Datum>,
    from: f64, to: f64, decimals: u32, prefix: String, suffix: String,
}

impl Clip {
    pub fn end(&self) -> f64 { self.start + self.duration }
    /// Has something of its own to show. A camera or an adjustment only changes other clips.
    pub fn has_picture(&self) -> bool { !matches!(self.kind.as_str(), "audio" | "camera" | "adjust") && self.hidden != Some(true) }
    pub fn has_sound(&self) -> bool { matches!(self.kind.as_str(), "audio" | "video" | "project") }

    /// A numeric property at `t` seconds into the clip: keyframes win, then the
    /// plain value, then `default`. `whole` is what percentages refer to.
    pub fn at(&self, name: &str, t: f64, base: Option<f32>, default: f32, whole: f32) -> f32 {
        let fixed = base.unwrap_or(default);
        let Some(keys) = self.keys.get(name) else { return fixed };
        match anim::segment(keys, t, |k| k.t, |k| &k.ease) {
            Some((a, b, p)) => {
                let (a, b) = (a.v.px(whole), b.v.px(whole));
                a + (b - a) * p
            }
            None => fixed,
        }
    }
}

impl Project {
    pub fn length(&self) -> f64 {
        self.duration.unwrap_or_else(|| {
            self.tracks.iter().flat_map(|t| &t.clips).map(Clip::end).fold(0.0, f64::max)
        })
    }
    pub fn frames(&self) -> u64 { (self.length() * self.fps - 1e-6).ceil().max(0.0) as u64 }

    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(ti, t)| {
            t.clips.iter().position(|c| c.id == id).map(|ci| (ti, ci))
        })
    }

    /// Checks and loads a project. Every problem is reported at once, so an
    /// agent can repair a file in one pass instead of one error at a time.
    pub fn parse(text: &str) -> Result<Project, Vec<Issue>> {
        let mut value: Value = serde_json::from_str(text).map_err(|e| {
            vec![Issue::new(format!("line {}", e.line()), format!("not valid JSON: {e}"), "")]
        })?;
        // Files made before the program was called ArcX.
        if let Some(root) = value.as_object_mut().filter(|r| !r.contains_key("arcx")) {
            if let Some(version) = root.remove("kadr") { root.insert("arcx".into(), version); }
        }
        let issues = validate(&value);
        if !issues.is_empty() { return Err(issues); }
        assign_ids(&mut value);
        serde_json::from_value(value)
            .map_err(|e| vec![Issue::new("project".into(), e.to_string(), "")])
    }

    /// The project with its blanks filled in; see `vars::fill`.
    pub fn filled(&self, given: &Map<String, Value>) -> Result<Project, Vec<Issue>> {
        let mut value = serde_json::to_value(self).expect("project is plain data");
        if given.is_empty() && !crate::vars::any(&value) { return Ok(self.clone()); }
        let issues = crate::vars::fill(&mut value, given);
        if !issues.is_empty() { return Err(issues); }
        value.as_object_mut().expect("project is an object").remove("vars");
        let issues = validate(&value);
        if !issues.is_empty() { return Err(issues); }
        serde_json::from_value(value).map_err(|e| vec![Issue::new("project".into(), e.to_string(), "")])
    }

    pub fn to_json(&self) -> String { serde_json::to_string_pretty(self).expect("project is plain data") }
}

/// The folder beside a project for undo steps and other files of the program's own.
pub fn own_folder(base: &std::path::Path) -> std::path::PathBuf {
    let (now, before) = (base.join(".arcx"), base.join(".kadr"));
    // Undo steps from before the program was called ArcX come along.
    if before.is_dir() && !now.exists() { let _ = std::fs::rename(before, &now); }
    now
}

/// Reads a project that the clip `outer` of another project shows. Clip ids get
/// that clip's in front, so two showings of one file stay apart.
pub fn load_inner(base: &std::path::Path, src: &str, outer: &str) -> Result<Project, String> {
    let text = std::fs::read_to_string(base.join(src)).map_err(|e| format!("cannot open {src}: {e}"))?;
    let explain = |issues: Vec<Issue>| format!("{src} has a problem: {}", issues[0]);
    let mut p = Project::parse(text.trim_start_matches('\u{feff}')).and_then(|p| p.filled(&Map::new())).map_err(explain)?;
    for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips) { c.id = format!("{outer}/{}", c.id); }
    Ok(p)
}

/// Gives every track and clip without an id a short stable one.
pub fn assign_ids(project: &mut Value) {
    let mut used: HashSet<String> = HashSet::new();
    let Some(tracks) = project.get_mut("tracks").and_then(Value::as_array_mut) else { return };
    let id_of = |v: &Value| v.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
    for t in tracks.iter() {
        used.extend(id_of(t));
        used.extend(t["clips"].as_array().into_iter().flatten().filter_map(id_of));
    }
    // Names are never given back, so each search goes on where the last one ended.
    let mut next: HashMap<String, usize> = HashMap::new();
    let mut fresh = |stem: &str| {
        let n = next.entry(stem.into()).or_insert(0);
        loop {
            *n += 1;
            let id = format!("{stem}{n}");
            if used.insert(id.clone()) { return id; }
        }
    };
    for t in tracks {
        if id_of(t).is_none() { t["id"] = json!(fresh("track")); }
        for c in t.get_mut("clips").and_then(Value::as_array_mut).into_iter().flatten() {
            if id_of(c).is_none() {
                let stem = c["type"].as_str().unwrap_or("clip").to_string();
                c["id"] = json!(fresh(&stem));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ty {
    Num(f64, f64),
    Len,
    Str,
    Bool,
    Paint,
    Shadow,
    One(&'static [&'static str]),
    Move(&'static [&'static str]),
    Words,
    Data,
    Effects,
    Curve,
}

pub struct Field {
    pub name: &'static str,
    pub ty: Ty,
    /// Clip types it applies to; empty means every type that has a picture.
    pub on: &'static [&'static str],
    pub animates: bool,
    pub doc: &'static str,
}

const fn f(name: &'static str, ty: Ty, on: &'static [&'static str], animates: bool, doc: &'static str) -> Field {
    Field { name, ty, on, animates, doc }
}

const ALL: &[&str] = KINDS;
const PIC: &[&str] = &[];
const TXT: &[&str] = &["text", "captions", "number", "chart"];
const MEDIA: &[&str] = &["image", "video", "project"];
const SOLID: &[&str] = &["text", "number", "shape"];
/// What a camera and an adjustment understand, out of the picture properties.
const CAMERA: &[&str] = &["name", "hidden", "x", "y", "z", "scale", "rotation", "tiltX", "tiltY"];
const ADJUST: &[&str] = &["name", "hidden", "filter", "effects", "mix", "opacity", "blur", "brightness", "contrast", "saturation", "temperature", "vignette",
    "exposure", "highlights", "shadows", "tint", "hue", "lift", "gamma", "gain", "curve", "lut"];
const SOUND: &[&str] = &["audio", "video", "project"];
const SRC: &[&str] = &["image", "video", "audio", "project", "model"];
const PAINTED: &[&str] = &["text", "captions", "number", "chart", "shape", "model"];

pub const FIELDS: &[Field] = &[
    f("name", Ty::Str, ALL, false, "Label shown in the timeline"),
    f("hidden", Ty::Bool, ALL, false, "Skip this clip"),
    f("x", Ty::Len, PIC, true, "Horizontal position of the anchor; px or \"50%\". Default 50%"),
    f("y", Ty::Len, PIC, true, "Vertical position of the anchor; px or \"50%\". Default 50%"),
    f("w", Ty::Len, PIC, true, "Width; text wraps to it. Media defaults to the whole frame"),
    f("h", Ty::Len, PIC, true, "Height"),
    f("anchor", Ty::One(ANCHORS), PIC, false, "Point of the clip placed at x,y. Default center"),
    f("scale", Ty::Num(0.0, 50.0), PIC, true, "1 is actual size"),
    f("rotation", Ty::Num(-36000.0, 36000.0), PIC, true, "Degrees clockwise"),
    f("tiltX", Ty::Num(-36000.0, 36000.0), PIC, true, "3D: degrees leaning back (positive) or forward"),
    f("tiltY", Ty::Num(-36000.0, 36000.0), PIC, true, "3D: degrees turned to the right (positive) or left"),
    f("z", Ty::Num(-20000.0, 20000.0), PIC, true, "3D: depth in px; positive is nearer. On a camera, how far it moves in"),
    f("extrude", Ty::Num(0.0, 400.0), SOLID, true, "3D: thickness in px"),
    f("extrudeColor", Ty::Paint, SOLID, false, "3D: colour of the sides. Default a darker fill"),
    f("filter", Ty::One(FILTERS), PIC, false, "Ready-made colour look"),
    f("effects", Ty::Effects, PIC, false, "[{type, amount 0-1, color?}], applied in order"),
    f("mix", Ty::Num(0.0, 1.0), PIC, true, "Strength of the filter and effects. Default 1"),
    f("mask", Ty::One(&["ellipse", "band", "column", "star", "heart"]), PIC, false, "Show only this shape of the clip"),
    f("feather", Ty::Num(0.0, 1.0), PIC, true, "Softness of the mask's edge"),
    f("opacity", Ty::Num(0.0, 1.0), PIC, true, "0 invisible, 1 solid"),
    f("blend", Ty::One(BLENDS), PIC, false, "How it mixes with what is below"),
    f("blur", Ty::Num(0.0, 200.0), PIC, true, "Gaussian blur radius in px"),
    f("shadow", Ty::Shadow, PIC, false, "\"dx dy blur color\", e.g. \"0 8 24 #00000080\""),
    f("enter", Ty::Move(MOVES), PIC, false, "Entrance: {type, duration, ease}"),
    f("exit", Ty::Move(MOVES), PIC, false, "Exit: {type, duration, ease}"),
    f("transition", Ty::Move(TRANSITIONS), PIC, false, "Handover from the previous clip on this track"),
    f("text", Ty::Str, &["text"], false, "The words. \\n breaks lines, *word* takes the highlight colour"),
    f("font", Ty::Str, TXT, false, "Installed font family"),
    f("size", Ty::Num(1.0, 2000.0), TXT, true, "Font size in px"),
    f("weight", Ty::Num(100.0, 900.0), TXT, false, "400 regular, 700 bold"),
    f("italic", Ty::Bool, TXT, false, "Slanted text"),
    f("align", Ty::One(&["left", "center", "right"]), TXT, false, "Line alignment. Default center"),
    f("lineHeight", Ty::Num(0.5, 4.0), TXT, false, "Multiple of size. Default 1.15"),
    f("tracking", Ty::Num(-0.5, 2.0), TXT, false, "Letter spacing in em"),
    f("uppercase", Ty::Bool, TXT, false, "Draw in capitals"),
    f("highlight", Ty::Paint, TXT, false, "Colour for *marked* or spoken words"),
    f("fill", Ty::Paint, PAINTED, false, "Colour, or \"linear(90, #a, #b)\""),
    f("stroke", Ty::Paint, PAINTED, false, "Outline colour"),
    f("strokeWidth", Ty::Num(0.0, 400.0), PAINTED, true, "Outline width in px"),
    f("background", Ty::Paint, TXT, false, "Box drawn behind the text"),
    f("padding", Ty::Num(0.0, 400.0), TXT, false, "Space between text and its box"),
    f("radius", Ty::Num(0.0, 4000.0), PIC, true, "Corner radius in px"),
    f("shape", Ty::One(&["rect", "ellipse", "line", "polygon", "star", "path"]), &["shape"], false, "Which shape"),
    f("path", Ty::Str, &["shape"], false, "SVG path data, for shape \"path\""),
    f("points", Ty::Num(3.0, 64.0), &["shape"], false, "Corners of a polygon or star"),
    f("draw", Ty::Num(0.0, 1.0), &["shape"], true, "How much of the outline is drawn"),
    f("body", Ty::One(BODIES), &["model"], false, "3D: a built-in solid. Turn it with keys for tiltY"),
    f("material", Ty::One(MATERIALS), &["model"], false, "3D: what it is made of. Default plastic"),
    f("src", Ty::Str, SRC, false, "File, relative to the project. A project clip shows another project file; a model clip takes .obj or .stl"),
    f("fit", Ty::One(&["cover", "contain", "fill", "blur"]), MEDIA, false, "blur: whole picture over a blurred copy"),
    f("focusX", Ty::Num(0.0, 1.0), MEDIA, true, "Part kept when cropping, 0 left to 1 right"),
    f("focusY", Ty::Num(0.0, 1.0), MEDIA, true, "Part kept when cropping, 0 top to 1 bottom"),
    f("trim", Ty::Num(0.0, 1e7), SOUND, false, "Seconds skipped at the start of the file"),
    f("speed", Ty::Num(0.1, 16.0), SOUND, false, "Playback rate"),
    f("loop", Ty::Bool, SOUND, false, "Repeat to fill the clip"),
    f("brightness", Ty::Num(-1.0, 1.0), MEDIA, true, "0 unchanged"),
    f("contrast", Ty::Num(-1.0, 1.0), MEDIA, true, "0 unchanged"),
    f("saturation", Ty::Num(-1.0, 1.0), MEDIA, true, "0 unchanged, -1 greyscale"),
    f("temperature", Ty::Num(-1.0, 1.0), MEDIA, true, "Negative cooler, positive warmer"),
    f("vignette", Ty::Num(0.0, 1.0), MEDIA, true, "Darkened corners"),
    f("exposure", Ty::Num(-4.0, 4.0), MEDIA, true, "Stops lighter or darker"),
    f("highlights", Ty::Num(-1.0, 1.0), MEDIA, true, "Brightest parts only"),
    f("shadows", Ty::Num(-1.0, 1.0), MEDIA, true, "Darkest parts only"),
    f("tint", Ty::Num(-1.0, 1.0), MEDIA, true, "Negative greener, positive pinker"),
    f("hue", Ty::Num(-180.0, 180.0), MEDIA, true, "Turns every colour around the wheel, in degrees"),
    f("lift", Ty::Paint, MEDIA, false, "Colour wheel for shadows; #808080 changes nothing"),
    f("gamma", Ty::Paint, MEDIA, false, "Colour wheel for middle tones; #808080 changes nothing"),
    f("gain", Ty::Paint, MEDIA, false, "Colour wheel for highlights; #808080 changes nothing"),
    f("curve", Ty::Curve, MEDIA, false, "Tone curve, e.g. \"0,0 0.25,0.18 0.75,0.82 1,1\""),
    f("lut", Ty::Str, MEDIA, false, "A .cube colour table in the project folder"),
    f("key", Ty::Paint, MEDIA, false, "Green screen: the colour to make transparent"),
    f("keyRange", Ty::Num(0.0, 1.0), MEDIA, true, "Green screen: how much around that colour goes. Default 0.35"),
    f("volume", Ty::Num(0.0, 4.0), SOUND, true, "1 is the file's own level"),
    f("fadeIn", Ty::Num(0.0, 600.0), SOUND, false, "Seconds"),
    f("fadeOut", Ty::Num(0.0, 600.0), SOUND, false, "Seconds"),
    f("duck", Ty::Bool, SOUND, false, "Dip under speech on other tracks"),
    f("words", Ty::Words, &["captions"], false, "[{t, d, w}] timed from the start of the clip"),
    f("style", Ty::Str, &["captions"], false, "Caption style; see `arcx styles`"),
    f("maxWords", Ty::Num(1.0, 20.0), &["captions"], false, "Most words on screen at once"),
    f("chart", Ty::One(&["bar", "column", "line", "donut"]), &["chart"], false, "Chart type"),
    f("data", Ty::Data, &["chart"], false, "[{label, value, color?}]"),
    f("from", Ty::Num(-1e15, 1e15), &["number"], false, "Counts from"),
    f("to", Ty::Num(-1e15, 1e15), &["number"], false, "Counts to"),
    f("decimals", Ty::Num(0.0, 8.0), &["number"], false, "Digits after the point"),
    f("prefix", Ty::Str, &["number"], false, "Text before the number"),
    f("suffix", Ty::Str, &["number"], false, "Text after the number"),
];

impl Field {
    pub fn applies_to(&self, kind: &str) -> bool {
        match kind {
            "camera" => CAMERA.contains(&self.name),
            "adjust" => ADJUST.contains(&self.name),
            _ if self.on.is_empty() => kind != "audio",
            _ => self.on.contains(&kind),
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Issue {
    pub path: String,
    pub problem: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fix: String,
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.problem)?;
        if self.fix.is_empty() { Ok(()) } else { write!(f, " ({})", self.fix) }
    }
}

impl Issue {
    fn new(path: String, problem: String, fix: impl Into<String>) -> Issue {
        Issue { path, problem, fix: fix.into() }
    }
}

const ROOT_KEYS: &[&str] =
    &["arcx", "name", "width", "height", "fps", "background", "duration", "vars", "tracks", "credits"];
const TRACK_KEYS: &[&str] = &["id", "name", "hidden", "muted", "locked", "clips"];
const CLIP_KEYS: &[&str] = &["id", "type", "start", "duration", "keys"];

pub fn validate(project: &Value) -> Vec<Issue> {
    let mut out = Vec::new();
    // Blanks are checked with their defaults in them.
    let mut filled = Value::Null;
    if crate::vars::any(project) {
        filled = project.clone();
        out.extend(crate::vars::fill(&mut filled, &Map::new()));
    }
    let project = if filled.is_null() { project } else { &filled };
    let Some(root) = project.as_object() else {
        return vec![Issue::new("project".into(), "must be a JSON object".into(), "")];
    };
    unknown_keys(root, ROOT_KEYS, "", &mut out);
    if root.get("arcx").and_then(Value::as_u64) != Some(1) {
        out.push(Issue::new("arcx".into(), "format version is missing or unknown".into(), "set \"arcx\": 1"));
    }
    for side in ["width", "height"] {
        let ok = root.get(side).and_then(Value::as_u64).is_some_and(|v| (16..=7680).contains(&v) && v % 2 == 0);
        if !ok {
            out.push(Issue::new(side.into(), "must be an even whole number from 16 to 7680".into(), "e.g. 1920 x 1080 or 1080 x 1920"));
        }
    }
    if let Some(v) = root.get("fps") { number(v, 1.0, 120.0, "fps", &mut out); }
    if let Some(v) = root.get("duration") { number(v, 0.01, 86400.0, "duration", &mut out); }
    if let Some(v) = root.get("background") { check(v, Ty::Paint, "background", &mut out); }

    let mut ids: Vec<&str> = Vec::new();
    match root.get("tracks") {
        None => {}
        Some(Value::Array(tracks)) => for (ti, track) in tracks.iter().enumerate() {
            let path = format!("tracks[{ti}]");
            let Some(map) = track.as_object() else {
                out.push(Issue::new(path, "must be an object with \"clips\"".into(), ""));
                continue;
            };
            unknown_keys(map, TRACK_KEYS, &path, &mut out);
            ids.extend(map.get("id").and_then(Value::as_str));
            for key in ["hidden", "muted", "locked"] {
                if let Some(v) = map.get(key) { check(v, Ty::Bool, &format!("{path}.{key}"), &mut out); }
            }
            match map.get("clips") {
                None => {}
                Some(Value::Array(clips)) => for (ci, clip) in clips.iter().enumerate() {
                    let path = format!("{path}.clips[{ci}]");
                    ids.extend(clip.get("id").and_then(Value::as_str));
                    validate_clip(clip, &path, &mut out);
                },
                Some(_) => out.push(Issue::new(format!("{path}.clips"), "must be a list".into(), "")),
            }
        },
        Some(_) => out.push(Issue::new("tracks".into(), "must be a list".into(), "")),
    }
    ids.retain(|id| !id.is_empty());
    ids.sort_unstable();
    for pair in ids.windows(2) {
        if pair[0] == pair[1] {
            out.push(Issue::new("tracks".into(), format!("id \"{}\" is used twice", pair[0]), "ids must be unique; leave one out to have it assigned"));
        }
    }
    out
}

pub fn validate_clip(clip: &Value, path: &str, out: &mut Vec<Issue>) {
    let Some(map) = clip.as_object() else {
        out.push(Issue::new(path.into(), "must be an object".into(), ""));
        return;
    };
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("");
    if !KINDS.contains(&kind) {
        out.push(Issue::new(format!("{path}.type"), format!("unknown clip type \"{kind}\""), suggest(kind, KINDS)));
        return;
    }
    if let Some(v) = map.get("start") { number(v, 0.0, 86400.0, &format!("{path}.start"), out); }
    match map.get("duration") {
        Some(v) => number(v, 0.001, 86400.0, &format!("{path}.duration"), out),
        None => out.push(Issue::new(format!("{path}.duration"), "missing".into(), "length in seconds")),
    }
    for (key, value) in map {
        if CLIP_KEYS.contains(&key.as_str()) { continue; }
        let at = format!("{path}.{key}");
        match FIELDS.iter().find(|f| f.name == key) {
            Some(field) if field.applies_to(kind) => check(value, field.ty, &at, out),
            Some(field) => {
                let on = if field.on.is_empty() { "clips with a picture".into() } else { field.on.join(", ") };
                out.push(Issue::new(at, format!("does nothing on a {kind} clip"), format!("only for: {on}")));
            }
            None => {
                let names: Vec<&str> = FIELDS.iter().filter(|f| f.applies_to(kind)).map(|f| f.name).chain(CLIP_KEYS.iter().copied()).collect();
                out.push(Issue::new(at, "unknown property".into(), suggest(key, &names)));
            }
        }
    }
    for need in match kind {
        "text" => &["text"][..],
        "image" | "video" | "audio" | "project" => &["src"],
        "captions" => &["words"],
        "chart" => &["data"],
        "number" => &["to"],
        _ => &[],
    } {
        if !map.contains_key(*need) {
            out.push(Issue::new(format!("{path}.{need}"), format!("a {kind} clip needs this"), ""));
        }
    }
    if let Some(keys) = map.get("keys") { validate_keys(keys, kind, path, out); }
}

fn validate_keys(keys: &Value, kind: &str, path: &str, out: &mut Vec<Issue>) {
    let Some(map) = keys.as_object() else {
        out.push(Issue::new(format!("{path}.keys"), "must map a property to a list of keyframes".into(), "{\"x\": [{\"t\": 0, \"v\": 100}, {\"t\": 1, \"v\": 500}]}"));
        return;
    };
    for (name, list) in map {
        let at = format!("{path}.keys.{name}");
        let field = FIELDS.iter().find(|f| f.name == name && f.animates && f.applies_to(kind));
        let Some(field) = field else {
            let names: Vec<&str> = FIELDS.iter().filter(|f| f.animates && f.applies_to(kind)).map(|f| f.name).collect();
            out.push(Issue::new(at, format!("cannot be animated on a {kind} clip"), suggest(name, &names)));
            continue;
        };
        let Some(list) = list.as_array().filter(|l| !l.is_empty()) else {
            out.push(Issue::new(at, "must be a list of {t, v, ease?}".into(), ""));
            continue;
        };
        let mut last = f64::NEG_INFINITY;
        for (i, key) in list.iter().enumerate() {
            let at = format!("{at}[{i}]");
            match key.get("t").and_then(Value::as_f64) {
                Some(t) if t >= last => last = t,
                Some(_) => out.push(Issue::new(format!("{at}.t"), "keyframes must be in time order".into(), "")),
                None => out.push(Issue::new(format!("{at}.t"), "missing time in seconds".into(), "")),
            }
            match key.get("v") {
                Some(v) => check(v, field.ty, &format!("{at}.v"), out),
                None => out.push(Issue::new(format!("{at}.v"), "missing value".into(), "")),
            }
            if let Some(e) = key.get("ease") { check_ease(e, &format!("{at}.ease"), out); }
        }
    }
}

fn unknown_keys(map: &Map<String, Value>, known: &[&str], path: &str, out: &mut Vec<Issue>) {
    for key in map.keys().filter(|k| !known.contains(&k.as_str())) {
        let at = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
        out.push(Issue::new(at, "unknown property".into(), suggest(key, known)));
    }
}

fn number(v: &Value, min: f64, max: f64, path: &str, out: &mut Vec<Issue>) {
    if !v.as_f64().is_some_and(|n| (min..=max).contains(&n)) {
        out.push(Issue::new(path.into(), format!("{v} is not a number from {min} to {max}"), ""));
    }
}

fn check_ease(v: &Value, path: &str, out: &mut Vec<Issue>) {
    let name = v.as_str().unwrap_or("");
    if !anim::is_ease(name) {
        out.push(Issue::new(path.into(), format!("unknown ease {v}"), suggest(name, anim::EASES)));
    }
}

fn check(v: &Value, ty: Ty, path: &str, out: &mut Vec<Issue>) {
    let mut bad = |problem: String, fix: String| out.push(Issue::new(path.into(), problem, fix));
    match ty {
        Ty::Num(min, max) => number(v, min, max, path, out),
        Ty::Bool => if !v.is_boolean() { bad(format!("{v} is not true or false"), String::new()) },
        Ty::Str => if !v.is_string() { bad(format!("{v} is not text"), String::new()) },
        Ty::Len => {
            let ok = v.is_number() || v.as_str().is_some_and(|s| {
                let s = s.trim();
                s.strip_suffix('%').or(s.strip_suffix("px")).unwrap_or(s).trim().parse::<f32>().is_ok_and(f32::is_finite)
            });
            if !ok { bad(format!("{v} is not a length"), "a number of px, or \"50%\"".into()) }
        }
        Ty::Paint => if v.as_str().and_then(crate::paint::parse).is_none() {
            bad(format!("{v} is not a colour"), "\"#rrggbb\", \"#rrggbbaa\", a CSS colour name, or \"linear(90, #a, #b)\"".into())
        },
        Ty::Shadow => if v.as_str().and_then(crate::paint::shadow).is_none() {
            bad(format!("{v} is not a shadow"), "\"dx dy blur color\", e.g. \"0 8 24 #00000080\"".into())
        },
        Ty::One(options) => {
            let s = v.as_str().unwrap_or("");
            if !options.contains(&s) { bad(format!("{v} is not an option"), suggest(s, options)) }
        }
        Ty::Move(options) => {
            let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
            if !options.contains(&kind) { bad(format!("unknown type \"{kind}\""), suggest(kind, options)); }
            if let Some(d) = v.get("duration") { number(d, 0.0, 60.0, &format!("{path}.duration"), out); }
            if let Some(e) = v.get("ease") { check_ease(e, &format!("{path}.ease"), out); }
        }
        Ty::Words => {
            let ok = v.as_array().is_some_and(|l| l.iter().all(|w| w["t"].is_number() && w["d"].is_number() && w["w"].is_string()));
            if !ok { bad("must be a list of {t, d, w}".into(), "[{\"t\": 0, \"d\": 0.3, \"w\": \"Hello\"}]".into()) }
        }
        Ty::Curve => if v.as_str().and_then(crate::look::curve).is_none() {
            bad(format!("{v} is not a curve"), "2 to 16 points from left to right, each 0 to 1: \"0,0 0.5,0.6 1,1\"".into())
        },
        Ty::Effects => {
            let names: Vec<&str> = crate::look::EFFECTS.iter().map(|e| e.id).collect();
            let Some(list) = v.as_array() else { return bad("must be a list of effects".into(), "[{\"type\": \"grain\", \"amount\": 0.4}]".into()) };
            for (i, e) in list.iter().enumerate() {
                let kind = e["type"].as_str().unwrap_or("");
                if !names.contains(&kind) { bad(format!("unknown effect \"{kind}\""), suggest(kind, &names)); }
                if !e["amount"].is_null() && !e["amount"].as_f64().is_some_and(|a| (0.0..=1.0).contains(&a)) { bad(format!("effect {i}: amount must be from 0 to 1"), String::new()); }
                if !e["color"].is_null() && e["color"].as_str().and_then(crate::paint::color).is_none() { bad(format!("effect {i}: {} is not a colour", e["color"]), "\"#rrggbb\"".into()); }
            }
        }
        Ty::Data => {
            let ok = v.as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|d| d["label"].is_string() && d["value"].is_number()));
            if !ok { bad("must be a list of {label, value}".into(), "[{\"label\": \"2025\", \"value\": 42}]".into()) }
        }
    }
}

/// "did you mean" for near misses, otherwise the list of options.
fn suggest(got: &str, options: &[&str]) -> String {
    let near = options.iter().map(|o| (distance(&got.to_lowercase(), &o.to_lowercase()), o)).min();
    match near {
        Some((d, o)) if !got.is_empty() && d <= 1 + got.len() / 4 => format!("did you mean \"{o}\"?"),
        _ => format!("one of: {}", options.join(", ")),
    }
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_clip(clip: Value) -> Value {
        json!({"arcx": 1, "width": 1920, "height": 1080, "tracks": [{"clips": [clip]}]})
    }

    #[test]
    fn loads_a_small_project_and_assigns_ids() {
        let src = with_clip(json!({"type": "text", "text": "Hi", "start": 1, "duration": 2.5, "x": "50%"}));
        let p = Project::parse(&src.to_string()).unwrap();
        assert_eq!(p.tracks[0].clips[0].id, "text1");
        assert_eq!(p.length(), 3.5);
        assert_eq!(p.frames(), 105);
        assert_eq!(Project::parse(&p.to_json()).unwrap(), p, "saving and loading changes nothing");
    }

    #[test]
    fn reports_every_problem_with_a_suggestion() {
        let src = with_clip(json!({"type": "text", "text": "Hi", "duration": 2, "colour": "red", "opacty": 1, "size": -4, "src": "a.png", "enter": {"type": "raise"}}));
        let issues = validate(&src);
        let fix = |end: &str| issues.iter().find(|i| i.path.ends_with(end)).unwrap_or_else(|| panic!("{end}: {issues:?}")).fix.clone();
        assert!(fix(".opacty").contains("opacity"));
        assert!(fix(".enter").contains("rise"));
        assert!(fix(".src").contains("image"));
        fix(".size");
        fix(".colour");
        assert_eq!(issues.len(), 5);
    }

    #[test]
    fn thousands_of_clips_get_names_quickly_and_in_order() {
        let mut clips: Vec<Value> = (0..20_000).map(|i| json!({"type": "text", "text": "x", "start": i, "duration": 1})).collect();
        clips[5]["id"] = json!("text2");
        let mut p = json!({"arcx": 1, "tracks": [{"clips": clips}]});
        let began = std::time::Instant::now();
        assign_ids(&mut p);
        let ids: Vec<&str> = p["tracks"][0]["clips"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
        assert_eq!((&ids[..7], ids[19_999]), (&["text1", "text3", "text4", "text5", "text6", "text2", "text7"][..], "text20000"));
        assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
    }

    #[test]
    fn duplicate_ids_are_caught() {
        let src = json!({"arcx": 1, "width": 64, "height": 64, "tracks": [
            {"clips": [{"id": "a", "type": "shape", "duration": 1}, {"id": "a", "type": "shape", "duration": 1}]}]});
        assert_eq!(validate(&src).len(), 1);
    }

    /// The struct and the table must describe the same properties.
    #[test]
    fn field_table_matches_the_clip_struct() {
        let source = include_str!("project.rs");
        let body = source.split("\nclip! {").nth(1).unwrap().split("\n}").next().unwrap();
        let mut in_struct: Vec<String> = body.split(',').filter_map(|p| p.split_once(':')).map(|(n, _)| {
            let mut out = String::new();
            let mut up = false;
            for ch in n.trim().trim_start_matches("r#").chars() {
                if ch == '_' { up = true } else if up { out.extend(ch.to_uppercase()); up = false } else { out.push(ch) }
            }
            out
        }).collect();
        let mut in_table: Vec<String> = FIELDS.iter().map(|f| f.name.to_string()).collect();
        in_struct.sort();
        in_table.sort();
        assert_eq!(in_struct, in_table);
    }

    #[test]
    fn keyframes_override_plain_values() {
        let src = with_clip(json!({"type": "shape", "duration": 2, "x": 5, "keys": {"x": [{"t": 0, "v": 0, "ease": "linear"}, {"t": 2, "v": "100%", "ease": "linear"}]}}));
        let p = Project::parse(&src.to_string()).unwrap();
        let c = &p.tracks[0].clips[0];
        assert!((c.at("x", 1.0, Some(5.0), 0.0, 1920.0) - 960.0).abs() < 0.01);
        assert_eq!(c.at("y", 1.0, Some(7.0), 0.0, 1080.0), 7.0);
    }

    #[test]
    fn a_project_from_before_the_new_name_still_opens() {
        let p = Project::parse(&json!({"kadr": 1, "width": 64, "height": 64, "tracks": []}).to_string()).unwrap();
        assert_eq!(p.arcx, 1);
        assert!(p.to_json().contains("\"arcx\"") && !p.to_json().contains("kadr"));
        let dir = std::env::temp_dir().join(format!("arcx-name-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".kadr/undo")).unwrap();
        assert!(own_folder(&dir).join("undo").is_dir() && !dir.join(".kadr").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
