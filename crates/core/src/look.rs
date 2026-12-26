//! The effects and colour filters a clip can have. How each is drawn lives in
//! `arcx-draw`; this is the list that files, menus and agents share.

pub struct Effect {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Used when the clip gives no colour; empty when the effect takes none.
    pub color: &'static str,
    /// Looks different on every frame even when nothing else changes.
    pub moves: bool,
}

const fn e(id: &'static str, name: &'static str, about: &'static str, color: &'static str, moves: bool) -> Effect { Effect { id, name, about, color, moves } }

pub const EFFECTS: &[Effect] = &[
    e("glow", "Glow", "Bright parts bleed light", "", false),
    e("dream", "Dream", "Soft haze over a sharp picture", "", false),
    e("aura", "Aura", "Coloured light around text, shapes and cut-outs", "#5CC8FF", false),
    e("chroma", "Colour split", "Red and blue drift apart, like a cheap lens", "", false),
    e("glitch", "Glitch", "Bursts of torn, shifted strips", "", true),
    e("vhs", "Tape", "Worn video tape: bleeding colour, noise, tracking", "", true),
    e("scanlines", "Scan lines", "The rows of an old screen", "", false),
    e("grain", "Grain", "Fine film grain", "", true),
    e("film", "Old film", "Grain, scratches, dust and unsteady light", "", true),
    e("flicker", "Flicker", "Uneven light", "", true),
    e("pixelate", "Pixels", "Large square blocks; also hides faces and plates", "", false),
    e("halftone", "Newsprint", "Printed dots on paper", "", false),
    e("posterize", "Poster", "A few flat steps of colour", "", false),
    e("duotone", "Duotone", "Two inks, dark and coloured", "#FF6B4A", false),
    e("tint", "Wash", "One colour washed over the picture", "#F2B23E", false),
    e("invert", "Negative", "Colours reversed", "", false),
    e("ink", "Ink", "Hard black and white", "", false),
    e("sketch", "Pencil", "Drawn lines on paper", "", false),
    e("trace", "Traced light", "Glowing outlines on black", "#6CF0C2", false),
    e("emboss", "Emboss", "Pressed into grey metal", "", false),
    e("sharpen", "Sharpen", "Crisper detail", "", false),
    e("fisheye", "Fisheye", "Bulging lens", "", false),
    e("wave", "Wave", "Slow sideways sway, like under water", "", true),
    e("ripple", "Ripple", "Rings spreading from the middle", "", true),
    e("swirl", "Swirl", "Twisted around the middle", "", false),
    e("mirror", "Mirror", "Left half reflected on the right", "", false),
    e("kaleidoscope", "Kaleidoscope", "Six reflected wedges", "", false),
    e("tiles", "Tiles", "Repeated in a grid", "", false),
    e("zoomBlur", "Zoom blur", "Streaks out from the middle", "", false),
    e("smear", "Motion blur", "Sideways streaks", "", false),
    e("tiltShift", "Miniature", "Sharp band, soft above and below", "", false),
    e("shake", "Shake", "Hand-held camera jitter", "", true),
    e("leak", "Light leak", "Warm light drifting in from the edge", "#FF8A3D", true),
    e("spotlight", "Spotlight", "Dark except around the middle", "", false),
    e("letterbox", "Cinema bars", "Black bars above and below", "", false),
    e("snow", "Snow", "Falling flakes", "", true),
    e("rain", "Rain", "Driving streaks", "", true),
    e("motes", "Motes", "Floating points of soft light", "#FFE2B0", true),
    e("thermal", "Thermal", "Heat camera colours", "", false),
    e("night", "Night vision", "Green, noisy and round", "", true),
];

pub fn effect(id: &str) -> Option<&'static Effect> { EFFECTS.iter().find(|e| e.id == id) }

/// A colour grade: contrast, saturation and brightness of the middle tones,
/// then a colour added to the shadows and one to the lights.
pub struct Filter {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub contrast: f32,
    pub saturation: f32,
    pub gamma: f32,
    pub shadows: [f32; 3],
    pub lights: [f32; 3],
}

#[allow(clippy::too_many_arguments)]
const fn g(id: &'static str, name: &'static str, about: &'static str, contrast: f32, saturation: f32, gamma: f32, shadows: [f32; 3], lights: [f32; 3]) -> Filter {
    Filter { id, name, about, contrast, saturation, gamma, shadows, lights }
}

