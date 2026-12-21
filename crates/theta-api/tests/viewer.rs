//! What HRC offers on a hand opened in its viewer, replayed on the viewer
//! save HRC wrote (`re/harness/fixtures/mc_hu_postflop_viewer.hrcv`):
//! the ranges of a postflop calculation created at a decision
//! (`PostflopSetupWizard`, `ReachRanges` on the viewer's nodes) and the
//! "Bunching" tab. `tests/data/viewer_hu_postflop.json` holds HRC's answers
//! (`McHarness` with "viewReach", `BunchingHarness` with "viewer"; see
//! `re/harness/compare_viewer.py`).

use serde_json::{json, Value};

fn fixture() -> (String, Value) {
    let path = format!("{}/../../fixtures/mc_hu_postflop_viewer.hrcv", env!("CARGO_MANIFEST_DIR"));
    let data = format!("{}/tests/data/viewer_hu_postflop.json", env!("CARGO_MANIFEST_DIR"));
    (path, serde_json::from_str(&std::fs::read_to_string(data).unwrap()).unwrap())
}

#[test]
fn postflop_calculation_from_a_viewer_save() {
    let (path, cases) = fixture();
    let (mut equal, mut refused) = (0, 0);
    for case in cases["reach"].as_array().unwrap() {
        let args = json!({
            "path": path, "node": case["node"], "board": case["board"], "iterations": 0, "threads": 1,
            "postflop": {"type": "basic"},
        });
        let out = theta_api::call("subtree_from", &args);
        let hrc = &case["hrc"];
        if hrc.get("error").is_some() {
            // A range that needs a strategy of the flop, which the file does not have.
            assert!(out.unwrap_err().contains("no strategies"), "node {}", case["node"]);
            refused += 1;
            continue;
        }
        let out = out.unwrap_or_else(|e| panic!("node {}: {e}", case["node"]));
        assert_eq!(out.json["ranges"], hrc["reach"], "node {}", case["node"]);
        assert_eq!(out.json["start"].as_str().unwrap(), hrc["reach_start"].as_str().unwrap().trim_matches(|c| c == '[' || c == ']'));
        equal += 1;
    }
    assert_eq!((equal, refused), (1, 2));
}

#[test]
fn bunching_on_a_viewer_save() {
    let (path, cases) = fixture();
    let (mut equal, mut refused) = (0, 0);
    for case in cases["bunching"].as_array().unwrap() {
        let a = &case["args"];
        let args = json!({"path": path, "node": a["node"].to_string(), "action": a["action"], "samples": a["samples"], "rng_state": a["seed"]});
        let out = theta_api::call("bunching", &args);
        let hrc = &case["hrc"];
        if hrc.get("error").is_some() {
            assert!(out.is_err(), "{a}");
            refused += 1;
            continue;
        }
        let out = out.unwrap_or_else(|e| panic!("{a}: {e}"));
        let table: Vec<String> = hrc["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join("\t"))
            .collect();
        assert_eq!(out.text.split("\n\n").next().unwrap().lines().skip(1).collect::<Vec<_>>(), table, "{a}");
        for (ours, theirs) in out.json["steps"].as_array().unwrap().iter().zip(hrc["steps"].as_array().unwrap()) {
            assert_eq!(ours["passed"], theirs["passed"]);
            let reversed: Vec<Value> = theirs["remaining"].as_array().unwrap().iter().rev().cloned().collect();
            assert_eq!(ours["remaining"], Value::Array(reversed), "{a}");
        }
        equal += 1;
    }
    assert_eq!((equal, refused), (2, 1));
}
