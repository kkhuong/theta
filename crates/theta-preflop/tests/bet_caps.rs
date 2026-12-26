//! Bet caps of live cash games (port only, not in HRC; `theta_preflop::tree::caps`):
//! every decision of a capped tree, raises within the cap and the raise
//! count, solving a capped spot, and the rake of such games.

use theta_preflop::betting::{end_state, Action, ActionKind, HandSetup, Position, Rake, RakeType};
use theta_preflop::mc::{ClassBuckets, Convergence, McSolver, Rng, Sampling};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::caps::{BetCaps, StreetCaps};
use theta_preflop::tree::{BasicPostflop, CheckRules, PostflopRules, SimpleRules, Sizings, TreeRules};

const CAP: i64 = 30_000; // $300 in hundredths

fn caps(max_bet: Option<i64>, max_bet_total: Option<i64>, max_raises: Option<u32>) -> BetCaps {
    let street = StreetCaps { max_bet, max_bet_total, max_raises, ..StreetCaps::default() };
    BetCaps { preflop: street, postflop: street }
}

/// $1-$3, `players` seats with `big_blinds` each.
fn setup(players: usize, big_blinds: i64, caps: BetCaps) -> HandSetup {
    let mut setup = HandSetup::new(vec![big_blinds * 300; players], 300, 100, 0).with_compat(theta_preflop::compat::mode());
    setup.caps = caps;
    setup
}

fn rules() -> TreeRules {
    let s = |t: &str| Some(Sizings::parse(t).unwrap());
    TreeRules::Simple(SimpleRules {
        sizes: vec![s("3bb"), s("3x"), s("2.5x"), s("all-in")],
        allin_threshold: 100.0,
        flats: vec![1, 1, 1, 1, 1],
        sb_complete: true,
    })
}

fn postflop() -> PostflopRules {
    PostflopRules::Basic(BasicPostflop { geo: [vec![60.0], vec![60.0]], ..BasicPostflop::default() })
}

fn solver(setup: HandSetup) -> McSolver {
    McSolver::with_postflop(
        setup,
        EquityModel::ChipEv { rake: None },
        3,
        &rules(),
        &postflop(),
        CheckRules::default(),
        Box::new(ClassBuckets),
        Sampling::Pruned,
        Rng::new([1, 2, 3, 4]),
    )
    .unwrap()
}

/// Every raise of every line: (largest bet before it, raises on the street before it, the raise).
fn raises(setup: &HandSetup, paths: impl Iterator<Item = Vec<Action>>) -> Vec<(i64, u32, Action)> {
    let mut out = Vec::new();
    for path in paths {
        let mut pos = Position::new(setup);
        for action in path {
            while action.street > pos.state.street {
                pos = pos.next_street();
            }
            if action.kind == ActionKind::Raise {
                out.push((pos.state.max_bet(), pos.state.raises, action));
            }
            pos = pos.replay(action).unwrap();
        }
    }
    out
}

#[test]
fn every_decision_keeps_the_caps() {
    // Without caps the tree has raises above $300 and more than three raises a street.
    let open = setup(3, 300, BetCaps::default());
    let free = solver(open.clone());
    let all = raises(&open, free.nodes.iter().map(|n| n.path.clone()));
    assert!(all.iter().any(|(before, _, r)| r.amount - before > CAP));
    assert!(all.iter().any(|(_, count, _)| *count > 3));

    let capped = setup(3, 300, caps(Some(CAP), None, Some(3)));
    let solver = solver(capped.clone());
    let all = raises(&capped, solver.nodes.iter().map(|n| n.path.clone()));
    assert!(!all.is_empty());
    for (before, count, raise) in &all {
        assert!(raise.amount - before <= CAP, "{raise} over {before}");
        // The opening bet (preflop: the blinds) and at most three raises.
        assert!(*count <= 3, "{raise} after {count} bets");
        // An all-in only where the stack is within the cap.
        assert!(!raise.all_in || raise.amount - before <= CAP);
    }
    // The cap binds: some raises are exactly $300 more, and a 4-bet preflop exists, no 5-bet.
    assert!(all.iter().any(|(before, _, r)| r.amount - before == CAP));
    assert!(all.iter().any(|(_, count, r)| r.street == 0 && *count == 3));
    // Where no raise is left, a call is (the decisions after the last raise have call and fold).
    for node in &solver.nodes {
        if let Some(d) = node.decision() {
            assert!(d.children.len() >= 2);
        }
    }

    // A cap on the total of a street: nobody puts in more than $200 on one street.
    let total = setup(2, 300, caps(None, Some(20_000), None));
    let solver = self::solver(total.clone());
    let all = raises(&total, solver.nodes.iter().map(|n| n.path.clone()));
    assert!(all.iter().all(|(_, _, r)| r.amount <= 20_000));
    assert!(all.iter().any(|(_, _, r)| r.amount == 20_000));
}

/// A capped heads-up spot (preflop, checked down after it) converges.
#[test]
fn capped_spot_converges() {
    let setup = setup(2, 200, caps(Some(CAP), None, Some(3)));
    let mut solver =
        Solver::with_rules(setup, EquityModel::ChipEv { rake: None }, 2, AlgorithmKind::FictitiousPlay, &rules(), CheckRules::default())
            .unwrap();
    solver.iterate(20).unwrap();
    let early = solver.exploitability(0).unwrap() + solver.exploitability(1).unwrap();
    solver.iterate(1000).unwrap();
    let late = solver.exploitability(0).unwrap() + solver.exploitability(1).unwrap();
    eprintln!("exploitability {early} -> {late}");
    // A five-hundredth of what it was after 20 iterations (about 1.86 -> 0.0034).
    assert!(late < early / 100.0, "{early} -> {late}");
}

