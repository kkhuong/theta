//! Replays HRC's range export on a Monte Carlo hand: `re/harness/fixtures/mc_hu_simple_export.json`
//! holds, for a seeded single-thread run, the CSV file and the HTML table HRC's own
//! `CsvRangeExport` and `HtmlRangeExport` wrote for actions of its preflop decisions
//! (`re/harness/compare_export.py --save`; the page without HRC's template around it).
//! The `export` argument of `nash` must write the same, below its own line on how good the numbers are.

mod csv_table;

use csv_table::below_the_quality;
use serde_json::{json, Value};
use std::path::PathBuf;

#[test]
fn exports_of_a_seeded_run() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mc_hu_simple_export.json");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let input = &fixture["input"];
    let chips = |v: &Value| v.as_f64().unwrap() / 100.0;
    let hand = json!({
        "engine": "monte_carlo", "threads": 1, "sampling": "pruned",
        "stacks": input["stacks"].as_array().unwrap().iter().map(chips).collect::<Vec<f64>>(),
        "big_blind": chips(&input["blinds"][0]), "small_blind": chips(&input["blinds"][1]), "ante": 0,
        "tree": {"type": input["tree"]["script"]}, "check_nodes": "fold_tree",
        "iterations": input["iterations"], "rng_state": input["seed"], "runouts": 1,
    });
    let has_template = theta_library::export::template().is_ok();
    let mut compared = 0;
    for table in fixture["exports"].as_array().unwrap() {
        let node = table["decision"].to_string();
        let mut csv = hand.clone();
        csv["export"] = json!({"format": "csv", "node": node, "action": table["action"]});
        let out = theta_api::call("nash", &csv).unwrap();
        assert_eq!(below_the_quality(out.json["export"]["content"].as_str().unwrap()), table["csv"], "csv of {}", table["title"]);
        if has_template {
            let mut html = hand.clone();
            html["export"] = json!({"format": "html", "node": node, "action": table["action"], "title": table["title"]});
            let out = theta_api::call("nash", &html).unwrap();
            let page = out.json["export"]["content"].as_str().unwrap();
            assert!(page.contains(table["html"].as_str().unwrap()), "html of {}", table["title"]);
        }
        compared += 1;
    }
    assert_eq!(compared, 4);
}

#[test]
fn what_cannot_be_exported() {
    // A decision after the flop has buckets, not hand classes: it is exported per combo and needs a board
    // (`postflop_export.rs`).
    let hand = json!({
        "engine": "monte_carlo", "threads": 1, "stacks": [3000, 3000], "big_blind": 100, "small_blind": 50, "ante": 0,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb"], "allowed_flats_per_raise": [1, 1]},
        "postflop": {"type": "basic"}, "abstraction": "classes", "iterations": 2000,
    });
    let nodes = theta_api::call("nash", &hand).unwrap().json["nodes"].clone();
    let flop = nodes.as_array().unwrap().iter().position(|n| n["type"] == "decision" && n["street"] == 1).unwrap();
    let decisions_before =
        nodes.as_array().unwrap()[..flop].iter().filter(|n| n["type"] == "decision").count();
    let mut after = hand.clone();
    after["export"] = json!({"format": "csv", "node": decisions_before.to_string(), "action": 1});
    assert!(theta_api::call("nash", &after).unwrap_err().contains("export.board is needed"));
    let mut first = hand.clone();
    first["export"] = json!({"format": "csv", "action": 0});
    // The first action has EVs of 0 (or none for a hand never dealt).
    let csv = theta_api::call("nash", &first).unwrap().json["export"]["content"].as_str().unwrap().to_string();
    assert!(below_the_quality(&csv).lines().skip(1).all(|l| l.ends_with(",0.000") || l.ends_with(",NaN")));
}
