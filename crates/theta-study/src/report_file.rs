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
            "title": {"type": "string", "description": "A name for the report (the file's name when not given)."},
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

/// A report without paths and without the settings of the machine it was asked on, on its way into a file and out of an older one.
fn clean(r: &mut Report) {
    [&mut r.request, &mut r.flop].into_iter().chain(r.turn.values_mut()).chain(r.river.values_mut()).for_each(crate::inputs::without_paths);
    let own = |v: &mut Value| {
        if let Some(m) = v.as_object_mut() {
            ["device", "threads", "memory_mb", "gpu_share", "handle", "save", "refresh"].iter().for_each(|k| drop(m.shift_remove(*k)));
        }
    };
    own(&mut r.request);
    [&mut r.request, &mut r.flop].into_iter().filter_map(|v| v.get_mut("spot")).for_each(own);
}

fn flop_count(flop: &Value) -> usize {
    flop.get("flops").and_then(Value::as_array).map_or(0, Vec::len)
}

/// `postflop_report_save`.
pub fn save(args: &Value) -> Result<Output, String> {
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
    if let Ok(read) = crate::inputs::resolve("postflop_report", &request).and_then(|r| crate::models::inline("postflop_report", &r)) {
        request = read;
    }
    crate::equity::name_fgs_depth(&mut request);
    let mut report = Report {
        title: a.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| stem(path)),
        request,
        flop: a.flop,
        turn: a.turn.unwrap_or_default(),
        river: a.river.unwrap_or_default(),
    };
    clean(&mut report);
    let bytes = report.write_file(path, now() / 86_400 * 86_400)?;
    let flops = flop_count(&report.flop);
    let json = json!({
        "path": a.path, "bytes": bytes, "title": report.title, "flops": flops,
        "turn_reports": report.turn.len(), "river_reports": report.river.len(),
    });
    let text = format!(
        "saved {} ({} flops, {} turn and {} river reports)",
        a.path,
        flops,
        report.turn.len(),
        report.river.len()
    );
    Ok(Output { json, text })
}

/// `postflop_report_load`.
pub fn load(args: &Value) -> Result<Output, String> {
    let a: PathArgs = crate::parse(args)?;
    let (mut report, saved_at) = Report::read_file(&a.path)?;
    crate::equity::saved_fgs_depth(&mut report.request);
    clean(&mut report);
    let flops = flop_count(&report.flop);
    let text = format!(
        "{}: {} flops, {} turn and {} river reports",
        report.title,
        flops,
        report.turn.len(),
        report.river.len()
    );
    let json = json!({
        "path": a.path, "title": report.title, "time_saved": saved_at, "flops": flops,
        "file_info": {"contents": "strategy", "solved_with": report.flop["solved_with"]},
        "request": report.request, "flop": report.flop, "turn": report.turn, "river": report.river,
    });
    Ok(Output { json, text })
}

/// What a file is, by its extension and (for `.theta`) its header: (format, kind).
pub fn kind_of(path: &std::path::Path) -> (String, Option<&'static str>) {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let kind = match ext.as_str() {
        "theta" => theta_save::report::file_kind(path),
        "hrcz" | "hrcv" => Some("preflop"),
        "cfr" => Some("postflop"),
        "json" => Some("setup"),
        _ => None,
    };
    (ext, kind)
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
        (Some(_), None) => format!("{}: not a file theta opens", a.path),
    };
    Ok(Output { json, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::tempdir::TempDir;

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
        assert_eq!(kind(&json!({"path": path})).unwrap().json["kind"], "report");
        assert!(save(&json!({"path": dir.file("x.cfr"), "flop": flop})).unwrap_err().contains(".theta"));
        let missing = kind(&json!({"path": dir.file("none.theta")})).unwrap().json;
        assert_eq!((missing["exists"].clone(), missing["kind"].clone()), (json!(false), Value::Null));
    }
}
