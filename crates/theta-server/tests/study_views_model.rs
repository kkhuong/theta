//! The Blockers tab's and the Fold view's web models (`web/app/js/blockersmodel.js`, `foldmodel.js`): the fixed class
//! map, the per-card frequency and EV change, what a card blocks, the ranking, and the call-versus-fold split with
//! Chops. Runs the models in node (`tests/study_views_model.mjs`); skipped with a notice when node is missing.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn the_study_views_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node").arg(here.join("tests/study_views_model.mjs")).arg(here.join("web/app/js")).output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            return;
        }
    };
    assert!(out.status.success(), "node failed: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from study_views_model.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 50, "the model's checks ran");
    let failed: Vec<String> = checks
        .iter()
        .filter(|c| c["ok"] != true)
        .map(|c| format!("{}: got {}, want {}", c["name"].as_str().unwrap_or(""), c["got"], c["want"]))
        .collect();
    assert!(failed.is_empty(), "model checks failed:\n{}", failed.join("\n"));
}
