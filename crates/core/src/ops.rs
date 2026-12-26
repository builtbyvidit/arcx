//! Edit operations, shared by the command line, agents and the editor.
//!
//! A batch either applies completely or not at all, and the result is always a
//! valid project.

use crate::project::{self, Clip, Issue, Project, Track};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

pub const OPS: &[(&str, &str)] = &[
    ("add", "{track, clip}: put a clip on a track; the track is made if it does not exist"),
    ("set", "{id, props}: change properties of a clip; null removes one"),
    ("remove", "{ids, ripple?}: delete clips; ripple closes the gap"),
    ("move", "{id, start?, track?}: move a clip in time or to another track"),
    ("trim", "{id, start?, end?}: change where a clip starts or ends without moving its content"),
    ("split", "{id, t}: cut a clip in two"),
    ("addTrack", "{name?, id?, index?}: new track; later tracks draw on top"),
    ("setTrack", "{id, props}: rename, hide, mute or lock a track"),
    ("moveTrack", "{id, index}: change the drawing order"),
    ("removeTrack", "{id}: delete a track and its clips"),
    ("setProject", "{props}: name, width, height, fps, background, duration, vars"),
];

fn issue(n: usize, problem: impl Into<String>, fix: impl Into<String>) -> Vec<Issue> {
    vec![Issue { path: format!("ops[{n}]"), problem: problem.into(), fix: fix.into() }]
}

pub fn apply(project: &Project, ops: &[Value]) -> Result<Project, Vec<Issue>> {
    let mut p = project.clone();
    for (n, op) in ops.iter().enumerate() {
        p = one(p, op, n)?;
    }
    Ok(p)
}

/// Runs an edited copy through the same checks as a file from disk.
fn reload(value: Value, n: usize) -> Result<Project, Vec<Issue>> {
    Project::parse(&value.to_string()).map_err(|mut issues| {
        for i in &mut issues { i.path = format!("ops[{n}] {}", i.path); }
        issues
    })
}

/// Checks a clip as it will look with the project's blanks filled in.
fn check(p: &Project, clip: &Value, path: &str) -> Result<(), Vec<Issue>> {
    let mut filled = clip.clone();
    let mut issues = crate::vars::fill_clip(&mut filled, path, &p.vars);
    project::validate_clip(&filled, path, &mut issues);
    if issues.is_empty() { Ok(()) } else { Err(issues) }
}

/// The first name of the form "text7" that no track or clip has.
fn free_id(p: &Project, stem: &str) -> String {
    let used: HashSet<&str> = p.tracks.iter().flat_map(|t| std::iter::once(&t.id).chain(t.clips.iter().map(|c| &c.id)))
        .map(String::as_str).filter(|id| id.starts_with(stem)).collect();
    (1..).map(|n| format!("{stem}{n}")).find(|id| !used.contains(id.as_str())).expect("endless range")
}

fn merge(target: &mut Map<String, Value>, props: &Map<String, Value>) {
    for (k, v) in props {
        if v.is_null() { target.remove(k); } else { target.insert(k.clone(), v.clone()); }
    }
}

