//! Writing over a file is asked for, by one rule for every operation: a file that is there is replaced only with `"overwrite": true` beside the field that
//! names it. A solve may be saved over any saved solve without it (to save again is that), but over nothing else, and not with `"overwrite": false`. Asked before anything is solved.
//!
//! Not here: a library of ranges or structures, the favourites and the like, which are added to (`theta_runtime::files::change`), and the operations
//! whose target is not in their arguments as it stands (`rename_hand`, `duplicate_hand`, `library_edit`): they ask by the same words
//! ([`theta_runtime::files::ask_before`]).

use super::Place;
use serde_json::{json, Value};
use theta_runtime::error::Error;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// What an operation writes there.
#[derive(Clone, Copy, PartialEq)]
enum Writes {
    /// A text, a table, an archive.
    Export,
    /// A solve that can be opened again.
    Save,
}
use Writes::{Export, Save};

/// Operation, the field that names the file (`export.file`: inside another), what is written there.
const FILES: &[(&str, &str, Writes)] = &[
    ("nash", "save", Save),
    ("nash", "save_viewer", Save),
    ("nash", "export.file", Export),
    ("nash", "pio_export.output", Export),
    ("nash", "json_export.output", Export),
    ("load", "save", Save),
    ("load", "save_viewer", Save),
    ("load", "export.file", Export),
    ("subtree_from", "save", Save),
    ("subtree_from", "save_viewer", Save),
    ("convert", "output", Save),
    ("add_postflop_data", "save", Save),
    ("change_abstraction", "save", Save),
    ("postflop_solve", "save", Save),
    ("postflop_save", "save", Save),
    ("postflop_solve_multiway", "save", Save),
    ("postflop_load_multiway", "save", Save),
    ("hand_histories", "output", Export),
    ("pio_export", "output", Export),
    ("json_export", "output", Export),
    ("hand_config", "save", Export),
    ("bubble_export", "file", Export),
    ("postflop_ladders", "file", Export),
];

const OVERWRITE: &str = "overwrite";

fn of(operation: &str) -> impl Iterator<Item = (Option<&'static str>, &'static str, Writes)> + use<'_> {
    FILES.iter().filter(move |f| f.0 == operation).map(|&(_, field, writes)| match field.split_once('.') {
        Some((inside, name)) => (Some(inside), name, writes),
        None => (None, field, writes),
    })
}

/// Whether the table has the operation's field.
#[cfg(test)]
pub(super) fn asks(operation: &str, field: &str) -> bool {
    of(operation).any(|(inside, name, _)| inside.is_none() && name == field)
}

/// Writes `overwrite` into the operation's schema, beside each field that names a file it writes.
/// (Without a default: those are part of the solve cache's keys and of a spot's fingerprint.)
pub(super) fn document(operation: &str, schema: &mut Value) {
    for (inside, name, writes) in of(operation) {
        let object = match inside {
            Some(inside) => &mut schema["properties"][inside],
            None => &mut *schema,
        };
        let properties = object["properties"].as_object_mut().filter(|p| p.contains_key(name));
        let properties = properties.unwrap_or_else(|| panic!("{operation} has no {name} to write to"));
        let what = match writes {
            Export => "Replace the file if there is one; without it that is refused.",
            Save => "true: replace whatever file is there. false: refuse to replace any. Left out: a saved solve is replaced, any other file is refused.",
        };
        properties.insert(OVERWRITE.into(), json!({"type": "boolean", "description": what}));
    }
}

/// Whether the arguments say `overwrite`, which the operations themselves do not know.
pub(super) fn has_overwrite(operation: &str, args: &Value) -> bool {
    of(operation).any(|(inside, ..)| object(args, inside).get(OVERWRITE).is_some())
}

pub(super) fn without_overwrite(operation: &str, mut args: Value) -> Value {
    for (inside, ..) in of(operation) {
        let object = match inside {
            Some(inside) => args.get_mut(inside),
            None => Some(&mut args),
        };
        if let Some(o) = object.and_then(Value::as_object_mut) {
            o.remove(OVERWRITE);
        }
    }
    args
}

fn object<'a>(args: &'a Value, inside: Option<&str>) -> &'a Value {
    inside.map_or(args, |inside| &args[inside])
}

static REPLACE: AtomicBool = AtomicBool::new(false);

/// Every call of this program may write over files: its person said so once for all (`theta --replace`).
pub(crate) fn replace_all() {
    REPLACE.store(true, Ordering::Relaxed);
}

/// Refuses a call that would write over a file without saying so. Files that share one `overwrite` are refused together: whoever says yes has seen them all.
pub(super) fn ask(operation: &str, args: &Value) -> Result<(), Error> {
    let mut there: Vec<(Option<&str>, &str, &Path)> = Vec::new();
    for (inside, name, writes) in of(operation) {
        let object = object(args, inside);
        let Some(path) = object[name].as_str().filter(|p| !p.is_empty()).map(Path::new) else { continue };
        if !may_replace(path, object[OVERWRITE].as_bool(), writes) && theta_runtime::files::is_there(path) {
            there.push((inside, name, path));
        }
    }
    let Some(&(inside, name, _)) = there.first() else { return Ok(()) };
    let together: Vec<&Path> = there.iter().filter(|file| file.0 == inside).map(|file| file.2).collect();
    let root = Place::root();
    let object = inside.map(|inside| root.at(inside));
    Err(theta_runtime::files::there_already(&together, object.as_ref().unwrap_or(&root).at(name).field().as_ref()))
}

/// The same question for a save that is no operation's argument: the hand of a live session.
pub(crate) fn ask_to_save(path: &str, overwrite: Option<bool>) -> Result<(), Error> {
    let path = Path::new(path);
    theta_runtime::files::ask_before(path, may_replace(path, overwrite, Save), "path")
}

/// Whether a file at `path` may go: as the call says, a no too; where it says nothing, a save replaces a save.
fn may_replace(path: &Path, overwrite: Option<bool>, writes: Writes) -> bool {
    overwrite.unwrap_or_else(|| REPLACE.load(Ordering::Relaxed) || writes == Save && is_a_save(path))
}

/// A file of Theta's or HRC's that holds a solve: known by how it begins.
fn is_a_save(path: &Path) -> bool {
    /// How a zip archive begins, which an `.hrcz` and an `.hrcv` are.
    const ZIP: &[u8] = b"PK";
    let mut head = [0; 8];
    let begins = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok();
    let hrc = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("hrcz") || e.eq_ignore_ascii_case("hrcv"));
    begins && (head == *theta_save::native::MAGIC || hrc && head.starts_with(ZIP))
}
