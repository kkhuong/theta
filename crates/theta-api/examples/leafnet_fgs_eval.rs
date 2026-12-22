//! How far the flop values theta uses under FGS are from flop solves with FGS payoffs
//! (results/leafnet_fgs_2026-12-20). For each case (an 8-max tournament spot, BB ante 1bb posted
//! first from the stack), the Monte Carlo preflop solver is run under FGS with the chip leaf net
//! (two rounds), and the most frequent heads-up ends that see a flop with chips behind are taken
//! with the ranges that reach them. Each end is solved on FLOPS flops three times:
//!
//! - **FGS-exact**: terminals paid the FGS value of the stacks after the hand
//!   (`realize::end_curve`, the solve's own valuation: the next hands simulated, then ICM);
//! - **ICM-exact**: terminals paid the ICM value of the stacks after the hand (the same end,
//!   valued by plain ICM with the same payouts: what the ICM net is trained on);
//! - **chip**: a chip solve, its pot shares applied as theta applies them under a tournament model
//!   today (realization without `tournament`, and the chip leaf net): share x the end's first
//!   player's prize-money swing.
//!
//! Every value is a class's postflop minus check-down value as a share of what the pot is worth to
//! that player (its swing: winning the pot over losing it). Compared with FGS-exact: chip-exact
//! (mapped), chip net (mapped), ICM net (fed the end's ICM features), ICM-exact, check-down (0).
//!
//!   cargo run --release -p theta-api --example leafnet_fgs_eval -- OUT.jsonl [FLOPS] [ENDS_PER_CASE] [CASES]
//!
//! OUT.jsonl keeps each solved end (resumable: ends already in it are not solved again). Env:
//! FGS_DEPTH (2), DEALS (preflop deals per round, 20,000,000), CURVE_POINTS (33), LEAFNET_TARGET /
//! LEAFNET_MAXIT (the solves, realization's defaults 2 % / 60).

use std::io::{BufRead, Write};
use std::sync::Arc;
use theta_api::realize_solve_flop;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::{EquityModel, Valuation};
use theta_preflop::realize::leafnet::{icm_features, shipped, shipped_icm};
use theta_preflop::realize::{aggregate, end_curve, end_curve_with, flops, solve_flops_with, EndCurve, Settings, Spot};
use theta_preflop::tree::TreeRules;

struct Case {
    name: &'static str,
    stacks: [f64; 8],
    payouts: Vec<f64>,
}

fn norm(v: &[f64]) -> Vec<f64> {
    let s: f64 = v.iter().sum();
    v.iter().map(|x| x / s).collect()
}

fn cases() -> Vec<Case> {
    // Seats: 0 = UTG ... 5 = BTN, 6 = SB, 7 = BB.
    let ft = norm(&[1.0, 0.68, 0.5, 0.38, 0.3, 0.24, 0.2, 0.17]);
    let bubble = norm(&[1.0, 0.68, 0.5, 0.38, 0.3, 0.24, 0.2]);
    let sat = vec![0.2; 5];
    vec![
        Case { name: "ft_eq30", stacks: [30.0; 8], payouts: ft.clone() },
        Case { name: "ft_mixed", stacks: [55.0, 40.0, 30.0, 25.0, 20.0, 35.0, 18.0, 27.0], payouts: ft.clone() },
        Case { name: "bubble_eq30", stacks: [30.0; 8], payouts: bubble.clone() },
        Case { name: "bubble_mixed", stacks: [50.0, 35.0, 22.0, 28.0, 40.0, 18.0, 25.0, 32.0], payouts: bubble.clone() },
        Case { name: "bubble_eq20", stacks: [20.0; 8], payouts: bubble.clone() },
        Case { name: "ft_eq40", stacks: [40.0; 8], payouts: ft.clone() },
        Case { name: "sat5_eq30", stacks: [30.0; 8], payouts: sat },
        Case { name: "ft_covered", stacks: [15.0, 45.0, 30.0, 60.0, 25.0, 20.0, 35.0, 22.0], payouts: ft },
    ]
}

