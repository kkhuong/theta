//! Hands HRC's enumerated engine cannot solve (README "HRC bugs fixed"): with a small blind as
//! big as the big blind, the small blind may check, and HRC starts every showdown after that
//! check with all his hands, while the fold beside it starts with none, so the first pass fails
//! with "children outweigh the node". Outside HRC mode the check counts as the choice it is.
//!
//! HRC has no answer for these hands, so the fixed results are checked for sense: the chips add
//! up, the solver converges, both algorithms agree, and the Monte Carlo engine, which builds the
//! same tree and solves it by sampling, finds the same equities. The mode is process-wide, so
//! the whole check runs in one test that sets it itself.

use theta_preflop::betting::{HandSetup, Rake, RakeType};
use theta_preflop::compat::{self, Compat};
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::TreeRules;

fn setup(stacks: &[i64], ante: i64) -> HandSetup {
    HandSetup::new(stacks.to_vec(), 10_000, 10_000, ante).with_compat(theta_preflop::compat::mode())
}

fn solver(stacks: &[i64], ante: i64, model: EquityModel, algorithm: AlgorithmKind) -> Result<Solver, String> {
    let mut s = Solver::new(setup(stacks, ante), model, 3, algorithm)?;
    s.iterate(1)?;
    Ok(s)
}

fn chip_ev() -> EquityModel {
    EquityModel::ChipEv { rake: None }
}

#[test]
fn equal_blinds_are_solved() {
    let hands: [(&[i64], i64); 5] = [
        (&[100_000, 100_000], 0),
        (&[190_000, 17_500, 180_000], 1_250),
        (&[120_000, 80_000, 100_000], 1_000),
        (&[2_800, 300_000, 27_500, 87_500], 0),
        (&[95_000, 22_500, 1_900, 150_000, 92_500, 110_000], 1_250),
    ];
    let raked = || EquityModel::ChipEv { rake: Some(Rake { fraction: 0.035, cap: 3_000, kind: RakeType::GgNetwork }) };
    let fp = AlgorithmKind::FictitiousPlay;

    compat::set(Compat::Hrc);
    for (stacks, ante) in &hands[1..] {
        let error = solver(stacks, *ante, chip_ev(), fp).err().expect("HRC fails on this hand");
        assert!(error.contains("children outweigh the node"), "{error}");
    }
    assert!(solver(hands[1].0, hands[1].1, raked(), fp).is_err());
    // Heads-up nobody else is there to notice, and HRC solves the hand: the fixed start
    // leads to the same equilibrium.
    let mut heads_up = solver(hands[0].0, hands[0].1, chip_ev(), fp).unwrap();
    heads_up.iterate(1_000).unwrap();
    let hrc_heads_up = [heads_up.ev(0).unwrap(), heads_up.ev(1).unwrap()];

    compat::set(Compat::Fixed);
    for (k, (stacks, ante)) in hands.into_iter().enumerate() {
        let n = stacks.len();
        let total: f64 = stacks.iter().sum::<i64>() as f64 / 100.0;
        let mut evs = Vec::new();
        for algorithm in [fp, AlgorithmKind::CfrPlus { seed: 1 }] {
            let mut s = solver(stacks, ante, chip_ev(), algorithm).unwrap();
            s.iterate(1_000).unwrap();
            let ev: Vec<f64> = (0..n).map(|p| s.ev(p).unwrap()).collect();
            // Chip EV without rake: the chips are only moved around.
            assert!((ev.iter().sum::<f64>() - total).abs() < 1e-6 * total, "{stacks:?}: {ev:?}");
            // Converged: nobody gains more than a twentieth of a big blind by deviating.
            for p in 0..n {
                let gain = s.exploitability(p).unwrap();
                assert!(gain.abs() < 0.5, "{stacks:?} {algorithm:?}: player {p} gains {gain} chips");
            }
            evs.push(ev);
        }
        for p in 0..n {
            assert!((evs[0][p] - evs[1][p]).abs() < 0.5, "{stacks:?}: player {p}: {evs:?}");
        }
        if k == 0 {
            for p in 0..2 {
                assert!((evs[0][p] - hrc_heads_up[p]).abs() < 0.05, "{:?} vs HRC {hrc_heads_up:?}", evs[0]);
            }
        }
        if k < 3 {
            // The Monte Carlo engine on the same tree.
            let rules = TreeRules::PushFold;
            let mut mc = McSolver::new(setup(stacks, ante), chip_ev(), 3, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
            assert_eq!(mc.nodes.len(), Solver::new(setup(stacks, ante), chip_ev(), 3, fp).unwrap().nodes.len());
            mc.run(600_000);
            let sampled = mc.ev();
            for p in 0..n {
                assert!((sampled[p] - evs[0][p]).abs() < 3.0, "{stacks:?}: player {p}: exact {:?}, sampled {sampled:?}", evs[0]);
            }
        }
    }
    // With rake the chips add up to less, but the hand is solved.
    let mut s = solver(hands[1].0, hands[1].1, raked(), fp).unwrap();
    s.iterate(200).unwrap();
    let total: f64 = hands[1].0.iter().sum::<i64>() as f64 / 100.0;
    let sum: f64 = (0..3).map(|p| s.ev(p).unwrap()).sum();
    assert!(sum < total && sum > total * 0.99, "{sum} of {total}");
}
