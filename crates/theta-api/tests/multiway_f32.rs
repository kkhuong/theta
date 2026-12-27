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
        "board": board, "pot": 10, "ante": 0,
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

/// The algorithm matrix on the multiway benchmark spots (results/multiway_2026-12-14): env SPOTS (file stems, comma
/// separated), ITERS, ALGS (default dcfr,cfr+,pcfr+), ROUNDS (default 1,0.01), THREADS (default 3). One TSV line per
/// check: spot, algorithm, rounding, storage, iteration, seconds, largest gain % of the pot (ICM: a MATRIX$ line, the
/// largest gain in $ of the prize pool).
#[test]
#[ignore = "a measurement"]
fn measure_algorithm_matrix() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../results/multiway_2026-12-14");
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let iters: u32 = env("ITERS", "400").parse().unwrap();
    let threads: u32 = env("THREADS", "3").parse().unwrap();
    for stem in env("SPOTS", "river_srp3").split(',') {
        let base: Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{stem}.json")).unwrap()).unwrap();
        for alg in env("ALGS", "dcfr,cfr+,pcfr+").split(',') {
            for round in env("ROUNDS", "1,0.01").split(',') {
                for compress in [false, true] {
                    let mut a = base.clone();
                    for k in ["note", "save", "load", "locks"] {
                        a.as_object_mut().unwrap().remove(k);
                    }
                    a["algorithm"] = json!(alg);
                    a["round_to"] = json!(round.parse::<f64>().unwrap());
                    a["compress"] = json!(compress);
                    a["iterations"] = json!(iters);
                    a["check_every"] = json!((iters / 10).max(1));
                    a["target_exploitability"] = json!(0.0);
                    a["threads"] = json!(threads);
                    let r = theta_api::postflop::multiway::solve(a).unwrap();
                    for e in r["convergence"].as_array().unwrap() {
                        println!(
                            "MATRIX\t{stem}\t{alg}\t{round}\t{}\t{}\t{:.3}\t{:.5}",
                            if compress { "16bit" } else { "f32" },
                            e["iteration"],
                            e["seconds"].as_f64().unwrap(),
                            // Under ICM the log has the gain in $ only (`max_gain`): printed as such, with a $ mark.
                            e["max_gain_pct_pot"].as_f64().unwrap_or(f64::NAN)
                        );
                        if e["max_gain_pct_pot"].is_null() {
                            println!("MATRIX$\t{stem}\t{alg}\t{round}\t{}\t{}\t{:.3}\t{:.6}", if compress { "16bit" } else { "f32" }, e["iteration"], e["seconds"].as_f64().unwrap(), e["max_gain"].as_f64().unwrap_or(f64::NAN));
                        }
                    }
                }
            }
        }
    }
}
