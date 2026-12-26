//! Hand management on files: HRC's "Rename Hand" (`RenameHandCommand`),
//! "Duplicate Hand" (`DuplicatehandHandler`, `DuplicateHandJob`), "Add
//! Postflop Strategy Data" (`ConvertpostflopHandler`) and "Change Postflop
//! Abstraction" (`ChangeabstractionsHandler`).
//!
//! HRC does these to the hand in the editor; a hand here lives in a file, so
//! they read a save file and write one.

use theta_hrc::HrcSave;
use super::AbstractionArg;
use crate::Output;
use theta_hrc::edit::{NOTHING_TO_CONVERT, NO_AVERAGES};
use theta_save::{Body, Save};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// `RenameHandCommand`'s validator: the dialog's complaint about a name, if any.
pub fn name_problem(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        // The dialog shows no text for it and keeps OK disabled.
        Some("Enter a name.")
    } else if name.encode_utf16().count() > 100 {
        Some("Name is too long.")
    } else if name.contains(['\\', '/', '\'', '"', '<', '>']) {
        Some("Name contains invalid characters.")
    } else if cfg!(windows) && theta_runtime::files::name_problem(name).is_some() {
        // HRC's rule lets these through; Windows writes `a:b` into a hidden stream of the file `a`.
        Some("Name contains invalid characters.")
    } else {
        None
    }
}

/// The name HRC shows for a hand loaded from `path`: the file name, with `.hrcz` or `.hrcv` taken out.
fn hand_name(path: &Path) -> String {
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    file.replace(".hrcz", "").replace(".hrcv", "")
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default()
}

fn existing(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if !p.is_file() {
        return Err(format!("{path}: no such file"));
    }
    Ok(p)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameArgs {
    path: String,
    name: String,
    #[serde(default)]
    check: bool,
    #[serde(default)]
    overwrite: bool,
}

pub fn rename_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["path", "name"],
        "properties": {
            "path": {"type": "string", "description": "The hand's file (.hrcz, .hrcv or a hand config .json)."},
            "name": {"type": "string", "description": "The new name: 1 to 100 characters, none of \\ / ' \" < >. The file keeps its folder and extension."},
            "check": {"type": "boolean", "default": false, "description": "Only check the name, as HRC's dialog does while typing."},
            "overwrite": {"type": "boolean", "default": false, "description": "Replace a file that already has the new name."}
        }
    })
}