pub const FILTERS: &[Filter] = &[
    g("daylight", "Daylight", "Clean and a little brighter", 1.06, 1.08, 1.08, [0.0, 0.0, 0.01], [0.02, 0.02, 0.0]),
    g("harbour", "Harbour", "Teal shadows, orange skin", 1.12, 1.05, 1.0, [-0.05, 0.02, 0.07], [0.07, 0.02, -0.06]),
    g("amber", "Amber", "Low evening sun", 1.05, 1.1, 1.04, [0.03, 0.0, -0.03], [0.1, 0.05, -0.08]),
    g("fjord", "Fjord", "Cold, clear north light", 1.08, 0.85, 1.02, [-0.03, 0.0, 0.06], [-0.04, 0.01, 0.05]),
    g("attic", "Attic", "Faded print from a drawer", 0.82, 0.78, 1.06, [0.09, 0.06, 0.07], [0.03, 0.01, -0.05]),
    g("matte", "Matte", "Lifted blacks, quiet colour", 0.86, 0.9, 1.0, [0.07, 0.07, 0.08], [-0.02, -0.02, -0.02]),
    g("noir", "Noir", "Deep black and white", 1.45, 0.0, 0.94, [-0.03, -0.03, -0.03], [0.03, 0.03, 0.03]),
    g("silver", "Silver", "Soft black and white", 0.95, 0.0, 1.08, [0.03, 0.03, 0.04], [0.0, 0.0, 0.0]),
    g("parchment", "Parchment", "Warm brown monochrome", 0.98, 0.0, 1.04, [0.07, 0.03, -0.02], [0.05, 0.0, -0.13]),
    g("bleach", "Bleach", "Harsh, drained war-film look", 1.35, 0.45, 1.0, [-0.02, -0.01, 0.0], [0.03, 0.03, 0.01]),
    g("rosewater", "Rosewater", "Gentle pink light", 0.96, 0.98, 1.08, [0.04, 0.0, 0.03], [0.06, -0.01, 0.02]),
    g("moss", "Moss", "Damp woodland greens", 1.02, 0.9, 0.98, [-0.02, 0.03, -0.01], [0.01, 0.04, -0.05]),
    g("dusk", "Dusk", "Violet shadows, peach sky", 1.06, 1.05, 0.98, [0.03, -0.03, 0.09], [0.08, 0.01, -0.02]),
    g("arcade", "Arcade", "Electric magenta and cyan", 1.2, 1.35, 0.98, [0.06, -0.05, 0.12], [-0.03, 0.05, 0.08]),
    g("crossed", "Crossed", "Film in the wrong chemistry", 1.22, 1.15, 1.0, [-0.04, 0.0, 0.1], [0.05, 0.08, -0.1]),
    g("sherbet", "Sherbet", "Airy pastels", 0.8, 0.92, 1.18, [0.08, 0.06, 0.09], [0.0, 0.0, 0.01]),
    g("desert", "Desert", "Dry heat and dust", 1.1, 0.82, 1.03, [0.05, 0.02, -0.03], [0.08, 0.05, -0.05]),
    g("cellar", "Cellar", "Greenish, uneasy interiors", 1.14, 0.7, 0.92, [-0.03, 0.02, 0.0], [-0.01, 0.04, -0.03]),
    g("postcard", "Postcard", "Bold travel colour", 1.14, 1.32, 1.04, [0.0, 0.0, 0.02], [0.03, 0.02, -0.01]),
    g("overcast", "Overcast", "Flat grey calm", 0.9, 0.62, 1.03, [0.02, 0.03, 0.05], [-0.02, 0.0, 0.02]),
    g("candle", "Candle", "Dim, close and golden", 1.12, 0.95, 0.88, [0.02, -0.01, -0.04], [0.12, 0.05, -0.14]),
    g("chrome", "Chrome", "Hard, cool and glossy", 1.3, 0.88, 1.04, [-0.02, -0.01, 0.03], [0.0, 0.01, 0.04]),
    g("seventies", "Seventies", "Brown, yellow, slightly soft", 0.92, 0.88, 1.02, [0.07, 0.03, 0.0], [0.05, 0.04, -0.1]),
    g("moonlit", "Moonlit", "Day turned into night", 1.05, 0.5, 0.68, [-0.03, -0.01, 0.07], [-0.12, -0.05, 0.05]),
];

pub fn filter(id: &str) -> Option<&'static Filter> { FILTERS.iter().find(|f| f.id == id) }

/// Points of a tone curve, `"0,0 0.3,0.2 1,1"`: input to output, each 0 to 1.
pub fn curve(text: &str) -> Option<Vec<(f32, f32)>> {
    let points: Option<Vec<(f32, f32)>> = text.split_whitespace().map(|p| {
        let (x, y) = p.split_once(',')?;
        let (x, y) = (x.parse::<f32>().ok()?, y.parse::<f32>().ok()?);
        ((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)).then_some((x, y))
    }).collect();
    points.filter(|p| (2..=16).contains(&p.len()) && p.windows(2).all(|w| w[0].0 < w[1].0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{self, Project};

    #[test]
    fn the_lists_agree_and_are_checked() {
        assert!(FILTERS.iter().map(|f| f.id).eq(project::FILTERS.iter().copied()));
        for (i, e) in EFFECTS.iter().enumerate() {
            assert!(EFFECTS[..i].iter().all(|o| o.id != e.id));
            assert!(e.color.is_empty() || crate::paint::color(e.color).is_some());
        }
        let load = |clip: &str| Project::parse(&format!(r#"{{"arcx":1,"width":640,"height":360,"tracks":[{{"clips":[{clip}]}}]}}"#));
        let p = load(r#"{"type":"adjust","duration":2,"filter":"noir","effects":[{"type":"grain"}],"keys":{"mix":[{"t":0,"v":0},{"t":1,"v":1}]}}"#).unwrap();
        assert_eq!(p.tracks[0].clips[0].effects.as_ref().unwrap()[0].amount, 0.5);
        assert!(load(r#"{"type":"camera","duration":2,"z":200,"tiltY":10}"#).is_ok());
        assert!(load(r#"{"type":"camera","duration":2,"opacity":0.5}"#).is_err());
        assert!(load(r#"{"type":"adjust","duration":2,"curve":"0,0 0.5,0.7 1,1"}"#).is_ok());
        assert!(load(r#"{"type":"adjust","duration":2,"curve":"0,0 0.5"}"#).is_err());
        let issues = load(r#"{"type":"text","text":"a","duration":2,"effects":[{"type":"grian","amount":3}]}"#).unwrap_err();
        assert_eq!(issues.len(), 2);
        assert!(issues[0].fix.contains("grain"));
    }
}
