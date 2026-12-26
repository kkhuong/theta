use serde_json::{json, Value};
fn spot(amount: f64, pot: f64, device: &str, it: u32) -> Value {
    json!({"board": "Ks8d4c7h2s", "pot": pot, "iterations": it, "check_every": it, "target_exploitability": 0, "threads": 2, "device": device, "compress": false,
        "table_stacks": [20, 45, 60, 110, 40, 25], "blinds": {"big_blind": 1, "small_blind": 0.5, "ante": 1},
        "equity": {"model": "icm", "payouts": [40, 25, 15, 10, 6, 4], "bounty": {"type": "knockout", "amount": amount}},
        "bunching": {"default": "8max", "in_pot": ["CO", "SB", "BB"], "depth_bb": 40},
        "players": [{"name": "SB", "stack": 40, "seat": 4, "range": "AA,KK,88,AK,KQ,KJ,QJ,JT,T9s"},
            {"name": "BB", "stack": 25, "seat": 5, "range": "KQ,KT,87s,76s,A8s,QJ,JT,44"},
            {"name": "CO", "stack": 60, "seat": 2, "range": "AK,AQ,K9s,88,77,JT,T9s,A5s"}],
        "bets": {"bet": [50], "raise": [100], "allin": true}})
}
#[test]
fn ko() {
    let gpu = std::env::var("KO_GPU").is_ok();
    for it in [1u32, 2, 3, 5, 10, 20, 30, 40, 45, 50, 55, 60, 80, 100, 150, 300, 1000] {
        let run = |a: f64, d: &str| { let r = theta_api::call("postflop_solve_multiway", &spot(a, 9.0, d, it)).unwrap().json;
            let f = |k: &str| (0..3).map(|p| r["players"][p][k].as_f64().unwrap()).collect::<Vec<_>>();
            (f("ev"), f("best_response_gain"), r["run"]["device"].as_str().unwrap().to_string()) };
        let c = run(6.0, "cpu");
        let d = |x: &Vec<f64>| x.iter().zip(&c.0).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        let sum = |x: &Vec<f64>| x.iter().sum::<f64>();
        let mut line = format!("it {it}: cpu gain {:.4}", sum(&c.1));
        for k in [1e-7, -1e-7, 1e-6, -1e-6, 1e-5, -1e-5] { let n = run(6.0 * (1.0 + k), "cpu"); line += &format!(" | {k:e}: {:.5}", d(&n.0)); }
        if gpu { for _ in 0..2 { let g = run(6.0, "gpu"); line += &format!(" | {} {:.6} gain {:.4}", g.2, d(&g.0), sum(&g.1)); }
            for k in [1e-7, -1e-7, 1e-6] { let g = run(6.0 * (1.0 + k), "gpu"); line += &format!(" | gpu {k:e}: {:.5}", d(&g.0)); } }
        println!("KO {line}");
    }
}
