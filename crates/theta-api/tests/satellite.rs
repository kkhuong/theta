//! Satellites through `nash`: equal seats as flat-payout ICM, and milestone (American)
//! satellites, where a stack that reaches the target wins a seat at once.

use serde_json::{json, Value};

fn solve(equity: Value) -> Value {
    let args = json!({"stacks": [200000, 150000, 100000], "big_blind": 10000, "small_blind": 5000, "ante": 0,
                      "equity": equity, "nodes": {"depth": 0}});
    theta_api::call("nash", &args).unwrap().json
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}

#[test]
fn satellite_shorthand_is_flat_icm() {
    let a = solve(json!({"model": "satellite", "seats": 1, "seat_value": 10400, "extra": [6175]}));
    let b = solve(json!({"model": "icm", "payouts": [10400, 6175]}));
    assert_eq!(a["ev"], b["ev"]);
    assert_eq!(a["start_equity"], b["start_equity"]);
}

#[test]
fn milestone_satellite() {
    let base = json!({"model": "satellite", "seats": 1, "seat_value": 10400, "extra": [6175]});
    let mut m = base.clone();
    m["milestone"] = json!({"target": 220000});
    let (flat, mile) = (solve(base), solve(m));
    // Nobody holds the target before the hand: the same starting equities.
    assert_eq!(flat["start_equity"], mile["start_equity"]);
    // Prizes are conserved: every player's value adds up to the seat and the bubble prize.
    let total: f64 = nums(&mile["ev"]).iter().sum();
    assert!((total - 16_575.0).abs() < 1e-6, "{total}");
    // Chips above the target are worth nothing, so the strategies differ.
    assert_ne!(flat["ev"], mile["ev"]);
}

#[test]
fn milestone_refuses_bad_arguments() {
    let bad = json!({"model": "satellite", "seats": 1, "seat_value": 10400, "milestone": {"target": -5}});
    assert!(theta_api::call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "equity": bad})).is_err());
}

/// After the flop a target stack is for two players: three get told so.
#[test]
fn a_target_stack_with_three_players_after_the_flop_is_refused_in_words() {
    let players: Vec<Value> = ["AA", "KK", "QQ"].iter().map(|r| json!({"stack": 20, "range": r})).collect();
    let args = json!({"board": "Kh7d2c5s9h", "pot": 9, "ante": 0, "players": players, "bets": {"river": {"bet": [75]}},
                      "equity": {"model": "satellite", "seats": 1, "seat_value": 100, "milestone": {"target": 50}}});
    let e = theta_api::call("postflop_solve_multiway", &args).unwrap_err();
    assert!(e.contains("not supported with 3 or more players after the flop") && !e.contains("wired"), "{e}");
}
