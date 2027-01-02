//! On the river a hand that nothing in the other player's range beats never folds, whatever frequency is asked (the owner's rule,
//! 2026-12-28; theta-study's unbeaten.rs): every tool that moves hands to a number, at a target of 1.0. What a user writes for exact
//! hands stays as written. (3-way: no tool aims at a frequency there; its nodelocks are ranges per action.)

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

const LINE: &str = "check, bet 50";

/// Kh7d2c5s9h: 8-6 is the nuts (9-8-7-6-5). `ip`: what the other player may hold.
fn solve(handle: &str, board: &str, ip: &str) {
    solve_with(handle, board, ip, "a");
}

/// OOP checks always, so that every hand of his faces the bet.
fn solve_with(handle: &str, board: &str, ip: &str, raise: &str) {
    call("postflop_solve", json!({
        "board": board, "pot": 10, "ante": 0, "stack": 20, "handle": handle, "oop_range": "KK,86s,77,A7,QJ,JT", "ip_range": ip,
        "bets": {"river": {"bet": "50", "raise": raise}}, "threads": 2, "accuracy": 0.2, "max_iterations": 400}));
    let n = call("postflop_node", json!({"handle": handle, "line": ""}));
    let checks: Vec<f64> = n["actions"].as_array().unwrap().iter().map(|a| if a["action"] == "check" { 1.0 } else { 0.0 }).collect();
    call("postflop_lock", json!({"handle": handle, "line": "", "strategy": {"all": checks}, "accuracy": 0.2, "max_iterations": 400}));
}

/// How often `hand` folds at the decision, and how often the range does.
fn folds(handle: &str, hand: &str) -> (f64, f64) {
    let n = call("postflop_node", json!({"handle": handle, "line": LINE, "hands": true}));
    let k = n["actions"].as_array().unwrap().iter().position(|a| a["action"] == "fold").unwrap();
    let x = n["hands"].as_array().unwrap().iter().find(|x| x["hand"] == hand).unwrap_or_else(|| panic!("{hand} is not there"));
    (f(&x["strategy"][k]), f(&n["actions"][k]["frequency"]))
}

const WITH_THE_STRAIGHT: &str = "AK,KQ,99,QJ,T9,86s";
const WITHOUT: &str = "AK,KQ,99,QJ,T9";

#[test]
fn a_fit_to_a_fold_rate_never_folds_the_nuts() {
    for fit in ["ev", "scale", "exploit"] {
        solve("nf-1", "Kh7d2c5s9h", WITH_THE_STRAIGHT);
        let r = call("postflop_lock", json!({"handle": "nf-1", "line": LINE, "frequency": {"action": "fold", "frequency": 1.0}, "fit": fit, "max_iterations": if fit == "exploit" { 200 } else { 0 }}));
        let (nuts, all) = folds("nf-1", "8s6s");
        assert_eq!(nuts, 0.0, "{fit}");
        assert!(all < 1.0, "{fit}");
        assert_eq!(f(&r["fit"]["asked"]), 1.0, "{fit}: {}", r["fit"]);
        assert!((f(&r["fit"]["reached"]) - all).abs() < 1e-4 && r["fit"]["met"] == false, "{fit}: {} range {all}", r["fit"]);
        assert!(r["fit"]["why"].as_str().is_some_and(|w| w.contains("never folds")), "{fit}: {}", r["fit"]);
        if fit != "exploit" {
            // A set of kings loses to the straight: it may fold, and has to for the number.
            assert_eq!(folds("nf-1", "KsKd").0, 1.0, "{fit}");
        }
    }
    call("postflop_close", json!({"handle": "nf-1"}));
}

/// The nuts nodelocked to fold by hand, then a share of the range asked of the same decision: the fit has to look for it by what it will nodelock. (It had a
/// count of its own, which gave part of that fold to the action asked for: 28.1 % found, 24.4 % nodelocked.)
#[test]
fn the_number_a_fit_finds_is_the_number_it_nodelocks() {
    for action in ["call", "raise"] {
        solve("nf-6", "Kh7d2c5s9h", WITH_THE_STRAIGHT);
        call("postflop_lock", json!({"handle": "nf-6", "line": LINE, "strategy": {"86s": [1, 0, 0]}, "partial": true, "accuracy": 0.05, "max_iterations": 1000}));
        let actions = call("postflop_node", json!({"handle": "nf-6", "line": LINE}))["actions"].clone();
        let to = actions.as_array().unwrap().iter().find(|a| a["action"] == action).unwrap();
        let asked = f(&to["frequency"]) + 0.1;
        let r = call("postflop_lock", json!({"handle": "nf-6", "line": LINE, "frequency": {"action": to["token"], "frequency": asked}, "fit": "exploit", "max_iterations": 4000}));
        assert!(r["fit"]["met"] == true, "{action}: {}", r["fit"]);
        assert_eq!(folds("nf-6", "8s6s").0, 0.0, "{action}");
    }
    call("postflop_close", json!({"handle": "nf-6"}));
}

