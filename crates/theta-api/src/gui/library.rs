//! Organising the saved-ranges library and the structure library
//! (`theta_library::organize`): the bookmarked-ranges panel of HRC's range
//! editor and its Structure Manager, on a library file.

use crate::Output;
use theta_library::organize::{self, Address, Folder, Position};
use theta_library::own_file;
use theta_library::ranges::{RangeFolder, SavedRange};
use theta_library::structure::{self, BountyType, StructureFolder, TournamentStructure};
use theta_runtime::error::Error;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryArgs {
    file: String,
    kind: String,
    #[serde(default = "list")]
    action: String,
    #[serde(default)]
    selected: Option<String>,
    #[serde(default)]
    items: Vec<String>,
    #[serde(default)]
    target: Option<String>,
    #[serde(default = "on")]
    position: String,
    #[serde(default)]
    name: Option<String>,
    /// export of structures: all items under one folder, where HRC writes the first only.
    #[serde(default)]
    gather: bool,
    #[serde(default)]
    range: Option<String>,
    #[serde(default)]
    structure: Option<Value>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    from: Vec<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

fn list() -> String {
    "list".into()
}

fn on() -> String {
    "on".into()
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["file", "kind"],
        "properties": {
            "file": {"type": "string", "description": "The library file (HRC's rangesdata/custom.json or structuredata/custom.json, or any file in that format). A missing file is an empty library \"Custom\"."},
            "kind": {"enum": ["ranges", "structures"]},
            "action": {
                "enum": ["list", "save", "new_category", "add", "rename", "delete", "move", "copy", "cut", "paste", "import", "export"],
                "default": "list",
                "description": "list: the tree with the address of every node. save: rewrite the file as HRC writes it. new_category: a folder (name, default \"New Category\") in the \
                                current folder. add: a range (name, range) or structure (structure, HRC's JSON form) in the current folder. \
                                rename: selected gets name. delete: items. move: items are dropped on, before or after target (drag and drop). \
                                copy / cut: items as HRC's clipboard text (returned as clipboard). paste: text into the current folder. \
                                import: the files from. export: items (none: the whole library) to the file to. \
                                The current folder is selected if that is a folder, the folder of selected if it is a range or \
                                structure, and the root without selected. Every change is written to file at once."
            },
            "selected": {"type": "string", "description": "Address of the selected node: \"\" the root, \"0.2\" a folder (third sub-folder of the first folder), \"0.2#1\" the second range or structure in it."},
            "items": {"type": "array", "items": {"type": "string"}, "description": "Addresses of the nodes acted on."},
            "target": {"type": "string", "description": "move: address of the node dropped on."},
            "position": {"enum": ["on", "before", "after"], "default": "on", "description": "move: where relative to target."},
            "name": {"type": "string", "description": "A name of 1 to 100 characters. export of several ranges: the folder they are put under (default \"Custom Folder\"); with `gather`, the \
                                           folder the structures are put under."},
            "gather": {"type": "boolean", "default": false, "description": "export of structures: put all items under a folder called `name` (default \"Custom Folder\"). Without it only the first item is exported, as in HRC."},
            "range": {"type": "string", "description": "add (ranges): the range in HRC notation."},
            "structure": {"type": "object", "description": "add (structures): {\"name\", \"prizes\": {\"1\": 60, ..}, \"bountyType\", ..} as the structure operation returns it."},
            "text": {"type": "string", "description": "paste: the clipboard text (what copy returned, or for ranges a range in HRC notation)."},
            "from": {"type": "array", "items": {"type": "string"}, "description": "import: the files to read (ranges: one)."},
            "to": {"type": "string", "description": "export: the file to write."},
            "overwrite": {"type": "boolean", "default": false, "description": "export: replace the file if there is one."}
        }
    })
}

fn bounty_name(t: Option<BountyType>) -> &'static str {
    match t {
        Some(BountyType::Ko) => "ko",
        Some(BountyType::Pko) => "pko",
        _ => "none",
    }
}

