//! The `continuation` equity model through `nash` (experiment E1, results/experiments_2026-12-14.md):
//! the stacks after the hand valued by solving the rest of the tournament instead of ICM.

use serde_json::{json, Value};

fn solve(equity: Value) -> Value {
    let args = json!({"stacks": [2000, 1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular",
                      "equity": equity, "nodes": {"depth": 0}, "threads": 4});
    theta_api::call("nash", &args).unwrap().json
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}

#[test]
fn continuation_values_conserve_prizes_and_differ_from_icm() {
    let c = solve(json!({"model": "continuation", "payouts": [50, 30, 20], "steps": 12}));
    let i = solve(json!({"model": "icm", "payouts": [50, 30, 20]}));
    let (cv, iv) = (nums(&c["start_equity"]), nums(&i["start_equity"]));
    assert!((cv.iter().sum::<f64>() - 100.0).abs() < 1e-6, "{cv:?}");
    assert!((nums(&c["ev"]).iter().sum::<f64>() - 100.0).abs() < 1e-3, "{c}");
    // The short stack in the big blind is worth less than ICM says (blinds are coming).
    assert!(cv.iter().zip(&iv).any(|(a, b)| (a - b).abs() > 0.05), "{cv:?} vs {iv:?}");
    // Options are checked.
    let bad = json!({"stacks": [2000, 1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 0,
                     "equity": {"model": "continuation", "payouts": [50, 30, 20], "max_active": 5}});
    assert!(theta_api::call("nash", &bad).is_err());
}

/// A postflop spot paid by the continuation model (the same `equity` as nash; it plays on, so it needs the seats: here
/// the BB against the BTN).
#[test]
fn postflop_spot_with_continuation_payoffs() {
    let args = json!({"board": "KcQd7h4s2c", "pot": 200, "stack": 600, "oop_range": "KK,65s,AQ", "ip_range": "QQ,AK,JTs",
        "bets": {"river": {"bet": "100", "raise": ""}}, "threads": 2, "accuracy": 0.5, "max_iterations": 500,
        "equity": {"model": "continuation", "payouts": [50, 30, 20], "steps": 12},
        "table": {"table_stacks": [900, 1200, 600], "seats": [2, 0]}, "big_blind": 100, "small_blind": 50, "ante": 0});
    let r = theta_api::call("postflop_solve", &args).unwrap().json;
    let v = r["game_value"]["oop"].as_f64().unwrap() + r["game_value"]["ip"].as_f64().unwrap();
    assert!(v > 0.0 && v < 100.0, "{r}");
    theta_api::call("postflop_close", &json!({"handle": r["handle"]})).unwrap();
}
