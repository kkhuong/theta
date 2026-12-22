//! Several runouts per showdown (`McSolver::set_runouts`, `theta_preflop::mc::runouts`), outside HRC
//! mode: the same game in expectation with less noise. Heads-up push/fold, where the exact answer
//! is known (the enumerated solver), at a fixed number of deals.

use theta_preflop::betting::HandSetup;
use theta_preflop::compat::{set, Compat};
use theta_preflop::hands::{class_weight, NUM_CLASSES};
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::TreeRules;

fn setup() -> HandSetup {
    HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode())
}

fn mc(runouts: u32, seed: u64, deals: u64) -> McSolver {
    let mut mc = McSolver::new(setup(), EquityModel::ChipEv { rake: None }, 2, &TreeRules::PushFold, Sampling::Pruned, Rng::for_worker(seed, 0))
        .unwrap();
    mc.set_runouts(runouts);
    mc.run(deals);
    mc
}

/// Mean over classes (by combos) and both decisions of |sampled - exact| shove/call frequency.
fn error(mc: &McSolver, exact: &Solver) -> f64 {
    let mut total = 0.0;
    // Both decisions (the small blind's shove, the big blind's call), matched by their paths.
    for node in mc.nodes.iter().filter(|n| n.decision().is_some()) {
        let other = exact.nodes.iter().find(|e| e.path_string() == node.path_string()).expect("the same tree");
        let (e, s) = (other.decision().unwrap(), node.decision().unwrap());
        for c in 0..NUM_CLASSES {
            let w = class_weight(c) as f64 / 1326.0;
            total += w * (e.strategy[1][c] - s.average(c)[1]).abs() / 2.0;
        }
    }
    total
}

#[test]
fn runouts_are_repeatable_and_closer_to_the_exact_answer() {
    set(Compat::Fixed);
    let mut exact = Solver::new(setup(), EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
    exact.iterate(400).unwrap();
    // Same seed, same deals: the same result, also with the extra boards.
    let bits = |m: &McSolver| m.ev_sum().iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&mc(8, 3, 20_000)), bits(&mc(8, 3, 20_000)));
    // One thread of run_parallel is run(), extra boards included.
    let mut parallel =
        McSolver::new(setup(), EquityModel::ChipEv { rake: None }, 2, &TreeRules::PushFold, Sampling::Pruned, Rng::new([9, 9, 9, 9]))
            .unwrap();
    parallel.set_runouts(8);
    parallel.run_parallel(20_000, 1, 3);
    assert_eq!(bits(&parallel), bits(&mc(8, 3, 20_000)));
    // Errors over a few seeds at 100k deals: several runouts clearly closer.
    let deals = 100_000;
    let one: f64 = (1..=4).map(|s| error(&mc(1, s, deals), &exact)).sum::<f64>() / 4.0;
    let eight: f64 = (1..=4).map(|s| error(&mc(8, s, deals), &exact)).sum::<f64>() / 4.0;
    eprintln!("mean error at {deals} deals: 1 runout {one:.4}, 8 runouts {eight:.4}");
    assert!(eight < 0.8 * one, "1 runout {one}, 8 runouts {eight}");
    // Unbiased: the EV of the small blind agrees with the exact one.
    let m = mc(8, 5, 400_000);
    assert!((m.ev()[0] - exact.ev(0).unwrap()).abs() < 3.0, "{:?} vs {:?}", m.ev(), exact.ev(0));
}
