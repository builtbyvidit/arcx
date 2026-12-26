//! Lists the editor's files so they can be built into the program.

use std::path::Path;

fn main() {
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("ui");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    collect(&root, &root, &mut files);
    files.sort();
    let list: String = files.iter().map(|(name, path)| format!("    ({name:?}, include_bytes!({path:?})),\n")).collect();
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("ui.rs");
    std::fs::write(out, format!("const UI: &[(&str, &[u8])] = &[\n{list}];\n")).unwrap();
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        // The mock server and its samples are for development only.
        if name == "dev" || name.starts_with('.') { continue; }
        if path.is_dir() { collect(root, &path, out); }
        else if ["html", "css", "js", "mjs", "svg", "png"].iter().any(|x| name.ends_with(&format!(".{x}"))) {
            println!("cargo:rerun-if-changed={}", path.display());
            out.push((name, path.to_string_lossy().into_owned()));
        }
    }
}
