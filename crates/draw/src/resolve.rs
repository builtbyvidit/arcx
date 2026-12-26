//! Works out what is on screen at one moment: which clips, where, and in what
//! state. No drawing happens here, which makes it cheap to tell that two
//! frames are identical and to find the clip under the pointer.

use crate::captions;
use crate::space::{focal, Space, View};
use arcx_core::anim::ease;
use arcx_core::project::{Clip, Move, Project, Track};

/// How reveal effects treat the words of a text clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reveal { Letters, Words, LettersRise, LettersDrop }

/// Everything about a clip that depends on time, in project pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<'a> {
    pub clip: &'a Clip,
    /// Seconds into the clip.
    pub t: f64,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub rotation: f32,
    pub opacity: f32,
    pub blur: f32,
    /// Share of the clip uncovered from the left; 1 is all of it.
    pub wipe: f32,
    /// Seconds of reveal so far, for text that arrives in pieces.
    pub reveal: Option<(Reveal, f32, f32)>,
    /// Part of the frame it may draw on: x, y, w, h.
    pub window: Option<(f32, f32, f32, f32)>,
    /// Shape uncovering it during a transition, and how far along that is.
    pub uncover: Option<(&'static str, f32)>,
    /// Effects a transition adds to the clip's own.
    pub extra: Vec<(&'static str, f32)>,
    pub space: Space,
}

pub fn clips_at<'a>(project: &'a Project, t: f64) -> Vec<Item<'a>> {
    let (fw, fh) = (project.width as f32, project.height as f32);
    let mut out = Vec::new();
    for (n, track) in project.tracks.iter().enumerate().filter(|(_, t)| !t.hidden) {
        let from = out.len();
        // The time comes first: it rules out nearly every clip of a long film.
        let shown = |c: &&Clip| t >= c.start && t < c.end() && (c.has_picture() || c.kind == "adjust" && c.hidden != Some(true));
        for clip in track.clips.iter().filter(shown) {
            let handover = clip.transition.as_ref().and_then(|m| Some((m, before(track, clip)?)));
            match handover {
                Some((m, previous)) if t < clip.start + length(m, 0.5) => {
                    let p = ease(m.ease.as_deref().unwrap_or("inOut"), ((t - clip.start) / length(m, 0.5)) as f32);
                    let mut a = item(previous, previous.duration - 1e-4 + (t - clip.start), fw, fh, true);
                    let mut b = item(clip, t - clip.start, fw, fh, true);
                    hand_over(&m.kind, p, &mut a, &mut b, fw, fh);
                    out.extend([a, b]);
                }
                _ => out.push(item(clip, t - clip.start, fw, fh, false)),
            }
        }
        let view = project.tracks[n + 1..].iter().filter(|t| !t.hidden).flat_map(|t| &t.clips)
            .find(|c| t >= c.start && t < c.end() && c.kind == "camera" && c.hidden != Some(true)).map(|c| view(c, t - c.start, fw, fh));
        for i in &mut out[from..] { i.space.view = view; flatten(i, fw, fh); }
    }
    out.retain(|i| i.opacity > 0.002 && i.scale > 0.0005 && i.wipe > 0.0);
    out
}

fn view(c: &Clip, t: f64, fw: f32, fh: f32) -> View {
    View {
        x: c.at("x", t, c.x.as_ref().map(|v| v.px(fw)), fw / 2.0, fw), y: c.at("y", t, c.y.as_ref().map(|v| v.px(fh)), fh / 2.0, fh),
        z: c.at("z", t, c.z, 0.0, 1.0), scale: c.at("scale", t, c.scale, 1.0, 1.0), rotation: c.at("rotation", t, c.rotation, 0.0, 1.0),
        tilt: (c.at("tiltX", t, c.tilt_x, 0.0, 1.0), c.at("tiltY", t, c.tilt_y, 0.0, 1.0)),
    }
}

