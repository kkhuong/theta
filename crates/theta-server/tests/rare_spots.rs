//! What the pages show of a decision the solver hardly works on, and of the hands it never updated there: `tests/rare_spots.mjs` runs the
//! page's own modules in node; skipped with a notice when node is missing.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn what_the_pages_say_of_a_rare_spot() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node").arg(here.join("tests/rare_spots.mjs")).arg(here.join("web/app/js")).output() {
        Ok(o) => o,
        Err(e) => return eprintln!("skipped: node is not installed ({e})"),
    };
    assert!(out.status.success(), "node failed: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from rare_spots.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() >= 9, "the checks ran");
    let failed: Vec<&Value> = checks.iter().filter(|c| c["ok"] != true).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}
