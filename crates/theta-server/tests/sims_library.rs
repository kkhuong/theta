//! The Sims Library's web model (`web/app/js/librarymodel.js`) and the strip's grouped folds (`simsmodel.js`
//! groupFolds): the owner's seat names, the tree's selection and breadcrumb, the arguments of a search, the action colours
//! and small charts, the table after a pack line (antes from the stack and on top, all-ins), a reference decision as
//! the Sims screen's node, and "U8–CO · Fold ×5". Runs the model in node (`tests/sims_library.mjs`); skipped with a
//! notice when node is missing. Synthetic data only.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn the_sims_library_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/sims_library.mjs"))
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from sims_library.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() >= 35, "the model's checks ran");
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
