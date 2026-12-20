//! 16-bit storage rounds its strategy sums stochastically by default (2026-12-20,
//! results/sr16_default_2026-12-20/README.md), and stays reproducible: the dither is a hash of each
//! row's numbers and the entry's index (no RNG, no seed), so the same solve gives the same bits.
//! One test in its own binary: the rounding mode is process-wide.

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

fn solve(iters: u32) -> (u64, Vec<u32>) {
    let sizes = StreetSizes { bet: vec![33.0, 75.0], raise: vec![], reraise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board("Kh7d2c5s").unwrap(),
        pot: 100.0,
        eff_stack: 200.0,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        ..Default::default()
    };
    let (o, i) = (Range::parse("99-22,A9s-A2s,KTs-K8s,QJs,JTs,T9s,98s,87s,76s").unwrap(), Range::parse("TT+,AJs+,KQs,AQo+").unwrap());
    let mut g = Game::with_options(cfg, [&o, &i], BuildOptions { compressed: true, isomorphic: true }).unwrap();
    while g.iteration < iters {
        g.iterate();
    }
    let e = g.exploitability_fast().0;
    let root: Vec<u32> = g.strategy_at("r:0").unwrap().1.iter().map(|x| x.to_bits()).collect();
    (e.to_bits(), root)
}

#[test]
fn sixteen_bit_default_is_stochastic_strategy_and_reproducible() {
    // The default (nothing set, THETA_STOCHASTIC_ROUNDING unset in the test run): twice, the same bits.
    let a = solve(60);
    let b = solve(60);
    assert_eq!(a, b, "two 16-bit solves with the default rounding differ");
    // Off (round to nearest) is a different answer: the default is not round-to-nearest.
    theta_postflop::tree::set_stochastic_rounding_strategy_only(false);
    let c = solve(60);
    assert_ne!(a, c, "the default 16-bit rounding gave round-to-nearest's bits");
    // Back on: the default's bits again.
    theta_postflop::tree::set_stochastic_rounding_strategy_only(true);
    assert_eq!(solve(60), a);
}
