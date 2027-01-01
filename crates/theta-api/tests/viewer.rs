//! What HRC offers on a hand opened in its viewer, replayed on the viewer
//! save HRC wrote (`re/harness/fixtures/mc_hu_postflop_viewer.hrcv`):
//! the ranges of a postflop calculation created at a decision
//! (`PostflopSetupWizard`, `ReachRanges` on the viewer's nodes) and the
//! "Bunching" tab. `tests/data/viewer_hu_postflop.json` holds HRC's answers
//! (`McHarness` with "viewReach", `BunchingHarness` with "viewer"; see
//! `re/harness/compare_viewer.py`).

mod bunching_panel;

use serde_json::{json, Value};
use theta_runtime::recordings::Cases;

const RECORDED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/viewer_hu_postflop.json");

fn fixture() -> (String, Value) {
    let path = format!("{}/../../fixtures/mc_hu_postflop_viewer.hrcv", env!("CARGO_MANIFEST_DIR"));
    (path, serde_json::from_str(&std::fs::read_to_string(RECORDED).unwrap()).unwrap())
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
    let (path, _) = fixture();
    let answers = Cases::among(RECORDED, "/bunching").check(|case, want| bunching_panel::panel(&path, case, want));
    let refused = answers.iter().filter(|a| a.get("error").is_some()).count();
    assert_eq!((answers.len() - refused, refused), (2, 1));
}