pub fn rename(a: RenameArgs) -> Result<Output, String> {
    let from = existing(&a.path)?;
    let current = hand_name(&from);
    if let Some(problem) = name_problem(&a.name) {
        if a.check {
            return Ok(Output { json: json!({"valid": false, "problem": problem, "current": current}), text: problem.to_string() });
        }
        return Err(problem.to_string());
    }
    let ext = extension(&from);
    let file = if a.name.ends_with(&ext) { a.name.clone() } else { format!("{}{ext}", a.name) };
    let to = from.with_file_name(&file);
    if a.check {
        let value = json!({"valid": true, "problem": null, "current": current, "path": to.to_string_lossy(), "exists": to.exists() && to != from});
        return Ok(Output { json: value, text: format!("{} -> {}", from.display(), to.display()) });
    }
    if to != from {
        if to.exists() && !a.overwrite {
            return Err(format!("{} exists already; give \"overwrite\": true to replace it", to.display()));
        }
        theta_runtime::files::replace(&from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    let value = json!({"path": to.to_string_lossy(), "name": hand_name(&to), "previous": a.path});
    Ok(Output { json: value, text: format!("renamed to {}", to.display()) })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateArgs {
    path: String,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

pub fn duplicate_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["path"],
        "properties": {
            "path": {"type": "string", "description": "The hand's file (.hrcz or .hrcv)."},
            "to": {"type": "string", "description": "The copy's file. Default: \"Copy of <file name>\" next to the original, HRC's name for the duplicate."},
            "overwrite": {"type": "boolean", "default": false, "description": "Replace an existing file."}
        }
    })
}

/// "Duplicate Hand": a second hand with the same settings, tree, node data,
/// locks and equities. HRC copies every node's store through the bytes a
/// save holds, so the duplicate of a saved hand is that file again.
pub fn duplicate(a: DuplicateArgs) -> Result<Output, String> {
    let from = existing(&a.path)?;
    let file = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let to = match &a.to {
        Some(to) => PathBuf::from(to),
        None => from.with_file_name(format!("Copy of {file}")),
    };
    if to == from {
        return Err("the copy needs another file than the original".into());
    }
    if to.exists() && !a.overwrite {
        return Err(format!("{} exists already; give \"overwrite\": true to replace it", to.display()));
    }
    // A save file must be one: a damaged file is not worth a second copy.
    if extension(&from) != ".json" {
        theta_hrc::viewer::Viewer::open(&from).map(|_| ())?;
    }
    theta_runtime::files::copy_whole(&from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    let value = json!({"path": to.to_string_lossy(), "name": format!("Copy of {}", hand_name(&from)), "original": a.path});
    Ok(Output { json: value, text: format!("copied to {}", to.display()) })
}

fn complete(path: &str) -> Result<Save, String> {
    let save = Save::read_file(path)?;
    if !save.is_complete() {
        return Err(format!("{path}: a viewer save does not hold the whole hand; this needs a complete save (.hrcz)"));
    }
    Ok(save)
}

/// As HRC: into a temporary file next to the target, then moved over it (`theta_save::write_file_atomically`: a
/// temporary of this call's own, flushed with its error checked and synced before the rename). Until 2026-12-22 it was
/// one shared `<path>.tmp` (two writers, or a stale one, clashed), the zip's last buffer was flushed only on drop (a
/// failed write was lost and the truncated file replaced the good one) and nothing was synced.
fn write(save: &Save, path: &str) -> Result<(), String> {
    let target = Path::new(path);
    theta_save::write_file_atomically(target, |out| {
        if theta_save::native::wants_theta(target) {
            save.write_theta(out, theta_save::native::Options::default())
        } else {
            save.write(out)
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConvertArgs {
    path: String,
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    check: bool,
}

pub fn convert_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["path"],
        "properties": {
            "path": {"type": "string", "description": "A complete save (.hrcz)."},
            "save": {"type": "string", "description": "Where to write the converted hand. Default: over the file itself."},
            "check": {
                "type": "boolean", "default": false,
                "description": "Only report: how many postflop decisions store no averaged strategies, and HRC's warning for them."
            }
        }
    })
}

/// "Add Postflop Strategy Data", and with `check` the condition of the range
/// view's warning: the postflop nodes of a whole hand keep strategy sums for
/// the node only, and what HRC shows per hand there is the current strategy.
pub fn convert(a: ConvertArgs) -> Result<Output, String> {
    // "live:<id>": the hand of a live session, which is checked where it is (and converted in its working file).
    if let Some(held) = crate::live::live_hand(&a.path)? {
        let hand = held.read()?;
        if !a.check {
            return Err("a live session's hand is converted in its working file: write it there (/save) and convert that".into());
        }
        let mut before = theta_hrc::edit::PostflopData::default();
        for d in hand.solver.nodes.iter().filter_map(|n| n.decision()).filter(|d| d.street > 0) {
            before.decisions += 1;
            before.with_data += 1;
            if d.store_kind() == theta_hrc::edit::NODE_SUMS {
                before.without_averages += 1;
                before.added_values += d.buckets() * d.children.len();
            }
        }
        let text = match before.without_averages {
            0 => NOTHING_TO_CONVERT.to_string(),
            n => format!("{n} of {} postflop decisions store no averaged strategies
{NO_AVERAGES}", before.decisions),
        };
        let value = json!({
            "postflop_decisions": before.decisions,
            "without_averages": before.without_averages,
            "added_values": before.added_values,
            "warning": if before.without_averages > 0 { json!(NO_AVERAGES) } else { Value::Null },
        });
        return Ok(Output { json: value, text });
    }
    let mut save = complete(&a.path)?;
    let before = save.postflop_data();
    let mut value = json!({
        "postflop_decisions": before.decisions,
        "without_averages": before.without_averages,
        "added_values": before.added_values,
        // HRC shows it for a selected action of such a node once a board is chosen.
        "warning": if before.without_averages > 0 { json!(NO_AVERAGES) } else { Value::Null },
    });
    if a.check {
        let text = match before.without_averages {
            0 => NOTHING_TO_CONVERT.to_string(),
            n => format!("{n} of {} postflop decisions store no averaged strategies\n{NO_AVERAGES}", before.decisions),
        };
        return Ok(Output { json: value, text });
    }
    if before.without_averages == 0 {
        return Err(NOTHING_TO_CONVERT.into());
    }
    let converted = save.add_postflop_data()?;
    let target = a.save.as_deref().unwrap_or(&a.path);
    write(&save, target)?;
    value["converted"] = json!(converted);
    value["warning"] = Value::Null;
    value["saved"] = json!(target);
    let text = format!(
        "{converted} postflop nodes converted, written to {target}\nPostflop nodes have now been converted to store averaged strategies."
    );
    Ok(Output { json: value, text })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbstractionArgs {
    path: String,
    #[serde(default)]
    abstraction: Option<Value>,
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    check: bool,
}

pub fn abstraction_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["path"],
        "properties": {
            "path": {"type": "string", "description": "A complete save (.hrcz) of a whole hand solved with postflop betting."},
            "abstraction": {
                "type": ["string", "integer", "array"],
                "description": "The new bucket counts, as nash's abstraction: \"512\", \"1024,256,256\" (flop, turn, river) or \
                                \"default\". Left out: only the hand's current abstractions and the available ones are listed."
            },
            "save": {"type": "string", "description": "Where to write the changed hand. Default: over the file itself."},
            "check": {"type": "boolean", "default": false, "description": "Only report what would be reset."}
        }
    })
}

/// "Manage Postflop Abstractions": another bucket count for some streets.
/// The nodes of a street whose abstraction changes are reset.
pub fn change_abstraction(a: AbstractionArgs) -> Result<Output, String> {
    use theta_preflop::abstraction::Registry;
    let mut save = complete(&a.path)?;
    if save.settings.get("subtree").is_some_and(|s| !s.is_null()) {
        return Err("Changing abstractions is not yet possiblle for postflop calculations, coming soon.".into());
    }
    let current =
        save.abstractions().ok_or("This hand has been calculated with the postflop mode disabled, this operation is not available.")?;
    let registry = Registry::global();
    let available: Vec<Vec<i32>> = (1..=3).map(|street| registry.for_street(street).iter().map(|d| d.buckets).collect()).collect();
    let values = |save: &Save| -> [usize; 4] {
        let mut out = [0usize; 4];
        for node in &save.nodes {
            if let Body::Decision { street, data: Some(data), .. } = &node.body {
                out[usize::from(*street).min(3)] += data.values.len();
            }
        }
        out
    };
    let before = values(&save);
    let mut value = json!({
        "current": current.iter().map(|(buckets, id)| json!({"buckets": buckets, "id": id})).collect::<Vec<_>>(),
        "available": {"flop": available[0], "turn": available[1], "river": available[2]},
        "values": {"flop": before[1], "turn": before[2], "river": before[3]},
    });
    let Some(wanted) = &a.abstraction else {
        let list = |street: usize| available[street].iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ");
        let text = format!(
            "flop {} buckets (available: {})\nturn {} (available: {})\nriver {} (available: {})",
            current[0].0,
            list(0),
            current[1].0,
            list(1),
            current[2].0,
            list(2)
        );
        return Ok(Output { json: value, text });
    };
    let argument: AbstractionArg = AbstractionArg::deserialize(wanted).map_err(|e| format!("abstraction: {e}"))?;
    if matches!(&argument, AbstractionArg::Named(name) if name == "classes") {
        return Err("a saved hand's abstraction can only be changed to one of HRC's precomputed ones".into());
    }
    let (_, configuration) = super::abstraction_for(&argument)?;
    let list = configuration.ok_or("no abstraction")?;
    let entry = |street: usize| -> Result<(usize, String), String> {
        let e = &list["abstractions"][street];
        Ok((e["buckets"].as_u64().ok_or("no bucket count")? as usize, e["id"].as_str().ok_or("no id")?.to_string()))
    };
    let new = [entry(1)?, entry(2)?, entry(3)?];
    let changed: Vec<bool> = (0..3).map(|i| current[i].1.as_deref() != Some(new[i].1.as_str())).collect();
    let reset = save.change_abstraction(&new)?;
    let after = values(&save);
    value["new"] = json!(new.iter().map(|(buckets, id)| json!({"buckets": buckets, "id": id})).collect::<Vec<_>>());
    value["changed"] = json!({"flop": changed[0], "turn": changed[1], "river": changed[2]});
    value["reset_nodes"] = json!({"flop": reset[1], "turn": reset[2], "river": reset[3]});
    value["values_after"] = json!({"flop": after[1], "turn": after[2], "river": after[3]});
    let total = |v: &[usize; 4]| v[1] + v[2] + v[3];
    let mut text = format!(
        "{} nodes reset (flop {}, turn {}, river {}); stored numbers after the flop: {} -> {}",
        reset.iter().sum::<usize>(),
        reset[1],
        reset[2],
        reset[3],
        total(&before),
        total(&after)
    );
    if !changed.iter().any(|&c| c) {
        text = "Changing an abstraction will fully reset any Postflop nodes for that street! (nothing changes)".into();
    }
    if !a.check {
        let target = a.save.as_deref().unwrap_or(&a.path);
        write(&save, target)?;
        value["saved"] = json!(target);
        text.push_str(&format!("\nwritten to {target}"));
    }
    Ok(Output { json: value, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name_problem(""), Some("Enter a name."));
        assert_eq!(name_problem(&"x".repeat(101)), Some("Name is too long."));
        assert_eq!(name_problem(&"x".repeat(100)), None);
        assert_eq!(name_problem("a/b"), Some("Name contains invalid characters."));
        assert_eq!(name_problem("it's"), Some("Name contains invalid characters."));
        assert_eq!(name_problem("BU vs BB (3-bet pot) 40bb"), None);
    }

    /// `write` goes through a temporary file of its own: a `<path>.tmp` already there (another writer's, or one left
    /// behind; here a folder, which no one can create a file over) is not in its way. Until 2026-12-22 every writer
    /// used that one name and failed ("Is a directory"); two at once clashed.
    #[test]
    fn write_uses_a_temporary_file_of_its_own() {
        let dir = theta_runtime::tempdir::TempDir::new("files-write");
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/mc_hu_simple_tree.hrcz");
        let save = Save::read_file(fixture).unwrap();
        for name in ["hand.hrcz", "hand.theta"] {
            let target = dir.join(name);
            std::fs::create_dir_all(dir.join(format!("{name}.tmp"))).unwrap();
            write(&save, &target.to_string_lossy()).unwrap();
            assert_eq!(Save::read_file(&target).unwrap().nodes.len(), save.nodes.len(), "{name}");
        }
        let left: Vec<String> = std::fs::read_dir(&*dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), 4, "only the two files and the two folders: {left:?}");
    }

    #[test]
    fn rename_and_duplicate() {
        let dir = theta_runtime::tempdir::TempDir::new("files");
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/mc_hu_simple_tree.hrcz");
        let original = dir.join("hand.hrcz");
        std::fs::copy(fixture, &original).unwrap();
        let path = |p: &Path| p.to_string_lossy().into_owned();
        let copy = duplicate(DuplicateArgs { path: path(&original), to: None, overwrite: false }).unwrap();
        assert_eq!(copy.json["name"], "Copy of hand");
        let copied = dir.join("Copy of hand.hrcz");
        assert_eq!(std::fs::read(&copied).unwrap(), std::fs::read(&original).unwrap());
        assert!(duplicate(DuplicateArgs { path: path(&original), to: None, overwrite: false }).unwrap_err().contains("exists already"));
        let renamed = rename(RenameArgs { path: path(&copied), name: "SB open".into(), check: false, overwrite: false }).unwrap();
        assert_eq!(renamed.json["name"], "SB open");
        assert!(dir.join("SB open.hrcz").is_file() && !copied.exists());
        let bad = rename(RenameArgs { path: path(&original), name: "a<b".into(), check: true, overwrite: false }).unwrap();
        assert_eq!(bad.json["problem"], "Name contains invalid characters.");
        // A hand without postflop play has nothing to convert and no abstraction to change.
        let checked = convert(ConvertArgs { path: path(&original), save: None, check: true }).unwrap();
        assert_eq!((&checked.json["without_averages"], &checked.json["warning"]), (&json!(0), &Value::Null));
        assert_eq!(convert(ConvertArgs { path: path(&original), save: None, check: false }).unwrap_err(), NOTHING_TO_CONVERT);
        let refused = change_abstraction(AbstractionArgs { path: path(&original), abstraction: None, save: None, check: true });
        assert!(refused.unwrap_err().contains("postflop mode disabled"));
    }
}
