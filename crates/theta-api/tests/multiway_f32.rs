//! f32 against 16-bit storage in a 3-player river solve (equal iterations), by algorithm and bet rounding.
//!
//! Finding (2026-12-22, audit multiway-realize): with bets rounded to 0.01 chip (`round_to` 0.01) DCFR, linear and
//! vanilla CFR stall in f32 at 1.4-1.9 % of the pot (one player's gain stays put), and 16-bit storage
//! at ~1.0 %; CFR+ (0.05 %) and PCFR+ (0.03 %) converge in f32, ahead of 16-bit (1.2 %, 0.2 %); bets rounded
//! to 1 chip: DCFR converges in f32 (0.09 %), ahead of 16-bit (0.47 %). The storage is not at fault: the same
//! update runs on both; algorithms that keep negative regrets can cycle in 3-player games (no convergence
//! guarantee beyond two players), and the 16-bit rounding perturbs the cycle.

use serde_json::{json, Value};

fn spot(board: &str, compress: bool, iterations: u32) -> Value {
    let alg = std::env::var("ALG").unwrap_or("dcfr".into());
    let round: f64 = std::env::var("ROUND").ok().and_then(|x| x.parse().ok()).unwrap_or(1.0);
    json!({
        "algorithm": alg, "round_to": round,
        "board": board, "pot": 10,
        "players": [
            {"name": "A", "stack": 30, "range": "88-22,A9s-A2s,K9s+,Q9s+,J8s+,T8s+,97s+,86s+,76s,65s,54s,ATo-A8o,KTo+,QTo+,JTo"},
            {"name": "B", "stack": 30, "range": "77+,A8s+,A5s,A4s,KTs+,QTs+,JTs,T9s,ATo+,KJo+"},
            {"name": "C", "stack": 30, "range": "TT-55,AQs-ATs,KJs+,QJs,JTs,T9s,98s,AQo,AJo"},
        ],
        "bets": {"bet": [33, 75], "raise": [60], "allin": true}, "cap": 3,
        "equity": {"model": "chip_ev"},
        "compress": compress, "iterations": iterations, "check_every": iterations / 8, "target_exploitability": 0.0,
    })
}

fn gains(r: &Value) -> Vec<(u64, f64)> {
    r["convergence"].as_array().map(|l| l.iter().map(|e| (e["iteration"].as_u64().unwrap(), e["max_gain_pct_pot"].as_f64().unwrap_or(f64::NAN))).collect()).unwrap_or_default()
}

#[test]
#[ignore = "a measurement"]
fn measure_f32_vs_16bit() {
    let board = std::env::var("BOARD").unwrap_or("Ks 7d 2c 9h 4s".into());
    let it: u32 = std::env::var("ITERS").ok().and_then(|x| x.parse().ok()).unwrap_or(1600);
    for compress in [true, false] {
        let r = theta_api::postflop::multiway::solve(spot(&board, compress, it)).unwrap();
        println!("MEASURE compress {compress}: {:?}", gains(&r));
    }
}