fn envf(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn setup_of(case: &Case) -> HandSetup {
    let bb = 10_000i64;
    let mut s = HandSetup::new(case.stacks.iter().map(|&x| (x * bb as f64).round() as i64).collect(), bb, bb / 2, bb);
    s.ante_type = AnteType::BigBlindAnteFirst;
    s
}

fn fgs_model(case: &Case, depth: usize) -> EquityModel {
    EquityModel::Fgs { payouts: case.payouts.clone(), bounty: None, depth, depth_3way: 1, next_level: None }
}

/// Runs the preflop solver with the chip leaf net for two rounds and returns it.
fn preflop(case: &Case, depth: usize, deals: u64) -> McSolver {
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get());
    let t = std::time::Instant::now();
    let mut solver =
        McSolver::new(setup_of(case), fgs_model(case, depth), 3, &TreeRules::General(Default::default()), Sampling::Pruned, Rng::new([1, 2, 3, 4]))
            .expect("solver");
    eprintln!("{}: tree built in {:.1}s ({} nodes)", case.name, t.elapsed().as_secs_f64(), solver.nodes.len());
    let settings = Settings { leafnet: true, ..Default::default() };
    for round in 1..=2 {
        solver.run_parallel(deals, threads, 7 + round as u64);
        let (table, _, _) = theta_preflop::realize::compute(&solver, &settings, round, None, &Default::default(), &realize_solve_flop, &mut |_| {}).expect("leaf net tables");
        solver.set_realization(Some(Arc::new(table)));
        let compat = solver.setup.compat;
        for node in &mut solver.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                d.reset(false, compat);
            }
        }
    }
    solver.run_parallel(deals, threads, 99);
    eprintln!("{}: preflop done in {:.1}s", case.name, t.elapsed().as_secs_f64());
    solver
}

