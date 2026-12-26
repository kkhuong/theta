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

/// Files from before the field: their strategies say whether there were rounds.
#[test]
fn an_old_file_is_not_sampled_on_only_when_its_strategies_were_restarted() {
    let dir = TempDir::new("load-flop-values-old");
    let old = |path: &str, name: &str| {
        let mut save = theta_save::Save::read_file(path).unwrap();
        save.settings["engine"].as_object_mut().unwrap().remove("flopvalues");
        let to = dir.path().join(name).to_str().unwrap().to_string();
        save.write_file(&to).unwrap();
        to
    };
    let leafnet = old(&solve(&dir, "leafnet.hrcz", json!({"postflop": {"type": "leafnet", "cache_dir": ""}})), "old_leafnet.hrcz");
    let e = load(&leafnet, json!({"iterations": 1000})).unwrap_err();
    assert!(e.contains("does not say how its flops were valued") && e.contains("cannot be told apart"), "{e}");
    load(&leafnet, json!({})).expect("still shown");
    load(&leafnet, json!({"iterations": 1000, "reset": "all"})).expect("starting over is a check-down solve");
    // A plain solve goes on as ever, nodelocked or not, and again after that.
    let locks = json!([{"node": 0, "action": 0, "range": "72o,83o,94o"}]);
    for (name, extra) in [("plain.hrcz", json!({})), ("nodelocked.hrcz", json!({"locks": locks, "lock_after": 5000}))] {
        let path = solve(&dir, name, extra);
        load(&path, json!({"iterations": 1000, "save": path})).unwrap_or_else(|e| panic!("{name}: {e}"));
        load(&path, json!({"iterations": 1000})).unwrap_or_else(|e| panic!("{name}, again: {e}"));
    }
}

/// A check-down hand whose average strategies were reset is still a check-down hand: more sampling is correct.
/// Until the save named that, the old-file heuristic refused it, the same way it refuses an old leafnet file.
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
