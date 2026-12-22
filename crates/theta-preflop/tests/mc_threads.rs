//! `McSolver::run_parallel` hands out deals in batches from a shared counter. On one thread it
//! must deal exactly what `run` deals with the same generator (the run is repeatable); on several
//! it must deal exactly the number of hands asked for.

use theta_preflop::betting::HandSetup;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::TreeRules;

fn push_fold(rng: Rng) -> McSolver {
    let setup = HandSetup::new(vec![100_000, 80_000, 120_000], 10_000, 5_000, 1_000).with_compat(theta_preflop::compat::mode());
    McSolver::new(setup, EquityModel::ChipEv { rake: None }, 3, &TreeRules::PushFold, Sampling::Pruned, rng).unwrap()
}

fn bits(mc: &McSolver) -> Vec<u64> {
    let mut out: Vec<u64> = mc.ev_sum().iter().map(|v| v.to_bits()).collect();
    for node in &mc.nodes {
        if let Some(decision) = node.decision() {
            for bucket in 0..NUM_CLASSES {
                out.extend(decision.average(bucket).iter().map(|v| v.to_bits()));
            }
        }
    }
    out
}

#[test]
fn one_thread_is_the_sequential_run() {
    let seed = 42;
    // Not a multiple of the batch, so the last batch is a partial one.
    let deals = 25_000 + 333;
    let mut parallel = push_fold(Rng::new([1, 2, 3, 4]));
    parallel.run_parallel(deals, 1, seed);
    let mut sequential = push_fold(Rng::for_worker(seed, 0));
    sequential.run(deals);
    assert_eq!(parallel.iterations, deals);
    assert_eq!(bits(&parallel), bits(&sequential));
    // And again: the same bits.
    let mut again = push_fold(Rng::new([1, 2, 3, 4]));
    again.run_parallel(deals, 1, seed);
    assert_eq!(bits(&parallel), bits(&again));
    // Any deal batch (the tuning knob mc.deal_batch): one thread deals the same sequence.
    for batch in [1u64, 64, 4096, 100_000] {
        let mut tuned = push_fold(Rng::new([1, 2, 3, 4]));
        theta_preflop::tuning::with_override("mc.deal_batch", serde_json::json!(batch), || tuned.run_parallel(deals, 1, seed));
        assert_eq!(bits(&tuned), bits(&sequential), "deal batch {batch}");
    }
}

#[test]
fn several_threads_deal_every_hand_once() {
    for (deals, threads, batch) in [(0, 4, 1024u64), (10, 4, 1024), (1_024, 3, 1024), (50_000 + 7, 4, 1024), (3_000, 64, 1024), (50_000 + 7, 4, 256), (50_000 + 7, 3, 4096)] {
        let mut mc = push_fold(Rng::new([1, 2, 3, 4]));
        theta_preflop::tuning::with_override("mc.deal_batch", serde_json::json!(batch), || mc.run_parallel(deals, threads, 7));
        assert_eq!(mc.iterations, deals);
        // Chip EV is zero-sum: every dealt hand adds the same total (the stacks) to the EV sums.
        let mut one = push_fold(Rng::new([1, 2, 3, 4]));
        one.run(1);
        let per_deal: f64 = one.ev_sum().iter().sum();
        let total: f64 = mc.ev_sum().iter().sum();
        let stacks = per_deal * deals as f64;
        assert!((total - stacks).abs() <= 1e-6 * stacks.max(1.0), "{deals} deals on {threads} threads: {total} vs {stacks}");
    }
}
