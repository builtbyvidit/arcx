//! Films written as code. A script in JavaScript or TypeScript makes the
//! project; it needs Node, Bun or Deno, and the finished project does not.

use crate::studio::{self, Failure, Studio};
use arcx_core::anim;
use arcx_core::project::{self, Clip, Project, Ty};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const SDK: &str = include_str!("../sdk/arcx.js");
const RUN: &str = include_str!("../sdk/run.js");

fn write(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|now| now == text) { return Ok(()); }
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Puts the library and its types beside a script.
fn sdk(dir: &Path) -> Result<(), String> {
    write(&dir.join("arcx.js"), SDK)?;
    write(&dir.join("arcx.d.ts"), &types())
}

/// Type declarations, made from the same table that checks projects.
fn types() -> String {
    let quoted = |l: &[&str]| l.iter().map(|o| format!("'{o}'")).collect::<Vec<_>>().join(" | ");
    let mut out = String::from("// Made by ArcX. Read by your code editor for completion and checking.\n");
    out += &format!("export type Ease = {};\nexport type Move = {{ type: {}; duration?: number; ease?: Ease }};\n", quoted(anim::EASES), quoted(project::MOVES));
    out += &format!("export type Transition = {{ type: {}; duration?: number; ease?: Ease }};\n", quoted(project::TRANSITIONS));
    out += &format!("export type EffectName = {};\n", quoted(&arcx_core::look::EFFECTS.iter().map(|e| e.id).collect::<Vec<_>>()));
    out += "export type Effect = { type: EffectName; amount?: number; color?: string };\nexport type Key = { t: number; v: number | string; ease?: Ease };\nexport type Word = { t: number; d: number; w: string };\nexport type Datum = { label: string; value: number; color?: string };\nexport interface Clip { type: string; start: number; duration: number; [name: string]: unknown }\n";
    for kind in project::KINDS {
        let fields: Vec<_> = project::FIELDS.iter().filter(|f| f.applies_to(kind)).collect();
        out += &format!("export interface {} {{\n  /** Seconds into the film */ at?: number;\n  /** Length in seconds */ for?: number;\n  id?: string;\n", title(kind));
        for f in &fields {
            let ty = match f.ty {
                Ty::Num(..) => "number".into(), Ty::Bool => "boolean".into(), Ty::Len => "number | string".into(), Ty::One(o) => quoted(o),
                Ty::Move(o) => if o == project::TRANSITIONS { "Transition" } else { "Move" }.into(),
                Ty::Words => "Word[]".into(), Ty::Data => "Datum[]".into(), Ty::Effects => "Effect[]".into(), Ty::Str | Ty::Paint | Ty::Shadow | Ty::Curve => "string".to_string(),
            };
            out += &format!("  /** {} */ {}?: {ty};\n", f.doc.replace("*/", ""), f.name);
        }
        let names = quoted(&fields.iter().filter(|f| f.animates).map(|f| f.name).collect::<Vec<_>>());
        if !names.is_empty() {
            out += &format!("  /** Keyframes, in seconds from the start of the clip */ keys?: Partial<Record<{names}, Key[]>>;\n");
            out += &format!("  /** A value for every moment: `animate: {{ y: t => 500 + 40 * Math.sin(t * 3) }}` */ animate?: Partial<Record<{names}, (seconds: number, frame: number) => number | string>>;\n");
        }
        out += "}\n";
    }
    for (name, args, kind) in [("text", "words: string", "Text"), ("image", "src: string", "Image"), ("video", "src: string", "Video"), ("audio", "src: string", "Audio"), ("inner", "src: string", "Project"),
        ("model", "bodyOrFile: NonNullable<Model['body']> | (string & {})", "Model"), ("shape", "shape: NonNullable<Shape['shape']>", "Shape"), ("number", "to: number", "Number_"), ("captions", "words: Word[]", "Captions"), ("chart", "chart: NonNullable<Chart['chart']>, data: Datum[]", "Chart")] {
        out += &format!("export function {name}({args}, props?: {kind}): Clip;\n");
    }
    out + "export function camera(props?: Camera): Clip;
export function adjust(props?: Adjust): Clip;
export function move<T extends string>(type: T, duration?: number, ease?: Ease): { type: T; duration?: number; ease?: Ease };
export function fx(type: EffectName, amount?: number, color?: string): Effect;
export function keys(...pairs: [t: number, v: number | string, ease?: Ease][]): Key[];
export function sequence(clips: Clip[], options?: { at?: number; gap?: number; transition?: Transition }): Clip[];
export function stagger(clips: Clip[], each: number, from?: number): Clip[];
type Many = (Clip | Many | null | undefined | false)[];
export type Track = Many | { id?: string; name?: string; hidden?: boolean; muted?: boolean; clips: Many };
export interface Film { arcx: 1; width: number; height: number; fps: number; tracks: unknown[] }
export function film(about: { name?: string; width?: number; height?: number; fps?: number; background?: string; duration?: number; vars?: Record<string, string | number> }, ...tracks: Track[]): Film;
"
}

