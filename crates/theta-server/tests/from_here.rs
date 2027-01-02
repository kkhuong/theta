//! What the Sims screen says of how exact one decision is, of solving on from there and of other sizes there: a turn is solved here, the operations are asked, and
//! `tests/from_here.mjs` puts their answers through the page's own words in node; skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

#[test]
fn what_the_screen_says_of_a_decision_and_of_solving_on() {
    let call = |op: &str, args: Value| theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    call("postflop_solve", json!({"handle": "fh", "board": "Ks9d5c2h", "pot": 20, "stack": 40, "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
        "bets": {"turn": {"bet": "50", "raise": "100"}, "river": {"bet": "50", "raise": "100"}}, "accuracy": 0.1, "max_iterations": 12}));
    let here = call("postflop_accuracy_at", json!({"handle": "fh", "line": "check, check, 7c"}))["here"].clone();
    let sizes = call("postflop_other_sizes", json!({"handle": "fh", "line": "check, check, 7c", "sizes": [25, 120]}));
    let solved_on = call("postflop_solve_on", json!({"handle": "fh", "line": "check, check, 7c"}));
    let dir = theta_runtime::tempdir::TempDir::new("from-here-words");
    let answers = dir.join("answers.json");
    std::fs::write(&answers, json!({"here": here, "solved_on": solved_on, "sizes": sizes}).to_string()).unwrap();

    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node").arg(crate_dir.join("tests/from_here.mjs")).arg(crate_dir.join("web/app/js")).arg(&answers).output() {
        Ok(o) => o,
        Err(e) => return eprintln!("skipped: node is not installed ({e})"),
    };
    assert!(out.status.success(), "node failed: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from from_here.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() >= 12, "the checks ran");
    let failed: Vec<&Value> = checks.iter().filter(|c| c["ok"] != true).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}
