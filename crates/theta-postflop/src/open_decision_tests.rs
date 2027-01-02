//! `open_decision.rs`: many groups a walk against one at a time, groups that add up to the whole range, twins that a turn parts.

use super::{group_walk::MAX_COLS, PlaysOn};
use crate::bunching::{Bunching, BunchingMethod};
use crate::bunching_spots;
use crate::cards::{card_str, parse_board};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::TreeConfig;
use crate::Game;
use theta_runtime::interrupt;

const OOP: &str = "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s";
const IP: &str = "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s";

fn game(board: &str, isomorphic: bool) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 20.0,
        eff_stack: 40.0,
        cap: 2,
        ..Default::default()
    };
    cfg.sizes.iter_mut().flatten().for_each(|street| {
        street.bet = vec![50.0];
        street.raise = vec![100.0];
    });
    let options = BuildOptions {
        compressed: false,
        isomorphic,
    };
    let ranges = [OOP, IP].map(|range| Range::parse(range).unwrap());
    Game::with_options(cfg, [&ranges[0], &ranges[1]], options).unwrap()
}

/// Many groups in one walk give the numbers of a walk per group bit for bit: a river (groups of one hand), a reduced turn
/// and a reduced flop (groups of suit twins, mirrored runouts), without and with marginal bunching (six folded players);
/// after a check, a bet, and a bet with each of his answers.
#[test]
fn many_groups_a_walk_give_the_numbers_of_one() {
    for (board, isomorphic, iterations) in [
        ("Ks9d5c2h2d", false, 100),
        ("Ks9s5s2h", true, 30),
        ("Ks9s5d", true, 10),
    ] {
        for bunched in [false, true] {
            let mut g = game(board, isomorphic);
            if bunched {
                let board: String = g.cfg.board.iter().map(|&c| card_str(c)).collect();
                g.set_bunching(&bunching_spots::weights(&board, 6)).unwrap();
            }
            (0..iterations).for_each(|_| g.iterate());
            for path in ["r:0", "r:0:c"] {
                let at = g.open_decision(path).unwrap();
                let groups = at.smallest_groups();
                assert!(groups.len() > MAX_COLS, "{board}: one walk takes them all");
                let answers = at.next(&[1]).unwrap().expect("he can answer a bet").1.len();
                let bet_and_answers = (0..answers).map(|answer| vec![1, answer]);
                for after in [vec![0], vec![1]].into_iter().chain(bet_and_answers) {
                    let many = at.values(&after, &groups, PlaysOn::AsSolved).unwrap();
                    let one = at.values_group_by_group(&after, &groups).unwrap();
                    let bits = |values: &[Vec<f32>]| -> Vec<u32> {
                        values.iter().flatten().map(|x| x.to_bits()).collect()
                    };
                    assert_eq!(many.len(), groups.len());
                    assert!(
                        bits(&many) == bits(&one),
                        "{board} {path} {after:?}, bunched {bunched}"
                    );
                }
            }
        }
    }
}

/// The values against all groups add up to what the actions are worth against the whole range: by the average strategy the EVs of
/// the nodes behind them, by the best play on the best response's.
#[test]
fn the_groups_add_up_to_the_range() {
    for (board, isomorphic) in [("Ks9d5c2h2d", false), ("Ks9s5s2h", true)] {
        let mut g = game(board, isomorphic);
        (0..60).for_each(|_| g.iterate());
        for path in ["r:0", "r:0:c"] {
            let at = g.open_decision(path).unwrap();
            let groups = at.smallest_groups();
            let hands = at.hands(at.player).len();
            let (best, _) = g.node_best_response(path, at.player).unwrap();
            let children = g.children_at(path).unwrap();
            let nobody_as_solved = vec![false; hands];
            let mut checked = 0;
            for action in 0..at.actions().len() {
                let sum = |plays_on| {
                    let values = at.values(&[action], &groups, plays_on).unwrap();
                    move |h: usize| values.iter().map(|group| group[h] as f64).sum::<f64>()
                };
                let by_best = sum(PlaysOn::Best {
                    as_solved: &nobody_as_solved,
                });
                let solved = sum(PlaysOn::AsSolved);
                let (ev, _) = g
                    .node_hand_evs(&format!("{path}:{}", children[action]), at.player)
                    .unwrap();
                // (Node EVs and best responses are up to one constant over the actions: compared with the first hand's.)
                let live: Vec<usize> = (0..hands)
                    .filter(|&h| {
                        at.met[h] > 1e-9 && ev[h].is_finite() && best[action][h].is_finite()
                    })
                    .collect();
                let off = |of: &dyn Fn(usize) -> f64, want: &[f64]| -> Vec<f64> {
                    live.iter().map(|&h| of(h) / at.met[h] - want[h]).collect()
                };
                for (what, apart) in [
                    ("as solved", off(&solved, &ev)),
                    ("best", off(&by_best, &best[action])),
                ] {
                    let worst = apart
                        .iter()
                        .map(|x| (x - apart[0]).abs())
                        .fold(0.0, f64::max);
                    assert!(
                        worst < 2e-3,
                        "{board} {path} action {action}, {what}: {worst}"
                    );
                }
                checked += live.len();
            }
            assert!(checked > 100, "{board} {path}: {checked}");
        }
    }
}

