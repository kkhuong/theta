//! The Badugi study's web model (`web/app/js/badugimodel.js`) on answers shaped like badugi_study's: the strip's cards,
//! going back and forth on a walked line, the squares. Runs the model in node (`tests/badugi_model.mjs`); skipped with
//! a notice when node is missing.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn the_badugi_study_walks_a_hand() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/badugi_model.mjs"))
        .arg(here.join("web/app/js"))
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from badugi_model.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 10, "the model's checks ran");
    let failed: Vec<String> = checks
        .iter()
        .filter(|c| c["ok"] != true)
        .map(|c| format!("{}: got {}, want {}", c["name"], c["got"], c["want"]))
        .collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
