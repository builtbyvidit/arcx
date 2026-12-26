//! Blanks in a project, so one design makes many videos. `vars` in the project
//! gives each blank a name and a default; `{{name}}` in any text shows it.

use crate::project::Issue;
use serde_json::{Map, Value};

/// Whether a project has anything to fill in.
pub fn any(project: &Value) -> bool {
    fn blank(v: &Value) -> bool {
        match v {
            Value::String(s) => s.contains("{{"),
            Value::Array(l) => l.iter().any(blank),
            Value::Object(m) => m.values().any(blank),
            _ => false,
        }
    }
    project["vars"].as_object().is_some_and(|m| !m.is_empty()) || blank(&project["tracks"]) || blank(&project["background"])
}

/// Fills every blank in place. `given` replaces defaults by name, and with a
/// name like `number1.to` it sets that property of that clip.
pub fn fill(project: &mut Value, given: &Map<String, Value>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut vars = match project.get("vars") {
        None => Map::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return vec![issue("vars", "must map names to values", "{\"title\": \"Hello\"}")],
    };
    for (name, value) in vars.iter().chain(given) {
        if !(value.is_string() || value.is_number() || value.is_boolean()) { issues.push(issue(format!("vars.{name}"), "must be text or a number", "")); }
    }
    for (name, value) in given {
        let Some((clip, property)) = name.split_once('.') else {
            if vars.contains_key(name) { vars.insert(name.clone(), value.clone()); }
            else { issues.push(issue(format!("vars.{name}"), "the project has no variable with this name", names(&vars))); }
            continue;
        };
        let found = project["tracks"].as_array_mut().into_iter().flatten().filter_map(|t| t["clips"].as_array_mut()).flatten().find(|c| c["id"] == clip);
        match found {
            Some(c) => c[property] = value.clone(),
            None => issues.push(issue(name.clone(), format!("there is no clip \"{clip}\""), "")),
        }
    }
    for part in ["tracks", "background", "name"] {
        if let Some(v) = project.get_mut(part) { walk(v, part, &vars, &mut issues); }
    }
    issues
}

/// Fills the blanks of a single clip, for checking it before it joins the project.
pub fn fill_clip(clip: &mut Value, path: &str, vars: &Map<String, Value>) -> Vec<Issue> {
    let mut issues = Vec::new();
    walk(clip, path, vars, &mut issues);
    issues
}

fn walk(v: &mut Value, path: &str, vars: &Map<String, Value>, issues: &mut Vec<Issue>) {
    match v {
        Value::String(s) if s.contains("{{") => match text(s, vars) {
            Ok(filled) => *s = filled,
            Err(name) => issues.push(issue(path, format!("there is no variable \"{name}\""), names(vars))),
        },
        Value::Array(l) => for (n, v) in l.iter_mut().enumerate() { walk(v, &format!("{path}[{n}]"), vars, issues); },
        Value::Object(m) => for (k, v) in m.iter_mut() { walk(v, &format!("{path}.{k}"), vars, issues); },
        _ => {}
    }
}

/// Fills the blanks of one text. The error is the name that is missing.
pub fn text(s: &str, vars: &Map<String, Value>) -> Result<String, String> {
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((name, tail)) = after.split_once("}}") else { break };
        let name = name.trim();
        out += before;
        match vars.get(name) {
            Some(Value::String(v)) => out += v,
            Some(v) => out += &v.to_string(),
            None => return Err(name.into()),
        }
        rest = tail;
    }
    Ok(out + rest)
}

fn names(vars: &Map<String, Value>) -> String {
    if vars.is_empty() { return "add it to \"vars\" in the project".into(); }
    format!("one of: {}", vars.keys().cloned().collect::<Vec<_>>().join(", "))
}

fn issue(path: impl Into<String>, problem: impl Into<String>, fix: impl Into<String>) -> Issue {
    Issue { path: path.into(), problem: problem.into(), fix: fix.into() }
}

#[cfg(test)]
mod tests {
    use crate::project::Project;
    use serde_json::{json, Map, Value};

    fn given(v: Value) -> Map<String, Value> { v.as_object().unwrap().clone() }

    #[test]
    fn one_design_makes_many_videos() {
        let p = Project::parse(&json!({"arcx": 1, "width": 100, "height": 100, "vars": {"city": "Oslo", "ink": "#ff0000"}, "tracks": [{"clips": [
            {"id": "a", "type": "text", "text": "Hello {{ city }}!", "fill": "{{ink}}", "duration": 2},
            {"id": "n", "type": "number", "to": 5, "duration": 2}]}]}).to_string()).unwrap();
        assert_eq!(p.tracks[0].clips[0].text.as_deref(), Some("Hello {{ city }}!"), "the blank stays in the file");
        let own = p.filled(&Map::new()).unwrap();
        assert_eq!((own.tracks[0].clips[0].text.as_deref(), own.tracks[0].clips[0].fill.as_deref()), (Some("Hello Oslo!"), Some("#ff0000")));
        let other = p.filled(&given(json!({"city": "Lima", "n.to": 9}))).unwrap();
        assert_eq!((other.tracks[0].clips[0].text.as_deref(), other.tracks[0].clips[1].to), (Some("Hello Lima!"), Some(9.0)));
    }

    #[test]
    fn mistakes_are_named() {
        let bad = |v: Value| Project::parse(&v.to_string()).unwrap_err()[0].to_string();
        let e = bad(json!({"arcx": 1, "width": 100, "height": 100, "vars": {"city": "Oslo"}, "tracks": [{"clips": [{"type": "text", "text": "{{town}}", "duration": 1}]}]}));
        assert!(e.contains("town") && e.contains("city"), "{e}");
        let e = bad(json!({"arcx": 1, "width": 100, "height": 100, "vars": {"ink": "not a colour"}, "tracks": [{"clips": [{"type": "text", "text": "a", "fill": "{{ink}}", "duration": 1}]}]}));
        assert!(e.contains("fill"), "{e}");
        let p = Project::parse(&json!({"arcx": 1, "width": 100, "height": 100, "tracks": []}).to_string()).unwrap();
        assert!(p.filled(&given(json!({"nope": 1}))).is_err() && p.filled(&given(json!({"x.to": 1}))).is_err());
    }
}
