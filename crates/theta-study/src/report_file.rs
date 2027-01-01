//! **Reports are not saved to files for now** (owner, 2026-12-26; docs/reference/reports-parked.md): the two operations answer with `said::reports_parked`'s
//! words, and so does every operation that is given such a file ([`given`]). The code below stays; its tests call it by [`inside`], which no operation does.
//!
//! Report files and file kinds: `postflop_report_save` writes a whole postflop report (the flop
//! report, then the turn and river reports made from it) into one `.theta` file,
//! `postflop_report_load` opens it again, and `file_kind` names what a file is (preflop hand,
//! postflop tree, multiway game, report, setup) for the GUI's Open and the desktop app's recent
//! files. The file format is theta-save's (`theta_save::report`); the report itself is kept as
//! the JSON `postflop_report` returns, so this module does not depend on how reports are made.

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use theta_save::report::Report;

pub fn save_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["path", "flop"],
        "properties": {
            "path": {"type": "string", "description": "The file to write (.theta; another extension is refused). An existing file is replaced only with overwrite."},
            "flop": {"type": "object", "description": "The flop report: postflop_report's answer (or report_queue's result), as returned."},
            "request": {"type": "object", "description": "The postflop_report arguments the report was made with (kept, so the report can be run again or extended)."},
            "turn": {"type": "object", "description": "Turn reports by flop: {\"Kh7d2c\": report, ...}, each as its operation returned it."},
            "river": {"type": "object", "description": "River reports by flop and turn: {\"Kh7d2c As\": report, ...}."},
            "title": {"type": "string", "description": "A name for the report, written into the file: whoever opens it reads it (not given: the file's name, which is not written)."},
            "overwrite": {"type": "boolean", "default": false},
        }
    })
}

pub fn load_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["path"],
        "properties": {
            "path": {"type": "string", "description": "A report file written by postflop_report_save."},
        }
    })
}

