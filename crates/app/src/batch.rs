//! Many videos from one project: values for its blanks, from the command line
//! or from the rows of a table.

use crate::export::Options;
use crate::server;
use crate::studio::{Failure, Studio};
use arcx_core::vars;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// `name=value` pairs. What looks like a number becomes one.
pub fn pairs<'a>(list: impl Iterator<Item = &'a str>) -> Result<Map<String, Value>, Failure> {
    list.map(|p| p.split_once('=').map(|(k, v)| (k.trim().to_string(), typed(v))).ok_or_else(|| format!("write \"{p}\" as name=value").into())).collect()
}

fn typed(v: &str) -> Value {
    // Text such as 007 or 1e5 is more often a code than a number.
    let plain = v.parse::<f64>().ok().filter(|n| n.is_finite() && n.to_string() == v);
    plain.map_or_else(|| json!(v), |n| json!(n))
}

/// The rows of a CSV file with a heading, or a JSON list of objects.
pub fn rows(file: &Path) -> Result<Vec<Map<String, Value>>, Failure> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    let found = if text.trim_start().starts_with('[') {
        serde_json::from_str(text).map_err(|e| format!("{} is not a list of objects: {e}", file.display()))?
    } else {
        let mut lines = csv(text).into_iter();
        let heads = lines.next().unwrap_or_default();
        lines.enumerate().map(|(n, cells)| {
            if cells.len() != heads.len() { return Err(Failure::from(format!("row {} has {} cells, and the heading has {}", n + 2, cells.len(), heads.len()))); }
            Ok(heads.iter().map(|h| h.trim().to_string()).zip(cells.iter().map(|c| typed(c))).collect())
        }).collect::<Result<Vec<_>, _>>()?
    };
    if found.is_empty() { return Err(format!("{} has no rows", file.display()).into()); }
    Ok(found)
}

/// Commas between cells; a cell in quotes may hold commas, lines and `""`.
fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => { chars.next(); cell.push('"'); }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() { row.push(cell); rows.push(row); }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

/// Exports the project once for each row. `o.out` may hold blanks too, such as
/// `out/{{name}}.mp4`, and `{{n}}` is the number of the row.
pub fn export(studio: &Studio, rows: &[Map<String, Value>], o: &Options, cancel: &AtomicBool, progress: &mut dyn FnMut(f32, &str)) -> Result<Vec<Value>, Failure> {
    let (project, _) = studio.project();
    let pattern = o.out.to_string_lossy().into_owned();
    if rows.len() > 1 && !pattern.contains("{{") { return Err("every row would write the same file; put a blank in its name, such as \"out/{{n}}.mp4\"".into()); }
    // Everything is checked before the first video, so a typing mistake in the
    // last row does not come to light an hour later.
    let mut jobs: Vec<(PathBuf, _)> = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let named = |f: Failure| Failure { message: format!("row {}: {}", n + 1, f.message), issues: f.issues };
        let mut given = Map::new();
        let mut names: Map<String, Value> = project.vars.clone();
        for (k, v) in row {
            names.insert(k.clone(), v.clone());
            if k.contains('.') || project.vars.contains_key(k) { given.insert(k.clone(), v.clone()); }
            else if !pattern.replace(' ', "").contains(&format!("{{{{{k}}}}}")) {
                return Err(named(format!("\"{k}\" is not a variable of this project; it has: {}", project.vars.keys().cloned().collect::<Vec<_>>().join(", ")).into()));
            }
        }
        for v in names.values_mut() { *v = json!(server::file_stem(&v.as_str().map_or_else(|| v.to_string(), String::from))); }
        names.insert("n".into(), json!(n + 1));
        let out = PathBuf::from(vars::text(&pattern, &names).map_err(|e| named(format!("there is no \"{e}\" for the file name").into()))?);
        if jobs.iter().any(|(p, _)| *p == out) { return Err(named(format!("{} is already used by an earlier row", out.display()).into())); }
        jobs.push((out, project.filled(&given).map_err(|e| named(e.into()))?));
    }
    let count = jobs.len();
    jobs.into_iter().enumerate().map(|(n, (out, filled))| {
        let note = |text: &str| if count == 1 { text.to_string() } else { format!("{} of {count}: {text}", n + 1) };
        studio.export_as(&filled, &Options { out, ..o.clone() }, cancel, &mut |p, text| progress((n as f32 + p) / count as f32, &note(text)))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_read_as_written() {
        assert_eq!(csv("a,b\r\n\"x, \"\"y\"\"\",2\n\n3,\"two\nlines\""), [vec!["a", "b"], vec!["x, \"y\"", "2"], vec!["3", "two\nlines"]]);
        assert_eq!((typed("12.5"), typed("007"), typed("1e5"), typed("")), (json!(12.5), json!("007"), json!("1e5"), json!("")));
        let p = pairs(["title=a=b", "n.to=5"].into_iter()).unwrap();
        assert_eq!((&p["title"], &p["n.to"]), (&json!("a=b"), &json!(5.0)));
    }

    #[test]
    fn one_project_becomes_a_file_for_every_row() {
        let dir = std::env::temp_dir().join(format!("arcx-batch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("card.json"), json!({"arcx": 1, "width": 160, "height": 90, "fps": 10, "vars": {"city": "Oslo"}, "tracks": [{"clips": [
            {"id": "a", "type": "text", "text": "{{city}}", "duration": 0.5}]}]}).to_string()).unwrap();
        std::fs::write(dir.join("rows.csv"), "city,file\nLima,one\n\"Rome/Milan\",two\n").unwrap();
        let studio = Studio::open(&dir.join("card.json")).unwrap();
        let list = rows(&dir.join("rows.csv")).unwrap();
        let go = |pattern: &str, rows: &[Map<String, Value>]| export(&studio, rows, &Options::new(dir.join(pattern), "mp4"), &AtomicBool::new(false), &mut |_, _| {});
        assert!(go("same.mp4", &list).unwrap_err().message.contains("same file"));
        assert!(go("{{city}}.mp4", &list).unwrap_err().message.contains("\"file\""));
        assert_eq!(go("{{file}}-{{city}}.mp4", &list).unwrap().len(), 2);
        assert!(dir.join("one-Lima.mp4").is_file() && dir.join("two-Rome-Milan.mp4").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
