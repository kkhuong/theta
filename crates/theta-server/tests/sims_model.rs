//! The Sims screen's web model (`web/app/js/simsmodel.js`): amounts with their unit and no space, frequencies, theta's
//! bNN / rNN sizes (the owner's r33 = 4bb and r55 = 5.9bb example), the action order and colours, the 169 classes and
//! blockers, a postflop_node answer as the screen draws it (positions, pot, stacks behind, SPR), grid cells (views,
//! Range height, Horizontal) and the decision strip. Runs the model in node (`tests/sims_model.mjs`); skipped with a
//! notice when node is missing.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn the_sims_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/sims_model.mjs"))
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from sims_model.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 50, "the model's checks ran");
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