pub fn kind_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["path"],
        "properties": {
            "path": {"type": "string"},
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveArgs {
    path: String,
    flop: Value,
    #[serde(default)]
    request: Option<Value>,
    #[serde(default)]
    turn: Option<Map<String, Value>>,
    #[serde(default)]
    river: Option<Map<String, Value>>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathArgs {
    path: String,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn stem(path: &std::path::Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn title_of(r: &Report, path: &std::path::Path) -> String {
    if r.title.trim().is_empty() { stem(path) } else { r.title.clone() }
}

/// A report without paths and without the settings of the machine it was asked on, on its way into a file and out of one, whoever wrote it.
fn clean(r: &mut Report) {
    [&mut r.request, &mut r.flop].into_iter().chain(r.turn.values_mut()).chain(r.river.values_mut()).for_each(|v| {
        crate::inputs::without_paths(v);
    });
    let own = |v: &mut Value| {
        if let Some(m) = v.as_object_mut() {
            ["device", "threads", "memory_mb", "gpu_share", "handle", "save", "refresh"].iter().for_each(|k| drop(m.shift_remove(*k)));
        }
    };
    own(&mut r.request);
    // Where and with how much memory it ran: into the note of the machine, which nothing acts on.
    if let Some(run) = r.flop.as_object_mut().and_then(|m| m.shift_remove("run_device")) {
        if let Some(last) = r.flop.get_mut("solved_with").and_then(Value::as_array_mut).and_then(|l| l.last_mut()).filter(|l| l.is_object()) {
            last["run"] = run;
        }
    }
    // So are the notes on why a flop ran where it did.
    let mut why = Map::new();
    for row in r.flop.get_mut("flops").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        let model = row.get_mut("villain_model").and_then(|v| v.get_mut("solved_again")).and_then(Value::as_object_mut).and_then(|m| m.shift_remove("note"));
        let notes: Vec<Value> = [row.shift_remove("device_note"), model].into_iter().flatten().filter(Value::is_string).collect();
        if let (Some(flop), false) = (row.get("flop").and_then(Value::as_str), notes.is_empty()) {
            why.insert(flop.into(), Value::Array(notes));
        }
    }
    if let Some(last) = r.flop.get_mut("solved_with").and_then(Value::as_array_mut).and_then(|l| l.last_mut()).filter(|l| l.is_object() && !why.is_empty()) {
        last["flops"] = Value::Object(why);
    }
    if let Some(v) = r.request.get_mut("villain_model").filter(|v| v.is_object()) {
        v["model"] = crate::models::for_a_file(&v["model"]);
    }
    [&mut r.flop].into_iter().chain(r.turn.values_mut()).chain(r.river.values_mut()).for_each(crate::models::answers_for_a_file);
    [&mut r.request, &mut r.flop].into_iter().filter_map(|v| v.get_mut("spot")).for_each(own);
}

fn flop_count(flop: &Value) -> usize {
    flop.get("flops").and_then(Value::as_array).map_or(0, Vec::len)
}

fn path_in(args: &Value) -> &str {
    args["path"].as_str().unwrap_or("a report")
}

/// `postflop_report_save`: parked.
pub fn save(args: &Value) -> Result<Output, String> {
    Err(theta_runtime::fault::said::report_refused(path_in(args)).into())
}

/// `postflop_report_load`: parked.
pub fn load(args: &Value) -> Result<Output, String> {
    save(args)
}

/// Refuses a call that names a report file to be read, whichever operation it is.
pub fn given(args: &Value) -> Result<(), String> {
    // (Damage in the byte that names the kind makes a report of any other file: who opens it says that it is damaged.)
    let damaged = |p: &str| {
        let read = std::fs::File::open(p).map_err(|e| e.to_string()).and_then(|mut f| theta_runtime::stored::header::Header::read(&mut f).map(drop).map_err(String::from));
        read.is_err_and(|e| theta_runtime::fault::of(&e).is_some_and(|f| f.json()["code"] == "file_unreadable"))
    };
    let report = |p: &&str| theta_save::report::file_kind(p) == Some("report") && !damaged(p);
    match ["file", "path", "input"].iter().filter_map(|k| args[*k].as_str()).find(report) {
        Some(path) => Err(theta_runtime::fault::said::report_refused(path).into()),
        None => Ok(()),
    }
}

/// Saving and opening a report as they were, from inside.
#[doc(hidden)]
pub mod inside {
    pub use super::{load_report as load, save_report as save};
}

fn remarks_of(path: &std::path::Path) -> Result<theta_runtime::stored::header::Remarks, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    theta_runtime::stored::header::Header::read(&mut f)?.0.remarks(&mut f).map_err(String::from)
}

#[doc(hidden)]
pub fn save_report(args: &Value) -> Result<Output, String> {
    let a: SaveArgs = crate::parse(args)?;
    let path = std::path::Path::new(&a.path);
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("theta")) {
        return Err(format!("{}: a report is saved as a .theta file", a.path));
    }
    if !a.flop.is_object() {
        return Err("flop: the flop report (postflop_report's answer) is an object".into());
    }
    if path.exists() && !a.overwrite {
        return Err(format!("{} exists (overwrite: true replaces it)", a.path));
    }
    // The report may be opened on another person's computer: no path, nothing of this machine, the day and not the time.
    let mut request = a.request.unwrap_or(Value::Null);
    let mut warnings: Vec<String> = vec![];
    // What its spot and its model name by a file goes in as what they hold; each by itself, and what cannot be read is said.
    match crate::inputs::resolve("postflop_report", &request) {
        Ok(read) => request = read,
        // The spot as it was solved, with those files read, is in the report.
        Err(e) if a.flop["spot"].is_object() => {
            request["spot"] = a.flop["spot"].clone();
            warnings.push(format!("a file the request names cannot be read now ({e}): the saved request has the spot as it was solved"));
        }
        Err(e) => {
            request = Value::Null;
            warnings.push(format!("the request is not in the file, the report cannot be run again from it: {e}"));
        }
    }
    match crate::models::inline("postflop_report", &request) {
        Ok(read) => request = read,
        Err(e) => warnings.push(format!("the player model is not in the file, choose one to run the report again from it: {e}")),
    }
    crate::equity::name_fgs_depth(&mut request);
    let mut report = Report {
        // (None given: the file goes by its name, whatever that is on the day. A name of the day it was saved is not written into it.)
        title: a.title.filter(|t| !t.trim().is_empty()).unwrap_or_default(),
        request,
        flop: a.flop,
        turn: a.turn.unwrap_or_default(),
        river: a.river.unwrap_or_default(),
        // (The user's own words stay when the report is saved over again.)
        remarks: if path.exists() { remarks_of(path).map_err(|e| format!("{}: the remarks in it cannot be read, so it is not written over ({e}): give another name", path.display()))? } else { Default::default() },
    };
    clean(&mut report);
    let title = title_of(&report, path);
    let bytes = report.write_file(path, now() / 86_400 * 86_400, &json!(crate::spots::summary::of_a_report(&report.flop["spot"])))?;
    let flops = flop_count(&report.flop);
    let json = json!({
        "path": a.path, "bytes": bytes, "title": title, "flops": flops,
        "turn_reports": report.turn.len(), "river_reports": report.river.len(),
    });
    let mut json = json;
    if !warnings.is_empty() {
        json["warnings"] = json!(warnings);
    }
    let mut text = format!(
        "saved {} ({} flops, {} turn and {} river reports)",
        a.path,
        flops,
        report.turn.len(),
        report.river.len()
    );
    warnings.iter().for_each(|w| text.push_str(&format!("\nwarning: {w}")));
    Ok(Output { json, text })
}

#[doc(hidden)]
pub fn load_report(args: &Value) -> Result<Output, String> {
    let a: PathArgs = crate::parse(args)?;
    let (mut report, saved_at) = Report::read_file(&a.path)?;
    crate::equity::saved_fgs_depth(&mut report.request)?;
    clean(&mut report);
    let title = title_of(&report, std::path::Path::new(&a.path));
    let flops = flop_count(&report.flop);
    let text = format!(
        "{}: {} flops, {} turn and {} river reports",
        title,
        flops,
        report.turn.len(),
        report.river.len()
    );
    let json = json!({
        "path": a.path, "title": title, "time_saved": saved_at, "flops": flops,
        "file_info": {"contents": "strategy", "solved_with": report.flop["solved_with"]},
        "request": report.request, "flop": report.flop, "turn": report.turn, "river": report.river,
    });
    Ok(Output { json, text })
}

/// What a file is, by its extension and (for `.theta`) its header: (format, kind).
pub fn kind_of(path: &std::path::Path) -> (String, Option<&'static str>) {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let kind = match ext.as_str() {
        "theta" => theta_save::report::file_kind(path).filter(|kind| *kind != "report"),
        "hrcz" | "hrcv" => Some("preflop"),
        "json" => Some("setup"),
        _ => None,
    };
    (ext, kind)
}

