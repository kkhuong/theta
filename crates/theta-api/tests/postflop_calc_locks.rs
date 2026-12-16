//! Range locks on the decisions of a postflop calculation (the port's own: HRC's range editor
//! works by hand class, which these per-hand nodes do not have). A range per combo, per class or
//! both is mapped onto the decision's buckets through the calculation's board, or that board with
//! the later cards for a decision on a later street (as `theta_preflop::mc::boardlock` does for a whole
//! hand): each hand in the range takes its weight.

use theta_api::call;
use serde_json::{json, Value};

fn calculation() -> Value {
    json!({
        "stacks": [3000, 3000], "big_blind": 100, "small_blind": 50,
        "engine": "monte_carlo", "threads": 1, "iterations": 3000, "rng_state": [9, 8, 7, 6],
        "postflop": {"type": "basic"}, "abstraction": "strict",
        "subtree": {"board": "As9c7h", "start": "R250, C", "ranges": ["KsAh, QQ, 8s7s:0.5, 65s", "AdQd, 99, 77, Ts8s"]},
    })
}

fn with(mut base: Value, more: Value) -> Value {
    for (k, v) in more.as_object().unwrap() {
        base[k] = v.clone();
    }
    base
}

fn decisions(result: &Value) -> Vec<Value> {
    result["nodes"].as_array().unwrap().iter().filter(|n| n["type"] == "decision").cloned().collect()
}

/// The hands that take an action of the first decision, as the result shows them.
fn shown(result: &Value, decision: usize, action: usize) -> String {
    decisions(result)[decision]["actions"][action]["range"].as_str().unwrap().to_string()
}

const RANGE: &str = "QQ, 6s5s:0.25, KhKd";
/// What RANGE leaves of the hands that reach the first decision (SB's range on As9c7h).
const LOCKED: &str = "6s5s:0.250, QdQc, QhQc, QhQd, QsQc, QsQd, QsQh";

fn temp(name: &str) -> String {
    std::env::temp_dir().join(format!("pie-calc-locks-{}-{name}", std::process::id())).to_str().unwrap().to_string()
}

