//! A part of the tree (`nodes`) in what a live session returns: `/result` and the result of a
//! run with `wait`, against the whole result of the same thing.

use super::tests::serial;
use super::{close, create, result, run, wait};
use crate::nash::selection::tests::{agrees, random_selection, Random};
use serde_json::{json, Value};

fn scratch(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("pie-live-selection-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name).to_string_lossy().into_owned()
}

fn with(base: &Value, key: &str, value: Value) -> Value {
    let mut args = base.clone();
    args[key] = value;
    args
}

#[test]
fn live_parts_equal_the_whole() {
    let _guard = serial();
    let mut rng = Random(0x1ee7_c0de_4242);
    let hand = json!({"stacks": [2000, 1600, 1100], "big_blind": 100, "small_blind": 50, "engine": "monte_carlo", "threads": 1,
                      "iterations": 3000, "rng_state": [5, 6, 7, 8], "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "all-in"]},
                      "postflop": {"type": "basic"}, "abstraction": "classes"});
    let (work, twin) = (scratch("work.hrcz"), scratch("twin.hrcz"));
    crate::call("nash", &with(&hand, "save", json!(work))).unwrap();
    std::fs::copy(&work, &twin).unwrap();
    let id = create(&json!({"path": work, "autosave_seconds": 0})).unwrap();
    assert_eq!(wait(&id).unwrap()["state"], "idle");
    let detail = json!({"detail": ["evs", "reach", "locks"], "display": "table_equity"});
    let runs = [
        json!({"iterations": 2000, "threads": 1, "seed": 3}),
        json!({"steps": [{"lock": {"node": 0, "action": 1, "range": "TT+, AQs+"}}]}),
        json!({"add_branch": {"node": 0, "action": "R100000"}}),
        json!({"iterations": 1500, "threads": 1, "seed": 9, "full": true}),
    ];
    for (r, args) in runs.iter().enumerate() {
        // The run on the twin file gives the whole result the session's run would.
        let mut file_args = args.clone();
        for (k, v) in detail.as_object().unwrap() {
            file_args[k] = v.clone();
        }
        let live_args = file_args.clone();
        file_args["path"] = json!(twin);
        file_args["save"] = json!(twin);
        let whole = crate::call("load", &file_args).unwrap().json;
        let (open, selected, depth, arg) = random_selection(&mut rng, &whole);
        let part = run(&id, &with(&live_args, "nodes", arg), true).unwrap().unwrap();
        agrees(&whole, &part["result"], &open, selected.as_deref(), depth, &format!("run {r}"));
        // And a look at the hand as it is now.
        let mut view = detail.clone();
        if args.get("full").is_some() {
            view["full"] = json!(true);
        }
        let whole = result(&id, Some(&view)).unwrap()["result"].clone();
        for round in 0..3 {
            let (open, selected, depth, arg) = random_selection(&mut rng, &whole);
            let part = result(&id, Some(&with(&view, "nodes", arg))).unwrap();
            agrees(&whole, &part["result"], &open, selected.as_deref(), depth, &format!("view after run {r}, round {round}"));
        }
    }
    close(&id);

    // An enumerated session.
    let id = create(&json!({"stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "iterations": 40,
                            "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1]}}))
    .unwrap();
    assert_eq!(wait(&id).unwrap()["state"], "idle");
    let whole = result(&id, Some(&detail)).unwrap()["result"].clone();
    for round in 0..4 {
        let (open, selected, depth, arg) = random_selection(&mut rng, &whole);
        let part = result(&id, Some(&with(&detail, "nodes", arg))).unwrap();
        agrees(&whole, &part["result"], &open, selected.as_deref(), depth, &format!("enumerated round {round}"));
    }
    close(&id);
}
