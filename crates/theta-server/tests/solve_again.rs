//! One number for what a nodelock solves to: what the panel says before, what the bar goes by, and what the answer says it went to. A Fast solve, whose target is
//! not the default of its street, is nodelocked here with nothing typed and with a number typed, and `tests/solve_again.mjs` reads the three with the page's own
//! code; skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use theta_runtime::control::{under, Control, ProgressFn};

#[test]
fn panel_bar_and_answer_name_one_target() {
    let call = |op: &str, args: Value| theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    call("postflop_solve", json!({"handle": "again", "mode": "fast", "board": "Kh7d2c3s", "pot": 20, "stack": 40, "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
        "bets": {"turn": {"bet": "50", "raise": "100"}, "river": {"bet": "50", "raise": "100"}}}));
    let cases: Vec<Value> = [json!({"accuracy": "", "maxIterations": ""}), json!({"accuracy": "0.7", "maxIterations": ""})]
        .into_iter()
        .map(|form| {
            let locks = call("postflop_locks", json!({"handle": "again"}));
            let events: Arc<Mutex<Vec<Value>>> = Arc::default();
            let kept = events.clone();
            let progress: ProgressFn = Arc::new(move |event: &Value| kept.lock().unwrap().push(event.clone()));
            let mut args = json!({"handle": "again", "line": "check", "strategy": {"AKs": [0, 1]}, "partial": true});
            if let Ok(typed) = form["accuracy"].as_str().unwrap().parse::<f64>() {
                args["accuracy"] = json!(typed);
            }
            let answer = under(Control { progress: Some(progress), ..Control::default() }, || call("postflop_lock", args));
            let events = events.lock().unwrap().clone();
            json!({"form": form, "target": locks["target"], "events": events, "run": answer["run"]})
        })
        .collect();
    let dir = theta_runtime::tempdir::TempDir::new("solve-again");
    let file = dir.join("cases.json");
    std::fs::write(&file, json!(cases).to_string()).unwrap();

    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node").arg(crate_dir.join("tests/solve_again.mjs")).arg(crate_dir.join("web/app/js")).arg(&file).output() {
        Ok(out) => out,
        Err(e) => return eprintln!("skipped: node is not installed ({e})"),
    };
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let said: Value = serde_json::from_slice(&out.stdout).expect("JSON from solve_again.mjs");
    let checks = said["checks"].as_array().unwrap();
    assert!(checks.len() >= 8, "{said}");
    for check in checks {
        assert_eq!(check["ok"], true, "{check}");
    }
}