#[test]
fn a_rate_within_reach_is_reached_without_them() {
    for fit in ["ev", "scale"] {
        solve("nf-2", "Kh7d2c5s9h", WITH_THE_STRAIGHT);
        let r = call("postflop_lock", json!({"handle": "nf-2", "line": LINE, "frequency": {"action": "fold", "frequency": 0.8}, "fit": fit, "max_iterations": 0}));
        let (nuts, all) = folds("nf-2", "8s6s");
        assert!(nuts == 0.0 && (all - 0.8).abs() < 1e-4 && r.get("fit").is_none(), "{fit}: {nuts} {all} {}", r["fit"]);
        // Another action's number: the rest folds, they do not.
        solve("nf-2", "Kh7d2c5s9h", WITH_THE_STRAIGHT);
        call("postflop_lock", json!({"handle": "nf-2", "line": LINE, "frequency": {"action": "call", "frequency": 0.0}, "fit": fit, "max_iterations": 0}));
        assert_eq!(folds("nf-2", "8s6s").0, 0.0, "{fit}");
    }
    call("postflop_close", json!({"handle": "nf-2"}));
}

/// Nobody has 8-6: a set of kings cannot lose. And a board that plays: everybody ties, nobody folds.
#[test]
fn what_the_range_cannot_beat_and_a_tie_do_not_fold() {
    for (board, hand) in [("Kh7d2c5s9h", "KsKd"), ("AsKsQsJsTs", "7h7d")] {
        for fit in ["ev", "scale"] {
            solve("nf-3", board, WITHOUT);
            call("postflop_lock", json!({"handle": "nf-3", "line": LINE, "frequency": {"action": "fold", "frequency": 1.0}, "fit": fit, "max_iterations": 0}));
            assert_eq!(folds("nf-3", hand).0, 0.0, "{board} {fit}");
        }
    }
    assert_eq!(folds("nf-3", "7h7d").1, 0.0, "the whole range ties");
    call("postflop_close", json!({"handle": "nf-3"}));
}

#[test]
fn nor_as_a_model_nor_on_the_ladder() {
    // (No raise in the tree: the straight calls, and a call is what an over-folder folds.)
    solve_with("nf-4", "Kh7d2c5s9h", WITH_THE_STRAIGHT, "");
    let r = call("postflop_ladder", json!({"handle": "nf-4", "line": LINE, "steps": [100], "keep_trees": false, "max_iterations": 50}));
    let step = r["steps"].as_array().filter(|s| s.iter().all(Value::is_object)).unwrap_or_else(|| r["rows"].as_array().unwrap()).last().unwrap().clone();
    assert!(step["why_less"].as_str().is_some_and(|w| w.contains("never folds")), "{step}");
    assert!(f(&step["applied"]) < f(&step["available"]) - 1.0, "{step}");
    let v = |x: f64| json!({"value": x, "evidence": "estimated"});
    let model = json!({"name": "folder", "description": "", "kind": "custom", "preflop": {}, "postflop": {"any": {"fold_to_bet": v(1.0), "raise_vs_bet": v(0.0)}}});
    let r = call("postflop_play_as_model", json!({"handle": "nf-4", "model": model, "player": "oop", "max_iterations": 0}));
    let (nuts, all) = folds("nf-4", "8s6s");
    assert!(nuts == 0.0 && all < 1.0, "{nuts} {all}");
    let said = &r["model"]["never_folds"];
    assert_eq!(f(&said["asked"]), 1.0, "{}", r["model"]);
    assert!(f(&said["reached"]) < 1.0 && said["why"].is_string(), "{said}");
    call("postflop_close", json!({"handle": "nf-4"}));
}

/// A nodelock written for exact hands is what was written; one of shares of the range (`frequencies`) is not.
#[test]
fn as_written_or_filled() {
    solve("nf-5", "Kh7d2c5s9h", WITH_THE_STRAIGHT);
    let lock = |how: &str, x: Value| call("postflop_lock", json!({"handle": "nf-5", "line": LINE, how: x, "max_iterations": 0}));
    lock("strategy", json!({"all": [1, 0, 0]}));
    assert_eq!(folds("nf-5", "8s6s").0, 1.0);
    let r = lock("frequencies", json!([1, 0, 0]));
    assert_eq!(folds("nf-5", "8s6s").0, 0.0);
    assert!(r["fit"]["why"].is_string(), "{}", r["fit"]);
    let r = lock("frequencies", json!([0.5, 0.5, 0]));
    assert!((folds("nf-5", "8s6s").1 - 0.5).abs() < 1e-3 && r["fit"].is_null(), "{}", r["fit"]);
    // A preview of the same: the hands it would set, and nothing changes.
    let before = call("postflop_node", json!({"handle": "nf-5", "line": LINE, "hands": true}));
    let shown = call("postflop_lock", json!({"handle": "nf-5", "line": LINE, "frequencies": [1, 0, 0], "preview": true}))["strategy"].clone();
    assert!(shown["8s6s"][0] == 0.0 && shown["KsKd"][0] == 1.0, "{shown}");
    assert_eq!(before, call("postflop_node", json!({"handle": "nf-5", "line": LINE, "hands": true})));
    let named = call("postflop_locks", json!({"handle": "nf-5", "line": LINE}))["unbeaten"].clone();
    assert!(named.as_array().unwrap().iter().any(|h| h == "8s6s") && !named.as_array().unwrap().iter().any(|h| h == "KsKd"), "{named}");
    call("postflop_close", json!({"handle": "nf-5"}));
}