fn one(mut p: Project, op: &Value, n: usize) -> Result<Project, Vec<Issue>> {
    let name = op["op"].as_str().unwrap_or("");
    let text = |key: &str| op[key].as_str().ok_or_else(|| issue(n, format!("{name} needs \"{key}\""), usage(name)));
    let seconds = |key: &str| match &op[key] {
        Value::Null => Ok(None),
        v => v.as_f64().filter(|v| v.is_finite()).map(Some).ok_or_else(|| issue(n, format!("\"{key}\" must be a time in seconds"), "")),
    };
    let props = || op["props"].as_object().ok_or_else(|| issue(n, format!("{name} needs \"props\""), usage(name)));
    let clip_at = |p: &Project, id: &str| p.find(id).ok_or_else(|| {
        let ids: Vec<&str> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.as_str()).take(40).collect();
        issue(n, format!("there is no clip \"{id}\""), if ids.is_empty() { "the project has no clips yet".into() } else { format!("clips: {}", ids.join(", ")) })
    });
    let track_at = |p: &Project, id: &str| p.tracks.iter().position(|t| t.id == id).ok_or_else(|| {
        let ids: Vec<&str> = p.tracks.iter().map(|t| t.id.as_str()).collect();
        issue(n, format!("there is no track \"{id}\""), format!("tracks: {}", ids.join(", ")))
    });

    match name {
        "add" => {
            let mut clip = op["clip"].clone();
            let Some(map) = clip.as_object_mut() else { return Err(issue(n, "add needs \"clip\"", usage(name))) };
            map.entry("start").or_insert(json!(0));
            check(&p, &clip, &format!("ops[{n}].clip"))?;
            let track = op["track"].as_str().unwrap_or("");
            // The rest of the project is already checked, so a clip that joins an existing
            // track needs only a name. Reading everything again made long edits very slow.
            let at = if track.is_empty() { p.tracks.len().checked_sub(1) } else { p.tracks.iter().position(|t| t.id == track) };
            let id = clip["id"].as_str().unwrap_or("").to_string();
            let taken = !id.is_empty() && p.tracks.iter().any(|t| t.id == id || t.clips.iter().any(|c| c.id == id));
            if let (Some(at), false) = (at, taken) {
                if id.is_empty() { clip["id"] = json!(free_id(&p, clip["type"].as_str().unwrap_or("clip"))); }
                p.tracks[at].clips.push(serde_json::from_value(clip).map_err(|e| issue(n, e.to_string(), ""))?);
                return Ok(p);
            }
            let mut value = serde_json::to_value(&p).expect("project is plain data");
            let tracks = value["tracks"].as_array_mut().expect("tracks is a list");
            match at {
                Some(at) => tracks[at]["clips"].as_array_mut().expect("clips is a list").push(clip),
                None => tracks.push(json!({"id": track, "clips": [clip]})),
            }
            p = reload(value, n)?;
        }
        "set" => {
            let (ti, ci) = clip_at(&p, text("id")?)?;
            let changes = props()?;
            if let Some(id) = changes.get("id").and_then(Value::as_str) {
                if p.find(id).is_some_and(|at| at != (ti, ci)) { return Err(issue(n, format!("the id \"{id}\" is taken"), "")); }
            }
            let mut clip = serde_json::to_value(&p.tracks[ti].clips[ci]).expect("clip is plain data");
            merge(clip.as_object_mut().expect("clip is an object"), changes);
            check(&p, &clip, &format!("ops[{n}].props"))?;
            p.tracks[ti].clips[ci] = serde_json::from_value(clip).map_err(|e| issue(n, e.to_string(), ""))?;
        }
        "remove" => {
            let ids: Vec<&str> = match (&op["ids"], &op["id"]) {
                (Value::Array(l), _) => l.iter().filter_map(Value::as_str).collect(),
                (_, Value::String(id)) => vec![id],
                _ => return Err(issue(n, "remove needs \"ids\"", usage(name))),
            };
            for id in &ids { clip_at(&p, id)?; }
            for track in &mut p.tracks {
                let (gone, mut kept): (Vec<Clip>, Vec<Clip>) = std::mem::take(&mut track.clips).into_iter().partition(|c| ids.contains(&c.id.as_str()));
                if op["ripple"] == json!(true) {
                    for c in &mut kept { c.start -= gone.iter().filter(|g| g.start < c.start - 1e-9).map(|g| g.duration).sum::<f64>(); c.start = tidy(c.start.max(0.0)); }
                }
                track.clips = kept;
            }
        }
        "move" => {
            let (ti, ci) = clip_at(&p, text("id")?)?;
            let to = match op["track"].as_str() { Some(id) => track_at(&p, id)?, None => ti };
            let mut clip = p.tracks[ti].clips.remove(ci);
            if let Some(s) = seconds("start")? { clip.start = tidy(s.max(0.0)); }
            p.tracks[to].clips.push(clip);
        }
        "trim" => {
            let (ti, ci) = clip_at(&p, text("id")?)?;
            let clip = &mut p.tracks[ti].clips[ci];
            let (start, end) = (seconds("start")?.unwrap_or(clip.start), seconds("end")?.unwrap_or(clip.end()));
            trim(clip, start, end).map_err(|e| issue(n, e, ""))?;
        }
        "split" => {
            let id = text("id")?;
            let (ti, ci) = clip_at(&p, id)?;
            let t = seconds("t")?.ok_or_else(|| issue(n, "split needs \"t\"", usage(name)))?;
            let clip = &p.tracks[ti].clips[ci];
            if t <= clip.start + 1e-3 || t >= clip.end() - 1e-3 {
                return Err(issue(n, format!("{t} is not inside \"{id}\""), format!("between {} and {}", clip.start, clip.end())));
            }
            let (mut left, mut right) = (clip.clone(), clip.clone());
            trim(&mut left, clip.start, t).and_then(|_| trim(&mut right, t, clip.end())).map_err(|e| issue(n, e, ""))?;
            (left.exit, left.fade_out, right.enter, right.transition, right.fade_in) = (None, None, None, None, None);
            let stem = clip.id.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
            right.id = free_id(&p, &stem);
            p.tracks[ti].clips.splice(ci..=ci, [left, right]);
        }
        "addTrack" => {
            let mut id = op["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() { id = (1..).map(|k| format!("track{k}")).find(|c| p.tracks.iter().all(|t| t.id != *c)).expect("endless range"); }
            if p.tracks.iter().any(|t| t.id == id) { return Err(issue(n, format!("track \"{id}\" already exists"), "")); }
            let at = op["index"].as_u64().map_or(p.tracks.len(), |i| (i as usize).min(p.tracks.len()));
            p.tracks.insert(at, Track { id, name: op["name"].as_str().unwrap_or("").into(), ..Default::default() });
        }
        "setTrack" => {
            let at = track_at(&p, text("id")?)?;
            let changes = props()?;
            if let Some(k) = changes.keys().find(|k| !["name", "hidden", "muted", "locked"].contains(&k.as_str())) {
                return Err(issue(n, format!("\"{k}\" cannot be set on a track"), "name, hidden, muted, locked"));
            }
            let mut value = serde_json::to_value(&p.tracks[at]).expect("track is plain data");
            merge(value.as_object_mut().expect("track is an object"), changes);
            p.tracks[at] = serde_json::from_value(value).map_err(|e| issue(n, e.to_string(), ""))?;
        }
        "moveTrack" => {
            let at = track_at(&p, text("id")?)?;
            let to = op["index"].as_u64().ok_or_else(|| issue(n, "moveTrack needs \"index\"", usage(name)))? as usize;
            let track = p.tracks.remove(at);
            p.tracks.insert(to.min(p.tracks.len()), track);
        }
        "removeTrack" => { let at = track_at(&p, text("id")?)?; p.tracks.remove(at); }
        "setProject" => {
            let changes = props()?;
            if changes.contains_key("tracks") || changes.contains_key("arcx") { return Err(issue(n, "setProject cannot replace tracks", "use the clip operations")); }
            let mut value = serde_json::to_value(&p).expect("project is plain data");
            merge(value.as_object_mut().expect("project is an object"), changes);
            p = reload(value, n)?;
        }
        _ => return Err(issue(n, format!("unknown operation \"{name}\""), OPS.iter().map(|o| o.0).collect::<Vec<_>>().join(", "))),
    }
    for t in &mut p.tracks { t.clips.sort_by(|a, b| a.start.total_cmp(&b.start)); }
    Ok(p)
}

