//! HRC's bubble factors and "Export to JSON", replayed on
//! `tests/data/pio/odd_chips.hrcz` (an ICM hand saved by the port).
//! `tests/data/json_export_odd_chips.json` holds what HRC's own classes give
//! for the same file (`re/harness/compare_json_export.py --file .. --save`,
//! `ExportHarness.java`): the bubble factors, and for a series of export
//! settings the archive's files or the text. The first 60,000 characters of
//! HRC's texts are kept whole, the rest as length and FNV-1a hash.

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};

fn fnv(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &byte in text.as_bytes() {
        h = (h ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// The files and the text of an export without what Theta puts beside HRC's: how good the numbers are.
fn as_hrc(ours: &Value) -> Value {
    let mut ours = ours.clone();
    if let Some(files) = ours.get_mut("files").and_then(Value::as_object_mut) {
        assert!(files.remove("quality.json").is_some());
    }
    if let Some(text) = ours.get("text").and_then(Value::as_str) {
        let (first, rest) = text.split_once('\n').unwrap();
        assert!(first.starts_with("quality: "), "{first}");
        ours["text"] = json!(rest);
    }
    ours
}

fn same(ours: &str, theirs: &Value, what: &str) {
    match theirs {
        Value::String(text) => assert_eq!(ours, text, "{what}"),
        short => {
            assert_eq!(ours.len() as u64, short["length"].as_u64().unwrap(), "{what}");
            assert_eq!(fnv(ours), short["fnv"].as_str().unwrap(), "{what}");
        }
    }
}

#[test]
fn equals_hrc() {
    let dir = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let path = format!("{dir}/pio/odd_chips.hrcz");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/json_export_odd_chips.json")).unwrap()).unwrap();
    let (mut tables, mut files, mut texts) = (0, 0, 0);
    for case in &cases {
        let mut args = case["args"].clone();
        args["path"] = json!(path);
        let hrc = &case["hrc"];
        if case["op"] == "bubble" {
            let out = theta_api::call("bubble_factors", &args).unwrap();
            assert_eq!(out.json["bubble_factors"], hrc["bubble"]);
            tables += 1;
            continue;
        }
        let out = as_hrc(&theta_api::call("json_export", &args).unwrap().json);
        if let Some(text) = hrc.get("text") {
            same(out["text"].as_str().unwrap(), text, &args.to_string());
            texts += 1;
            continue;
        }
        let ours = out["files"].as_object().unwrap();
        let theirs = hrc["files"].as_object().unwrap();
        assert_eq!(ours.keys().collect::<Vec<_>>(), theirs.keys().collect::<Vec<_>>(), "{args}");
        for (name, text) in theirs {
            same(ours[name].as_str().unwrap(), text, &format!("{args} {name}"));
            files += 1;
        }
    }
    assert_eq!((tables, texts), (1, 2));
    assert!(files > 50, "{files}");
}

#[test]
fn archive_and_arguments() {
    let dir = format!("{}/tests/data/pio", env!("CARGO_MANIFEST_DIR"));
    let path = format!("{dir}/odd_chips.hrcz");
    // The zip holds the same entries the operation returns.
    let td = TempDir::new("json-export");
    let zip_path = td.join("export.zip");
    let inline = theta_api::call("json_export", &json!({"path": path, "threshold": 0})).unwrap();
    let written = theta_api::call("json_export", &json!({"path": path, "threshold": 0, "output": zip_path})).unwrap();
    assert_eq!(written.json["nodes"], inline.json["nodes"]);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().unwrap().to_string()).collect();
    assert_eq!(names, inline.json["files"].as_object().unwrap().keys().cloned().collect::<Vec<_>>());
    assert_eq!(&names[..3], ["settings.json", "equity.json", "nodes/0.json"]);
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("nodes/0.json").unwrap(), &mut text).unwrap();
    assert_eq!(text, inline.json["files"]["nodes/0.json"]);
    let node: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(node["hands"].as_object().unwrap().len(), 169);
    assert_eq!(node["hands"]["AA"]["played"].as_array().unwrap().len(), node["children"].as_u64().unwrap() as usize);

    assert!(theta_api::call("json_export", &json!({"path": path, "scope": "through"})).unwrap_err().contains("node"));
    assert!(theta_api::call("json_export", &json!({"path": path, "scope": "selected", "nodes": ["999"]})).is_err());
    assert!(theta_api::call("json_export", &json!({"path": path, "threshold": 101})).is_err());
    // Chip EV has no bubble factors (HRC's message).
    let chips = format!("{dir}/hu_raked.hrcz");
    assert!(theta_api::call("bubble_factors", &json!({"path": chips})).unwrap_err().contains("$EV equity model"));
    let chip_export = theta_api::call("json_export", &json!({"path": chips})).unwrap();
    assert!(chip_export.json["files"].get("equity.json").is_none());
    // Stacks and model given directly.
    let direct = theta_api::call(
        "bubble_factors",
        &json!({"stacks": [1500, 1200, 490], "equity": {"model": "icm", "payouts": [50, 30, 20]}}),
    )
    .unwrap();
    let rows = direct.json["bubble_factors"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1][1], -1.0);
    assert!(rows[2][0].as_f64().unwrap() > 1.0);
}