fn range_tree(folder: &RangeFolder, path: &mut Vec<usize>, lines: &mut String) -> Value {
    let address = |path: &[usize], item: Option<usize>| Address { folders: path.to_vec(), item }.text();
    let indent = "  ".repeat(path.len());
    lines.push_str(&format!("{indent}[{}] {}/\n", address(path, None), folder.name.clone().unwrap_or_default()));
    let items: Vec<Value> = folder
        .ranges
        .iter()
        .enumerate()
        .map(|(i, r)| {
            lines.push_str(&format!("{indent}  [{}] {}: {}\n", address(path, Some(i)), r.name.clone().unwrap_or_default(), r.range.clone().unwrap_or_default()));
            json!({"id": address(path, Some(i)), "name": r.name, "range": r.range})
        })
        .collect();
    let folders: Vec<Value> = (0..folder.folders.len())
        .map(|i| {
            path.push(i);
            let v = range_tree(&folder.folders[i], path, lines);
            path.pop();
            v
        })
        .collect();
    json!({"id": address(path, None), "name": folder.name, "folders": folders, "ranges": items})
}

fn structure_tree(folder: &StructureFolder, path: &mut Vec<usize>, lines: &mut String) -> Value {
    let address = |path: &[usize], item: Option<usize>| Address { folders: path.to_vec(), item }.text();
    let indent = "  ".repeat(path.len());
    lines.push_str(&format!("{indent}[{}] {}/\n", address(path, None), folder.name().unwrap_or_default()));
    let items: Vec<Value> = folder
        .structures
        .iter()
        .enumerate()
        .map(|(i, s)| {
            lines.push_str(&format!("{indent}  [{}] {} ({} paid)\n", address(path, Some(i)), s.name().unwrap_or_default(), s.paid_spots()));
            json!({
                "id": address(path, Some(i)), "name": s.name(), "paid": s.paid_spots(), "bounty_type": bounty_name(s.bounty_type),
                "payouts": s.payouts().ok(),
                "structure": serde_json::from_str::<Value>(&s.to_gson().compact()).unwrap_or(Value::Null),
            })
        })
        .collect();
    let folders: Vec<Value> = (0..folder.folders.len())
        .map(|i| {
            path.push(i);
            let v = structure_tree(&folder.folders[i], path, lines);
            path.pop();
            v
        })
        .collect();
    json!({"id": address(path, None), "name": folder.name(), "folders": folders, "structures": items})
}

