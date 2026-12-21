//! Who is out of position in the flops the equity realization values (`realize::spots`), against the engine's own
//! acting order: the first player the betting rules let act on the flop is out of position
//! (results/realize_order_2026-12-21).

use theta_preflop::betting::{HandSetup, Position};
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::realize::spots;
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
