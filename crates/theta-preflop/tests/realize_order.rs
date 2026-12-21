//! Who is out of position in the flops the equity realization values (`realize::spots`), against the engine's own
//! acting order: the first player the betting rules let act on the flop is out of position
//! (results/realize_order_2026-12-21).

use theta_preflop::betting::{ActionKind, AnteType, HandSetup, Position, Straddle};
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::realize::{spots, Spot};
use theta_preflop::tree::custom::is_in_position;
use theta_preflop::tree::TreeRules;

/// Every flop end whose `Spot::order` disagrees with the betting rules, and how many ends there were.
fn wrong_orders(setup: &HandSetup) -> (Vec<String>, usize) {
    let rules = TreeRules::General(Default::default());
    let solver =
        McSolver::new(setup.clone(), EquityModel::ChipEv { rake: None }, setup.players().min(3), &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
    let ends = spots(&solver).unwrap();
    let mut wrong = vec![];
    for s in &ends {
        let mut pos = Position::new(&solver.setup);
        for &a in &solver.nodes[s.node].path {
            pos = pos.replay(a).unwrap();
        }
        let first = pos.next_street().actor.expect("a flop with chips behind has a player to act");
        if s.players[s.order[0]] != first {
            wrong.push(format!("{}: seat {} is valued out of position, seat {first} acts first", s.path, s.players[s.order[0]]));
        }
    }
    (wrong, ends.len())
}

fn setup(n: usize, skip_sb: bool) -> HandSetup {
    let mut s = HandSetup::new(vec![200_000; n], 10_000, 5_000, 0);
    s.skip_sb = skip_sb;
    s
}

#[test]
fn the_flop_spots_have_the_engines_order() {
    for n in 2..=9 {
        for skip_sb in [false, true] {
            let (wrong, ends) = wrong_orders(&setup(n, skip_sb));
            assert!(ends >= 2 && wrong.is_empty(), "{n} players, skip_sb {skip_sb}: {} of {ends} ends: {wrong:#?}", wrong.len());
        }
    }
}

/// The order from the rules of the game, spelled out: the seat after the button first, the button last; and HRC's own
/// `isPlayerInPosition`, which the tree rules and scripts use, says the same for every two seats.
#[test]
fn the_button_acts_last_after_the_flop() {
    for n in 2..=10 {
        for skip_sb in [false, true] {
            let s = setup(n, skip_sb);
            let place = |seat| s.postflop_place(seat);
            assert_eq!(place(s.button()), n - 1, "{n} players, skip_sb {skip_sb}");
            assert_eq!(place(s.first_after_flop()), 0);
            for a in 0..n {
                for b in (0..n).filter(|&b| b != a) {
                    assert_eq!(place(a) > place(b), is_in_position(&s, a as i32, b as i32), "{n} players, skip_sb {skip_sb}: seats {a} and {b}");
                }
            }
        }
    }
    assert_eq!([0, 1].map(|p| setup(2, false).postflop_place(p)), [1, 0], "heads-up the big blind acts first");
}

use ActionKind::{Call, Fold, Raise};

/// The flop spot after the line `kinds` (the smallest raise each time), and the open's size in big blinds.
fn after(setup: &HandSetup, kinds: &[ActionKind]) -> (Spot, f64) {
    let rules = TreeRules::General(Default::default());
    let solver = McSolver::new(setup.clone(), EquityModel::ChipEv { rake: None }, 3, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
    let (mut at, mut open) = (0, 0.0);
    for &kind in kinds {
        let d = solver.nodes[at].decision().expect("a decision");
        at = *d
            .children
            .iter()
            .filter(|&&c| solver.nodes[c].edge[0].kind == kind)
            .min_by_key(|&&c| solver.nodes[c].edge[0].amount)
            .unwrap_or_else(|| panic!("no {kind:?} after {}", solver.nodes[at].path_string()));
        if kind == Raise {
            open = solver.nodes[at].edge[0].amount as f64 / setup.big_blind as f64;
        }
    }
    let spot = spots(&solver).unwrap().into_iter().find(|s| s.node == at).expect("a flop with chips behind");
    (spot, open)
}

/// The seats in the order they act on the flop, first to act (out of position) first.
fn acting(s: &Spot) -> Vec<usize> {
    s.order.iter().map(|&i| s.players[i]).collect()
}

/// Small blind against big blind is two games: with two players dealt the small blind is the button and in position;
/// at a longer table where the others folded he is out of position. The seats are written out.
#[test]
fn sb_vs_bb_two_dealt_and_three_dealt() {
    assert_eq!(acting(&after(&setup(2, false), &[Raise, Call]).0), [1, 0], "two dealt: BB, then SB (the button)");
    assert_eq!(acting(&after(&setup(3, false), &[Fold, Raise, Call]).0), [1, 2], "three dealt, the button folds: SB, then BB");
    assert_eq!(acting(&after(&setup(3, false), &[Raise, Fold, Call]).0), [2, 0], "three dealt, the small blind folds: BB, then BTN");
    assert_eq!(acting(&after(&setup(3, true), &[Fold, Raise, Call]).0), [2, 1], "a dead small blind: BB, then BTN");
}

#[test]
fn three_way_pots_have_the_whole_order() {
    assert_eq!(acting(&after(&setup(3, false), &[Raise, Call, Call]).0), [1, 2, 0], "SB, BB, BTN");
    assert_eq!(acting(&after(&setup(3, true), &[Raise, Call, Call]).0), [2, 0, 1], "a dead small blind: BB, CO, BTN");
    assert_eq!(acting(&after(&setup(5, false), &[Raise, Fold, Call, Fold, Call]).0), [4, 0, 2], "BB, HJ, BTN");
}

/// Straddles, antes and a short stack change the pot and who is left, not the order after the flop.
#[test]
fn straddles_antes_and_short_stacks_keep_the_order() {
    let near = |got: f64, want: f64, what: &str| assert!((got - want).abs() < 1e-9, "{what}: {got}, not {want}");
    // UTG straddles 2bb, the button opens, the blinds fold, UTG calls.
    let mut s = setup(4, false);
    s.straddle = Straddle::Single;
    let (spot, open) = after(&s, &[Raise, Fold, Fold, Call]);
    assert_eq!(acting(&spot), [0, 1], "UTG, then BTN");
    near(spot.pot, 2.0 * open + 1.5, "pot with the dead blinds");
    // The big blind posts an ante of 1bb after the blind, from the stack.
    let mut s = setup(3, false);
    (s.ante, s.ante_type) = (10_000, AnteType::BigBlindBlindFirst);
    let (spot, open) = after(&s, &[Raise, Fold, Call]);
    assert_eq!(acting(&spot), [2, 0], "BB, then BTN");
    near(spot.pot, 2.0 * open + 0.5 + 1.0, "pot with the ante");
    let behind = |seat: usize| spot.behind[spot.players.iter().position(|&p| p == seat).unwrap()];
    near(behind(0), 20.0 - open, "BTN behind");
    near(behind(2), 19.0 - open, "BB behind");
    // The big blind has 1.5bb: whoever calls with him has nobody to bet against, and button against small blind is a
    // flop as ever.
    let mut s = setup(3, false);
    s.stacks[2] = 15_000;
    assert_eq!(acting(&after(&s, &[Raise, Call, Fold]).0), [1, 0], "SB, then BTN");
    let rules = TreeRules::General(Default::default());
    let solver = McSolver::new(s, EquityModel::ChipEv { rake: None }, 3, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
    for spot in spots(&solver).unwrap() {
        assert!(spot.behind.iter().all(|&b| b > 0.0), "{}: a player without chips is in a spot to be solved", spot.path);
    }
}
