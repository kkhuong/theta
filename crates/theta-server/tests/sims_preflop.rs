//! The preflop Sims screen's web model (`web/app/js/simspremodel.js`) and the tournament setup's helpers
//! (`web/app/js/tourney.js`): preflop labels in bb, the server's class order, chip EV and CSTE units, a preflop decision
//! as the Sims screen's node (actor by position, pot, stacks behind, the order and colours of the actions, cells,
//! the players still to act), the end of a line (a win, the flop, an all-in), the strip, the ICM pressure matrix, the
//! blinds in one field (100/200(200), 100(25)/200(25), 100/200, 2M/4M(4M)) both ways, the stage buttons, pay jumps,
//! ladder bands and the players-left slider. Runs the model in node (`tests/sims_preflop.mjs`); skipped with a notice
//! when node is missing.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn the_preflop_sims_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/sims_preflop.mjs"))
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from sims_preflop.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 60, "the model's checks ran");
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
