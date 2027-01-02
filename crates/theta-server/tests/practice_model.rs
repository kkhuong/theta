//! Practice's web model (`web/app/js/practicemodel.js`) on theta-api's answers: a practice_round item of made-up
//! hands, its practice_grade answer and practice_score, drawn as the page draws them (numbers in bb, frequencies as
//! "X% of the time", actions most aggressive first, the strip, the table facts with the ante, EV / EQ / EQR, the
//! score). Runs the model in node (`tests/practice_model.mjs`); skipped with a notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use theta_runtime::quality::{Limit, Quality};

/// Two made-up flop decisions (a fold that misses a call, a call played right), BTN opens, BB calls, 0.125bb antes.
fn review() -> Value {
    let mix = |call: f64, raise: f64| {
        json!([
            {"label": "Fold", "name": "Fold", "kind": "fold", "frequency": 0.0, "ev_bb": 0.0},
            {"label": "Call 1.95 bb", "name": "Call 1.95bb", "kind": "call", "frequency": 0.724, "ev_bb": call},
            {"label": "Raise 6.8 bb (50%)", "name": "r50 (6.8bb)", "kind": "raise", "frequency": 0.276, "ev_bb": raise},
            {"label": "All-in 36.8 bb", "name": "All-in 36.8bb", "kind": "allin", "frequency": 0.0, "ev_bb": -6.31},
        ])
    };
    let table = json!({"board": "Ks7d2c", "pot_bb": 7.85, "to_call_bb": 1.95, "behind_bb": 36.8, "at": 2,
                       "line": [{"street": 1, "player": 1, "name": "Check"}, {"street": 1, "player": 0, "name": "b33 (1.95bb)"}]});
    let quality = Quality::of_gain(Limit::Flop, Some(0.05));
    let replay = |h: &str| {
        json!({"hand": h, "hero": 1, "positions": ["BTN", "BB"], "big_blind": 100.0, "ante": 12.5, "ante_type": "regular", "players": [{"name": "a", "seat": 1, "stack": 4000.0}, {"name": "b", "seat": 2, "stack": 4000.0}],
        "actions": [{"street": 0, "player": 0, "action": "raise", "verb": "raise", "amount": 220.0}, {"street": 0, "player": 1, "action": "call", "verb": "call", "amount": 120.0}]})
    };
    json!({
        "decisions": [
            {"hand": "h1", "date": "2026-12-14", "street": "flop", "spot": "facing a c-bet", "position": "OOP", "cards": "As4s", "class": "A4s",
             "action": "Fold", "best": "Call 1.95 bb", "verdict": "mistake", "loss_bb": 0.99, "mix": mix(0.99, 0.95), "table": table, "quality": quality,
             "odds": {"call": {"pot": 7.85, "call": 1.95, "pot_odds": 0.19898, "equity": 0.346, "eqr": 0.86}}},
            {"hand": "h2", "date": "2026-12-14", "street": "flop", "spot": "facing a c-bet", "position": "OOP", "cards": "Jd8d", "class": "J8s",
             "action": "Call 1.95 bb", "best": "Call 1.95 bb", "verdict": "best", "loss_bb": 0.0, "mix": mix(1.2, 1.1), "table": table, "quality": quality},
        ],
        "replays": [replay("h1"), replay("h2")],
    })
}

#[test]
fn the_practice_model_draws_theta_apis_answers() {
    let r = review();
    let round = theta_api::call("practice_round", &json!({"review": r, "hands": 2}))
        .unwrap()
        .json;
    let item = round["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "h1:0")
        .unwrap()
        .clone();
    let h2 = round["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "h2:0")
        .unwrap()
        .clone();
    let graded = theta_api::call("practice_grade", &json!({"item": item, "choice": "Fold"}))
        .unwrap()
        .json;
    let right = theta_api::call(
        "practice_grade",
        &json!({"item": h2, "choice": "Call 1.95bb"}),
    )
    .unwrap()
    .json;
    let score = theta_api::call("practice_score", &json!({"answers": [graded, right]}))
        .unwrap()
        .json;
    let dir = theta_runtime::tempdir::TempDir::new("practice-model");
    let file = dir.join("data.json");
    std::fs::write(
        &file,
        serde_json::to_vec(
            &json!({"round": round, "item": item, "graded": graded, "score": score}),
        )
        .unwrap(),
    )
    .unwrap();

    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/practice_model.mjs"))
        .arg(here.join("web/app/js"))
        .arg(&file)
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
    let v: Value = serde_json::from_slice(&out.stdout).expect("JSON from practice_model.mjs");
    let checks = v["checks"].as_array().unwrap();
    assert!(checks.len() > 30, "the model's checks ran");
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
