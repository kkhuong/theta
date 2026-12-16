//! `add_branch` on a decision with a frequency lock, fixed mode: the lock is removed, the action
//! added, and the lock set again with the target of every action still there (none for the
//! inserted one). HRC rebuilds such a node without its targets and fails at the next deal, so HRC
//! mode refuses.

use theta_preflop::compat::{self, Compat};
use serde_json::{json, Value};

fn hand(more: Value) -> Result<Value, String> {
    let mut args = json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "engine": "monte_carlo", "threads": 1,
        "rng_state": [1, 2, 3, 4], "iterations": 3000, "detail": ["locks"],
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true},
        "frequency_locks": [{"node": 0, "targets": [-1, 0.3, -1], "edge": [0, 0, 0.5]}],
    });
    args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    theta_api::call("nash", &args).map(|out| out.json)
}

fn root_actions(result: &Value) -> Vec<String> {
    result["nodes"][0]["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().unwrap().to_string()).collect()
}

fn root_lock(result: &Value) -> Value {
    result["nodes"][0]["frequency_lock"].clone()
}

/// The targets of the root's frequency lock (kept in single precision).
fn targets(result: &Value) -> Vec<Option<f32>> {
    root_lock(result)["targets"].as_array().unwrap().iter().map(|t| t.as_f64().map(|t| t as f32)).collect()
}

#[test]
fn a_frequency_lock_is_set_again_after_add_branch() {
    compat::set(Compat::Fixed);
    let before = hand(json!({})).unwrap();
    assert_eq!(root_actions(&before)[1..], ["C50", "R250"]);
    assert_eq!(targets(&before), [None, Some(0.3), None]);
    let open_edge = root_lock(&before)["edge"][2].clone();

    // A new open: the targets stay with their actions, the new one has none.
    let added = hand(json!({"add_branch": {"node": 0, "action": "R350", "iterations": 20000}})).unwrap();
    assert_eq!(root_actions(&added)[1..], ["C50", "R250", "R350"]);
    assert_eq!(targets(&added), [None, Some(0.3), None, None]);
    // The edge given to the 2.5 bb open stays with it; the new open has none.
    let lock = root_lock(&added);
    assert_eq!((&lock["edge"][2], &lock["edge"][3]), (&open_edge, &json!(0.0)), "{lock}");
    // The lock holds while the new branch is sampled: the limp is played about 30% of the time.
    let limp = added["nodes"][0]["actions"][1]["frequency"].as_f64().unwrap();
    assert!((limp - 0.3).abs() < 0.05, "{limp}");

    // Saved, loaded and sampled on with the lock (HRC fails at this point).
    let file = std::env::temp_dir().join(format!("pie-branch-flock-{}.hrcz", std::process::id()));
    let file = file.to_str().unwrap();
    hand(json!({"add_branch": {"node": 0, "action": "R350", "iterations": 2000}, "save": file})).unwrap();
    let more = theta_api::call("load", &json!({"path": file, "iterations": 5000, "threads": 1, "detail": ["locks"]})).unwrap().json;
    assert_eq!(targets(&more), [None, Some(0.3), None, None]);
    let _ = std::fs::remove_file(file);

    // Replacing the limp's tree keeps its target.
    let replaced = hand(json!({"add_branch": {"node": 0, "action": "C", "tree": {"type": "push_fold"}, "iterations": 2000}})).unwrap();
    assert_eq!(root_actions(&replaced)[1..], ["C50", "R250"]);
    assert_eq!(targets(&replaced), [None, Some(0.3), None]);

    // HRC mode keeps HRC's refusal.
    compat::set(Compat::Hrc);
    let refused = hand(json!({"add_branch": {"node": 0, "action": "R350"}})).unwrap_err();
    compat::set(Compat::Fixed);
    assert!(refused.contains("frequency lock"), "{refused}");
}
