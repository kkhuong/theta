//! Turn cards through the API (refactor phase 4: they were theta-api unit tests; the feature is theta-study's
//! `turn_cards` now, the operations stay theta-api's).

use serde_json::json;

#[test]
fn operation_groups_a_solved_flop() {
    let r = theta_api::call(
        "postflop_solve",
        &json!({"board": "9h8h4c", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,99,88,44,AhKh,QhJh,T7s,65s", "ip_range": "AA,QQ,TT,AK,JTs,76s",
                "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}},
                "accuracy": 5, "max_iterations": 30}),
    )
    .unwrap();
    let h = r.json["handle"].as_str().unwrap().to_string();
    let v = theta_api::call("postflop_turn_cards", &json!({"handle": h, "line": "check, check"})).unwrap().json;
    assert_eq!(v["player"], "OOP");
    let cards = v["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 49);
    assert!(cards.iter().all(|c| c.get("actions").is_some()), "every turn card is read (isomorphic twins too)");
    let g = |name: &str| v["groups"].as_array().unwrap().iter().find(|x| x["group"] == name).cloned().unwrap();
    assert_eq!(g("flush")["cards"], 11);
    assert_eq!(g("overcard")["cards"], 20);
    assert_eq!(g("straight")["cards"], 24);
    for grp in v["groups"].as_array().unwrap() {
        let t: f64 = grp["actions"].as_array().unwrap().iter().map(|a| a["frequency"].as_f64().unwrap()).sum();
        assert!((t - 1.0).abs() < 1e-3, "{grp}");
    }
    // The reply to a turn bet: IP acts.
    let v2 = theta_api::call("postflop_turn_cards", &json!({"handle": h, "line": "check, check", "after": "bet 75"})).unwrap().json;
    assert_eq!(v2["player"], "IP");
    assert!(theta_api::call("postflop_turn_cards", &json!({"handle": h, "line": "check"})).is_err(), "not where the turn is dealt");
    theta_api::call("postflop_close", &json!({"handle": h})).unwrap();
}