/// Depth without any tilt is only a change of size and position, which the
/// ordinary, faster way of drawing handles.
fn flatten(i: &mut Item, fw: f32, fh: f32) {
    if i.clip.kind == "adjust" || i.space == Space::default() || !i.space.is_flat() { return; }
    let p = i.space.place(fw, fh, (i.x, i.y), [0.0; 3]);
    let f = focal(fw, fh);
    if f - p[2] < f * 0.05 { i.opacity = 0.0; return; }
    let near = f / (f - p[2]);
    (i.x, i.y) = (fw / 2.0 + p[0] * near, fh / 2.0 + p[1] * near);
    i.scale *= near * i.space.view.map_or(1.0, |v| v.scale);
    i.rotation -= i.space.view.map_or(0.0, |v| v.rotation);
    i.space = Space::default();
}

/// The clip that ends where this one starts.
fn before<'a>(track: &'a Track, clip: &Clip) -> Option<&'a Clip> {
    track.clips.iter().find(|c| c.has_picture() && c.id != clip.id && (c.end() - clip.start).abs() < 0.021)
}

fn length(m: &Move, default: f64) -> f64 { m.duration.unwrap_or(default).max(1e-3) }

fn hand_over<'a>(kind: &str, p: f32, a: &mut Item<'a>, b: &mut Item<'a>, fw: f32, fh: f32) {
    // Strongest in the middle, nothing at either end.
    let peak = 1.0 - (p * 2.0 - 1.0).abs();
    // Some transitions swap the pictures at the height of the disturbance.
    let swap = |a: &mut Item, b: &mut Item| if p < 0.5 { b.opacity = 0.0 } else { a.opacity = 0.0 };
    match kind {
        "dip" => { a.opacity *= (1.0 - p * 2.0).max(0.0); b.opacity *= (p * 2.0 - 1.0).max(0.0); }
        "flash" => { swap(a, b); for i in [&mut *a, &mut *b] { i.extra.push(("white", peak)); } }
        "wipeLeft" => b.window = Some((fw * (1.0 - p), 0.0, fw * p, fh)),
        "wipeRight" => b.window = Some((0.0, 0.0, fw * p, fh)),
        "wipeUp" => b.window = Some((0.0, fh * (1.0 - p), fw, fh * p)),
        "wipeDown" => b.window = Some((0.0, 0.0, fw, fh * p)),
        "diagonal" => b.uncover = Some(("diagonal", p)), "circle" => b.uncover = Some(("circle", p)), "clock" => b.uncover = Some(("clock", p)),
        "split" => b.uncover = Some(("split", p)), "blinds" => b.uncover = Some(("blinds", p)),
        "blocks" => b.uncover = Some(("blocks", p)), "dissolve" => b.uncover = Some(("dissolve", p)),
        "pushLeft" | "whipLeft" => { a.x -= fw * p; b.x += fw * (1.0 - p); }
        "pushRight" | "whipRight" => { a.x += fw * p; b.x -= fw * (1.0 - p); }
        "pushUp" => { a.y -= fh * p; b.y += fh * (1.0 - p); }
        "pushDown" => { a.y += fh * p; b.y -= fh * (1.0 - p); }
        "coverLeft" => { a.x -= fw * 0.25 * p; b.x += fw * (1.0 - p); }
        "coverUp" => { a.y -= fh * 0.25 * p; b.y += fh * (1.0 - p); }
        // Only the picture on top changes size, and never below full, so no edge shows.
        "zoom" => { a.scale *= 1.0 + 0.8 * p; a.opacity *= 1.0 - p; std::mem::swap(a, b); }
        "zoomOut" => { b.scale *= 1.8 - 0.8 * p; b.opacity *= p; }
        "spin" => {
            swap(a, b);
            // Large enough that the corners never show.
            a.rotation += 60.0 * p; b.rotation -= 60.0 * (1.0 - p);
            for i in [&mut *a, &mut *b] { i.scale *= 1.0 + peak * 0.9; i.extra.push(("zoomBlur", peak)); }
        }
        "blur" => {
            let unit = fw.min(fh) / 1080.0;
            a.blur += 60.0 * unit * p; b.blur += 60.0 * unit * (1.0 - p);
            b.opacity *= p;
        }
        "pixelate" => { swap(a, b); for i in [&mut *a, &mut *b] { i.extra.push(("pixelate", peak)); } }
        "glitch" => { swap(a, b); for i in [&mut *a, &mut *b] { i.extra.push(("glitch", (peak * 1.6).min(1.0))); } }
        "flip" => { swap(a, b); a.space.turn.1 = -180.0 * p; b.space.turn.1 = 180.0 * (1.0 - p); }
        "cube" => {
            a.space.turn.1 = -90.0 * p; b.space.turn.1 = 90.0 * (1.0 - p);
            for i in [&mut *a, &mut *b] { i.space.axis = fw / 2.0; }
            // The face turning towards us has to be drawn last.
            if p < 0.5 { std::mem::swap(a, b); }
        }
        _ => b.opacity *= p,
    }
    if kind.starts_with("whip") { for i in [&mut *a, &mut *b] { i.extra.push(("smear", peak)); } }
}

