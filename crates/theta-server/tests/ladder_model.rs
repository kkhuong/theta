//! The exploit ladder's web model (`web/app/js/laddermodel.js`) on a real ladder: an overfold ladder (+5, +20) facing a
//! river bet is run through theta-api here, written to a temporary file, and `tests/ladder_model.mjs` checks the model
//! in node against it (columns, the leak's frequency, our position names, EV changes, replies per hand class, the lines
//! that change most, step parsing, the leaks a decision allows). Skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use theta_runtime::tempdir::TempDir;

#[test]
fn the_ladder_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: node is not installed");
        return;
    }
    let dir = TempDir::new("theta-ladder-model");
    let call = |op: &str, args: Value| {
        theta_api::call(op, &args)
            .unwrap_or_else(|e| panic!("{op}: {e}"))
            .json
    };
    call(
        "postflop_solve",
        json!({
            "board": "Ks9d5c2h2d", "pot": 20, "stack": 40,
            "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
            "bets": {"river": {"bet": "50,100", "raise": "100"}}, "threads": 2, "accuracy": 0.2, "max_iterations": 400, "handle": "lm-1",
        }),
    );
    let node = call(
        "postflop_node",
        json!({"handle": "lm-1", "line": "check, bet 50"}),
    );
    let root = call("postflop_node", json!({"handle": "lm-1", "line": ""}));
    let ladder = call(
        "postflop_ladder",
        json!({"handle": "lm-1", "line": "check, bet 50", "steps": [5, 20], "max_iterations": 200, "keep_trees": false, "save_to": dir.path().to_string_lossy()}),
    );
    call("postflop_close", json!({"handle": "lm-1"}));
    let data = dir.join("ladder.json");
    std::fs::write(
        &data,
        serde_json::to_string(&json!({"ladder": ladder, "node": node, "root": root})).unwrap(),
    )
    .unwrap();
    let out = Command::new("node")
        .arg(here.join("tests/ladder_model.mjs"))
        .arg(here.join("web/app/js"))
        .arg(&data)
        .output()
        .expect("node");
    assert!(
        out.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from ladder_model.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 15, "the model's checks ran");
    let failed: Vec<String> = checks
        .iter()
        .filter(|c| c["ok"] != true)
        .map(|c| {
            format!(
                "{}: got {}, want {}",
                c["name"].as_str().unwrap_or(""),
                c["got"],
                c["want"]
            )
        })
        .collect();
    assert!(
        failed.is_empty(),
        "model checks failed:\n{}",
        failed.join("\n")
    );
}
