//! Play vs theta's web model (`web/app/js/playmodel.js`): blinds in the compact form and back, levels from CSV and
//! JSON, the levels table, bet sizes in theta's notation (bNN, rNN), the bet panel's labels, amounts in bb and chips,
//! review labels and the unsettled state, the seat map (heads-up and the design's 9-max phone felt) and seat tags.
//! Runs the model in node (`tests/play_model.mjs`); then the play_new requests the new-match form builds are sent to
//! theta-api, which must accept them (stateless, one solver iteration). Skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

#[test]
fn the_play_model_and_its_requests() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/play_model.mjs"))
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from play_model.mjs");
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

    // The form's requests are valid play_new arguments: theta-api deals the first hand from each.
    let dir = theta_runtime::tempdir::TempDir::new("play-model");
    std::env::set_var("THETA_PLAY_DIR", &*dir);
    for (name, args) in v["requests"].as_object().unwrap() {
        let mut a = args.clone();
        a["stateless"] = json!(true);
        a["iterations"] = json!(1);
        a["seed"] = json!(1);
        let r = theta_api::call("play_new", &a)
            .unwrap_or_else(|e| panic!("{name}: play_new refused the form's request: {e}"));
        assert!(r.json["hand"]["number"] == 1, "{name}: hand 1 dealt");
        assert!(
            r.json["hand"]["blinds"]
                .as_str()
                .is_some_and(|b| b.contains('/')),
            "{name}: the hand's blinds"
        );
        if let Some(t) = r.json["tournament"].as_object() {
            assert!(t["blinds"].as_str().is_some(), "{name}: the level's blinds");
        }
    }
    let t = theta_api::call("play_new", &json!({"stateless": true, "iterations": 1, "seed": 1, "tournament": v["requests"]["match_time"]["tournament"]})).unwrap().json;
    assert_eq!(t["tournament"]["blinds"], "100/200(200)");
    assert_eq!(t["tournament"]["next_blinds"], "100/300(300)");
    assert_eq!(t["tournament"]["level_length_ms"], 20 * 60_000);
    assert_eq!(t["hand"]["big_blind"], 200);
    let same = theta_api::call("play_new", &json!({"stateless": true, "iterations": 1, "seed": 1, "tournament": v["requests"]["match_same"]["tournament"]})).unwrap().json;
    assert!(
        same["tournament"]["next_blinds"].is_null(),
        "one level: no next blinds"
    );
}
