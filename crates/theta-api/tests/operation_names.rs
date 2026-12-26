//! The program names its operations in messages, descriptions and docs ("solve on with postflop_resolve"): each such name is one of
//! `operations()`. (On 2026-12-26 a refusal sent its reader to `postflop_as_model`, which is `postflop_play_as_model`.)

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Words of an operation's form that are none, nor a setting of one (those are read off the schemas): tuning and estimate entries, fields
/// of answers and of the GUI's settings, a folder of results. A new one comes here only if no reader could take it for an operation to call.
const OTHER: [&str; 11] = [
    "nash_gpu",
    "postflop_bunching",
    "postflop_decisions",
    "postflop_estimate_scale",
    "postflop_icm",
    "postflop_info_interval",
    "postflop_node_fields_2026",
    "postflop_settings",
    "postflop_solved",
    "postflop_solver",
    "postflop_turn_seconds_per_iteration_1_thread",
];

/// `postflop_…` and `nash_…` in `text`.
fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with("postflop_") || w.starts_with("nash_"))
}

/// The texts between double quotes of a Rust source, without its comment lines.
fn literals(source: &str) -> Vec<String> {
    let code: String = source.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| [l, "\n"]).collect();
    let (mut out, mut open) = (vec![], None::<String>);
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        match (&mut open, c) {
            // (A quote as a character: '"'.)
            (None, '\'') if chars.peek() == Some(&'"') => drop(chars.next()),
            (None, '"') => open = Some(String::new()),
            (None, _) => {}
            // (What is escaped ends a word, as a new line does.)
            (Some(text), '\\') => {
                chars.next();
                text.push(' ');
            }
            (Some(_), '"') => out.extend(open.take()),
            (Some(text), c) => text.push(c),
        }
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        if path.is_dir() {
            sources(&path, out);
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            out.push(path);
        }
    }
}

/// Every key of a schema: the settings an operation takes.
fn keys(v: &serde_json::Value, out: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::Object(m) => m.iter().for_each(|(k, v)| {
            out.insert(k.clone());
            keys(v, out);
        }),
        serde_json::Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
        _ => {}
    }
}

#[test]
fn every_operation_named_in_a_text_exists() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut known: BTreeSet<String> = OTHER.iter().map(|w| w.to_string()).collect();
    for o in theta_api::operations() {
        known.insert(o.name.into());
        keys(&o.input_schema, &mut known);
    }
    let mut unknown: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut seen = 0;
    let mut look = |text: &str, place: &str| {
        for w in names(text) {
            seen += 1;
            // ("postflop_" itself: a text about all of them.)
            if !known.contains(w) && !w.ends_with('_') {
                unknown.entry(w.into()).or_default().insert(place.into());
            }
        }
    };
    let mut files = vec![];
    for e in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        let src = e.path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    for f in &files {
        let place = f.strip_prefix(&root).unwrap_or(f).display().to_string().replace('\\', "/");
        literals(&std::fs::read_to_string(f).unwrap()).iter().for_each(|text| look(text, &place));
    }
    // Descriptions put together while running, and the pages people read.
    for o in theta_api::operations() {
        look(o.description, o.name);
        look(&o.input_schema.to_string(), o.name);
    }
    for page in ["docs/USAGE.md", "docs/operations.md"] {
        look(&std::fs::read_to_string(root.join(page)).unwrap(), page);
    }
    assert!(files.len() > 100 && seen > 500, "{} files, {seen} names: the test reads nothing", files.len());
    assert!(unknown.is_empty(), "names of operations that do not exist: {unknown:#?}");
}
