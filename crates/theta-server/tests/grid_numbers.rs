//! Numbers in grid cells (`web/app/js/gridnumber.js`): fewer decimals, then smaller type, then thousands, and never a
//! digit cut off, for every size of number in every room. Runs the rule in node (`tests/grid_numbers.mjs`); skipped with
//! a notice when node is missing.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn numbers_fit_their_cells() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/grid_numbers.mjs"))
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from grid_numbers.mjs");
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
