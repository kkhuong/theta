//! Wall time of enumerated push/fold solves with and without the bunching effect
//! (results/bunching_3way_2026-12-22/).
//!
//!     cargo run --profile fast-test -p theta-preflop --example bunching_timing -- [PLAYERS] [ITERATIONS] [RUNS]
//!     cargo run --profile fast-test -p theta-preflop --example bunching_timing -- general
//!
//! Chip EV, everyone 20bb, blinds 1/0.5bb, ante 0.125bb from every player taken from the stack (so 20bb behind after
//! posting), no rake, fictitious play, push/fold tree. Runs `none` and `folded` alternately RUNS times each and
//! prints every time and the medians (seconds), with the player-0 EV of the last run of each.

use std::time::Instant;
use theta_preflop::betting::HandSetup;
use theta_preflop::bunching::Bunching;
use theta_preflop::compat::Compat;
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};

fn run(players: usize, iterations: usize, bunching: Bunching) -> (f64, f64, usize) {
    let t = Instant::now();
    // Engine units are 1/100 chip; 1bb = 100 chips.
    let setup =
        HandSetup::new(vec![200_000; players], 10_000, 5_000, 1_250).with_compat(Compat::Fixed);
    let mut s = Solver::new(
        setup,
        EquityModel::ChipEv { rake: None },
        3,
        AlgorithmKind::FictitiousPlay,
    )
    .unwrap();
    s.set_bunching(bunching).unwrap();
    s.iterate(iterations).unwrap();
    (t.elapsed().as_secs_f64(), s.ev(0).unwrap(), s.nodes.len())
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// `general`: 3-handed, 15bb each, no ante, chip EV, General rules (theta's default raise sizes), 300 iterations:
/// each player's EV and, at every two-way showdown after a third player raised or called and then folded, the
/// largest change of a class's EV (classes with a finite EV in both; big blinds = the solver's chips / 100) between `none` and `folded`.
fn general() {
    use theta_preflop::nash::{EndKind, NodeKind};
    use theta_preflop::tree::{CheckRules, GeneralRules, TreeRules};
    let solve = |bunching| {
        let setup = HandSetup::new(vec![150_000; 3], 10_000, 5_000, 0).with_compat(Compat::Fixed);
        let rules = TreeRules::General(GeneralRules::default());
        let mut s = Solver::with_rules(
            setup,
            EquityModel::ChipEv { rake: None },
            3,
            AlgorithmKind::FictitiousPlay,
            &rules,
            CheckRules::default(),
        )
        .unwrap();
        s.set_bunching(bunching).unwrap();
        s.iterate(300).unwrap();
        s
    };
    let (none, folded) = (solve(Bunching::None), solve(Bunching::Folded));
    for p in 0..3 {
        println!(
            "{{\"player\": {p}, \"ev_none_bb\": {:.4}, \"ev_folded_bb\": {:.4}, \"exploitability_folded_bb\": {:.4}}}",
            none.ev(p).unwrap() / 100.0,
            folded.ev(p).unwrap() / 100.0,
            folded.exploitability(p).unwrap() / 100.0
        );
    }
    for (i, node) in folded.nodes.iter().enumerate() {
        let NodeKind::End(end) = &node.kind else {
            continue;
        };
        if end.kind != EndKind::Showdown2 {
            continue;
        }
        // A third player who put chips in and then folded.
        let third = node
            .path
            .iter()
            .any(|a| !node.players.contains(&(a.player as usize)) && a.amount > 0);
        if !third {
            continue;
        }
        for &p in &node.players {
            let (a, b) = (
                none.hand_evs_at(i, p).unwrap(),
                folded.hand_evs_at(i, p).unwrap(),
            );
            let worst = a
                .iter()
                .zip(&b)
                .filter(|(x, y)| x.is_finite() && y.is_finite())
                .map(|(x, y)| (x - y).abs())
                .fold(0.0, f64::max);
            println!(
                "{{\"end\": \"{}\", \"player\": {p}, \"max_class_ev_change_bb\": {:.4}}}",
                node.path_string(),
                worst / 100.0
            );
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("general") {
        return general();
    }
    let args: Vec<usize> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let players = args.first().copied().unwrap_or(9);
    let iterations = args.get(1).copied().unwrap_or(300);
    let runs = args.get(2).copied().unwrap_or(3);
    let (mut none, mut folded) = (Vec::new(), Vec::new());
    let (mut ev_none, mut ev_folded, mut nodes) = (0.0, 0.0, 0);
    for i in 0..runs {
        let (t, ev, n) = run(players, iterations, Bunching::None);
        println!("{{\"run\": {i}, \"bunching\": \"none\", \"seconds\": {t:.2}}}");
        none.push(t);
        ev_none = ev;
        nodes = n;
        let (t, ev, _) = run(players, iterations, Bunching::Folded);
        println!("{{\"run\": {i}, \"bunching\": \"folded\", \"seconds\": {t:.2}}}");
        folded.push(t);
        ev_folded = ev;
    }
    let (lo_n, hi_n) = (
        none.iter().cloned().fold(f64::MAX, f64::min),
        none.iter().cloned().fold(0.0, f64::max),
    );
    let (lo_f, hi_f) = (
        folded.iter().cloned().fold(f64::MAX, f64::min),
        folded.iter().cloned().fold(0.0, f64::max),
    );
    println!(
        "{{\"players\": {players}, \"iterations\": {iterations}, \"runs\": {runs}, \"nodes\": {nodes}, \"none_median\": {:.2}, \"none_range\": [{lo_n:.2}, {hi_n:.2}], \"folded_median\": {:.2}, \"folded_range\": [{lo_f:.2}, {hi_f:.2}], \"ev0_none_bb\": {:.3}, \"ev0_folded_bb\": {:.3}}}",
        median(&mut none),
        median(&mut folded),
        ev_none / 100.0,
        ev_folded / 100.0
    );
}
