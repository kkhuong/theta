//! Splash pots (`HandSetup::splash`, GTOpen's Preflop Lab feature, re-implemented): money the card room adds to
//! the pot before the deal. Nobody pays it; it is dead money in the main pot.
//!
//! The key identity: a splash of S on stacks [.., Y] is the same game as a big blind ante of S posted first from a
//! big blind of Y + S. Both start from the same chips behind and the same pot, so every end state, and every
//! strategy of every engine, is the same to the bit; only the big blind's start (its stack before posting) differs.

use theta_preflop::betting::{end_states, AnteType, BettingState, HandSetup, Position, Rake, RakeType};
use theta_preflop::compat::Compat;
use theta_preflop::fgs::NextLevel;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::TreeRules;

const BB: i64 = 10_000;

/// Stacks in hundredths of a chip, a splash of `splash` and an ante of `ante` (BB ante, posted first).
fn splashed(stacks: &[i64], splash: i64, ante: i64) -> HandSetup {
    let mut s = HandSetup::new(stacks.to_vec(), BB, BB / 2, ante).with_compat(Compat::Fixed);
    s.ante_type = AnteType::BigBlindAnteFirst;
    s.splash = splash;
    s
}

/// The same game with the splash paid as extra big blind ante by a big blind `splash` chips deeper.
fn as_bb_ante(stacks: &[i64], splash: i64, ante: i64) -> HandSetup {
    let mut deeper = stacks.to_vec();
    *deeper.last_mut().unwrap() += splash;
    splashed(&deeper, 0, ante + splash)
}

fn play<'a>(setup: &'a HandSetup, script: &str) -> Position<'a> {
    let mut pos = Position::new(setup);
    for step in script.split_whitespace() {
        pos = match step {
            "f" => pos.fold(),
            "x" => pos.check(),
            "c" => pos.call(),
            "r" => pos.raise_to(pos.min_raise),
            "a" => pos.raise_to(pos.max_raise),
            other => panic!("{other}"),
        };
    }
    pos
}

#[test]
fn the_splash_is_dead_money_in_the_main_pot() {
    let stacks = [200_000, 150_000, 300_000];
    let a = splashed(&stacks, 3 * BB, 0);
    let s = BettingState::new(&a);
    // Nobody paid it: the stacks are those after the blinds only; the pot has 1.5bb of blinds and 3bb of splash.
    assert_eq!(s.stacks, [200_000, 145_000, 290_000]);
    assert_eq!((s.dead, s.pot()), (3 * BB, 45_000));
    // Default 0: the state is the one without a splash.
    let none = splashed(&stacks, 0, 0);
    assert_eq!(BettingState::new(&none).pot(), 15_000);

    // Every line ends the same as the big blind ante game, with and without rake (raked with the pot).
    let b = as_bb_ante(&stacks, 3 * BB, 0);
    let rakes = [None, Some(Rake { fraction: 0.05, cap: 5_000, kind: RakeType::Full }), Some(Rake { fraction: 0.1, cap: 3_000, kind: RakeType::NoFlopNoDrop })];
    for script in ["f f", "a f f", "a c f", "a f c", "a c c", "r c c", "f c x", "f a c"] {
        for rake in &rakes {
            assert_eq!(end_states(&play(&a, script), rake.as_ref()), end_states(&play(&b, script), rake.as_ref()), "{script} {rake:?}");
        }
    }
    // A walk gives the big blind the small blind and the splash.
    assert_eq!(end_states(&play(&a, "f f"), None)[0].stacks, [200_000, 145_000, 300_000 + 5_000 + 3 * BB]);
    // The flop pot includes the splash: blinds completed to 1bb each, plus 3bb.
    let flop = play(&a, "c c x");
    assert_eq!(flop.state.pot(), 6 * BB);
}

/// Every strategy of a solver, as bits.
fn nash_bits(solver: &Solver) -> Vec<u64> {
    solver
        .nodes
        .iter()
        .filter_map(|n| n.decision())
        .flat_map(|d| d.strategy.iter().flat_map(|h| h.iter().map(|x| x.to_bits())).collect::<Vec<_>>())
        .collect()
}

