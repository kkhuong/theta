//! Geometric sizing hints that are not a positive pot fraction (README "HRC bugs fixed"): HRC
//! gives the minimum raise (below -50% through `Math.max(1.0, NaN)`), or the all-in at exactly
//! -50%; the port refuses the tree settings with an error unless HRC mode is on.
//!
//! Both modes in one test: the mode is the hand's (`HandSetup::compat`), not the process's.

use theta_preflop::betting::{HandSetup, Position};
use theta_preflop::compat::Compat;
use theta_preflop::mc::{ClassBuckets, McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::custom::sizing_geometric_hint;
use theta_preflop::tree::{take_error, BasicPostflop, CheckRules, PostflopRules, SimpleRules, TreeRules};

/// A tree with limps to the flop and the given geometric hints (in percent) after it.
fn build(geo: f64, compat: Compat) -> Result<McSolver, String> {
    let setup = HandSetup::new(vec![60_000, 60_000], 10_000, 5_000, 0).with_compat(compat);
    let rules = TreeRules::Simple(SimpleRules { sb_complete: true, ..SimpleRules::default() });
    let postflop = PostflopRules::Basic(BasicPostflop { geo: [vec![geo], vec![geo]], ..BasicPostflop::default() });
    take_error();
    let mc = McSolver::with_postflop(
        setup,
        EquityModel::ChipEv { rake: None },
        2,
        &rules,
        &postflop,
        CheckRules::default(),
        Box::new(ClassBuckets),
        Sampling::Pruned,
        Rng::new([1, 2, 3, 4]),
    )?;
    take_error().map_or(Ok(mc), Err)
}

#[test]
fn geometric_hints_must_be_positive() {
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(Compat::Hrc);
    let pos = Position::new(&setup);
    let min_raise = pos.clamp_raise(0);

    // HRC mode.
    take_error();
    // Below -50% (and not a number) the minimum raise, between -50% and 0 too; exactly -50%
    // the all-in (0 bets of infinite size lose against one bet of the whole stack).
    for hint in [-2.0, -0.7, f64::NAN, -0.25, 0.0] {
        assert_eq!(sizing_geometric_hint(&pos, hint), Some(min_raise), "{hint}");
    }
    assert_eq!(sizing_geometric_hint(&pos, -0.5), Some(pos.max_raise));
    assert_eq!(take_error(), None);
    assert!(build(-60.0, Compat::Hrc).is_ok());
    let valid = sizing_geometric_hint(&pos, 0.66);

    // Fixed.
    let setup = setup.clone().with_compat(Compat::Fixed);
    let pos = Position::new(&setup);
    for hint in [-0.5, -2.0, 0.0, f64::NAN, f64::INFINITY] {
        take_error();
        sizing_geometric_hint(&pos, hint);
        let error = take_error().unwrap_or_else(|| panic!("{hint} accepted"));
        assert!(error.contains("positive pot fraction"), "{error}");
    }
    assert_eq!(sizing_geometric_hint(&pos, 0.66), valid);
    assert_eq!(take_error(), None);
    let error = build(-60.0, Compat::Fixed).err().expect("the tree settings are refused");
    assert!(error.contains("not -60%"), "{error}");
    assert!(build(66.0, Compat::Fixed).is_ok());
}
