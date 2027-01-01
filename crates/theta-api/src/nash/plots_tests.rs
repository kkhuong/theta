//! Tests of `plots`.

use crate::call;
use serde_json::{json, Value};

/// The node plots of the enumerated engine, as data.
#[test]
fn node_plots() {
    let base = json!({"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 30,
                      "equity": {"model": "icm", "payouts": [50, 30, 20]}});
    let with = |plots: Value| {
        let mut args = base.clone();
        args["plots"] = plots;
        call("nash", &args)
    };
    let out = with(json!([
        {"type": "hot_cold", "node": "R1200", "action": 1},
        {"type": "range_vs_players", "node": 0, "action": 1},
        {"type": "range_vs_hands", "node": 0, "action": 1, "equity_node": "R1200", "equity_action": 1, "hands": ["AA", "72o"]},
        {"type": "range_vs_best_response", "node": 0, "action": 1, "response_node": "R1200", "response_action": 1},
    ]))
    .unwrap()
    .json;
    let plots = out["plots"].as_array().unwrap();
    // After the call of the push two players are in the pot; each range runs from its best hand down.
    let series = plots[0]["series"].as_array().unwrap();
    assert_eq!(series.len(), 2);
    for one in series {
        let points = one["points"].as_array().unwrap();
        assert_eq!(points[0][0], 0.0);
        assert!((points.last().unwrap()[0].as_f64().unwrap() - 1.0).abs() < 1e-9);
        assert!(points[1][1].as_f64().unwrap() >= points.last().unwrap()[1].as_f64().unwrap());
    }
    let players = plots[1]["series"].as_array().unwrap();
    assert_eq!(players.len(), 3);
    assert!(players.iter().all(|s| s["points"].as_array().unwrap().len() == 170));
    let hands = plots[2]["series"].as_array().unwrap();
    assert_eq!((&hands[0]["hand"], &hands[1]["hand"]), (&json!("AA"), &json!("72o")));
    let points = hands[0]["points"].as_array().unwrap();
    assert_eq!(points.len(), 169);
    // The last point has every hand pushing.
    assert!((points[168][0].as_f64().unwrap() - 1.0).abs() < 1e-6);
    assert_eq!(plots[2]["order"].as_array().unwrap().len(), 169);
    // Four EV lines and the width of the best response range, a point per hand added.
    let response = plots[3]["series"].as_array().unwrap();
    assert_eq!(response.len(), 5);
    assert!(response.iter().all(|s| s["points"].as_array().unwrap().len() == 169));
    assert_eq!((&response[0]["seat"], &response[1]["seat"], &response[4]["axis"]), (&json!("BTN"), &json!("SB"), &json!("range")));
    assert_eq!((&response[2]["best_response"], &response[1]["best_response"]), (&json!(true), &json!(false)));
    // The caller's best response is never worse for him than what he plays.
    for (best, now) in response[3]["points"].as_array().unwrap().iter().zip(response[1]["points"].as_array().unwrap()) {
        let (best, now) = (best[1].as_f64().unwrap_or(f64::NAN), now[1].as_f64().unwrap_or(f64::NAN));
        assert!(!(best < now - 1e-9), "{best} {now}");
    }
    // What HRC refuses is refused.
    assert!(with(json!([{"type": "hot_cold", "node": 0, "action": 1}])).unwrap_err().contains("two or more active players"));
    assert!(with(json!([{"type": "range_vs_players", "node": 0, "action": 0}])).unwrap_err().contains("first action"));
    let mut mc = base.clone();
    mc["engine"] = json!("monte_carlo");
    mc["plots"] = json!([{"type": "hot_cold", "node": 0, "action": 1}]);
    assert!(call("nash", &mc).unwrap_err().contains("enumerated"));
}