#[test]
fn a_range_lock_holds_through_sampling_and_is_what_is_shown() {
    let free = call("nash", &calculation()).unwrap().json;
    assert_ne!(shown(&free, 0, 1), LOCKED);
    let locked = call("nash", &with(calculation(), json!({
        "lock_after": 1000, "full": true, "detail": ["locks"],
        "locks": [{"node": 0, "action": 1, "range": RANGE}],
    })))
    .unwrap()
    .json;
    let root = &decisions(&locked)[0];
    assert_eq!(root["street"], 1);
    assert_eq!(shown(&locked, 0, 1), LOCKED);
    assert_eq!(root["actions"][1]["locked"], true);
    // Every bucket of the decision is one hand: locked at its weight, 0 for those not named.
    let strategy: Vec<f64> = root["actions"][1]["strategy"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(strategy.iter().all(|&f| f == 0.0 || f == 0.25 || f == 1.0), "{strategy:?}");
    // The other actions share out the rest.
    let rest: Vec<f64> = [0, 2].iter().map(|&a| root["actions"][a]["frequency"].as_f64().unwrap()).collect();
    assert!((rest.iter().sum::<f64>() + root["actions"][1]["frequency"].as_f64().unwrap() - 1.0).abs() < 1e-9);

    // The same as a step, and with set_strategy; the board may be given (the calculation's own).
    let steps = |step: Value| {
        call("nash", &with(calculation(), json!({"iterations": 1000, "steps": [step, {"iterate": {"iterations": 2000}}]}))).unwrap().json
    };
    assert_eq!(shown(&steps(json!({"lock": {"node": 0, "action": 1, "range": RANGE}})), 0, 1), LOCKED);
    assert_eq!(shown(&steps(json!({"lock": {"node": "R250, C150, X", "action": "X", "range": RANGE, "board": "As9c7h"}})), 0, 1), LOCKED);
    let set = steps(json!({"set_strategy": {"node": 0, "ranges": [null, RANGE, "AhKs"]}}));
    assert_eq!(shown(&set, 0, 1), LOCKED);
    assert_eq!(shown(&set, 0, 2), "AhKs");
    // By class only, and per combo only.
    assert_eq!(shown(&steps(json!({"lock": {"node": 0, "action": 1, "range": "QQ"}})), 0, 1), "QdQc, QhQc, QhQd, QsQc, QsQd, QsQh");
    assert_eq!(shown(&steps(json!({"lock": {"node": 0, "action": 1, "range": "QsQh:0.5, 8s7s"}})), 0, 1), "8s7s, QsQh:0.500");

    // A board that is not the calculation's is refused.
    let refused = call("nash", &with(calculation(), json!({"locks": [{"node": 0, "action": 1, "range": RANGE, "board": "Ks9c7h"}]})));
    assert!(refused.unwrap_err().contains("the calculation is played on"));
}

#[test]
fn a_decision_on_a_later_street_takes_the_cards_after_the_board() {
    let free = call("nash", &calculation()).unwrap().json;
    let all = decisions(&free);
    let index = all.iter().position(|d| d["street"] == 2).unwrap();
    let path = all[index]["path"].as_str().unwrap().trim_start_matches('[').trim_end_matches(']').to_string();
    let lock = |board: Option<&str>| {
        let mut entry = json!({"node": path, "action": 0, "range": "QQ, 8s7s:0.5, 99, Ts8s:0.5"});
        if let Some(board) = board {
            entry["board"] = json!(board);
        }
        let mut args = with(calculation(), json!({"lock_after": 1000, "locks": [entry]}));
        args["subtree"]["runout"] = json!("2c");
        call("nash", &args)
    };
    let error = lock(None).unwrap_err();
    assert!(error.contains("on the turn"), "{error}");
    let with_runout = lock(Some("2c")).unwrap().json;
    let full_board = lock(Some("As9c7h2c")).unwrap().json;
    let range = |result: &Value| decisions(result)[index]["actions"][0]["range"].as_str().unwrap().to_string();
    // The hands of the turn decision that reach it on 2c, at their weights.
    let reach = decisions(&with_runout)[index]["range"].as_str().unwrap().to_string();
    let tokens = |text: &str| text.split(", ").map(str::to_string).collect::<std::collections::BTreeSet<String>>();
    let expected: std::collections::BTreeSet<String> =
        ["8s7s:0.500", "QdQc", "QhQc", "QhQd", "QsQc", "QsQd", "QsQh", "9h9d", "9s9d", "9s9h", "Ts8s:0.500"]
            .iter()
            .filter(|h| tokens(&reach).iter().any(|r| r.split(':').next() == h.split(':').next()))
            .map(|h| h.to_string())
            .collect();
    assert!(expected.len() >= 3, "{reach}");
    assert_eq!(tokens(&range(&with_runout)), expected);
    assert_eq!(range(&full_board), range(&with_runout));
}

#[test]
fn save_and_load_keep_the_lock() {
    let file = temp("saved.hrcz");
    let saved = call("nash", &with(calculation(), json!({
        "lock_after": 1000, "locks": [{"node": 0, "action": 1, "range": RANGE}], "save": file,
    })))
    .unwrap()
    .json;
    assert_eq!(shown(&saved, 0, 1), LOCKED);
    let loaded = call("load", &json!({"path": file, "detail": ["locks"]})).unwrap().json;
    assert_eq!(shown(&loaded, 0, 1), LOCKED);
    assert_eq!(decisions(&loaded)[0]["actions"][1]["locked"], true);
    let more = call("load", &json!({"path": file, "iterations": 2000, "threads": 1, "rng_state": [1, 2, 3, 4]})).unwrap().json;
    assert_eq!(shown(&more, 0, 1), LOCKED);
    assert!(decisions(&more)[0]["visits"].as_u64() > decisions(&loaded)[0]["visits"].as_u64());
    // A lock set on the loaded hand is kept by its file too.
    let again = temp("again.hrcz");
    call("load", &json!({"path": file, "steps": [{"lock": {"node": 0, "action": 2, "range": "AhKs:0.5"}}], "save": again})).unwrap();
    let reread = call("load", &json!({"path": again})).unwrap().json;
    assert_eq!(shown(&reread, 0, 2), "AhKs:0.500");
    assert_eq!(shown(&reread, 0, 1), LOCKED);
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&again);
}
