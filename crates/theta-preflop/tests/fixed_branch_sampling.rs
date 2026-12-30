//! HRC bug fixed: sampling below a node in the per-player mode (a player who acts below has
//! a range that is not all hands) walks each deal with the pruned walk of a side branch, so
//! the player's first decision, the node itself for the player who acts there, is skipped
//! half the time: 3000 deals below a decision add about 1500 updates to it. Outside HRC mode
//! the player's decisions on the sampled line are always updated, as a walk over the whole
//! tree does it.
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use theta_preflop::betting::{ActionKind, HandSetup};
use theta_preflop::compat::{self, Compat};
use theta_preflop::mc::{ClassBuckets, McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::{BasicPostflop, CheckRules, PostflopRules, SimpleRules, Sizings, TreeRules};

fn solver(sampling: Sampling) -> McSolver {
    let setup = HandSetup::new(vec![200_000, 200_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode());
    let sizes = vec![Some(Sizings::parse("2.5bb").unwrap()), None, None, None];
    let rules = TreeRules::Simple(SimpleRules { sizes, sb_complete: true, flats: vec![1, 1, 0, 0, 0], ..SimpleRules::default() });
    let mut mc = McSolver::with_postflop(
        setup,
        EquityModel::ChipEv { rake: None },
        2,
        &rules,
        &PostflopRules::Basic(BasicPostflop::default()),
        CheckRules::default(),
        Box::new(ClassBuckets),
        sampling,
        Rng::new([3, 1, 4, 1]),
    )
    .unwrap();
    mc.run(20_000);
    mc
}

/// The big blind's decision after the small blind raises (HRC samples per player only below
/// a decision before the flop).
fn facing_raise(mc: &McSolver) -> usize {
    (0..mc.nodes.len())
        .find(|&i| {
            let path = &mc.nodes[i].path;
            mc.nodes[i].decision().is_some() && path.len() == 1 && path[0].kind == ActionKind::Raise && path[0].amount < 200_000
        })
        .expect("the big blind facing a raise")
}

/// Updates the node gets from `deals` deals sampled below it.
fn updates(mc: &mut McSolver, node: usize, deals: u64) -> u64 {
    let branch = mc.branch(node).unwrap();
    assert!(branch.per_player(), "both players have ranges here");
    let before = mc.nodes[node].decision().unwrap().visits();
    mc.run_branch(&branch, deals).unwrap();
    mc.nodes[node].decision().unwrap().visits() - before
}

#[test]
fn every_deal_below_a_node_updates_it() {
    compat::set(Compat::Hrc);
    let mut mc = solver(Sampling::Pruned);
    let node = facing_raise(&mc);
    let hrc = updates(&mut mc, node, 3000);
    assert!((1300..1700).contains(&hrc), "HRC: about half the deals update the node, got {hrc}");

    compat::set(Compat::Fixed);
    let mut mc = solver(Sampling::Pruned);
    assert_eq!(updates(&mut mc, node, 3000), 3000);
    // Also on several threads.
    let branch = mc.branch(node).unwrap();
    let before = mc.nodes[node].decision().unwrap().visits();
    mc.run_branch_parallel(&branch, 4000, 4, 77).unwrap();
    assert_eq!(mc.nodes[node].decision().unwrap().visits() - before, 4000);

    // Without pruning nothing changes: both modes walk the same way with the same numbers.
    let strategies = |mode| {
        compat::set(mode);
        let mut mc = solver(Sampling::Explore);
        let n = updates(&mut mc, node, 2000);
        let d = mc.nodes[node].decision().unwrap();
        (n, (0..d.buckets()).map(|b| d.average(b)).collect::<Vec<_>>())
    };
    let (a, b) = (strategies(Compat::Hrc), strategies(Compat::Fixed));
    assert_eq!(a.0, 2000);
    assert_eq!(a, b);
    compat::set(Compat::Fixed);
}
