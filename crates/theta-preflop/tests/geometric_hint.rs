//! Geometric sizing hints that are not a positive pot fraction (docs/reference/hrc-differences.md, "HRC bugs fixed"): HRC
//! gives the minimum raise (below -50% through `Math.max(1.0, NaN)`), or the all-in at exactly
//! -50%; the port refuses the tree settings with an error.

use theta_runtime::error::Error;
use theta_preflop::betting::{HandSetup, Position};
use theta_preflop::mc::{ClassBuckets, McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::custom::sizing_geometric_hint;
use theta_preflop::tree::{take_error, BasicPostflop, CheckRules, PostflopRules, SimpleRules, TreeRules};

/// A tree with limps to the flop and the given geometric hints (in percent) after it.
fn build(geo: f64) -> Result<McSolver, Error> {
    let setup = HandSetup::new(vec![60_000, 60_000], 10_000, 5_000, 0);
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
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
    let pos = Position::new(&setup);
    for hint in [-0.5, -2.0, 0.0, f64::NAN, f64::INFINITY] {
        take_error();
        sizing_geometric_hint(&pos, hint);
        let error = take_error().unwrap_or_else(|| panic!("{hint} accepted"));
        assert!(error.to_string().contains("positive pot fraction"), "{error}");
    }
    // A positive one gives HRC's size.
    assert_eq!(sizing_geometric_hint(&pos, 0.66), Some(21_545));
    assert_eq!(take_error(), None);
    let error = build(-60.0).err().expect("the tree settings are refused");
    assert!(error.to_string().contains("not -60%"), "{error}");
    assert!(build(66.0).is_ok());
}
