//! The numbers the app calls the solver's (`web/app/js/defaults.js`, `SOLVER`) are the solver's: its constants, and the defaults its operations
//! state. Skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use theta_study::{defaults::TODAY, mode};

#[test]
fn the_apps_defaults_are_the_solvers() {
    let url = format!("file://{}", Path::new(env!("CARGO_MANIFEST_DIR")).join("web/app/js/defaults.js").display());
    let out = match Command::new("node").args(["--input-type=module", "-e", "console.log(JSON.stringify((await import(process.argv[1])).SOLVER))", &url]).output() {
        Ok(o) => o,
        Err(e) => return eprintln!("skipped: node is not installed ({e})"),
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let app: Value = serde_json::from_slice(&out.stdout).unwrap();
    let all = theta_api::operations();
    let schema = |op: &str| all.iter().find(|o| o.name == op).unwrap_or_else(|| panic!("no operation {op}")).input_schema["properties"].clone();
    let of = |op: &str, arg: &str| schema(op)[arg]["default"].clone();
    // (The operation lists a short form of its schema; the whole one says every default.)
    let whole = theta_api::postflop::multiway::schema();
    let multiway = |arg: &str| whole["properties"][arg]["default"].clone();
    let nash = |part: &str, kind: &str, arg: &str| {
        let s = schema("nash");
        s[part]["oneOf"].as_array().unwrap().iter().find(|v| v["properties"]["type"]["const"] == kind).unwrap()["properties"][arg]["default"].clone()
    };
    let solver = json!({
        "iterations": mode::ENUMERATED_ITERATIONS, "deals": mode::MC_DEALS, "fastDeals": mode::FAST_MC_DEALS,
        "statHands": of("line_stats", "hands"), "bunchingSamples": of("bunching", "samples"), "handsPerFile": of("hand_histories", "batch_size"),
        "geo": nash("postflop", "basic", "postflop_geo")[0][0], "allinThreshold": nash("tree", "general", "preflop_allin_threshold"),
        "addAllinSpr": nash("tree", "general", "preflop_add_allin_spr"),
        "flopAccuracy": mode::default_accuracy_pct(3), "laterAccuracy": mode::default_accuracy_pct(4), "fastAccuracy": mode::FAST_ACCURACY_PCT,
        "flopIterations": mode::default_max_iterations(3), "laterIterations": mode::default_max_iterations(4),
        "reportAccuracy": theta_study::postflop::REPORT_ACCURACY_PCT,
        "sizes": {"bet": TODAY.bet, "raise": TODAY.raise, "cap": TODAY.cap},
        "multiway": {"iterations": multiway("iterations"), "accuracy": multiway("target_exploitability"),
                     "cap": multiway("cap"), "roundTo": multiway("round_to")},
        "review": {"pushBb": of("my_hands", "max_push_bb"), "flops": of("my_hands", "max_postflop"), "accuracy": of("my_hands", "accuracy"),
                   "iterations": of("my_hands", "max_iterations")},
    });
    // 66 and 66.0 are one number.
    fn same(a: &Value, b: &Value) -> bool {
        match (a.as_object(), b.as_object()) {
            (Some(x), Some(y)) => x.len() == y.len() && x.iter().all(|(k, v)| same(v, &y[k])),
            _ => a == b || a.as_f64().is_some() && a.as_f64() == b.as_f64(),
        }
    }
    for (k, v) in app.as_object().unwrap() {
        assert!(same(v, &solver[k]), "{k}: the app has {v}, the solver {}", solver[k]);
    }
    assert_eq!(app.as_object().unwrap().len(), solver.as_object().unwrap().len());
}
