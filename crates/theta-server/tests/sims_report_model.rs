//! The Sims reports' web model (`web/app/js/simsreportmodel.js`): card groups as theta's postflop_turn_cards (all 49
//! turns of Ks7d2c, river cards on a four-card board), flop textures, report actions (bNN with the amount, rNN,
//! All-in, the action palette), theta's six-flop report (BB checks Ks7d2c at 86.7 % frequency, Th9h6c unsettled), the
//! K72 turn and river reports (GTO Wizard's pot-share EV: both players' EVs add up to the pot; EQR = EV / (EQ x pot)),
//! weighted averages, rank / pairing / connectivity filters, sorting, columns and groups. Runs the model in node
//! (`tests/sims_report_model.mjs`) on `tests/data/sims_report`; skipped with a notice when node is missing.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[test]
fn the_sims_report_model() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/sims_report_model.mjs"))
        .arg(here.join("web/app/js"))
        .arg(here.join("tests/data/sims_report"))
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from sims_report_model.mjs");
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