/// What an action did besides changing the tree.
#[derive(Default)]
struct Done {
    changed: bool,
    note: String,
    extra: Vec<(&'static str, Value)>,
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

/// The actions that change nothing in the library: they only look at it.
const LOOKING: [&str; 3] = ["list", "copy", "export"];

/// Does an action on the library of `a`: on what its file holds, which is written again where the action changes it.
fn on_library<F: Folder>(a: &LibraryArgs, action: impl FnOnce(&mut F) -> Result<Done, Error>) -> Result<(F, Done), Error> {
    let path = Path::new(&a.file);
    if LOOKING.contains(&a.action.as_str()) {
        let mut root = own_file::read(path)?;
        let done = action(&mut root)?;
        return Ok((root, done));
    }
    own_file::change(path, |root| action(root).map(|done| (done.changed, done)))
}

/// The actions both libraries share. `structures` selects the Structure
/// Manager's variants where the two differ.
fn act<F: Folder>(root: &mut F, a: &LibraryArgs, structures: bool, new_item: &dyn Fn(&LibraryArgs) -> Result<F::Item, String>) -> Result<Done, String> {
    let selected = a.selected.as_deref().map(Address::parse).transpose()?;
    let items: Vec<Address> = a.items.iter().map(|i| Address::parse(i)).collect::<Result<_, _>>()?;
    let mut done = Done { changed: !LOOKING.contains(&a.action.as_str()), ..Done::default() };
    match a.action.as_str() {
        "list" => {}
        // "Save": the file in HRC's own form.
        "save" => {}
        "new_category" => {
            let name = a.name.as_deref().unwrap_or("New Category");
            if name.is_empty() || name.encode_utf16().count() > 100 {
                return Err(if name.is_empty() { "Enter a name." } else { "Name is too long." }.into());
            }
            let at = organize::new_folder(root, selected.as_ref(), name)?;
            done.extra.push(("created", json!(at.text())));
        }
        "add" => {
            let at = organize::add_item(root, selected.as_ref(), new_item(a)?, structures)?;
            done.extra.push(("created", json!(at.text())));
        }
        "rename" => {
            let node = selected.ok_or("rename needs `selected`")?;
            organize::rename(root, &node, a.name.as_deref().ok_or("rename needs `name`")?)?;
        }
        "delete" => {
            let removed = organize::delete(root, &items)?;
            done.extra.push(("deleted", json!(removed)));
        }
        "move" => {
            let target = Address::parse(a.target.as_deref().ok_or("move needs `target`")?)?;
            let position = match a.position.as_str() {
                "on" => Position::On,
                "before" => Position::Before,
                "after" => Position::After,
                other => return Err(format!("position \"{other}\": on, before or after")),
            };
            let moved = organize::move_nodes(root, &items, &target, position)?;
            done.extra.push(("moved", json!(moved)));
        }
        "copy" | "cut" => {
            let text = organize::copy_text(root, &items, structures)?;
            done.extra.push(("clipboard", json!(text)));
            if a.action == "cut" {
                organize::delete(root, &items)?;
            }
        }
        "paste" => {
            let text = a.text.as_deref().ok_or("paste needs `text`")?;
            let added = organize::paste(root, selected.as_ref(), text)?;
            done.extra.push(("pasted", json!(added)));
        }
        "export" => {
            let to = a.to.as_deref().ok_or("export needs `to`")?;
            // HRC's "Export Selected Structures" writes the first selected node only and ignores the
            // name. With `gather`, the structures go under a folder of that name, as its range export does.
            let gathered = structures && a.gather;
            let name = if structures && !gathered { None } else { a.name.as_deref().or(gathered.then_some("Custom Folder")) };
            let folder = organize::export(root, &items, name, structures && !gathered)?;
            let file = if structures && !to.ends_with(".json") { format!("{to}.json") } else { to.to_string() };
            theta_runtime::files::ask_before(file.as_ref(), a.overwrite, "to")?;
            theta_runtime::files::write_over(file.as_ref(), folder.text()).map_err(|e| format!("{file}: {e}"))?;
            done.note = format!("{} {} were successfully exported to:\n{file}", folder.count(), if structures { "structures" } else { "ranges" });
            done.extra.push(("exported", json!(folder.count())));
            done.extra.push(("to", json!(file)));
        }
        other => return Err(format!("unknown action \"{other}\"")),
    }
    Ok(done)
}

pub fn run(a: LibraryArgs) -> Result<Output, String> {
    let mut lines = String::new();
    let (tree, done) = match a.kind.as_str() {
        "ranges" => {
            let (root, done) = on_library(&a, |root| {
                let done = match a.action.as_str() {
                    "import" => {
                        let [from] = &a.from[..] else { return Err("import of ranges takes one file in `from`".into()) };
                        let count = organize::import_ranges(root, &read(from)?).map_err(|e| format!("Failed to import ranges from file:\n{from} ({e})"))?;
                        Done {
                            changed: true,
                            note: {
                                let folder = root.folders.last().and_then(|f| f.name.clone()).unwrap_or_default();
                                format!("{count} ranges were successfully imported into the Custom/{folder} category.")
                            },
                            extra: vec![("imported", json!(count))],
                        }
                    }
                    // A range on the clipboard is pasted as "Copied Range" (`aE.e()` tries that first).
                    "paste" if a.text.as_deref().is_some_and(|t| theta_preflop::range::parse_range(t).is_some()) => {
                        let range = theta_preflop::range::parse_range(a.text.as_deref().unwrap_or_default()).expect("just parsed");
                        let selected = a.selected.as_deref().map(Address::parse).transpose()?;
                        let item = SavedRange { name: Some("Copied Range".into()), range: Some(theta_preflop::range::format_range(&range)) };
                        let at = organize::add_item(root, selected.as_ref(), item, false)?;
                        Done { changed: true, note: String::new(), extra: vec![("created", json!(at.text())), ("pasted", json!(1))] }
                    }
                    _ => act(root, &a, false, &|a| {
                        let text = a.range.as_deref().ok_or("add needs `range`")?;
                        let range = theta_preflop::range::parse_range(text).ok_or("not a valid range")?;
                        Ok(SavedRange { name: Some(a.name.clone().unwrap_or_else(|| "New Range".into())), range: Some(theta_preflop::range::format_range(&range)) })
                    })?,
                };
                Ok(done)
            })?;
            (range_tree(&root, &mut Vec::new(), &mut lines), done)
        }
        "structures" => {
            let (root, done) = on_library(&a, |root| {
                let done = match a.action.as_str() {
                    "import" => {
                        if a.from.is_empty() {
                            return Err("import needs the files in `from`".into());
                        }
                        let mut texts = Vec::new();
                        for from in &a.from {
                            let text = read(from)?;
                            structure::parse_structures(&text).map_err(|e| format!("Failed to import structures from file:\n{from} ({e})"))?;
                            texts.push(text);
                        }
                        let count = organize::import_structures(root, &texts)?;
                        Done {
                            changed: true,
                            note: format!("{count} structures were successfully imported into the Custom/Imported category."),
                            extra: vec![("imported", json!(count))],
                        }
                    }
                    _ => act(root, &a, true, &|a| {
                        let given = a.structure.as_ref().ok_or("add needs `structure`")?;
                        let mut s = TournamentStructure::from_json(given)?;
                        if let Some(name) = &a.name {
                            s.set_name(name);
                        }
                        if s.raw_name.is_none() {
                            s.set_name("New Structure");
                        }
                        // The editor files a copy (`StructureManagerEditor.b(StructureFolder, int, TournamentStructure)`).
                        Ok(s.filed()?)
                    })?,
                };
                Ok(done)
            })?;
            (structure_tree(&root, &mut Vec::new(), &mut lines), done)
        }
        other => return Err(format!("kind \"{other}\": ranges or structures")),
    };
    let mut value = json!({"tree": tree, "saved": done.changed});
    for (key, extra) in done.extra {
        value[key] = extra;
    }
    let mut text = lines.trim_end().to_string();
    if !done.note.is_empty() {
        value["message"] = json!(done.note);
        text = format!("{}\n{text}", done.note);
    }
    Ok(Output { json: value, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody else has the turn: who only looks is answered, and who changes waits.
    #[test]
    fn looking_at_a_library_takes_no_turn() {
        use std::time::Duration;
        let dir = theta_runtime::tempdir::TempDir::new("library-look");
        let (file, out) = (dir.file("custom.json"), dir.file("out.json"));
        let call = |action: &str| {
            let a = json!({"file": file, "kind": "ranges", "action": action, "items": ["#0"], "to": out, "name": "UTG", "range": "AA"});
            let (done, answer) = std::sync::mpsc::channel();
            std::thread::spawn(move || done.send(run(serde_json::from_value(a).unwrap()).map(drop)));
            answer
        };
        call("add").recv().unwrap().unwrap();
        let turn = theta_runtime::files::Turn::at(file.as_ref()).unwrap();
        for action in LOOKING {
            let answered = call(action).recv_timeout(Duration::from_secs(20));
            assert_eq!(answered.unwrap_or_else(|_| panic!("{action} waits for a turn")), Ok(()), "{action}");
        }
        let change = call("add");
        assert!(change.recv_timeout(Duration::from_millis(200)).is_err(), "a change does not wait");
        drop(turn);
        change.recv().unwrap().unwrap();
    }

    #[test]
    fn a_ranges_library_on_disk() {
        let dir = theta_runtime::tempdir::TempDir::new("library-edit");
        let file = dir.join("custom.json").to_string_lossy().into_owned();
        let call = |extra: Value| -> Result<Output, String> {
            let mut a = json!({"file": file, "kind": "ranges"});
            for (k, v) in extra.as_object().unwrap() {
                a[k] = v.clone();
            }
            run(serde_json::from_value(a).unwrap())
        };
        call(json!({"action": "new_category", "name": "6max"})).unwrap();
        let added = call(json!({"action": "add", "selected": "0", "name": "UTG", "range": "22+, ATs+"})).unwrap();
        assert_eq!(added.json["created"], "0#0");
        call(json!({"action": "add", "name": "top", "range": "KK+"})).unwrap();
        call(json!({"action": "move", "items": ["#0"], "target": "0#0", "position": "after"})).unwrap();
        let listed = call(json!({})).unwrap();
        assert_eq!(listed.json["tree"]["folders"][0]["ranges"][1]["name"], "top");
        assert_eq!(listed.json["saved"], false);
        // Export two ranges, import them into the same library, and paste a plain range.
        let out = dir.join("out.json").to_string_lossy().into_owned();
        let exported = call(json!({"action": "export", "items": ["0#0", "0#1"], "to": out, "name": "Mine"})).unwrap();
        assert_eq!(exported.json["exported"], 2);
        let imported = call(json!({"action": "import", "from": [out]})).unwrap();
        assert_eq!(imported.json["tree"]["folders"][1]["name"], "Mine");
        let pasted = call(json!({"action": "paste", "selected": "1", "text": "AA, AKs"})).unwrap();
        assert_eq!(pasted.json["tree"]["folders"][1]["ranges"][2], json!({"id": "1#2", "name": "Copied Range", "range": "AA, AKs"}));
        let cut = call(json!({"action": "cut", "items": ["1"]})).unwrap();
        assert!(cut.json["clipboard"].as_str().unwrap().contains("Copied Range"));
        assert_eq!(cut.json["tree"]["folders"].as_array().unwrap().len(), 1);
        assert!(call(json!({"action": "rename", "selected": "7", "name": "x"})).is_err());
    }

    #[test]
    fn several_structures_are_exported_under_a_name() {
        let dir = theta_runtime::tempdir::TempDir::new("library-edit-structures");
        let file = dir.join("custom.json").to_string_lossy().into_owned();
        let call = |mut args: Value| {
            args["file"] = json!(file);
            args["kind"] = json!("structures");
            crate::call("library_edit", &args)
        };
        call(json!({"action": "new_category", "name": "A"})).unwrap();
        call(json!({"action": "add", "selected": "0", "structure": {"name": "in", "prizes": {"1": 100}}})).unwrap();
        call(json!({"action": "add", "structure": {"name": "top", "prizes": {"1": 60, "2": 40}}})).unwrap();
        let out = dir.join("out.json").to_string_lossy().into_owned();
        // As in HRC: the first selected node only.
        let first = call(json!({"action": "export", "items": ["0#0", "#0"], "to": out, "overwrite": true})).unwrap();
        assert_eq!(first.json["exported"], 1);
        // A name alone changes nothing, as in HRC.
        let named = call(json!({"action": "export", "items": ["0#0", "#0"], "to": out, "name": "Picked", "overwrite": true})).unwrap();
        assert_eq!(named.json["exported"], 1);
        // With `gather`: all of them, under a folder of that name.
        let both = call(json!({"action": "export", "items": ["0#0", "#0"], "to": out, "name": "Picked", "gather": true, "overwrite": true})).unwrap();
        assert_eq!(both.json["exported"], 2);
        let written: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(written["name"], "Picked");
        assert_eq!(written["structures"].as_array().unwrap().len(), 2);
    }
}
