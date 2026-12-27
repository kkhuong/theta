//! A player model that leaves decisions free, on a low-memory or compact spot opened from a file or with a nodelock of its own: the answer is
//! the one of the strategy the spot holds and saves, as in f32. (2026-12-26: it read other rows for the nodelocked hands: 63.65 and an
//! exploitability of -6.4 % of the pot where the strategy had 13.84 and 0.4 %.)

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

fn call(op: &str, a: Value) -> Value {
    theta_api::call(op, &a).unwrap_or_else(|e| panic!("{op} {a}: {e}")).json
}

const RIVER: &str = "Kh9h5d2d3c";
const TURN: &str = "Kh9h5d2d";

fn solve(handle: &str, board: &str, storage: &str) {
    call("postflop_solve", json!({"handle": handle, "board": board, "pot": 100, "ante": 0, "stack": 300, "oop_range": "AA,KK:0.5,QJs,T9s,A5s",
        "ip_range": "QQ,JJ,AKs,KQs,T8s,65s:0.7", "bets": {"turn": {"bet": "66"}, "river": {"bet": "66,a", "raise": "a"}}, "cap": 2, "device": "cpu", "bunching": "none",
        "storage": if storage == "low_memory" { "f32" } else { storage }, "low_memory": storage == "low_memory", "settle": false, "accuracy": 0.1, "max_iterations": 1000, "threads": 2}));
}

/// OOP's EV and the exploitability in % of the pot, as an answer says them.
fn said(v: &Value) -> [f64; 2] {
    [v["game_value"]["oop"].as_f64().unwrap(), v["exploitability_pct"].as_f64().unwrap()]
}

/// What the spot holds, measured apart: saved and opened again in f32 storage. (Not a solve in f32: a model moves the strategy it finds, and two solves of a
/// spot may play the same EV with other hands, so the models on them are not the same.)
fn held(dir: &TempDir, handle: &str) -> [f64; 2] {
    let file = dir.file("held.theta");
    call("postflop_save", json!({"handle": handle, "save": file}));
    let v = call("postflop_load", json!({"file": file, "handle": "held", "device": "cpu"}));
    call("postflop_close", json!({"handle": "held"}));
    said(&v)
}

fn near(what: &str, a: [f64; 2], b: [f64; 2], tolerance: f64) {
    assert!((a[0] - b[0]).abs() <= tolerance && (a[1] - b[1]).abs() <= tolerance, "{what}: OOP's EV and exploitability % {a:?}, should be {b:?}");
}

/// The spot `handle`, opened from a file (`opened`) and with a nodelock on IP after a check (`locked`), then OOP plays as `any`.
fn against(dir: &TempDir, board: &str, storage: &str, opened: bool, locked: bool, any: &Value) {
    let what = format!("{board} {storage}, opened {opened}, nodelock {locked}, {any}");
    let handle = "spot";
    solve(handle, board, storage);
    if opened {
        let file = dir.file("spot.theta");
        call("postflop_save", json!({"handle": handle, "save": file}));
        call("postflop_close", json!({"handle": handle}));
        call("postflop_load", json!({"file": file, "handle": handle, "device": "cpu"}));
    }
    let how = json!({"accuracy": 0.1, "max_iterations": 1000});
    let with = |mut a: Value| {
        a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
        a
    };
    if locked {
        let n = call("postflop_node", json!({"handle": handle, "line": "check"}))["actions"].as_array().unwrap().len();
        let half: Vec<f64> = (0..n).map(|i| if i < 2 { 0.5 } else { 0.0 }).collect();
        let v = call("postflop_lock", with(json!({"handle": handle, "line": "check", "strategy": {"all": half}})));
        near(&format!("{what}: the nodelock"), said(&v["after"]), held(dir, handle), 0.02);
    }
    let v = call("postflop_play_as_model", with(json!({"handle": handle, "player": "oop", "model": {"name": "x", "kind": "custom", "preflop": {}, "postflop": {"any": any}}})));
    assert_eq!(v["run"]["exact_best_response"], false, "{what}: the model leaves a decision free");
    let answer = said(&v["results"]);
    near(&what, answer, held(dir, handle), 0.02);
    assert!(answer[1] > -1e-3 && answer[1] <= 0.5, "{what}: {answer:?}");
    // And solved on.
    let v = call("postflop_resolve", with(json!({"handle": handle})));
    near(&format!("{what}, solved on"), said(&v["results"]), held(dir, handle), 0.02);
    call("postflop_close", json!({"handle": handle}));
}

#[test]
#[cfg_attr(miri, ignore = "postflop solves")]
fn the_answer_to_a_model_is_the_spots_own_in_every_storage() {
    let dir = TempDir::new("model-low-memory");
    let some = json!({"fold_to_bet": 0.6});
    let more = json!({"stab": 0.2, "fold_to_bet": 0.6});
    for (board, storages) in [(RIVER, vec!["f32", "low_memory"]), (TURN, vec!["f32", "low_memory", "compact"])] {
        for any in [&some, &more] {
            for (opened, locked) in [(false, false), (true, false), (false, true), (true, true)] {
                for storage in &storages {
                    against(&dir, board, storage, opened, locked, any);
                }
            }
        }
    }
}
