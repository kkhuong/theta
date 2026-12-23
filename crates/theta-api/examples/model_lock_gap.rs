//! How far below the exact best response the hero's EV is after a player model locks every decision
//! of the villain (`postflop_play_as_model`, the reports' `villain_model`). With every villain decision
//! fixed the hero's best response is one walk (`best_response` in the results: the fast best-response
//! walk, which respects locks), so `best_response[hero] - game_value[hero]` is exactly what the hero
//! leaves on the table, in % of the pot. GTOpen 1.62 found its own reports 4-8 % of the pot too low.
//!
//! `cargo run --release -p theta-api --example model_lock_gap` (results/model_lock_br_2026-12-22).

use serde_json::{json, Value};
use std::time::Instant;

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn main() {
    let threads = std::env::var("THREADS").ok().and_then(|x| x.parse().ok()).unwrap_or(0u64);
    // Every kind of decision has a number, so the model locks every villain decision.
    let model = json!({"name": "loose passive", "postflop": {"any": {
        "stab": 0.55, "cbet": 0.55, "lead": 0.3, "raise_vs_bet": 0.06, "fold_to_bet": 0.25,
        "reraise": 0.0, "fold_to_raise": 0.3, "bet_size_pct": 75, "raise_size_pct": 100}}});
    let oop = "AA-22,AK-A8,KQ-K9,QJ,JT,T9,98,A5s-A2s,K8s-K6s,76s,65s";
    let ip = "AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s,A5s-A2s,Q9s,J9s,T8s";
    let spots = [
        ("river", json!({"board": "Ks9d5c2h2d", "pot": 20, "stack": 40, "bets": {"river": {"bet": "50,100", "raise": "100"}}, "cap": 2})),
        ("turn", json!({"board": "Ks9d5c2h", "pot": 20, "stack": 40, "bets": {"turn": {"bet": "50", "raise": "100"}, "river": {"bet": "75", "raise": "100"}}, "cap": 2})),
        ("flop", json!({"board": "Kh7d2c", "pot": 20, "stack": 60, "bets": {"flop": {"bet": "33", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}}, "cap": 1})),
    ];
    let accuracy = std::env::var("ACC").ok().and_then(|x| x.parse().ok()).unwrap_or(0.5f64);
    println!("spot | hero | locked / free | lock ms | iterated: its, ms, gap % pot | long: its, ms, gap % pot | exact: ms, gap % pot, EV - long EV % pot");
    for (name, spec) in spots {
        for (villain, hero) in [("ip", "oop"), ("oop", "ip")] {
            let solve = |handle: &str| {
                let mut s = spec.clone();
                s["handle"] = json!(handle);
                s["oop_range"] = json!(oop);
                s["ip_range"] = json!(ip);
                s["accuracy"] = json!(accuracy);
                s["max_iterations"] = json!(3000);
                s["threads"] = json!(threads);
                call("postflop_solve", s);
            };
            let gap = |r: &Value| {
                let res = &r["results"];
                let pot = res["pot_value"].as_f64().unwrap();
                let (ev, br) = (res["game_value"][hero].as_f64().unwrap(), res["best_response"][hero].as_f64().unwrap());
                let vgap = res["best_response"][villain].as_f64().unwrap() - res["game_value"][villain].as_f64().unwrap();
                assert!(vgap.abs() <= 1e-6 * pot.max(1.0) * 100.0, "the villain is not fully locked: gains {vgap}");
                (ev, (br - ev) / pot * 100.0, pot)
            };
            // The old way: lock only, then solve again from the equilibrium (what play_as_model did before).
            let h1 = format!("gap-{name}-{villain}-iter");
            solve(&h1);
            let t = Instant::now();
            let m = call("postflop_play_as_model", json!({"handle": h1, "model": model, "player": villain, "max_iterations": 0}));
            let lock_ms = t.elapsed().as_millis();
            let t = Instant::now();
            let it = call("postflop_resolve", json!({"handle": h1, "accuracy": accuracy, "max_iterations": 3000}));
            let it_ms = t.elapsed().as_millis();
            let (_, it_gap, _) = gap(&it);
            // The reference: solved on to 0.001 % of the pot.
            let t = Instant::now();
            let long = call("postflop_resolve", json!({"handle": h1, "accuracy": 0.001, "max_iterations": 20000}));
            let long_ms = t.elapsed().as_millis() + it_ms;
            let (long_ev, long_gap, pot) = gap(&long);
            call("postflop_close", json!({"handle": h1}));
            // play_as_model now (exact best response where the model fixes every decision).
            let h2 = format!("gap-{name}-{villain}-now");
            solve(&h2);
            let t = Instant::now();
            let r = call("postflop_play_as_model", json!({"handle": h2, "model": model, "player": villain, "accuracy": accuracy, "max_iterations": 3000}));
            let ms = t.elapsed().as_millis();
            let (ev, now_gap, _) = gap(&r);
            println!(
                "{name} | {hero} | {} / {} | {lock_ms} | {}, {it_ms}, {it_gap:.4} | {}, {long_ms}, {long_gap:.5} | {ms} (exact {}), {now_gap:.5}, {:.5}",
                m["model"]["decisions"], m["model"]["free"], it["run"]["iterations"], it["run"]["iterations"].as_u64().unwrap_or(0) + long["run"]["iterations"].as_u64().unwrap_or(0),
                r["run"]["exact_best_response"], (ev - long_ev) / pot * 100.0
            );
            call("postflop_close", json!({"handle": h2}));
        }
    }
}