/// What a file is by its header alone: the quick look of a list of files (`file_kind` the operation reads on, and says what is damaged).
pub fn kind_of_header(path: &std::path::Path) -> Option<&'static str> {
    theta_save::report::file_kind(path)
}

/// `file_kind`.
pub fn kind(args: &Value) -> Result<Output, String> {
    let a: PathArgs = crate::parse(args)?;
    let path = std::path::Path::new(&a.path);
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file());
    let (format, kind) = if meta.is_some() { kind_of(path) } else { (String::new(), None) };
    let json = json!({
        "path": a.path, "exists": meta.is_some(), "bytes": meta.as_ref().map(|m| m.len()),
        "format": format, "kind": kind,
    });
    let text = match (&meta, kind) {
        (None, _) => format!("{}: no such file", a.path),
        (Some(_), Some(kind)) => format!("{}: {kind} ({format})", a.path),
        (Some(_), None) if theta_save::report::file_kind(path) == Some("report") => theta_runtime::fault::said::report_refused(&a.path).into(),
        (Some(_), None) if json["format"] == "cfr" => theta_runtime::fault::said::cfr_refused(&a.path).into(),
        (Some(_), None) => format!("{}: not a file theta opens", a.path),
    };
    Ok(Output { json, text })
}

#[cfg(test)]
mod tests {
    use super::inside::{load, save};
    use super::*;
    use theta_runtime::tempdir::TempDir;

