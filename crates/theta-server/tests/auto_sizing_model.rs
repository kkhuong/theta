//! The Auto sizes screen's web model (`web/app/js/autosizingmodel.js`): the postflop_auto_sizing request from the form and the
//! screen's settings, and the answer as the tables draw it (rows, chips with "% of the time", range bar, dropped sizes, EV by
//! player, gaps). Runs the model in node (`tests/auto_sizing_model.mjs`); skipped with a notice when node is missing.
use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn the_auto_sizing_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/auto_sizing_model.mjs"))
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from auto_sizing_model.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 20, "the model's checks ran");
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