/// Compares one export with HRC's: the text, the files, or that both fail.
/// Returns the number of texts and files compared, or `None` where both refuse.
fn compare_export(ours: Result<Value, String>, hrc: &Value, what: &str) -> Option<usize> {
    if hrc.get("error").is_some() {
        assert!(ours.is_err(), "{what}: HRC fails ({})", hrc["error"]);
        return None;
    }
    let ours = as_hrc(&ours.unwrap_or_else(|e| panic!("{what}: {e}")));
    if let Some(text) = hrc.get("text") {
        same(ours["text"].as_str().unwrap(), text, what);
        return Some(1);
    }
    let files = ours["files"].as_object().unwrap();
    let theirs = hrc["files"].as_object().unwrap();
    assert_eq!(files.keys().collect::<Vec<_>>(), theirs.keys().collect::<Vec<_>>(), "{what}");
    for (name, text) in theirs {
        same(files[name].as_str().unwrap(), text, &format!("{what} {name}"));
    }
    Some(theirs.len())
}

/// A viewer save (`.hrcv`, written by the port for a heads-up hand with play
/// after the flop): HRC's dialog runs on a hand opened in its viewer, as far
/// as the file has the strategies. `json_export_viewer.json` is what HRC's
/// classes give for the file opened as its viewer opens it
/// (`compare_json_export.py --file x.hrcv --save`), with the cases it fails on.
#[test]
fn viewer_save_equals_hrc() {
    let dir = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let path = format!("{dir}/json_export_viewer.hrcv");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/json_export_viewer.json")).unwrap()).unwrap();
    let (mut compared, mut refused, mut after_flop) = (0, 0, 0);
    for case in &cases {
        let mut args = case["args"].clone();
        args["path"] = json!(path);
        if case["op"] == "bubble" {
            // A chip-EV hand: no bubble factors in HRC, an error here.
            assert!(case["hrc"]["bubble"].is_null());
            assert!(theta_api::call("bubble_factors", &args).is_err());
            continue;
        }
        let ours = theta_api::call("json_export", &args).map(|out| out.json);
        match compare_export(ours, &case["hrc"], &args.to_string()) {
            Some(count) => {
                compared += count;
                after_flop += usize::from(args.get("board").is_some() && args["scope"] == "selected");
            }
            None => refused += 1,
        }
    }
    // Decisions after the flop are exported where the first street's strategies are all a range needs.
    assert!(compared > 60 && refused > 5 && after_flop > 3, "{compared} compared, {refused} refused, {after_flop} after the flop");
}

/// A hand of the enumerated engine (three players, ICM, push or fold):
/// `json_export` of `nash`. `json_export_nash.json` is what HRC's classes
/// export from a `NashCalculation` of the same hand, built from the settings
/// the port writes and solved as `re/harness/run.sh` does
/// (`compare_json_export.py --nash --hand .. --save`).
#[test]
fn enumerated_hand_equals_hrc() {
    let dir = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/json_export_nash.json")).unwrap()).unwrap();
    let hand = json!({
        "stacks": [1500, 2100, 900], "big_blind": 200, "small_blind": 100, "ante": 25, "ante_type": "regular", "iterations": 50,
        "equity": {"model": "icm", "payouts": [50, 30, 20]}, "check_nodes": "fold_tree",
    });
    let mut compared = 0;
    for case in &cases {
        let mut args = hand.clone();
        args["json_export"] = case["args"].clone();
        let ours = theta_api::call("nash", &args).map(|out| out.json["json_export"].clone());
        compared += compare_export(ours, &case["hrc"], &case["args"].to_string()).expect("HRC exports all of these");
    }
    assert_eq!((cases.len(), compared), (8, 51));
    // The settings are those HRC keeps for such a hand; the EVs are those of the nodes the actions lead to.
    let mut args = hand.clone();
    args["json_export"] = json!({"scope": "selected", "nodes": ["0"]});
    let files = theta_api::call("nash", &args).unwrap().json["json_export"]["files"].clone();
    let settings: Value = serde_json::from_str(files["settings.json"].as_str().unwrap()).unwrap();
    assert_eq!(settings["engine"], json!({"type": "enumerated", "maxactive": 3}));
    let node: Value = serde_json::from_str(files["nodes/0.json"].as_str().unwrap()).unwrap();
    assert!(node["hands"]["AA"]["evs"][0].as_f64().unwrap() > 20.0, "the EV of folding is the stack's value, not 0");
    // The Monte Carlo engine exports from a saved hand.
    args["engine"] = json!("monte_carlo");
    assert!(theta_api::call("nash", &args).unwrap_err().contains("json_export operation"));
}
