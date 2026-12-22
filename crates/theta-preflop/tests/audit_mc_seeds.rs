//! Preflop audit 2026-12-22: a second `run_parallel` with the same seed must not deal the hands of the first again.

use theta_preflop::betting::HandSetup;
use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::TreeRules;

/// Heads-up push/fold with every decision locked to one action (the small blind jams, the big blind calls): each
/// deal then draws the same random numbers whatever was learnt, and its EV depends on the cards alone.
fn all_in() -> McSolver {
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode());
    let mut mc = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 2, &TreeRules::PushFold, Sampling::Plain, Rng::new([1, 2, 3, 4])).unwrap();
    for node in &mut mc.nodes {
        if let NodeKind::Decision(d) = &mut node.kind {
            let last = d.children.len() - 1;
            let buckets = d.buckets();
            for a in 0..d.children.len() {
                d.lock(a, &vec![if a == last { 1.0 } else { 0.0 }; buckets]).unwrap();
            }
        }
    }
    mc
}

#[test]
fn a_second_parallel_run_deals_new_hands() {
    for threads in [1, 2] {
        let mut mc = all_in();
        mc.run_parallel(20_000, threads, 9);
        let first = mc.ev_sum()[0];
        mc.run_parallel(20_000, threads, 9);
        let second = mc.ev_sum()[0] - first;
        // The same deals again would give the same sum to the last bits; new deals differ by about
        // sqrt(20000) * 10bb.
        assert!((second - first).abs() > 1_000.0, "{threads} threads: the second run summed {second}, the first {first}");
    }
}

/// A hand read back from its file (no deal count, no generator state) and sampled on with the same seed deals new
/// hands too: the deals its first decision has seen are mixed into the seed (until 2026-12-22 it dealt the hands the
/// file was solved with again, the default seed being the same for every call).
#[test]
fn a_hand_read_back_deals_new_hands() {
    for threads in [1, 2] {
        let mut mc = all_in();
        mc.run_parallel(20_000, threads, 9);
        let first = mc.ev_sum()[0];
        theta_preflop::mc::live::read_back(&mut mc).unwrap();
        assert_eq!(mc.ev_sum()[0], 0.0);
        mc.run_parallel(20_000, threads, 9);
        let second = mc.ev_sum()[0];
        assert!((second - first).abs() > 1_000.0, "{threads} threads: the run after reading back summed {second}, the first {first}");
    }
}
