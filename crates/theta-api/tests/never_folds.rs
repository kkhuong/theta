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

/// How often `hand` takes each action at the decision: fold, call, raise.
fn plays(handle: &str, hand: &str) -> [f64; 3] {
    let n = call("postflop_node", json!({"handle": handle, "line": LINE, "hands": true}));
    let x = n["hands"].as_array().unwrap().iter().find(|x| x["hand"] == hand).unwrap_or_else(|| panic!("{hand} is not there"));
    ["fold", "call", "raise"].map(|action| {
        let at = n["actions"].as_array().unwrap().iter().position(|a| a["action"] == action);
        at.map_or(0.0, |k| f(&x["strategy"][k]))
    })
}

fn paint(handle: &str, action: &str, hands: Value) -> Value {
    call("postflop_lock", json!({"handle": handle, "line": LINE, "painted": {"action": action, "hands": hands}, "max_iterations": 0}))
}

/// Hands that always call, painted to call half the time: the other half is the best other action's, never spread over all of them, and the
/// nuts do not fold it.
#[test]
fn what_painting_leaves_of_a_hand_goes_to_its_best_other_action() {
    solve("nf-paint", "Kh7d2c5s9h", WITH_THE_STRAIGHT);
    call("postflop_lock", json!({"handle": "nf-paint", "line": LINE, "strategy": {"86s": [0, 1, 0], "QJ": [0, 1, 0]}, "max_iterations": 0}));
    let before = plays("nf-paint", "KsKd");
    let r = paint("nf-paint", "call", json!({"86s": 0.5, "QJ": 0.25, "QsJs": 0.5}));
    assert!(r.get("fit").is_none(), "{}", r["fit"]);
    assert_eq!(plays("nf-paint", "8s6s"), [0.0, 0.5, 0.5]);
    // Queen high has nothing to raise an all-in for: it folds the rest. One hand's own number goes before its class's.
    assert_eq!(plays("nf-paint", "QdJd"), [0.75, 0.25, 0.0]);
    assert_eq!(plays("nf-paint", "QsJs"), [0.5, 0.5, 0.0]);
    assert_eq!(plays("nf-paint", "KsKd"), before);
    // Painted to fold, they fold.
    paint("nf-paint", "fold", json!({"8s6s": 0.5}));
    assert_eq!(plays("nf-paint", "8s6s")[0], 0.5);
    call("postflop_close", json!({"handle": "nf-paint"}));
}

/// Fold or call alone: what the nuts are not painted to call they cannot fold, and the answer says that the call came out higher.
#[test]
fn painting_says_what_the_nuts_did_not_follow() {
    solve_with("nf-paint-2", "Kh7d2c5s9h", WITH_THE_STRAIGHT, "");
    let r = paint("nf-paint-2", "call", json!({"all": 0.25}));
    assert_eq!(plays("nf-paint-2", "8s6s"), [0.0, 1.0, 0.0]);
    assert_eq!(plays("nf-paint-2", "KsKd"), [0.75, 0.25, 0.0]);
    assert!(r["fit"]["met"] == false && (f(&r["fit"]["asked"]) - 0.25).abs() < 1e-6, "{}", r["fit"]);
    assert!(r["warnings"][0].as_str().unwrap().contains("never folds"), "{}", r["warnings"]);
    for refused in [json!({"KhKd": 1}), json!({"KK": 1.5}), json!({"KQx": 1})] {
        assert!(theta_api::call("postflop_lock", &json!({"handle": "nf-paint-2", "line": LINE, "painted": {"action": "call", "hands": refused}})).is_err());
    }
    call("postflop_close", json!({"handle": "nf-paint-2"}));
}

/// A hand that holds a card dealt on the way to the decision is refused, not painted for nothing; painted on every runout, it is left out where the
/// card blocks it.
#[test]
fn a_hand_with_a_card_of_the_turn_cannot_be_painted_there() {
    call("postflop_solve", json!({
        "board": "Kh7d2c", "pot": 10, "ante": 0, "stack": 10, "handle": "nf-paint-3", "oop_range": "44,KQs", "ip_range": "44,AKs", "threads": 2, "accuracy": 5, "max_iterations": 10,
        "bets": {"flop": {"bet": "", "raise": ""}, "turn": {"bet": "50", "raise": ""}, "river": {"bet": "", "raise": ""}}}));
    let paint = |hand: &str, every_runout: bool| {
        let painted = json!({"action": "check", "hands": {hand: 0.5}});
        let lock = json!({"handle": "nf-paint-3", "line": "check, check, 4h", "painted": painted, "all_runouts": every_runout, "max_iterations": 0});
        theta_api::call("postflop_lock", &lock).map(|_| ())
    };
    let refused = paint("4h4c", false).unwrap_err();
    assert!(refused.contains("4h4c shares a card with the board"), "{refused}");
    paint("4s4c", false).unwrap();
    paint("4h4c", true).unwrap();
    assert!(paint("KhQh", true).unwrap_err().contains("KhQh shares a card"), "the spot's own board");
    call("postflop_close", json!({"handle": "nf-paint-3"}));
}