fn item<'a>(clip: &'a Clip, t: f64, fw: f32, fh: f32, handover: bool) -> Item<'a> {
    let half = (fw / 2.0, fh / 2.0);
    let mut i = Item {
        clip, t,
        x: clip.at("x", t, clip.x.as_ref().map(|v| v.px(fw)), half.0, fw),
        y: clip.at("y", t, clip.y.as_ref().map(|v| v.px(fh)), half.1, fh),
        scale: clip.at("scale", t, clip.scale, 1.0, 1.0),
        rotation: clip.at("rotation", t, clip.rotation, 0.0, 1.0),
        opacity: clip.at("opacity", t, clip.opacity, 1.0, 1.0).clamp(0.0, 1.0),
        blur: clip.at("blur", t, clip.blur, 0.0, 1.0),
        wipe: 1.0, reveal: None, window: None, uncover: None, extra: Vec::new(),
        space: Space { tilt: (clip.at("tiltX", t, clip.tilt_x, 0.0, 1.0), clip.at("tiltY", t, clip.tilt_y, 0.0, 1.0)), z: clip.at("z", t, clip.z, 0.0, 1.0), ..Default::default() },
    };
    let unit = fw.min(fh) / 1080.0;
    if let (Some(m), false) = (&clip.enter, handover) {
        let d = length(m, default_length(&m.kind, true)).min(clip.duration);
        if let Some(r) = reveal(&m.kind) { i.reveal = Some((r, t as f32, d as f32)); }
        else if t < d { arrive(&m.kind, ease(m.ease.as_deref().unwrap_or(default_ease(&m.kind)), (t / d) as f32), &mut i, unit); }
    }
    if let (Some(m), false) = (&clip.exit, handover) {
        let d = length(m, default_length(&m.kind, false)).min(clip.duration);
        let left = clip.duration - t;
        // An exit is the entrance run backwards, on an accelerating curve.
        if left < d {
            let p = 1.0 - ease(m.ease.as_deref().unwrap_or("in"), (1.0 - left / d) as f32);
            arrive(if reveal(&m.kind).is_some() { "fade" } else { &m.kind }, p, &mut i, unit);
        }
    }
    i
}

fn reveal(kind: &str) -> Option<Reveal> {
    match kind { "typewriter" => Some(Reveal::Letters), "words" => Some(Reveal::Words), "letters" => Some(Reveal::LettersRise), "letterDrop" => Some(Reveal::LettersDrop), _ => None }
}

/// Exits take about 70% as long as entrances.
fn default_length(kind: &str, enter: bool) -> f64 {
    let d = match kind { "typewriter" => 1.2, "words" | "letters" | "letterDrop" => 0.9, "wipe" | "flip" | "turn" => 0.6, "pop" => 0.45, "swing" => 0.9, "stamp" => 0.28, "fade" => 0.35, _ => 0.5 };
    if enter { d } else { d.min(0.6) * 0.7 }
}

fn default_ease(kind: &str) -> &'static str {
    match kind { "pop" | "swing" => "spring", "stamp" => "in", "wipe" => "inOutQuart", "fade" => "out", _ => "outQuart" }
}