    /// A player model is its numbers in a file: not whose they are, nor where they were counted.
    #[test]
    fn a_report_says_nothing_of_whose_model_it_was() {
        let dir = TempDir::new("report-model");
        let path = dir.file("r.theta");
        let profile = json!({"name": "vault Bob", "kind": "vault", "description": "VAULT, Bob: 9 hands", "created": "2026-12-25T10:00:00Z",
            "source": {"vault": {"db": "/Users/me/vault.db", "who": "Bob"}}, "postflop": {"flop": {"cbet": {"value": 0.7, "evidence": "measured", "n": 41}}}});
        let info = json!({"model": "vault Bob", "kind": "vault", "player": "IP", "decisions": 3});
        let flop = json!({"flops": [{"flop": "Kh7d2c", "villain_model": {"model": info}}], "villain_model": {"model": "vault Bob", "player": "ip"}});
        save(&json!({"path": path, "flop": flop, "request": {"villain_model": {"model": profile, "player": "ip"}}})).unwrap();
        let (file, _) = Report::read_file(&path).unwrap();
        let text = file.document(0).to_string();
        assert!(!["Bob", "vault", "/Users", "2026-12"].iter().any(|w| text.contains(w)), "{text}");
        assert_eq!(file.request["villain_model"]["model"]["postflop"], json!({"flop": {"cbet": 0.7}}));
        assert_eq!(file.flop["flops"][0]["villain_model"]["model"]["decisions"], 3);
        // The numbers are a model again.
        crate::models::resolve(&file.request["villain_model"]["model"], None).unwrap();
        // A model that is not there any more is said, and its name stays out.
        let said = save(&json!({"path": path, "overwrite": true, "flop": flop, "request": {"villain_model": {"model": "Bob who left", "dir": dir.to_string_lossy()}}})).unwrap();
        assert!(said.json["warnings"][0].as_str().unwrap().contains("player model is not in the file"));
        assert!(!Report::read_file(&path).unwrap().0.request.to_string().contains("Bob"));
    }

    #[test]
    fn save_load_kind() {
        let dir = TempDir::new("report-file");
        let path = dir.file("btn-bb.theta");
        let flop = json!({"flops": [{"flop": "Kh7d2c"}, {"flop": "As8d3c"}], "overall": {}});
        let saved = save(&json!({"path": path, "flop": flop, "request": {"flops": "quick"}, "turn": {"Kh7d2c": {"turns": []}}})).unwrap();
        assert_eq!(saved.json["flops"], 2);
        assert_eq!(saved.json["title"], "btn-bb");
        assert!(save(&json!({"path": path, "flop": flop})).unwrap_err().contains("exists"));
        save(&json!({"path": path, "flop": flop, "title": "Again", "overwrite": true})).unwrap();
        let back = load(&json!({"path": path})).unwrap();
        assert_eq!(back.json["flop"], flop);
        assert_eq!(back.json["title"], "Again");
        assert_eq!(back.json["turn"], json!({}));
        // No operation saves, opens or names one, and all say so in the same words.
        let parked = "Theta does not save reports to a file for now. Export the numbers as CSV";
        let what = kind(&json!({"path": path})).unwrap();
        assert!(what.json["kind"].is_null() && what.text.contains(parked), "{}", what.text);
        for e in [super::save(&json!({"path": dir.file("new.theta"), "flop": flop})).unwrap_err(), super::load(&json!({"path": path})).unwrap_err(), given(&json!({"file": path})).unwrap_err()] {
            assert!(e.contains(parked), "{e}");
            assert_eq!(theta_runtime::fault::of(&e).unwrap().json()["code"], "file_parked");
        }
        assert!(!std::path::Path::new(&dir.file("new.theta")).exists() && given(&json!({"save": path, "file": dir.file("none.theta")})).is_ok());
        assert!(save(&json!({"path": dir.file("x.cfr"), "flop": flop})).unwrap_err().contains(".theta"));
        let missing = kind(&json!({"path": dir.file("none.theta")})).unwrap().json;
        assert_eq!((missing["exists"].clone(), missing["kind"].clone()), (json!(false), Value::Null));
    }
}
