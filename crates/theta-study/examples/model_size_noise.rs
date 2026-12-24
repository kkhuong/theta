//! Where a player model says how often a player bets but not how big, the fit scales up the sizes the solve happened to give
//! his hands (theta-study `models::postflop::fit`). How much of that is solver noise, by how often the solve had him bet?
//! Each spot is solved twice, by two algorithms that share nothing but the game: DCFR to a usual accuracy (as a report in f32)
//! and DCFR+ further (compact_avg's); at every decision with two sizes or more both are fitted
//! to the same target, and the distance of the two size mixes is printed beside the solved share (total variation: 0 the
//! same mix, 1 no size in common). Then the hero's EV against each fit, and against a fit that puts every bet of a decision
//! under THIN on one size (the smallest: the option not built in).
//!
//!   cargo run --release -p theta-study --example model_size_noise -- CASES.json OUT.tsv [ID ...]
//!     (results/report_model_fit_2026-12-24: cases.json; chip EV cases with one size a street; LOOSE=0.3 TIGHT=0.1 % of the pot,
//!     TOLD=0.6, THIN=0.05)

use serde_json::Value;
use std::io::Write;
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::model_lock::ModelNode;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;
use theta_study::models::postflop::{fit, size_guess};

fn env(name: &str, default: f64) -> f64 {
    std::env::var(name).ok().and_then(|x| x.parse().ok()).unwrap_or(default)
}

fn game(c: &Value, plus: bool) -> Game {
    let s = &c["spot"];
    let mut cfg = TreeConfig {
        board: parse_board(c["flop"].as_str().unwrap()).unwrap(),
        pot: s["pot"].as_f64().unwrap(),
        eff_stack: s["stack"].as_f64().unwrap(),
        cap: s["cap"].as_u64().unwrap() as u32 as _,
        ..Default::default()
    };
    cfg.sizes.iter_mut().flatten().for_each(|x| *x = StreetSizes { bet: vec![75.0], raise: vec![], reraise: vec![], donk: None, allin: true });
    let r = |k: &str| Range::parse(s[k].as_str().unwrap()).unwrap();
    let mut g = Game::with_options(cfg, [&r("oop_range"), &r("ip_range")], BuildOptions { compressed: false, isomorphic: true }).unwrap();
    if plus {
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: false });
    }
    g
}

/// Solves to `pct` % of the pot; what it reached.
fn solve(g: &mut Game, pct: f64, most: usize) -> f64 {
    let pot = g.cfg.pot;
    for i in 1..=most {
        g.iterate();
        if i % 10 == 0 {
            let e = g.exploitability_fast().0 / pot * 100.0;
            if e <= pct {
                return e;
            }
        }
    }
    g.exploitability_fast().0 / pot * 100.0
}

/// A decision: line, board cards, solved share, reach, size mix, and the share of the fitted bets on hands that bet less than
/// 1, 5 and 10 % of the time in the solve (their sizes are the least sure).
type Seen = (String, usize, f64, f64, Vec<f64>, [f64; 3]);