/// Interface names; `Number` alone would hide JavaScript's own.
fn title(kind: &str) -> String {
    if kind == "number" { return "Number_".into(); }
    kind[..1].to_uppercase() + &kind[1..]
}

/// Runs a script and returns the project it makes.
pub fn run(script: &Path, given: &Map<String, Value>, scratch: &Path) -> Result<Project, Failure> {
    let script = std::path::absolute(script).map_err(|e| e.to_string())?;
    if !script.is_file() { return Err(format!("there is no script at {}", script.display()).into()); }
    sdk(script.parent().unwrap_or(Path::new(".")))?;
    std::fs::create_dir_all(scratch).map_err(|e| format!("cannot write to {}: {e}", scratch.display()))?;
    let runner = scratch.join("run.mjs");
    write(&runner, RUN)?;
    let mut missing = String::new();
    // Node reads TypeScript by itself from version 22.18.
    for (program, before) in [("node", &["--no-warnings"][..]), ("bun", &["run"]), ("deno", &["run", "-A"])] {
        let mut c = Command::new(program);
        c.args(before).arg(&runner).arg(&script).arg(Value::Object(given.clone()).to_string());
        #[cfg(windows)]
        { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
        let done = match c.output() { Ok(d) => d, Err(e) => { missing = e.to_string(); continue } };
        let said = String::from_utf8_lossy(&done.stderr);
        if !done.status.success() { return Err(format!("the script stopped:\n{}", said.trim()).into()); }
        if !said.trim().is_empty() { eprintln!("{}", said.trim()); }
        return Ok(Project::parse(&String::from_utf8_lossy(&done.stdout))?);
    }
    Err(format!("scripts need Node, Bun or Deno; install one from nodejs.org ({missing})").into())
}

/// Runs a script into a project file. An open editor sees it as one step.
pub fn build(script: &Path, out: &Path, given: &Map<String, Value>) -> Result<Project, Failure> {
    let made = run(script, given, &project::own_folder(out.parent().unwrap_or(Path::new("."))))?;
    if out.exists() { Studio::open(out)?.replace("Run script", "script", made.clone())?; } else { studio::save(out, &made)?; }
    Ok(made)
}

pub fn target(script: &Path, out: Option<&str>) -> PathBuf { out.map_or_else(|| script.with_extension("json"), PathBuf::from) }

/// When any script or data file beside the film was last saved.
pub fn newest(folder: &Path) -> Option<std::time::SystemTime> {
    std::fs::read_dir(folder).ok()?.flatten().filter(|f| f.path().extension().is_some_and(|e| ["js", "mjs", "ts", "mts", "csv"].iter().any(|k| e == *k)))
        .filter_map(|f| f.metadata().ok()?.modified().ok()).max()
}

/// A project as a script that makes the same project.
pub fn code(p: &Project) -> String {
    let js = |v: &Value| literal(v);
    let mut used = std::collections::BTreeSet::from(["film"]);
    let mut tracks = String::new();
    for t in &p.tracks {
        let mut about = serde_json::to_value(t).expect("plain data");
        about.as_object_mut().expect("a track").remove("clips");
        let inside: String = t.clips.iter().map(|c| format!("    {},\n", call(c, &mut used))).collect();
        let about = js(&about);
        tracks += &format!("  {}, clips: [\n{inside}  ] }},\n", about.trim_end_matches(" }"));
    }
    let mut about = serde_json::to_value(p).expect("plain data");
    for k in ["arcx", "tracks"] { about.as_object_mut().expect("a project").remove(k); }
    format!("import {{ {} }} from './arcx.js';\n\nexport default film({},\n{tracks});\n", used.into_iter().collect::<Vec<_>>().join(", "), js(&about))
}

fn call(c: &Clip, used: &mut std::collections::BTreeSet<&'static str>) -> String {
    let mut v = serde_json::to_value(c).expect("plain data");
    let m = v.as_object_mut().expect("a clip");
    let (kind, first): (&'static str, &[&str]) = match c.kind.as_str() {
        "text" => ("text", &["text"]), "image" => ("image", &["src"]), "video" => ("video", &["src"]), "audio" => ("audio", &["src"]), "project" => ("inner", &["src"]),
        "shape" => ("shape", &["shape"]), "number" => ("number", &["to"]), "captions" => ("captions", &["words"]), "chart" => ("chart", &["chart", "data"]), "camera" => ("camera", &[]), "model" => ("model", if c.src.is_some() { &["src"] } else { &["body"] }), _ => ("adjust", &[]),
    };
    used.insert(kind);
    m.remove("type");
    let mut args: Vec<String> = first.iter().map(|k| m.remove(*k).map_or_else(|| "undefined".into(), |v| literal(&v))).collect();
    let mut props = Map::new();
    for (from, to) in [("id", "id"), ("start", "at"), ("duration", "for")] { if let Some(v) = m.remove(from) { props.insert(to.into(), v); } }
    props.append(m);
    args.push(literal(&Value::Object(props)));
    format!("{kind}({})", args.join(", "))
}

/// JSON the way people write JavaScript.
fn literal(v: &Value) -> String {
    match v {
        Value::Object(m) if m.is_empty() => "{}".into(),
        Value::Object(m) => {
            let plain = |k: &str| k.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            format!("{{ {} }}", m.iter().map(|(k, v)| if plain(k) { format!("{k}: {}", literal(v)) } else { format!("{}: {}", json!(k), literal(v)) }).collect::<Vec<_>>().join(", "))
        }
        Value::Array(l) => format!("[{}]", l.iter().map(literal).collect::<Vec<_>>().join(", ")),
        Value::Number(n) => n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e15).map_or_else(|| n.to_string(), |f| format!("{}", f as i64)),
        Value::String(s) if !s.contains(['\'', '\\']) && !s.chars().any(char::is_control) => format!("'{s}'"),
        other => other.to_string(),
    }
}

