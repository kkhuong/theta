//! A new branch and its parent decision (README "HRC bugs fixed"): HRC's "Add or Replace
//! Action" starts the decision over (regrets, strategy sums and locks dropped); the port keeps
//! what the other actions learned and every lock, unless HRC mode is on.
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use theta_preflop::betting::{ActionKind, HandSetup};
use theta_preflop::compat::{self, Compat};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::{CheckRules, PostflopRules, TreeRules};

fn solver(deals: u64, lock_push: Option<f64>) -> McSolver {
    let setup = HandSetup::new(vec![100_000, 100_000, 100_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode());
    let mut mc = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 3, &TreeRules::PushFold, Sampling::Pruned, Rng::new([5, 6, 7, 8]))
        .unwrap();
    if let Some(f) = lock_push {
        let NodeKind::Decision(root) = &mut mc.nodes[0].kind else { unreachable!() };
        root.lock(1, &vec![f; NUM_CLASSES]).unwrap();
    }
    mc.run(deals);
    mc
}

/// Adds a raise to 2.5 big blinds (or, with `all_in`, rebuilds the push) at the root.
fn add_raise(mc: &mut McSolver, all_in: bool) {
    let amount = if all_in { 100_000 } else { 25_000 };
    mc.replace_branch(0, ActionKind::Raise, amount, 3, &TreeRules::PushFold, &PostflopRules::Off, CheckRules::app(false))
        .unwrap();
}

#[test]
fn a_new_branch_keeps_the_rest_of_its_parent() {
    // HRC: the root starts over, its lock is gone.
    compat::set(Compat::Hrc);
    let mut mc = solver(20_000, Some(0.3));
    add_raise(&mut mc, false);
    let root = mc.nodes[0].decision().unwrap();
    assert_eq!(root.children.len(), 3);
    assert_eq!(root.visits(), 0);
    assert!((0..3).all(|a| root.locked(a).is_none()));
    mc.run(1_000);

    compat::set(Compat::Fixed);
    // Learned values: fold and push keep their strategy sums, the new raise has none yet,
    // and the counter goes on.
    let mut mc = solver(20_000, None);
    let before: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|c| mc.nodes[0].decision().unwrap().average(c)).collect();
    let visits = mc.nodes[0].decision().unwrap().visits();
    assert!(visits > 0);
    add_raise(&mut mc, false);
    let root = mc.nodes[0].decision().unwrap();
    assert_eq!(root.visits(), visits);
    for (c, old) in before.iter().enumerate() {
        let now = root.average(c);
        assert_eq!(now.len(), 3);
        assert!((now[0] - old[0]).abs() < 1e-12 && now[1] == 0.0 && (now[2] - old[1]).abs() < 1e-12, "{c}: {old:?} {now:?}");
    }
    mc.run(5_000);
    // The new action is learned from there on: some hands start raising.
    let root = mc.nodes[0].decision().unwrap();
    assert!((0..NUM_CLASSES).any(|c| root.average(c)[1] > 0.0));

    // Locks: the push stays locked at 30% when a raise is added, and when the push itself is
    // rebuilt; the rebuilt push starts its own sums from zero.
    let mut mc = solver(20_000, Some(0.3));
    add_raise(&mut mc, false);
    let root = mc.nodes[0].decision().unwrap();
    assert!(root.locked(0).is_none() && root.locked(1).is_none());
    assert_eq!(root.locked(2).unwrap(), &vec![0.3; NUM_CLASSES][..]);
    let mut mc = solver(20_000, None);
    let folded: Vec<bool> = (0..NUM_CLASSES).map(|c| mc.nodes[0].decision().unwrap().average(c)[0] > 0.0).collect();
    add_raise(&mut mc, true);
    let root = mc.nodes[0].decision().unwrap();
    assert_eq!(root.children.len(), 2);
    for c in (0..NUM_CLASSES).filter(|&c| folded[c]) {
        let now = root.average(c);
        assert!(now[0] == 1.0 && now[1] == 0.0, "{c}: {now:?}");
    }
    mc.run(1_000);
}
