//! A tournament answer does not depend on the unit its prizes are given in. Until 2026-12-24 `postflop_solve` counted a pot
//! worth under 1e-9 payout units as worth 1e-9: a big stack's pot in a satellite (prizes of 1 seat) was reported, and stopped
//! as converged, at a small part of its real distance from equilibrium.

use serde_json::{json, Value};

/// Nine left for seven seats, or 150 for 100, with prizes of `seat` each; 2-way on a river, pot 6, no ante.
fn solve(left: usize, seats: usize, stacks: [f64; 2], seat: f64) -> Value {
    let others: Vec<f64> = (0..left - 2).map(|k| 10.0 + (k * 53 % 60) as f64).collect();
    let args = json!({
        "board": "Kh7d2c5s9d", "pot": 6, "ante": 0, "stack": 20,
        "oop_range": "AA,KQ,JTs,65s,98s,T9s,A2s", "ip_range": "KK,AK,QJ,77,A5s,88,K8s",
        "equity": {"model": "mtt_icm", "method": "de", "payouts": vec![seat; seats], "other_stacks": others},
        "table": {"stacks": stacks},
        "accuracy": 0.1, "max_iterations": 2000, "threads": 1, "device": "cpu",
    });
    theta_api::call("postflop_solve", &args).unwrap_or_else(|e| panic!("{e}")).json
}

#[test]
fn a_satellite_answer_is_the_same_in_seats_and_in_money() {
    for (left, seats, stacks) in [(150, 100, [400.0, 500.0]), (150, 100, [700.0, 800.0]), (9, 7, [2000.0, 2500.0])] {
        let (one, money) = (solve(left, seats, stacks, 1.0), solve(left, seats, stacks, 1048576.0));
        let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or_else(|| panic!("{k}: {v}"));
        let what = format!("{left} left, {seats} seats, {stacks:?}: the pot is worth {:e} of a seat", f(&one, "pot_value"));
        assert!((f(&one, "pot_value") * 1048576.0 / f(&money, "pot_value") - 1.0).abs() < 1e-3, "{what}, {:e}", f(&money, "pot_value") / 1048576.0);
        for v in [&one, &money] {
            assert_eq!(v["run"]["converged"], json!(true), "{what}");
            let gain = (f(&v["gain"], "oop") + f(&v["gain"], "ip")) / 2.0;
            assert!((100.0 * gain / f(v, "pot_value") - f(v, "exploitability_pct")).abs() < 1e-6, "{what}: {v}");
        }
        assert_eq!(one["iterations"], money["iterations"], "{what}: {} and {} %", one["exploitability_pct"], money["exploitability_pct"]);
    }
}