/// Writes a script for a project, with the library beside it.
pub fn export(p: &Project, out: &Path) -> Result<(), String> {
    if out.exists() { return Err(format!("{} already exists", out.display())); }
    sdk(out.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")))?;
    write(out, &code(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_becomes_code_and_comes_back_the_same() {
        let dir = std::env::temp_dir().join(format!("arcx-script-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = Project::parse(&json!({"arcx": 1, "name": "It's \"here\"", "width": 640, "height": 360, "tracks": [{"id": "a", "name": "Titles", "clips": [
            {"id": "t", "type": "text", "text": "One\ntwo 'three'", "start": 0.5, "duration": 2, "x": "50%", "enter": {"type": "rise", "duration": 0.4}, "keys": {"scale": [{"t": 0, "v": 1}, {"t": 2, "v": 1.2, "ease": "linear"}]}},
            {"id": "c", "type": "chart", "chart": "bar", "data": [{"label": "A", "value": 2.5}], "start": 3, "duration": 2}]}]}).to_string()).unwrap();
        export(&p, &dir.join("film.js")).unwrap();
        assert_eq!(run(&dir.join("film.js"), &Map::new(), &dir).unwrap(), p);
        std::fs::write(dir.join("wave.js"), "import { film, text, sequence, move } from './arcx.js';\nexport default ({ title = 'none' }) => film({}, sequence([text(title, { for: 2, animate: { y: t => 100 + t * 10, x: t => Math.sin(t) * 50 } }), text('b', { for: 1 })], { transition: move('fade', 0.3) }));").unwrap();
        let made = run(&dir.join("wave.js"), json!({"title": "Hello"}).as_object().unwrap(), &dir).unwrap();
        let clips = &made.tracks[0].clips;
        assert_eq!((clips[0].text.as_deref(), clips[1].start, clips[1].transition.is_some()), (Some("Hello"), 2.0, true));
        assert_eq!(clips[0].keys["y"].len(), 2, "a straight line needs two keyframes");
        assert!(clips[0].keys["x"].len() > 4 && clips[0].keys["x"].len() < 61, "{}", clips[0].keys["x"].len());
        std::fs::write(dir.join("bad.js"), "export default 5").unwrap();
        assert!(run(&dir.join("bad.js"), &Map::new(), &dir).unwrap_err().message.contains("film("));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
