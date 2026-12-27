//! Plain ICM (`"model": "icm"`) with a field at other tables. On 2026-12-26 a flop with 30 players elsewhere took 51 GB: the exact tables
//! double with every player, and from 64 players on their size overflowed. Above 16 players the values come from DE-ICM, and the answer says so.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn field(others: usize) -> Vec<f64> {
    (0..others).map(|k| 12.0 + (k * 37 % 50) as f64).collect()
}

fn two_way(others: usize, equity: Value) -> Value {
    call("postflop_solve", json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20, "oop_range": "QQ+,AK,KQ,77", "ip_range": "TT+,AK,KJ,QJs", "bets": {"river": {"bet": "75", "raise": "a"}},
        "equity": equity, "table": {"stacks": [30, 25], "other_stacks": if equity["model"] == "mtt_icm" { vec![] } else { field(others) }}, "accuracy": 0.2, "max_iterations": 400, "threads": 1, "device": "cpu", "cache": false}))
}

/// 30, 63, 64, 65 and 200 players left, a ladder and a satellite: solved at once in little memory, with the values of the tournament
/// model on the same field.
#[test]
fn a_field_at_other_tables_is_no_burden() {
    let start = std::time::Instant::now();
    for left in [30usize, 63, 64, 65, 200] {
        for payouts in [json!([50, 30, 20, 10, 5]), json!(vec![10; left - 2])] {
            let r = two_way(left - 2, json!({"model": "icm", "payouts": payouts}));
            assert_eq!(r["icm_method"], "de_icm", "{left}");
            let t = two_way(left - 2, json!({"model": "mtt_icm", "payouts": payouts, "other_stacks": field(left - 2), "method": "de"}));
            assert!(t["icm_method"].is_null());
            for p in ["oop", "ip"] {
                let (a, b) = (r["game_value"][p].as_f64().unwrap(), t["game_value"][p].as_f64().unwrap());
                assert!((a - b).abs() < 1e-6 * r["pot_value"].as_f64().unwrap().max(1e-3), "{left} left, {p}: {a} and {b}");
            }
        }
    }
    assert!(start.elapsed().as_secs() < 90, "{:?}", start.elapsed());
    if let Some(bytes) = theta_runtime::os::peak_rss_bytes() {
        assert!(bytes < 1_500_000_000, "{bytes} bytes");
    }
}

/// Few players keep the exact tables and an answer without the field; three players in the pot and the ICM operation say the method too.
#[test]
fn the_answer_names_the_method() {
    assert!(two_way(14, json!({"model": "icm", "payouts": [50, 30, 20]}))["icm_method"].is_null());
    assert_eq!(two_way(15, json!({"model": "satellite", "seats": 3, "seat_value": 10}))["icm_method"], "de_icm");
    let target = two_way(15, json!({"model": "satellite", "seats": 3, "seat_value": 10, "milestone": {"target": 90}}));
    assert!(target["game_value"]["oop"].as_f64().is_some_and(f64::is_finite), "{target}");
    for (others, method) in [(4, Value::Null), (40, json!("de_icm"))] {
        let r = call("postflop_solve_multiway", json!({"board": "Kh7d2c5s9h", "pot": 9, "ante": 0, "players": [
            {"name": "SB", "stack": 20, "range": "KQ,77"}, {"name": "BB", "stack": 25, "range": "AK,55"}, {"name": "BTN", "stack": 30, "range": "KJ,99"}],
            "bets": {"bet": [66], "raise": [], "allin": true}, "cap": 1, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "others": field(others), "iterations": 40, "threads": 1, "device": "cpu", "bunching": "none"}));
        assert_eq!(r["icm_method"], method, "{others} others");
    }
    let stacks = |n: usize| (0..n).map(|k| 1000 + 10 * k).collect::<Vec<_>>();
    assert!(call("icm", json!({"stacks": stacks(16), "payouts": [50, 30, 20]}))["icm_method"].is_null());
    assert_eq!(call("icm", json!({"stacks": stacks(17), "payouts": [50, 30, 20]}))["icm_method"], "de_icm");
}
