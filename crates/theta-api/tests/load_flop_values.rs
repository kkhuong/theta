//! A saved hand whose flops were not valued as checked down is not sampled on: the file does not hold the flop values
//! (until 2026-12-21 the sampling went on without them, with no word of it).

use serde_json::{json, Value};
use theta_hrc::HrcSave;
use theta_runtime::tempdir::TempDir;

fn solve(dir: &TempDir, name: &str, extra: Value) -> String {
    let path = dir.path().join(name).to_str().unwrap().to_string();
    let mut a = json!({
        "stacks": [20, 20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_blind_first",
        "engine": "monte_carlo", "iterations": 20000, "seed": 7, "threads": 1, "tree": {"type": "general"}, "cache": false, "save": path,
    });
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    theta_api::call("nash", &a).unwrap();
    path
}

fn load(path: &str, extra: Value) -> Result<Value, String> {
    let mut a = json!({"path": path, "threads": 1});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    theta_api::call("load", &a).map(|o| o.json)
}

#[test]
fn a_leafnet_hand_is_shown_but_not_sampled_on() {
    let dir = TempDir::new("load-flop-values");
    let leafnet = json!({"postflop": {"type": "leafnet", "cache_dir": ""}});
    for name in ["hand.hrcz", "hand.theta"] {
        let path = solve(&dir, name, leafnet.clone());
        let shown = load(&path, json!({})).unwrap();
        assert_eq!(shown["settings"]["engine"]["flopvalues"]["type"], "leafnet", "{name}");
        assert_eq!(shown["nodes"][0]["visits"], 20000, "{name}: the final sampling's");
        // Which net: one trained again is another.
        let nets = theta_preflop::realize::leafnet::fingerprints();
        assert!(nets["chips"].as_str().is_some_and(|f| f.len() >= 16) && nets["chips"] != nets["tournament"], "{nets}");
        assert_eq!(shown["settings"]["engine"]["flopvalues"]["nets"], nets, "{name}");
        for more in [json!({"iterations": 1000}), json!({"iterations": 1000, "reset": "all"}), json!({"steps": [{"iterate": {"iterations": 1000}}]})] {
            let e = load(&path, more.clone()).unwrap_err();
            assert!(e.contains("solved with postflop leafnet"), "{name} {more}: {e}");
        }
    }
}

/// A check-down hand whose average strategies were reset is still a check-down hand: more sampling is correct.
#[test]
fn a_check_down_hand_whose_sums_were_reset_can_be_sampled_on() {
    let dir = TempDir::new("load-flop-values-reset");
    let locks = json!([{"node": 0, "action": 0, "range": "72o,83o,94o"}]);
    let locked = solve(
        &dir,
        "reset_sums.hrcz",
        json!({"locks": locks, "lock_after": 5000, "lock_reset": "sums"}),
    );
    load(&locked, json!({"iterations": 1000})).unwrap_or_else(|e| panic!("lock_reset sums: {e}"));
    let shown = load(&locked, json!({})).unwrap();
    assert_eq!(shown["settings"]["engine"]["flopvalues"]["type"], "off");

    let plain = solve(&dir, "plain_then_reset.hrcz", json!({}));
    load(&plain, json!({"reset": "sums", "save": plain})).unwrap_or_else(|e| panic!("reset sums: {e}"));
    load(&plain, json!({"iterations": 1000})).unwrap_or_else(|e| panic!("after reset sums: {e}"));
}
