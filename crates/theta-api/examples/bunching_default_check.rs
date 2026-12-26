//! What the default bunching method costs and changes, spot by spot (results/bunching_default_2026-12-24): each spot solved
//! to one target without bunching and with `marginal` (the folds of theta's 8-max charts: GTO Wizard ChipEV, BB ante 1bb),
//! through the API as the app and the MCP solve it.
//!
//!   cargo run --release -p theta-api --example bunching_default_check -- OUT.json [name filter]
//!
//! Per spot and method: iterations, seconds in all and per iteration, the first solve on a flop apart (it counts the folded
//! players' cards once per flop), peak tables and weights, exploitability, both EVs, how far their sum is from the pot, the
//! EQR of both ranges, WHY's seconds at the root. CHECK_DEVICE=gpu_only solves on the GPU (default cpu).

use serde_json::{json, Value};
use std::time::Instant;

const BTN20: &str = "22+,A2s+,K2s+,Q5s+,J7s+,T7s+,97s+,86s+,76s,65s,54s,A3o+,K8o+,Q9o+,J9o+,T9o";
const BB20: &str = "66-22,A9s-A2s,K9s-K2s,QTs-Q2s,J9s-J4s,T9s-T6s,96s+,85s+,75s+,64s+,53s+,43s,A9o-A2o,KJo-K5o,Q8o+,J8o+,T8o+,97o+,87o";
const CO40: &str = "22+,A2s+,K6s+,Q8s+,J8s+,T8s+,98s,87s,76s,A8o+,KTo+,QTo+,JTo";
const BB40: &str = "99-22,AJs-A2s,KJs-K4s,QJs-Q6s,JTs-J7s,T7s+,96s+,86s+,75s+,64s+,53s+,AJo-A5o,KJo-K9o,QTo+,JTo";
const U8: &str = "55+,A5s+,A3s,KTs+,QTs+,JTs,T9s,ATo+,KQo";
const BB3B: &str = "TT+,AQs+,A5s-A4s,KQs,KJs,QJs,JTs,AQo+,KQo";
const BTNC3: &str = "TT-55,AQs-A8s,KTs+,QTs+,J9s+,T9s,98s,87s,AQo,KQo";

struct Spot {
    name: &'static str,
    board: &'static str,
    /// Pot and stack in big blinds.
    pot: f64,
    stack: f64,
    oop: &'static str,
    ip: &'static str,
    folds: Value,
    accuracy: f64,
    extra: Value,
}

