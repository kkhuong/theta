//! Preflop audit 2026-12-22: the dead small blind (`skip_sb`: the seat that would post the small blind busted last
//! hand; seats `[.., BU, BB]`) end to end: posting, who acts, ICM after busts (dead and moving button), FGS, Monte Carlo.

use theta_preflop::betting::{all_in_state, end_states_of, AnteType, HandSetup, Position};
use theta_preflop::equity;
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::{EquityModel, Valuation};
use theta_preflop::tree::TreeRules;

fn dead_sb(stacks: Vec<i64>, ante: i64, ante_type: AnteType) -> HandSetup {
    let mut s = HandSetup::new(stacks, 10_000, 5_000, ante).with_compat(theta_preflop::compat::Compat::Fixed);
    s.skip_sb = true;
    s.ante_type = ante_type;
    s
}

/// Three-handed `[CO, BU, BB]` and heads-up `[BU, BB]`: only the big blind posts a blind; the first seat acts first
/// before the flop, the big blind first after it; antes as asked (everyone, or the big blind's).
#[test]
fn posting_and_order_of_play() {
    for n in [2usize, 3, 6] {
        for (ante, kind, dead) in [(0, AnteType::Regular, 0), (1_250, AnteType::Regular, 0), (10_000, AnteType::BigBlindBlindFirst, 10_000), (10_000, AnteType::BigBlindAnteFirst, 10_000)] {
            let setup = dead_sb(vec![200_000; n], ante, kind);
            let pos = Position::new(&setup);
            let mut bets = vec![0; n];
            bets[n - 1] = 10_000;
            assert_eq!(pos.state.bets, bets, "{n} players {kind:?}: only the big blind posts");
            let antes: i64 = pos.state.committed.iter().sum();
            let want = if kind == AnteType::Regular { ante * n as i64 } else { 0 };
            assert_eq!((antes, pos.state.dead), (want, dead), "{n} players {kind:?}: antes");
            assert_eq!(pos.state.pot(), 10_000 + want + dead);
            assert_eq!(pos.actor, Some(0), "{n} players: the first seat acts first");
            assert_eq!(setup.button(), n - 2, "{n} players: the button sits before the big blind");
            // Everyone calls, the big blind checks: the big blind acts first on the flop.
            let mut p = pos.clone();
            while p.actor.is_some() {
                p = p.call();
            }
            let flop = p.next_street();
            assert_eq!(flop.actor, Some(n - 1), "{n} players: the big blind acts first after the flop");
            assert_eq!(setup.postflop_place(n - 2), n - 1, "the button acts last after the flop");
        }
    }
}

/// ICM after an all-in of a dead-small-blind hand: the equities share out the prize pool whoever busts, with the dead
/// and the moving button, and the next hand's seating is a rotation of the survivors.
#[test]
fn icm_after_busts_shares_the_pool() {
    let payouts = [50.0, 30.0, 20.0];
    for moving in [false, true] {
        let mut setup = dead_sb(vec![120_000, 60_000, 30_000, 90_000], 1_250, AnteType::Regular);
        setup.moving_button = moving;
        let model = EquityModel::Icm { payouts: payouts.to_vec(), bounty: None };
        let valuation = Valuation::new(model, &setup).unwrap();
        let start: f64 = valuation.start(&setup).unwrap().iter().sum();
        assert!((start - 100.0).abs() < 1e-9);
        for players in [vec![0, 3], vec![2, 3], vec![1, 2], vec![0, 1, 3], vec![1, 2, 3]] {
            for end in end_states_of(&all_in_state(&setup, &players), None, &[]) {
                let eq = valuation.end(&setup, &end).unwrap();
                let total: f64 = eq.iter().sum();
                assert!((total - 100.0).abs() < 1e-9, "moving {moving}, all-in {players:?}, stacks {:?}: {eq:?}", end.stacks);
                let next = equity::next_hand(&end.stacks, moving, true);
                let mut kept: Vec<i64> = end.stacks.iter().copied().filter(|&s| s > 0).collect();
                let mut seated = next.stacks.clone();
                kept.sort();
                seated.sort();
                assert_eq!(kept, seated);
                assert!(!(moving && next.skip_sb), "a moving button never leaves a dead small blind");
            }
        }
    }
}

/// FGS on a dead-small-blind hand: every end valued, the equities share out the pool.
#[test]
fn fgs_with_a_dead_small_blind() {
    let setup = dead_sb(vec![120_000, 60_000, 30_000, 90_000], 1_250, AnteType::Regular);
    let model = EquityModel::Fgs { payouts: vec![50.0, 30.0, 20.0], bounty: None, depth: 2, depth_3way: 1, next_level: None };
    let valuation = Valuation::new(model, &setup).unwrap();
    let start = valuation.start(&setup).unwrap();
    assert!((start.iter().sum::<f64>() - 100.0).abs() < 1e-6, "{start:?}");
    for players in [vec![0, 3], vec![2, 3], vec![0, 1, 3]] {
        for end in end_states_of(&all_in_state(&setup, &players), None, &[]) {
            let eq = valuation.end(&setup, &end).unwrap();
            assert!((eq.iter().sum::<f64>() - 100.0).abs() < 1e-6, "all-in {players:?}: {eq:?}");
        }
    }
}

/// A Monte Carlo push/fold solve of a dead-small-blind hand under chip EV: no chips appear or vanish.
#[test]
fn monte_carlo_with_a_dead_small_blind() {
    for n in [2usize, 3] {
        let setup = dead_sb(vec![100_000; n], 1_000, AnteType::Regular);
        let mut mc = McSolver::new(setup, EquityModel::ChipEv { rake: None }, n, &TreeRules::PushFold, Sampling::Pruned, Rng::for_worker(3, 0)).unwrap();
        mc.run(20_000);
        let ev = mc.ev();
        let total: f64 = ev.iter().sum();
        assert!((total - 1_000.0 * n as f64).abs() < 1e-6, "{n} players: {ev:?}");
    }
}