/// Puts an item `p` of the way into place; `p == 1` leaves it untouched.
fn arrive(kind: &str, p: f32, i: &mut Item, unit: f32) {
    let rest = 1.0 - p;
    let quick = (p * 1.8).clamp(0.0, 1.0);
    match kind {
        "none" => {}
        "rise" => { i.y += 56.0 * unit * rest; i.opacity *= quick; }
        "drop" => { i.y -= 56.0 * unit * rest; i.opacity *= quick; }
        "slideLeft" => { i.x += 140.0 * unit * rest; i.opacity *= quick; }
        "slideRight" => { i.x -= 140.0 * unit * rest; i.opacity *= quick; }
        "grow" => { i.scale *= 0.86 + 0.14 * p; i.opacity *= quick; }
        "shrink" => { i.scale *= 1.16 - 0.16 * p; i.opacity *= quick; }
        "pop" => { i.scale *= (0.55 + 0.45 * p).max(0.0); i.opacity *= (p * 3.0).clamp(0.0, 1.0); }
        "flip" => { i.space.tilt.0 -= 90.0 * rest; i.opacity *= quick; }
        "turn" => { i.space.tilt.1 += 85.0 * rest; i.opacity *= quick; }
        "swing" => { i.rotation -= 24.0 * rest; i.opacity *= (p * 3.0).clamp(0.0, 1.0); }
        "stamp" => { i.scale *= 1.0 + 1.1 * rest; i.opacity *= p.clamp(0.0, 1.0); }
        "spin" => { i.rotation -= 200.0 * rest; i.scale *= (0.3 + 0.7 * p).max(0.0); i.opacity *= quick; }
        "wipe" => i.wipe = p.clamp(0.0, 1.0),
        "blur" => { i.blur += 26.0 * unit * rest; i.opacity *= p.clamp(0.0, 1.0); }
        _ => i.opacity *= p.clamp(0.0, 1.0),
    }
}

/// True when the clip looks different from one frame to the next even though
/// its position and opacity are unchanged.
fn inner_state(i: &Item, fps: f64) -> u64 {
    let c = i.clip;
    let frame = (i.t * fps).round() as u64;
    let animated = |names: &[&str]| names.iter().any(|n| c.keys.get(*n).is_some_and(|k| k.last().is_some_and(|k| i.t <= k.t + 1.0 / fps)));
    let moving = match c.kind.as_str() {
        "video" | "project" => true,
        "number" => i.t < count_length(c) + 1.0 / fps,
        "chart" => i.t < 1.6,
        "captions" => captions_moving(c, i.t),
        _ => false,
    };
    let lively = i.extra.iter().any(|(k, _)| *k == "glitch")
        || c.effects.iter().flatten().any(|e| e.amount > 0.0 && arcx_core::look::effect(&e.kind).is_some_and(|k| k.moves));
    let revealing = i.reveal.is_some_and(|(_, t, d)| t <= d + 0.1);
    if moving || revealing || animated(&["w", "h", "size", "strokeWidth", "radius", "draw", "focusX", "focusY", "brightness", "contrast", "saturation", "temperature", "vignette",
        "exposure", "highlights", "shadows", "tint", "hue", "keyRange", "feather", "extrude", "mix"]) || lively {
        frame + 1
    } else if c.kind == "captions" { 1 << 40 | caption_page(c, i.t) as u64 } else { 0 }
}

pub fn count_length(c: &Clip) -> f64 { (c.duration * 0.7).min(1.8) }

fn caption_page(c: &Clip, t: f64) -> usize {
    let words = c.words.as_deref().unwrap_or(&[]);
    words.partition_point(|w| w.t <= t)
}

/// Captions move for a moment after each word; `sweep` and `type` move all through it.
fn captions_moving(c: &Clip, t: f64) -> bool {
    let words = c.words.as_deref().unwrap_or(&[]);
    let n = words.partition_point(|w| w.t <= t + 0.05);
    // A phrase leaves on its own timing, so stay on the safe side near ends.
    let near = |at: f64| t >= at - 0.1 && t <= at + 0.75;
    let full = c.style.as_deref().and_then(captions::style).is_some_and(|s| matches!(s.spoken, captions::Spoken::Sweep | captions::Spoken::Type));
    n.checked_sub(1).is_some_and(|i| near(words[i].t) || near(words[i].t + words[i].d) || full && t <= words[i].t + words[i].d + 0.75)
}

