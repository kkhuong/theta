//! Two bugs of HRC's Monte Carlo stores (README "HRC bugs fixed"), fixed unless HRC mode is on:
//! - "Reset Strategies" on a full store (type 31) sets its exact update counter back to the
//!   value last written into its array, losing the updates made since;
//! - where folding is offered although checking is free, a locked fold is not played.
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use theta_preflop::betting::{ActionKind, HandSetup};
use theta_preflop::compat::{self, Compat};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::{CheckRules, PostflopRules, SimpleRules, TreeRules};

fn push_fold() -> McSolver {
    let setup = HandSetup::new(vec![100_000, 100_000, 100_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode());
    McSolver::new(setup, EquityModel::ChipEv { rake: None }, 3, &TreeRules::PushFold, Sampling::Pruned, Rng::new([9, 8, 7, 6])).unwrap()
}

/// Visits of the root after giving it a full store (type 31) and 5000 deals, then after a reset
/// of the strategy sums.
fn full_store_reset() -> (u64, u64) {
    let mut mc = push_fold();
    let NodeKind::Decision(root) = &mut mc.nodes[0].kind else { unreachable!() };
    let size = 1 + 2 + (2 + 1 + 2) * NUM_CLASSES;
    root.restore(31, &vec![0.0; size]).unwrap();
    mc.run(5_000);
    let NodeKind::Decision(root) = &mut mc.nodes[0].kind else { unreachable!() };
    let before = root.visits();
    root.reset(false, theta_preflop::compat::mode());
    (before, root.visits())
}

/// The raw strategy sums of the fold, over all buckets, at the big blind's decision after a
/// limp, with the fold locked at 30% (the tree's extra fold where checking is free).
fn locked_fold_sums() -> f64 {
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode());
    let rules = TreeRules::Simple(SimpleRules { sb_complete: true, ..SimpleRules::default() });
    let mut mc = McSolver::with_postflop(
        setup,
        EquityModel::ChipEv { rake: None },
        2,
        &rules,
        &PostflopRules::Off,
        CheckRules::default(),
        Box::new(theta_preflop::mc::ClassBuckets),
        Sampling::Pruned,
        Rng::new([1, 2, 3, 4]),
    )
    .unwrap();
    let node = (0..mc.nodes.len())
        .find(|&i| {
            mc.nodes[i].decision().is_some_and(|d| {
                d.children.len() >= 2
                    && mc.nodes[d.children[0]].edge[0].kind == ActionKind::Fold
                    && mc.nodes[d.children[1]].edge[0].kind == ActionKind::Check
            })
        })
        .expect("a fold offered where checking is free");
    let NodeKind::Decision(d) = &mut mc.nodes[node].kind else { unreachable!() };
    d.lock(0, &vec![0.3; NUM_CLASSES]).unwrap();
    mc.run(20_000);
    let d = mc.nodes[node].decision().unwrap();
    assert_eq!(d.store_kind(), 23);
    let (n, values) = (d.children.len(), d.values());
    let row = 2 * n + 1;
    (0..NUM_CLASSES).map(|b| values[1 + row * b + n + 1]).sum()
}

#[test]
fn monte_carlo_stores() {
    compat::set(Compat::Hrc);
    let (before, after) = full_store_reset();
    assert!(before > 0);
    assert!(after < before, "HRC goes back to the counter last written out: {after} of {before}");
    assert_eq!(locked_fold_sums(), 0.0, "HRC never plays the locked fold");

    compat::set(Compat::Fixed);
    let (before, after) = full_store_reset();
    assert_eq!(after, before);
    assert!(locked_fold_sums() > 0.0);
}
