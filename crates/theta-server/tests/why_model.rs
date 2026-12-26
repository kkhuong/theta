//! The words of a WHY split (`web/app/js/whymodel.js`): a river with three spades is solved here, `postflop_why` is asked
//! for a bet over the check, a raise over the call and a call over the fold, and `tests/why_model.mjs` checks in node what
//! the pages print from them (results/why_hands_check_2026-12-23): no card to come on the river, the action the split is
//! really against, nobody named for the solve's noise, a grid cell whose combos are different hands, and the EVs of a cell and of the legend
//! (`handcells.js`), counted against the opponent's range combo by combo. Skipped with a
//! notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use theta_runtime::tempdir::TempDir;

#[test]
fn the_why_words() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: node is not installed");
        return;
    }
    let dir = TempDir::new("theta-why-model");
    let call = |op: &str, args: Value| theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    call("postflop_solve", json!({
        "board": "Qs7s2s9d4h", "pot": 6, "stack": 17,
        "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
        "bets": {"river": {"bet": "33,100", "raise": "100"}}, "threads": 2, "accuracy": 0.2, "max_iterations": 400, "handle": "wm-1",
    }));
    let why = |line: &str, base: &str, target: &str| call("postflop_why", json!({"handle": "wm-1", "line": line, "base": base, "target": target, "aside": false}));
    let mut splits = json!({
        "bet": why("", "check", "bet 33"),
        "bigger": why("", "bet 33", "bet 100"),
        "raise": why("bet 33", "call", "raise 100"),
        "call": why("bet 33", "fold", "call"),
    });
    // The decision itself, whose averages the solver gives: what the page makes of its hands must be the same.
    splits["node"] = call("postflop_node", json!({"handle": "wm-1", "line": "", "hands": true}));
    call("postflop_close", json!({"handle": "wm-1"}));
    call("postflop_solve", json!({
        "board": "As7d2c9h4s", "pot": 60, "stack": 100,
        "oop_range": "AK,AQ,AJ,KQ,99,77,JT", "ip_range": "AhKh,AhQh,AhJh,AhTh,KhKd,QhQd,KhQh,KhJh,JhTh,9s9d,7h7s",
        "bets": {"river": {"bet": "75", "raise": "100"}}, "threads": 2, "accuracy": 0.2, "max_iterations": 400, "handle": "wm-2",
    }));
    splits["suited"] = json!({
        "bet": call("postflop_why", json!({"handle": "wm-2", "line": "", "base": "check", "target": "bet 75", "aside": false})),
        "node": call("postflop_node", json!({"handle": "wm-2", "line": "", "hands": true})),
    });
    call("postflop_close", json!({"handle": "wm-2"}));
    let data = dir.join("why.json");
    std::fs::write(&data, serde_json::to_string(&splits).unwrap()).unwrap();
    let out = Command::new("node").arg(here.join("tests/why_model.mjs")).arg(here.join("web/app/js")).arg(&data).output().expect("node");
    assert!(out.status.success(), "node failed: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from why_model.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 20, "the model's checks ran");
    let failed: Vec<String> = checks
        .iter()
        .filter(|c| c["ok"] != true)
        .map(|c| format!("{}: got {}, want {}", c["name"].as_str().unwrap_or(""), c["got"], c["want"]))
        .collect();
    assert!(failed.is_empty(), "model checks failed:\n{}", failed.join("\n"));
}