fn usage(op: &str) -> String { OPS.iter().find(|o| o.0 == op).map_or(String::new(), |o| o.1.into()) }

/// Drops floating-point dust so files stay readable.
fn tidy(v: f64) -> f64 { (v * 1e6).round() / 1e6 }

/// Moves the edges of a clip while everything inside it stays put in time.
fn trim(clip: &mut Clip, start: f64, end: f64) -> Result<(), String> {
    let speed = clip.speed.unwrap_or(1.0);
    let mut shift = start.max(0.0) - clip.start;
    if clip.has_sound() && clip.r#loop != Some(true) {
        // There is nothing before the first frame of the file.
        shift = shift.max(-clip.trim.unwrap_or(0.0) / speed);
    }
    let start = clip.start + shift;
    if end - start < 0.01 { return Err("a clip must be at least 0.01 seconds long".into()); }
    if shift != 0.0 {
        if clip.has_sound() { clip.trim = Some(tidy((clip.trim.unwrap_or(0.0) + shift * speed).max(0.0))).filter(|t| *t > 0.0); }
        for key in clip.keys.values_mut().flatten() { key.t = tidy(key.t - shift); }
        for w in clip.words.iter_mut().flatten() { w.t = tidy(w.t - shift); }
    }
    clip.start = tidy(start);
    clip.duration = tidy(end - start);
    if let Some(words) = &mut clip.words { let d = clip.duration; words.retain(|w| w.t > -0.05 && w.t < d); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> Project {
        Project::parse(&json!({"arcx": 1, "width": 1920, "height": 1080, "tracks": [
            {"id": "v", "clips": [
                {"id": "video1", "type": "video", "src": "a.mp4", "start": 0, "duration": 10, "trim": 2, "speed": 2, "fadeIn": 1, "fadeOut": 1,
                 "keys": {"scale": [{"t": 0, "v": 1}, {"t": 10, "v": 2}]}},
                {"id": "video2", "type": "video", "src": "a.mp4", "start": 10, "duration": 5}]},
            {"id": "c", "clips": [{"id": "captions1", "type": "captions", "start": 0, "duration": 4, "words": [{"t": 0, "d": 1, "w": "one"}, {"t": 2, "d": 1, "w": "two"}]}]}]}).to_string()).unwrap()
    }

    fn run(p: &Project, ops: Value) -> Result<Project, Vec<Issue>> { apply(p, ops.as_array().unwrap()) }

    #[test]
    fn a_split_plays_exactly_like_the_original() {
        let before = start();
        let after = run(&before, json!([{"op": "split", "id": "video1", "t": 4}, {"op": "split", "id": "captions1", "t": 1.5}])).unwrap();
        let c = &after.tracks[0].clips;
        assert_eq!((c[0].duration, c[1].start, c[1].duration, c[1].trim), (4.0, 4.0, 6.0, Some(10.0)));
        assert_eq!((c[0].fade_in, c[0].fade_out, c[1].fade_in, c[1].fade_out), (Some(1.0), None, None, Some(1.0)));
        for t in [0.5, 3.9, 4.1, 9.0] {
            let value = |p: &Project| { let c = p.tracks[0].clips.iter().find(|c| t >= c.start && t < c.end()).unwrap(); c.at("scale", t - c.start, None, 1.0, 1.0) };
            assert!((value(&before) - value(&after)).abs() < 1e-4, "at {t}");
        }
        let words = |i: usize| after.tracks[1].clips[i].words.clone().unwrap();
        assert_eq!((words(0).len(), words(1).len(), words(1)[0].t), (1, 1, 0.5));
        assert_eq!(after.length(), before.length());
    }

    #[test]
    fn a_blank_can_stand_for_a_colour() {
        let named = run(&start(), json!([{"op": "setProject", "props": {"vars": {"ink": "#ff8800", "size": "big"}}}])).unwrap();
        let clip = |fill: &str| json!([{"op": "add", "track": "t", "clip": {"id": "a", "type": "text", "text": "Hi", "duration": 2, "fill": fill}}]);
        let added = run(&named, clip("{{ink}}")).unwrap();
        assert_eq!(added.find("a").map(|(t, c)| added.tracks[t].clips[c].fill.clone()), Some(Some("{{ink}}".into())));
        assert!(run(&added, json!([{"op": "set", "id": "a", "props": {"fill": "{{ink}}"}}])).is_ok());
        assert!(run(&named, clip("{{size}}")).unwrap_err()[0].problem.contains("not a colour"));
        assert!(run(&named, clip("{{nobody}}")).unwrap_err()[0].problem.contains("no variable"));
    }

    #[test]
    fn trim_stops_at_the_start_of_the_file() {
        let p = run(&start(), json!([{"op": "move", "id": "video1", "start": 5}, {"op": "trim", "id": "video1", "start": 0}])).unwrap();
        let c = &p.tracks[0].clips[0];
        assert_eq!((c.start, c.trim, c.duration), (4.0, None, 11.0));
    }

    #[test]
    fn ripple_delete_closes_the_gap() {
        let p = run(&start(), json!([{"op": "remove", "ids": ["video1"], "ripple": true}])).unwrap();
        assert_eq!(p.tracks[0].clips[0].start, 0.0);
    }

    #[test]
    fn a_bad_batch_changes_nothing_and_explains_itself() {
        let p = start();
        let e = run(&p, json!([{"op": "remove", "ids": ["video2"]}, {"op": "set", "id": "video1", "props": {"opacty": 1}}])).unwrap_err();
        assert!(e[0].path.starts_with("ops[1]") && e[0].fix.contains("opacity"));
        for bad in [json!([{"op": "split", "id": "video1", "t": 99}]), json!([{"op": "set", "id": "nope", "props": {}}]), json!([{"op": "fly"}]), json!([{}])] {
            assert!(run(&p, bad).is_err());
        }
    }

    #[test]
    fn adding_a_clip_gives_the_same_project_as_reading_it_from_a_file() {
        let clips = [json!({"type": "text", "text": "a", "duration": 1}), json!({"id": "text2", "type": "text", "text": "b", "start": 1, "duration": 1}),
            json!({"type": "text", "text": "c", "start": 2, "duration": 1}), json!({"id": "", "type": "video", "src": "b.mp4", "start": 20, "duration": 1})];
        let ops: Vec<Value> = clips.iter().map(|c| json!({"op": "add", "track": "v", "clip": c})).collect();
        let added = apply(&start(), &ops).unwrap();
        assert_eq!(added.tracks[0].clips[2..].iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["text1", "text2", "text3", "video3"]);
        assert_eq!(Project::parse(&added.to_json()).unwrap(), added);
        for taken in ["video1", "c"] {
            let e = run(&start(), json!([{"op": "add", "track": "v", "clip": {"id": taken, "type": "text", "text": "x", "duration": 1}}])).unwrap_err();
            assert!(e[0].problem.contains("used twice"), "{e:?}");
        }
    }

    #[test]
    fn add_creates_the_track_and_an_id() {
        let p = run(&start(), json!([{"op": "add", "track": "titles", "clip": {"type": "text", "text": "Hi", "duration": 2}}, {"op": "set", "id": "text1", "props": {"size": 90, "opacity": 0.5}}, {"op": "set", "id": "text1", "props": {"opacity": null}}])).unwrap();
        let c = &p.tracks[2].clips[0];
        assert_eq!((p.tracks[2].id.as_str(), c.id.as_str(), c.size, c.opacity), ("titles", "text1", Some(90.0), None));
    }
}