/// The Monte Carlo engine on a capped heads-up hand with betting after the
/// flop: HRC's convergence indicator falls as it samples.
#[test]
fn capped_monte_carlo_settles() {
    let mut solver = McSolver::with_postflop(
        setup(2, 100, caps(Some(CAP), None, Some(3))),
        EquityModel::ChipEv { rake: Some(Rake { fraction: 0.1, cap: 500, kind: RakeType::NoFlopNoDrop }) },
        2,
        &rules(),
        &postflop(),
        CheckRules::default(),
        Box::new(ClassBuckets),
        Sampling::Pruned,
        Rng::new([1, 2, 3, 4]),
    )
    .unwrap();
    let mut ci = Convergence::new(&solver, 0);
    solver.run(50_000);
    let first = ci.update(&solver).unwrap();
    solver.run(400_000);
    let later = ci.update(&solver).unwrap();
    eprintln!("ci {first} -> {later}");
    assert!(later.is_finite() && later < first, "{first} -> {later}");
}

/// Washington-style rake: 10% up to $5, nothing on a hand that ends before
/// the flop, the cap per hand.
#[test]
fn no_flop_no_drop_with_a_dollar_cap() {
    // The port's rake (README "HRC bugs fixed"): no rake on a bet nobody called.
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    let setup = setup(2, 100, BetCaps::default());
    let rake = Rake { fraction: 0.10, cap: 500, kind: RakeType::NoFlopNoDrop };
    // Raise to $9, fold: no flop, no rake (the uncalled $6 goes back).
    let pos = Position::new(&setup).raise_to(900).fold();
    let end = end_state(&pos.state, &[0], Some(&rake), &pos.actions);
    assert_eq!(end.stacks, [30_300, 29_700]);
    // Raise to $9, call ($18 pot), flop: bet $10, fold. The $18 pot pays $1.80.
    let pos = Position::new(&setup).raise_to(900).call().next_street();
    let pos = pos.raise_to(1_000).fold();
    let end = end_state(&pos.state, &[0], Some(&rake), &pos.actions);
    assert_eq!(end.stacks, [29_100, 29_100 + 1_800 - 180]);
    // A $600 pot at showdown pays the $5 cap, not $60.
    let pos = Position::new(&setup).raise_to(30_000).call();
    let end = end_state(&pos.state, &[2, 1], Some(&rake), &pos.actions);
    assert_eq!(end.stacks, [60_000 - 500, 0]);
}

/// The Washington games as the presets set them up (`theta_api::cash`): every bet
/// and raise of the tree is a whole number of the game's steps, at least its
/// minimum over the largest bet, at most $300 over it, with and without the
/// optional straddle.
#[test]
fn preset_games_bet_in_steps() {
    use theta_preflop::betting::Straddle;
    // (big blind, small blind, straddle, step, minimum)
    let games = [
        (300, 100, Straddle::Off, 100, 300),
        (300, 100, Straddle::Single, 100, 300),
        (500, 300, Straddle::Single, 500, 1_000),
        (500, 300, Straddle::Double, 500, 1_000),
    ];
    for (big_blind, small_blind, straddle, step, minimum) in games {
        let street = StreetCaps {
            max_bet: Some(CAP),
            max_bet_total: None,
            max_raises: Some(3),
            bet_increment: Some(step),
            min_bet: Some(minimum),
        };
        let mut setup = HandSetup::new(vec![200 * big_blind; 3], big_blind, small_blind, 0).with_compat(theta_preflop::compat::mode());
        setup.straddle = straddle;
        setup.caps = BetCaps { preflop: street, postflop: street };
        let solver = solver(setup.clone());
        let all = raises(&setup, solver.nodes.iter().map(|n| n.path.clone()));
        assert!(all.len() > 10);
        for (before, count, raise) in &all {
            let what = format!("{straddle:?} {raise} over {before}");
            assert!(raise.amount - before <= CAP, "{what}");
            assert!(*count <= 3, "{what}");
            if !raise.all_in {
                assert_eq!(raise.amount % step, 0, "{what}");
                assert!(raise.amount - before >= minimum, "{what}");
            }
        }
        // Sizes were rounded, not only left alone: pot-sized bets are rarely whole steps.
        assert!(all.iter().any(|(_, _, r)| r.street > 0 && !r.all_in));
    }
}

/// The all-in threshold beside a largest bet: a size it would turn into the all-in stays that size where the cap allows no all-in (an open to 90 blinds of
/// 200 became the largest one, 101 blinds), and becomes the all-in where the cap does.
#[test]
fn a_threshold_makes_no_all_in_of_a_size_under_a_cap() {
    let s = |t: &str| Some(Sizings::parse(t).unwrap());
    let rules = TreeRules::Simple(SimpleRules { sizes: vec![s("90bb")], allin_threshold: 40.0, flats: vec![1], sb_complete: true });
    let opens = |caps: BetCaps| {
        let setup = setup(3, 200, caps);
        let start = Position::new(&setup);
        setup.caps.apply(&start, rules.raise_sizes(&start))
    };
    assert_eq!(opens(BetCaps::default()), [60_000]);
    assert_eq!(opens(caps(Some(60_000), None, None)), [60_000]);
    assert_eq!(opens(caps(Some(CAP), None, Some(3))), [27_000]);
    assert_eq!(opens(caps(None, Some(CAP), None)), [27_000]);
    assert_eq!(opens(caps(None, Some(20_000), None)), [20_000]);
}