fn spots() -> Vec<Spot> {
    let f = |pot: [&str; 2], depth: f64, players: u64| json!({"default": "8max", "in_pot": pot, "depth_bb": depth, "players": players});
    let s = |name, board, pot, stack, oop, ip, folds, accuracy| Spot { name, board, pot, stack, oop, ip, folds, accuracy, extra: json!({}) };
    let btn = ["BTN", "BB"];
    let mut v = vec![
        s("river, 6 folded, 20bb", "Kh7d2c5s9h", 12.0, 14.0, BB20, BTN20, f(btn, 20.0, 8), 0.1),
        s("river, 6 folded, deep", "Kh7d2c5s9h", 12.0, 90.0, BB40, CO40, f(["CO", "BB"], 100.0, 8), 0.1),
        s("river, 1 folded", "Ts8s3d2c2h", 12.0, 30.0, BB20, BTN20, f(btn, 40.0, 3), 0.1),
        s("river, 3-bet pot", "Qh7c4d3s8h", 40.0, 40.0, BB3B, BTNC3, f(btn, 60.0, 8), 0.1),
        s("turn, 6 folded, 20bb", "Kh7d2c5s", 5.5, 17.5, BB20, BTN20, f(btn, 20.0, 8), 0.2),
        s("turn, 6 folded, deep", "Jh8h4c2d", 12.0, 90.0, BB40, CO40, f(["CO", "BB"], 100.0, 8), 0.2),
        s("turn, 3 folded, short", "Ah9d6s3s", 5.5, 8.0, BB20, BTN20, f(btn, 10.0, 5), 0.2),
        s("turn, monotone, U8 open", "Th7h2hKc", 5.5, 37.5, BB40, U8, f(["U8", "BB"], 40.0, 8), 0.2),
        s("flop, 6 folded, 20bb", "Kh7d2c", 5.5, 17.5, BB20, BTN20, f(btn, 20.0, 8), 0.3),
        s("flop, 3-bet pot", "Qs7s4d", 20.0, 40.0, BB3B, BTNC3, f(btn, 50.0, 8), 0.3),
        s("flop, paired, U8 open", "9s9d4h", 5.5, 37.5, BB40, U8, f(["U8", "BB"], 40.0, 8), 0.3),
        s("flop, monotone, 3 folded", "Jh8h3h", 5.5, 17.5, BB20, BTN20, f(btn, 20.0, 5), 0.3),
    ];
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [17.5, 17.5], "other_stacks": [30.0, 12.0]}});
    v.push(Spot { extra: icm.clone(), ..s("turn, ICM", "Kh7d2c5s", 5.5, 17.5, BB20, BTN20, f(btn, 20.0, 8), 0.2) });
    v.push(Spot { extra: icm, ..s("river, ICM", "Kh7d2c5s9h", 12.0, 14.0, BB20, BTN20, f(btn, 20.0, 8), 0.1) });
    v
}

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}\n{args}")).json
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn main() {
    let out = std::env::args().nth(1).expect("OUT.json");
    let only = std::env::args().nth(2).unwrap_or_default();
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    let device = std::env::var("CHECK_DEVICE").unwrap_or("cpu".into());
    let mut rows = vec![];
    println!("| Spot | Iterations none / marginal | s per iteration | Counting once per flop, s | Exploitability % | OOP EV % pot | EV sum - pot, % pot | OOP EQR | WHY s |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for s in spots().into_iter().filter(|s| s.name.contains(&only)) {
        let run = |bunching: Value| {
            let mut a = json!({"board": s.board, "pot": s.pot * 100.0, "stack": s.stack * 100.0, "oop_range": s.oop, "ip_range": s.ip,
                "bets": {"flop": {"bet": "33", "raise": "a"}, "turn": {"bet": "66", "raise": "a"}, "river": {"bet": "75", "raise": "a"}}, "cap": 3,
                "accuracy": s.accuracy, "max_iterations": 3000, "device": device, "cache": false, "handle": "check", "bunching": bunching});
            for (k, v) in s.extra.as_object().unwrap() {
                a[k.as_str()] = v.clone();
            }
            if let Some(t) = a.get_mut("table") {
                for k in ["stacks", "other_stacks"] {
                    t[k].as_array_mut().unwrap().iter_mut().for_each(|x| *x = json!(n(x) * 100.0));
                }
            }
            let r = call("postflop_solve", a);
            let node = call("postflop_node", json!({"handle": "check", "line": "r:0"}));
            let t = Instant::now();
            let _ = call("postflop_why", json!({"handle": "check", "line": "r:0"}));
            let why = t.elapsed().as_secs_f64();
            call("postflop_close", json!({"handle": "check"}));
            (r, node, why)
        };
        let (off, noff, woff) = run(json!("none"));
        let (on, non, won) = run(s.folds.clone());
        // The pot in the solve's units (chips, or prizes under ICM, whose EVs do not sum to anything fixed).
        let icm = !s.extra.as_object().unwrap().is_empty();
        let pot = n(&off["pot_value"]);
        let ev = |r: &Value, p: &str| n(&r["game_value"][p]);
        let sum = |r: &Value| if icm { Value::Null } else { json!((ev(r, "oop") + ev(r, "ip") - pot) / pot * 100.0) };
        let row = |r: &Value, node: &Value, why: f64| {
            json!({"iterations": r["run"]["iterations"], "seconds": n(&r["run"]["iterate_ms"]) / 1000.0, "elapsed_seconds": n(&r["run"]["elapsed_ms"]) / 1000.0, "exploitability_pct": r["exploitability_pct"],
                "ev_oop_pct_pot": ev(r, "oop") / pot * 100.0, "ev_ip_pct_pot": ev(r, "ip") / pot * 100.0, "ev_sum_minus_pot_pct": sum(r), "eqr": {"oop": node["players"]["oop"]["values"]["eqr"], "ip": node["players"]["ip"]["values"]["eqr"]},
                "why_seconds": why, "device": r["run"]["device"], "gpu_kernel": r["run"]["gpu_kernel"], "gpu_kernel_note": r["run"]["gpu_kernel_note"], "memory_mb": r["tree"]["memory_mb"], "bunching": r["run"]["bunching"], "estimate": r["run"]["estimate"]["bunching"]})
        };
        let (a, b) = (row(&off, &noff, woff), row(&on, &non, won));
        let per = |x: &Value| n(&x["seconds"]) / n(&x["iterations"]);
        println!(
            "| {} | {} / {} | {:.4} / {:.4} ({:.2}x) | {:.2} | {:.3} / {:.3} | {:.3} / {:.3} | {:+.4} | {:.3} / {:.3} | {:.2} / {:.2} |",
            s.name, a["iterations"], b["iterations"], per(&a), per(&b), per(&b) / per(&a), n(&b["estimate"]["build_seconds"]), n(&a["exploitability_pct"]), n(&b["exploitability_pct"]),
            n(&a["ev_oop_pct_pot"]), n(&b["ev_oop_pct_pot"]), n(&b["ev_sum_minus_pot_pct"]), n(&a["eqr"]["oop"]), n(&b["eqr"]["oop"]), woff, won
        );
        rows.push(json!({"spot": s.name, "board": s.board, "pot_bb": s.pot, "stack_bb": s.stack, "oop": s.oop, "ip": s.ip, "folds": s.folds, "accuracy": s.accuracy, "extra": s.extra, "none": a, "marginal": b}));
        std::fs::write(&out, serde_json::to_string_pretty(&json!({"ante": "no ante postflop; the charts' trees: BB ante 1bb", "rows": rows})).unwrap()).unwrap();
    }
}