/// A turn that breaks a swap of the flop parts the hands it paired: groups of their own, each with the value the full tree gives it, for the turn the
/// tree holds and for its left-out twin.
#[test]
fn a_turn_that_breaks_a_swap_parts_the_twins() {
    let solved = |isomorphic| {
        let mut g = game("JsJd4c", isomorphic);
        (0..10).for_each(|_| g.iterate());
        g
    };
    let (reduced, full) = (solved(true), solved(false));
    for turn in ["3s", "3d", "3c"] {
        let path = format!("r:0:c:c:{turn}");
        let (a, b) = (
            reduced.open_decision(&path).unwrap(),
            full.open_decision(&path).unwrap(),
        );
        let other = 1 - a.player;
        let groups = a.smallest_groups();
        assert_eq!(
            groups.iter().all(|group| group.len() == 1),
            turn != "3c",
            "{turn}"
        );
        // The same hands in the full tree, which has every suit.
        let hand_at = |place: usize| {
            (0..a.hands(other).len())
                .find(|&h| a.place(other, h) == place)
                .unwrap()
        };
        let same: Vec<Vec<usize>> = groups
            .iter()
            .map(|group| group.iter().map(|&p| hand_at(p)).collect())
            .collect();
        let (x, y) = (
            a.values(&[0], &groups, PlaysOn::AsSolved).unwrap(),
            b.values(&[0], &same, PlaysOn::AsSolved).unwrap(),
        );
        for (x, y) in x.iter().zip(&y) {
            for h in 0..a.hands(a.player).len() {
                let (x, y) = (x[a.place(a.player, h)], y[h]);
                assert!(
                    (x - y).abs() < 2e-3,
                    "{turn} hand {h}: {x}, with every suit {y}"
                );
            }
        }
    }
}

/// What the tree or the bunching weights cannot answer is refused: an action the decision does not have, one after the betting is over, none at
/// all, and the best play with weights that only a walk per group knows.
#[test]
fn what_cannot_be_answered_is_refused() {
    let mut g = game("Ks9d5c2h2d", false);
    let folded = [Range::parse("22+,A2s+,KTs+,QTs+,ATo+").unwrap()];
    let weights = Bunching::new(&folded, &g.cfg.board, BunchingMethod::Separable).unwrap();
    g.set_bunching(&weights).unwrap();
    g.iterate();
    let at = g.open_decision("r:0").unwrap();
    let groups = at.smallest_groups();
    for after in [&[][..], &[9], &[1, 9], &[1, 1, 0]] {
        assert!(at.next(after).is_err(), "next {after:?}");
        assert!(at.strategy_after(after).is_err(), "strategy {after:?}");
        let values = at.values(after, &groups, PlaysOn::AsSolved);
        assert!(values.is_err(), "values {after:?}");
    }
    assert!(at.plays_on_well(9, 0.0).is_err());
    assert!(!at.knows_best_play());
    let as_solved = vec![false; at.met.len()];
    let as_solved = &as_solved;
    assert!(at
        .values(&[0], &groups, PlaysOn::Best { as_solved })
        .is_err());
    assert!(at.values(&[0], &groups, PlaysOn::AsSolved).is_ok());
}

/// By the best play too a walk of many groups gives each the numbers of a walk of its own, to the bit: what the groups share (the best reply to the
/// whole range) does not depend on which of them are walked together.
#[test]
fn the_best_play_is_the_same_in_every_company() {
    for (board, isomorphic, iterations) in [("Ks9d5c2h2d", false, 60), ("Ks9s5s2h", true, 30)] {
        for bunched in [false, true] {
            let mut g = game(board, isomorphic);
            if bunched {
                g.set_bunching(&bunching_spots::weights(board, 6)).unwrap();
            }
            (0..iterations).for_each(|_| g.iterate());
            let at = g.open_decision("r:0").unwrap();
            let groups = at.smallest_groups();
            // (Some of each, suit twins alike.)
            let ranks = |&(a, b): &(u8, u8)| (a / 4 + b / 4) % 2 == 0;
            let as_solved: Vec<bool> = at.hands(at.player).iter().map(ranks).collect();
            let worth = |groups: &[Vec<usize>]| {
                let as_solved = &as_solved;
                at.values(&[1], groups, PlaysOn::Best { as_solved })
                    .unwrap()
            };
            let together = worth(&groups);
            for (group, together) in groups.iter().zip(&together).step_by(7) {
                let alone = &worth(std::slice::from_ref(group))[0];
                let same = alone
                    .iter()
                    .zip(together)
                    .all(|(x, y)| x.to_bits() == y.to_bits());
                assert!(same, "{board}, bunched {bunched}: {group:?}");
            }
        }
    }
}

/// Work that is told to stop gives no numbers, not a part of them: by both ways of counting.
#[test]
fn a_count_that_is_given_up_says_so() {
    let mut g = game("Ks9s5s2h", true);
    g.iterate();
    let count = |g: &Game| {
        let at = g.open_decision("r:0").unwrap();
        at.values(&[1], &at.smallest_groups(), PlaysOn::AsSolved)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    let mut group_by_group = game("Ks9s5s2h", false);
    let folded = [Range::parse("22+,A2s+,KTs+,QTs+,ATo+").unwrap()];
    let board = group_by_group.cfg.board.clone();
    let weights = Bunching::new(&folded, &board, BunchingMethod::Separable).unwrap();
    group_by_group.set_bunching(&weights).unwrap();
    for g in [&g, &group_by_group] {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        assert_eq!(count(g), Ok(()));
        let _watch = interrupt::for_now(Some(interrupt::Watch { stop, phase: None }));
        assert_eq!(count(g), Err(interrupt::stop_error().to_string()));
    }
}