/// A spot's per-class deltas and board weights from exact solves with `payoff` (None: chips).
fn solve(spot: &Spot, settings: &Settings, payoff: Option<Arc<EndCurve>>) -> (Vec<Vec<f64>>, Vec<Vec<f64>>, f64, f64) {
    let flop_set = flops(settings.flops);
    let weights: Vec<f64> = flop_set.iter().map(|f| f.1).collect();
    let t = std::time::Instant::now();
    let solves = solve_flops_with(spot, &flop_set, settings, &realize_solve_flop, payoff).expect("flop solves");
    let solved = aggregate(spot, &solves, &weights, t.elapsed().as_secs_f64());
    // Board weights per players entry (aggregate's order: spot.players).
    let mut w = vec![vec![0.0; NUM_CLASSES]; 2];
    for (f, &fw) in solves.iter().zip(&weights) {
        for p in 0..2 {
            for c in 0..NUM_CLASSES {
                w[spot.order[p]][c] += fw * f.weight[p][c];
            }
        }
    }
    (solved.delta, w, solved.exploitability_pct, solved.seconds)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_path = args.first().expect("OUT.jsonl").clone();
    let n_flops: usize = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(6);
    let per_case: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(3);
    let only: Option<Vec<String>> = args.get(3).map(|s| s.split(',').map(str::to_string).collect());
    let depth = envf("FGS_DEPTH", 2.0) as usize;
    let deals = envf("DEALS", 20_000_000.0) as u64;
    let points = envf("CURVE_POINTS", theta_preflop::realize::CURVE_POINTS as f64) as usize;
    let mut settings = Settings { flops: n_flops, ..Default::default() };
    settings.target_pct = envf("LEAFNET_TARGET", settings.target_pct);
    settings.max_iterations = envf("LEAFNET_MAXIT", settings.max_iterations as f64) as u32;
    let mut done: std::collections::BTreeSet<(String, String)> = Default::default();
    if let Ok(f) = std::fs::File::open(&out_path) {
        for l in std::io::BufReader::new(f).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) {
                done.insert((v["case"].as_str().unwrap_or("").into(), v["path"].as_str().unwrap_or("").into()));
            }
        }
    }
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&out_path).expect("output");
    let chip_net = shipped().expect("chip net");
    let icm_net = shipped_icm().expect("ICM net");
    for case in cases() {
        if only.as_ref().is_some_and(|o| !o.iter().any(|n| n == case.name)) {
            continue;
        }
        let solver = preflop(&case, depth, deals);
        let compat = solver.setup.compat;
        let icm_valuation = Valuation::new(EquityModel::Icm { payouts: case.payouts.clone(), bounty: None }, &solver.setup).expect("ICM");
        let mut spots: Vec<Spot> = theta_preflop::realize::spots(&solver).expect("spots").into_iter().filter(|s| s.players.len() == 2).collect();
        spots.sort_by(|a, b| b.frequency.total_cmp(&a.frequency));
        for spot in spots.iter().take(per_case) {
            if done.contains(&(case.name.to_string(), spot.path.clone())) {
                continue;
            }
            let t = std::time::Instant::now();
            let fgs = end_curve(&solver, spot, points).expect("FGS curve").expect("a curve");
            let curve_seconds = t.elapsed().as_secs_f64();
            let icm = end_curve_with(&solver.setup, &icm_valuation, &solver.nodes[spot.node].path, spot, points).expect("ICM curve").expect("a curve");
            let (d_fgs, w, e_fgs, t_fgs) = solve(spot, &settings, Some(Arc::new(fgs.clone())));
            let (d_icm, _, e_icm, t_icm) = solve(spot, &settings, Some(Arc::new(icm.clone())));
            let (d_chip, _, e_chip, t_chip) = solve(spot, &settings, None);
            // Swings per players entry (curves are in postflop order).
            let sw = fgs.swing(spot.pot);
            let swing = |i: usize| sw[spot.order.iter().position(|&k| k == i).unwrap()];
            let s0 = swing(0);
            let mapped = |d: &Vec<Vec<f64>>| -> Vec<Vec<f64>> { (0..2).map(|i| d[i].iter().map(|x| x * s0 / swing(i)).collect()).collect() };
            let chip_net_d = mapped(&chip_net.predict(spot, compat).delta);
            // The ICM features of the end: stacks behind (postflop order), the others, the payouts.
            let mut pos = theta_preflop::betting::Position::new(&solver.setup);
            for &a in &solver.nodes[spot.node].path {
                pos = pos.replay(a).unwrap();
            }
            let st = &pos.state;
            let seat = |k: usize| spot.players[spot.order[k]];
            let behind = [st.stacks[seat(0)] as f64, st.stacks[seat(1)] as f64];
            let others: Vec<f64> = (0..8).filter(|p| !spot.players.contains(p)).map(|p| st.stacks[p] as f64).filter(|&s| s > 0.0).collect();
            let feats = icm_features(st.pot() as f64, behind, &others, &case.payouts);
            let icm_net_d = icm_net.predict_icm(spot, feats, compat).delta;
            let line = serde_json::json!({
                "case": case.name, "path": spot.path, "players": spot.players, "order": spot.order, "pot": spot.pot,
                "behind": spot.behind, "spr": spot.spr(), "frequency": spot.frequency, "reach": spot.reach,
                "swing_fgs": sw, "swing_icm": icm.swing(spot.pot), "curve_fgs": fgs, "curve_icm": icm, "icm_features": feats,
                "weight": w, "fgs": d_fgs, "icm": d_icm, "chip_mapped": mapped(&d_chip), "chip": d_chip,
                "chip_net_mapped": chip_net_d, "icm_net": icm_net_d,
                "exploitability_pct": [e_fgs, e_icm, e_chip], "seconds": [curve_seconds, t_fgs, t_icm, t_chip],
                "settings": {"flops": n_flops, "target_pct": settings.target_pct, "max_iterations": settings.max_iterations, "fgs_depth": depth,
                             "deals": deals, "curve_points": points, "stacks_bb": case.stacks, "payouts": case.payouts,
                             "ante": "BB ante 1bb posted first, from the stack", "blinds": "0.5/1", "max_active": 3, "tree": "general (default sizes)"},
            });
            writeln!(out, "{line}").expect("write");
            out.flush().ok();
            eprintln!(
                "{} {} pot {:.2} spr {:.2} freq {:.4}: curve {:.1}s, solves {:.0}/{:.0}/{:.0}s",
                case.name,
                spot.path,
                spot.pot,
                spot.spr(),
                spot.frequency,
                curve_seconds,
                t_fgs,
                t_icm,
                t_chip
            );
        }
    }
}
