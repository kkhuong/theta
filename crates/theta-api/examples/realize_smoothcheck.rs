//! Measures the flop-sample noise of a realization table and what smoothing does to it, on the
//! referee spot (8-max 20bb ChipEV, CO opens to 2bb, BB calls; Octopi's or GTOW's ranges from
//! results/referee_bb_vs_co_20bb/ranges.json; pot 5.5bb, 17.875bb behind).
//!
//! `realize_smoothcheck <ranges.json> <octopi|gtow> <per-flop.json> [flops]`: solves the spot on each of
//! the first `flops` (default 44) of the 44 weighted flops (or reads them from `per-flop.json` when it
//! exists), then reports the realization of both players on all of them ("truth"), and the
//! root-mean-square error of n-flop draws (raw and smoothed) against the truth.
//! Env: BETS (theta_preflop::realize::Bets as JSON), TARGET (% pot), MAXIT. (Was theta-realize's
//! `smoothcheck`.)
use theta_preflop::hands::{class_name, NUM_CLASSES};
use theta_api::realize_solve_flop;
use theta_preflop::realize::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ranges: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let who = &args[2];
    let out = &args[3];
    let nflops: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(44);
    let parse = |key: &str| -> Vec<f64> {
        let text = ranges[who.as_str()][key].as_str().unwrap();
        theta_preflop::range::parse_range(text, theta_preflop::compat::mode()).unwrap().iter().map(|&x| x as f64).collect()
    };
    let (co, bb) = (parse("co"), parse("bb"));
    let spot = Spot {
        node: 0,
        path: "CO vs BB".into(),
        players: vec![5, 7],
        order: vec![1, 0],
        pot: 5.5,
        behind: vec![17.875, 17.875],
        reach: vec![co.clone(), bb.clone()],
        frequency: 1.0,
    };
    let mut settings = Settings { target_pct: 0.5, max_iterations: 300, ..Default::default() };
    if let Ok(b) = std::env::var("BETS") {
        settings.bets = serde_json::from_str(&b).unwrap();
    }
    if let Ok(t) = std::env::var("TARGET") {
        settings.target_pct = t.parse().unwrap();
    }
    if let Ok(t) = std::env::var("MAXIT") {
        settings.max_iterations = t.parse().unwrap();
    }
    let all = flops(44);
    let skip: usize = std::env::var("SKIP").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let set: Vec<(String, f64)> = all.iter().skip(skip).take(nflops).cloned().collect();
    let solves: Vec<FlopSolve> = if std::path::Path::new(out).exists() {
        serde_json::from_str(&std::fs::read_to_string(out).unwrap()).unwrap()
    } else {
        let t = std::time::Instant::now();
        let mut v = Vec::new();
        let at_once = std::env::var("AT_ONCE").ok().and_then(|s| s.parse().ok()).unwrap_or(FLOPS_AT_ONCE);
        for chunk in set.chunks(at_once) {
            let s = solve_flops(&spot, chunk, &settings, &realize_solve_flop).unwrap();
            for f in &s {
                eprintln!("{} expl {:.3}% pot, {} its ({:.0}s)", f.flop, f.exploitability / spot.pot * 100.0, f.iterations, t.elapsed().as_secs_f64());
            }
            v.extend(s);
        }
        std::fs::write(out, serde_json::to_string(&v).unwrap()).unwrap();
        v
    };
    let weights: Vec<f64> = solves.iter().map(|f| all.iter().find(|a| a.0 == f.flop).unwrap().1).collect();
    let truth = aggregate(&spot, &solves, &weights, 0.0);
    println!(
        "{} ranges, {} flops: R CO {:.3} (cd {:.3} pf {:.3}), R BB {:.3} (cd {:.3} pf {:.3}), expl {:.2}% pot",
        who,
        solves.len(),
        truth.postflop[0] / truth.checkdown[0],
        truth.checkdown[0],
        truth.postflop[0],
        truth.postflop[1] / truth.checkdown[1],
        truth.checkdown[1],
        truth.postflop[1],
        truth.exploitability_pct
    );
    // BB call EV against folding: pot share x pot - 1bb (posted blind already in).
    let eq_bb = equity_vs(&co, theta_preflop::compat::mode());
    let mut losers = Vec::new();
    for c in 0..NUM_CLASSES {
        let share = eq_bb[c] + truth.delta[1][c];
        let ev = share * spot.pot - 1.0;
        if bb[c] > 0.05 && ev < 0.0 {
            losers.push(format!("{} {:.0}% {:+.2}bb (R {:.2})", class_name(c), bb[c] * 100.0, ev, share / eq_bb[c]));
        }
    }
    println!("BB calls that lose (true equity + table): {}", losers.join(", "));
    // Hands (share of all 1326) whose call beats folding, and Octopi's calls (+ the same for any range given).
    let share: Vec<f64> = (0..NUM_CLASSES).map(|c| theta_preflop::hands::class_weight(c) as f64 / 1326.0).collect();
    let profitable: f64 = (0..NUM_CLASSES).filter(|&c| (eq_bb[c] + truth.delta[1][c]) * spot.pot > 1.0).map(|c| share[c]).sum();
    let called: f64 = (0..NUM_CLASSES).map(|c| bb[c] * share[c]).sum();
    println!("BB: calling beats folding for {:.1}% of hands; the range calls {:.1}%", profitable * 100.0, called * 100.0);
    let names = ["AA", "AKo", "KQo", "A5s", "T9s", "76s", "54s", "K5o", "Q8o", "J7o", "T6s", "72o"];
    let cells: Vec<String> = names
        .iter()
        .map(|n| {
            let c = theta_preflop::hands::class_index(n).unwrap();
            format!("{n} {:.2}", (eq_bb[c] + truth.delta[1][c]) / eq_bb[c])
        })
        .collect();
    println!("BB R by class: {}", cells.join(", "));
    if std::env::var("NOBOOT").is_ok() || solves.len() < 44 {
        return;
    }
    // Bootstrap n-flop draws.
    let total: f64 = weights.iter().sum();
    let mut seed: u64 = 12345;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let share: Vec<f64> = (0..NUM_CLASSES).map(|c| theta_preflop::hands::class_weight(c) as f64 / 1326.0).collect();
    let rms = |a: &[f64], b: &[f64], own: &[f64]| -> f64 {
        let (mut s, mut w) = (0.0, 0.0);
        for c in 0..NUM_CLASSES {
            let wc = share[c] * (own[c] + 0.25);
            s += wc * (a[c] - b[c]).powi(2);
            w += wc;
        }
        (s / w).sqrt()
    };
    // Strengths 0..1 shrink by a fixed share; "EB x" uses the per-class flop noise times x.
    let strengths = [0.0, 0.5, 0.75, 1.0, -0.5, -1.0, -1.5];
    for p in 0..2 {
        let (own, opp) = (&spot.reach[p], &spot.reach[1 - p]);
        let fit_truth = smooth(&truth.delta[p], &[], own, opp, 1.0, theta_preflop::compat::mode());
        println!("player {} ({}): fit of the truth itself, rms {:.4}", p, if p == 0 { "CO" } else { "BB" }, rms(&fit_truth, &truth.delta[p], own));
    }
    for n in [8usize, 16, 25] {
        let mut err = vec![vec![0.0; strengths.len()]; 2];
        let draws = 60;
        for _ in 0..draws {
            let mut w = vec![0.0; solves.len()];
            for _ in 0..n {
                let mut x = next() * total;
                let mut i = 0;
                while x >= weights[i] && i + 1 < weights.len() {
                    x -= weights[i];
                    i += 1;
                }
                w[i] += 1.0;
            }
            let est = aggregate(&spot, &solves, &w, 0.0);
            for p in 0..2 {
                let (own, opp) = (&spot.reach[p], &spot.reach[1 - p]);
                for (k, &s) in strengths.iter().enumerate() {
                    let sm = if s >= 0.0 { smooth(&est.delta[p], &[], own, opp, s, theta_preflop::compat::mode()) } else { smooth(&est.delta[p], &est.noise[p], own, opp, -s, theta_preflop::compat::mode()) };
                    err[p][k] += rms(&sm, &truth.delta[p], own).powi(2) / draws as f64;
                }
            }
        }
        for p in 0..2 {
            let cells: Vec<String> = strengths.iter().zip(&err[p]).map(|(s, e)| if *s >= 0.0 { format!("s={s}: {:.4}", e.sqrt()) } else { format!("EBx{}: {:.4}", -s, e.sqrt()) }).collect();
            println!("{n} flops, player {}: rms error vs 44 flops {}", if p == 0 { "CO" } else { "BB" }, cells.join("  "));
        }
    }
}