fn mc_bits(mc: &McSolver) -> Vec<u64> {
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

fn solve(setup: HandSetup, model: EquityModel, algorithm: AlgorithmKind, iterations: usize) -> Solver {
    let mut solver = Solver::new(setup, model, 3, algorithm).unwrap();
    solver.iterate(iterations).unwrap();
    solver
}

const STACKS: [i64; 3] = [120_000, 90_000, 150_000];

#[test]
fn enumerated_fp_and_cfr_solve_the_big_blind_ante_game() {
    let icm = EquityModel::Icm { payouts: vec![50.0, 30.0, 20.0], bounty: None };
    for model in [EquityModel::ChipEv { rake: None }, icm] {
        for algorithm in [AlgorithmKind::FictitiousPlay, AlgorithmKind::CfrPlus { seed: 7 }] {
            let a = solve(splashed(&STACKS, 2 * BB, BB), model.clone(), algorithm, 60);
            let b = solve(as_bb_ante(&STACKS, 2 * BB, BB), model.clone(), algorithm, 60);
            assert_eq!(nash_bits(&a), nash_bits(&b), "{model:?} {algorithm:?}");
            // Same chips at the end, so the same equity at every end; only the start differs.
            for p in 0..3 {
                assert_eq!(a.ev(p).unwrap().to_bits(), b.ev(p).unwrap().to_bits());
            }
        }
    }
    // Under chip EV the big blind starts 2bb lower with the splash.
    let a = solve(splashed(&STACKS, 2 * BB, BB), EquityModel::ChipEv { rake: None }, AlgorithmKind::FictitiousPlay, 1);
    let b = solve(as_bb_ante(&STACKS, 2 * BB, BB), EquityModel::ChipEv { rake: None }, AlgorithmKind::FictitiousPlay, 1);
    let (a, b) = (a.start_equity().unwrap(), b.start_equity().unwrap());
    assert!((b[2] - a[2] - 2.0 * b[0] / STACKS[0] as f64 * BB as f64).abs() < 1e-9, "{a:?} {b:?}");
}

#[test]
fn fgs_values_the_splash_in_this_hand_only() {
    // The splash is in the hand being solved, not in the next ones: the big blind ante game needs its ante back to
    // BB at depth 1 (the next level), and then it is the same game.
    let payouts = vec![50.0, 30.0, 20.0];
    let fgs = |next_level| EquityModel::Fgs { payouts: payouts.clone(), bounty: None, depth: 2, depth_3way: 1, next_level };
    let a = solve(splashed(&STACKS, 2 * BB, BB), fgs(None), AlgorithmKind::FictitiousPlay, 40);
    let level = NextLevel { at_depth: 1, big_blind: BB, small_blind: BB / 2, ante: BB };
    let b = solve(as_bb_ante(&STACKS, 2 * BB, BB), fgs(Some(level)), AlgorithmKind::FictitiousPlay, 40);
    assert_eq!(nash_bits(&a), nash_bits(&b));
}

#[test]
fn monte_carlo_solves_the_big_blind_ante_game() {
    let run = |setup: HandSetup| {
        let mut mc = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 3, &TreeRules::PushFold, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        mc.run_parallel(20_000, 1, 11);
        mc
    };
    let a = run(splashed(&STACKS, 2 * BB, BB));
    let b = run(as_bb_ante(&STACKS, 2 * BB, BB));
    assert_eq!(mc_bits(&a), mc_bits(&b));
}

/// The share of hand classes the first player does not fold at the root (unweighted over classes).
fn root_continue(solver: &Solver) -> f64 {
    let root = solver.nodes[0].decision().unwrap();
    let fold = root
        .children
        .iter()
        .position(|&c| solver.nodes[c].edge.last().is_some_and(|a| a.kind == theta_preflop::betting::ActionKind::Fold))
        .unwrap();
    1.0 - root.strategy[fold].iter().sum::<f64>() / NUM_CLASSES as f64
}

#[test]
fn ranges_widen_with_more_to_win() {
    // Heads-up 10bb push/fold, chip EV: the small blind shoves wider into a bigger pot.
    let hu = |splash| {
        let mut s = HandSetup::new(vec![100_000, 100_000], BB, BB / 2, 0).with_compat(Compat::Fixed);
        s.splash = splash;
        root_continue(&solve(s, EquityModel::ChipEv { rake: None }, AlgorithmKind::FictitiousPlay, 300))
    };
    let (none, two, five) = (hu(0), hu(2 * BB), hu(5 * BB));
    assert!(none < two && two < five, "SB shove share: {none} {two} {five}");
    // Three-handed ICM, the button too.
    let icm = |splash| {
        let mut s = HandSetup::new(STACKS.to_vec(), BB, BB / 2, 0).with_compat(Compat::Fixed);
        s.splash = splash;
        root_continue(&solve(s, EquityModel::Icm { payouts: vec![50.0, 30.0, 20.0], bounty: None }, AlgorithmKind::FictitiousPlay, 300))
    };
    assert!(icm(0) < icm(3 * BB));
}

#[test]
fn bad_splashes_are_refused() {
    let mut s = HandSetup::new(STACKS.to_vec(), BB, BB / 2, 0);
    s.splash = -1;
    assert!(Solver::new(s, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).is_err());
}