/// One hash per layer, each covering that layer and every one below it.
pub fn prefix_hashes(items: &[Item], fps: f64, seed: u64) -> Vec<u64> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut h);
    items.iter().map(|i| {
        i.clip.id.hash(&mut h);
        for v in [i.x, i.y, i.scale, i.rotation, i.opacity, i.blur, i.wipe] { v.to_bits().hash(&mut h); }
        if i.space != Space::default() {
            let s = &i.space;
            for v in [s.tilt.0, s.tilt.1, s.z, s.turn.0, s.turn.1, s.axis] { v.to_bits().hash(&mut h); }
            if let Some(c) = s.view { for v in [c.x, c.y, c.z, c.scale, c.rotation, c.tilt.0, c.tilt.1] { v.to_bits().hash(&mut h); } }
        }
        for (kind, amount) in i.extra.iter().chain(&i.uncover) { (kind, amount.to_bits()).hash(&mut h); }
        if let Some((x, y, w, k)) = i.window { for v in [x, y, w, k] { v.to_bits().hash(&mut h); } }
        inner_state(i, fps).hash(&mut h);
        h.finish()
    }).collect()
}

/// Frames of one project with the same fingerprint look the same.
pub fn fingerprint(project: &Project, t: f64) -> u64 {
    prefix_hashes(&clips_at(project, t), project.fps, 0).last().copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project(clips: serde_json::Value) -> Project {
        Project::parse(&json!({"arcx": 1, "width": 1080, "height": 1080, "tracks": [{"clips": clips}]}).to_string()).unwrap()
    }

    #[test]
    fn a_camera_moves_what_is_below_it_and_nothing_else() {
        let p = Project::parse(&json!({"arcx": 1, "width": 1000, "height": 1000, "tracks": [
            {"clips": [{"type": "shape", "x": 600, "duration": 2}]},
            {"clips": [{"type": "camera", "duration": 2, "z": 700, "x": 600}]},
            {"clips": [{"type": "shape", "x": 600, "duration": 2}]}]}).to_string()).unwrap();
        let items = clips_at(&p, 0.5);
        assert_eq!(items.len(), 2);
        assert!((items[0].x - 500.0).abs() < 0.01 && (items[0].scale - 2.0).abs() < 1e-4, "half the way to the picture doubles it");
        assert_eq!((items[1].x, items[1].scale), (600.0, 1.0));
    }

    #[test]
    fn a_still_stretch_has_one_fingerprint() {
        let p = project(json!([{"type": "text", "text": "Hi", "start": 0, "duration": 4, "enter": {"type": "rise", "duration": 0.5}, "exit": {"type": "fade", "duration": 0.4}}]));
        assert_ne!(fingerprint(&p, 0.1), fingerprint(&p, 0.2));
        assert_eq!(fingerprint(&p, 1.0), fingerprint(&p, 3.0));
        assert_ne!(fingerprint(&p, 3.7), fingerprint(&p, 3.8));
    }

    #[test]
    fn entrances_end_exactly_in_place() {
        for kind in arcx_core::project::MOVES {
            let p = project(json!([{"type": "text", "text": "Hi", "start": 0, "duration": 4, "enter": {"type": kind, "duration": 0.5}}]));
            let after = &clips_at(&p, 0.5)[0];
            assert_eq!((after.x, after.y, after.scale, after.opacity, after.blur, after.wipe, after.rotation), (540.0, 540.0, 1.0, 1.0, 0.0, 1.0, 0.0), "{kind}");
            assert_eq!(after.space, Space::default(), "{kind}");
        }
    }

    #[test]
    fn transitions_show_both_clips_then_one() {
        for kind in arcx_core::project::TRANSITIONS {
            let p = project(json!([{"type": "shape", "start": 0, "duration": 1}, {"type": "shape", "start": 1, "duration": 1, "transition": {"type": kind, "duration": 0.4}}]));
            assert_eq!(clips_at(&p, 0.9).len(), 1);
            let mid = clips_at(&p, 1.1).len();
            assert!(if ["dip", "flash", "spin", "pixelate", "glitch", "flip"].contains(kind) { mid == 1 } else { mid == 2 }, "{kind}: {mid}");
            assert_eq!(clips_at(&p, 1.5).len(), 1);
        }
    }
}
