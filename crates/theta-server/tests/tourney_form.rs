//! The quick tournament form (web app, `js/tourney.js`) against the GTOW ICM spot files
//! (`fixtures/gtow/icm/*.json`): loading each spot fills the form so that its nash request equals the
//! spot's `theta_request`, and the ladder text the form shows reads back (payout_ladder) into the
//! exact ladder. Runs the form's model in node (`tests/tourney_form.mjs`); skipped with a notice
//! when node is not installed.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

#[test]
fn every_gtow_spot_fills_the_quick_form_exactly() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = here.join("../../fixtures/gtow/icm");
    let out = match Command::new("node")
        .arg(here.join("tests/tourney_form.mjs"))
        .arg(here.join("web/app/js"))
        .arg(&fixtures)
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            return;
        }
    };
    assert!(out.status.success(), "node failed: {}", String::from_utf8_lossy(&out.stderr));
    let rows: Vec<Value> = serde_json::from_slice(&out.stdout).expect("JSON from tourney_form.mjs");
    assert_eq!(rows.len(), 10, "the ten GTOW ICM spots");
    for row in &rows {
        let name = row["name"].as_str().unwrap();
        assert_eq!(row["equal"], true, "{name}: the form's request differs from theta_request: {}", row["got"]);
        assert_eq!(row["equal_from_request"], true, "{name}: from theta_request alone");
        let spot: Value = serde_json::from_str(&std::fs::read_to_string(fixtures.join(name)).unwrap()).unwrap();
        assert_eq!(row["left"], spot["stage"]["players_left"], "{name}: players left");
        assert_eq!(row["paid"], spot["stage"]["places_paid"], "{name}: places paid");
        let read = theta_api::call("payout_ladder", &json!({"text": row["ladder_text"]})).unwrap();
        let want: Vec<f64> = spot["tournament"]["payouts"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let got: Vec<f64> = read.json["payouts"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert_eq!(got, want, "{name}: the ladder text reads back into the real ladder");
    }
}