/// The fit of a decision nobody has bet at to `told`; `thin`: under it every bet goes on the first size.
fn fitted(n: &ModelNode, avg: &[f32], reach: &[f32], told: f64, thin: f64) -> Option<(Vec<f32>, Option<(f64, Vec<f64>)>)> {
    // As `kind_of`: no bet yet on this street.
    if n.line.iter().any(|x| x.2 == n.board_len && x.1.starts_with('b')) {
        return None;
    }
    let groups: Vec<u8> = n.tokens.iter().map(|t| if t == "f" { 2 } else if t == "c" { 1 } else { 0 }).collect();
    let first = groups.iter().position(|&g| g == 0)?;
    let rows = fit(avg, reach, reach.len(), &groups, Some(told), None, None);
    let guess = size_guess(avg, &rows, reach, 1.0, &groups, told).map(|g| (g.solved, g.sizes.iter().map(|x| x.1).collect::<Vec<f64>>()));
    let rows = if guess.as_ref().is_some_and(|g| g.0 < thin) { fit(avg, reach, reach.len(), &groups, Some(told), None, Some(first)) } else { rows };
    Some((rows, guess))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&args[0]).unwrap()).unwrap();
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&args[1]).unwrap();
    let (loose, tight, told, thin) = (env("LOOSE", 0.3), env("TIGHT", 0.1), env("TOLD", 0.6), env("THIN", 0.05));
    for c in cases.iter().filter(|c| args[2..].iter().any(|a| c["id"] == a.as_str())) {
        let id = c["id"].as_str().unwrap();
        let p = usize::from(c["player"] != "oop");
        // The two solves.
        let mut seen: Vec<Vec<Seen>> = vec![];
        let mut evs = vec![];
        for (pct, plus) in [(loose, false), (tight, true)] {
            let mut g = game(c, plus);
            let e = solve(&mut g, pct, 4000);
            let range: f64 = g.t.weights[p].iter().map(|&x| x as f64).sum();
            let look = |n: &ModelNode, avg: &[f32], reach: &[f32]| -> (Option<Vec<f32>>, Option<Seen>) {
                let guess = fitted(n, avg, reach, told, 0.0).and_then(|x| x.1);
                let r = reach.iter().map(|&x| x as f64).sum::<f64>() / range;
                let rare = [0.01, 0.05, 0.1].map(|under| {
                    let nh = reach.len();
                    let own = |h: usize| (0..n.tokens.len()).filter(|&i| n.tokens[i].starts_with('b')).map(|i| avg[i * nh + h] as f64).sum::<f64>();
                    // As the fit scales up: 1 - (1 - own) x (1 - told) / (1 - now).
                    let now = guess.as_ref().map_or(0.0, |g| g.0);
                    let bets = |h: usize| reach[h] as f64 * (1.0 - (1.0 - own(h)) * (1.0 - told) / (1.0 - now));
                    (0..nh).filter(|&h| own(h) < under).map(bets).sum::<f64>() / (0..nh).map(bets).sum::<f64>().max(1e-12)
                });
                (None, guess.map(|(now, mix)| (n.path.to_string(), n.board_len, now, r, mix, rare)))
            };
            seen.push(g.lock_player_with(p, &|_| false, &look).unwrap().notes.into_iter().flatten().collect());
            // The hero's EV against the model fitted to this solve, without and with one size at thin decisions.
            for under in [0.0, thin] {
                let mut m = game(c, plus);
                solve(&mut m, pct, 4000);
                m.lock_player_with(p, &|_| false, &|n, avg, reach| (fitted(n, avg, reach, told, under).map(|x| x.0), ())).unwrap();
                m.restart_cold_hero(1 - p).unwrap();
                let left = solve(&mut m, 0.1, 3000);
                evs.push((m.ev_fast()[1 - p] / m.cfg.pot * 100.0, left));
            }
            eprintln!("{id}: solved to {e:.3} %");
        }
        let far: std::collections::HashMap<&str, &Seen> = seen[1].iter().map(|s| (s.0.as_str(), s)).collect();
        for (path, cards, now, reach, mix, rare) in &seen[0] {
            // A decision one of the two solves bets more often than told is not scaled up there.
            let Some(f) = far.get(path.as_str()) else { continue };
            let tv = mix.iter().zip(&f.4).map(|(a, b)| (a - b).abs()).sum::<f64>() / 2.0;
            writeln!(out, "{id}\t{path}\t{cards}\t{now:.6}\t{:.6}\t{reach:.5}\t{tv:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}", f.2, mix.last().unwrap(), f.4.last().unwrap(), rare[0], rare[1], rare[2]).unwrap();
        }
        println!("{id}\t{}", evs.iter().map(|(ev, left)| format!("{ev:.2} ({left:.2})")).collect::<Vec<_>>().join("\t"));
    }
}
