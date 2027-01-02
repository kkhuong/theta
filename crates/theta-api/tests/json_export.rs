//! HRC's bubble factors and "Export to JSON", replayed on
//! `tests/data/pio/odd_chips.hrcz` (an ICM hand saved by the port).
//! `tests/data/json_export_odd_chips.json` holds what HRC's own classes give
//! for the same file (`re/harness/compare_json_export.py --file .. --save`,
//! `ExportHarness.java`): the bubble factors, and for a series of export
//! settings the archive's files or the text. The first 60,000 characters of
//! HRC's texts are kept whole, the rest as length and FNV-1a hash.

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};
use theta_runtime::recordings::Cases;

fn fnv(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &byte in text.as_bytes() {
        h = (h ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// An export in the form it was recorded in: the text or the files, those too long to keep as length and hash, or that it fails.
fn recorded(ours: Result<Value, String>, want: &Value) -> Value {
    let ours = match ours {
        Ok(ours) => ours,
        // (Why is said in other words.)
        Err(e) => return want.get("error").map_or_else(|| json!({"error": e}), |_| want.clone()),
    };
    // (How good the numbers are stands beside HRC's words: a file of its own, or the first line.)
    let text = |text: &Value, want: &Value| {
        let t = text.as_str().unwrap();
        if want.is_object() { json!({"length": t.len(), "fnv": fnv(t)}) } else { text.clone() }
    };
    match ours["files"].as_object() {
        None => {
            let (first, rest) = ours["text"].as_str().unwrap().split_once('\n').unwrap();
            assert!(first.starts_with("quality: "), "{first}");
            json!({"text": text(&json!(rest), &want["text"])})
        }
        Some(files) => {
            assert!(files.contains_key("quality.json"));
            json!({"files": files.iter().filter(|(name, _)| *name != "quality.json").map(|(name, t)| (name.clone(), text(t, &want["files"][name]))).collect::<serde_json::Map<_, _>>()})
        }
    }
}

/// How many files and texts there are in answers of [`recorded`].
fn counted<'a>(answers: impl IntoIterator<Item = &'a Value>) -> (usize, usize) {
    answers.into_iter().fold((0, 0), |(files, texts), a| (files + a["files"].as_object().map_or(0, |f| f.len()), texts + usize::from(a.get("text").is_some())))
}

#[test]
fn equals_hrc() {
    let dir = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let path = format!("{dir}/pio/odd_chips.hrcz");
    let answers = Cases::read(format!("{dir}/json_export_odd_chips.json")).check(|case, want| {
        let mut args = case["args"].clone();
        args["path"] = json!(path);
        if case["op"] == "bubble" {
            return json!({"bubble": theta_api::call("bubble_factors", &args).unwrap().json["bubble_factors"]});
        }
        recorded(theta_api::call("json_export", &args).map(|out| out.json), want)
    });
    let (files, texts) = counted(&answers);
    assert_eq!((answers.iter().filter(|a| a.get("bubble").is_some()).count(), texts), (1, 2));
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

/// A viewer save (`.hrcv`, written by the port for a heads-up hand with play
/// after the flop): HRC's dialog runs on a hand opened in its viewer, as far
/// as the file has the strategies. `json_export_viewer.json` is what HRC's
/// classes give for the file opened as its viewer opens it
/// (`compare_json_export.py --file x.hrcv --save`), with the cases it fails on.
#[test]
fn viewer_save_equals_hrc() {
    let dir = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let path = format!("{dir}/json_export_viewer.hrcv");
    let mut after_flop = 0;
    let answers = Cases::read(format!("{dir}/json_export_viewer.json")).check(|case, want| {
        let mut args = case["args"].clone();
        args["path"] = json!(path);
        if case["op"] == "bubble" {
            // A chip-EV hand: no bubble factors in HRC, an error here.
            assert!(theta_api::call("bubble_factors", &args).is_err());
            return want.clone();
        }
        let ours = recorded(theta_api::call("json_export", &args).map(|out| out.json), want);
        after_flop += usize::from(ours.get("error").is_none() && args.get("board").is_some() && args["scope"] == "selected");
        ours
    });
    let (files, texts) = counted(&answers);
    let (compared, refused) = (files + texts, answers.iter().filter(|a| a.get("error").is_some()).count());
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
    let hand = json!({
        "stacks": [1500, 2100, 900], "big_blind": 200, "small_blind": 100, "ante": 25, "ante_type": "regular", "iterations": 50,
        "equity": {"model": "icm", "payouts": [50, 30, 20]}, "check_nodes": "fold_tree", "bunching": "none",
    });
    let answers = Cases::read(format!("{dir}/json_export_nash.json")).check(|case, want| {
        let mut args = hand.clone();
        args["json_export"] = case["args"].clone();
        recorded(theta_api::call("nash", &args).map(|out| out.json["json_export"].clone()), want)
    });
    let (files, texts) = counted(&answers);
    assert_eq!((answers.len(), files + texts), (8, 51));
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
    args.as_object_mut().unwrap().remove("bunching");
    assert!(theta_api::call("nash", &args).unwrap_err().contains("json_export operation"));
}
