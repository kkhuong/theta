//! How theta turns a bet menu into chips, checked by hand (2026-12-22, auto sizing step 1).
//!
//! Conventions (the same as PioSOLVER's tree builder and GTO Wizard's trees):
//! - a bet `bNN` puts in NN % of the pot as it stands before the bet: the dead money at the root (blinds, antes,
//!   earlier streets) plus every chip put in since;
//! - a raise `rNN` is the call plus NN % of the pot after that call: raise to = the bet faced + NN/100 x (pot + the
//!   call). GTO Wizard's library: pot 7.3 with a 1.2 bet in it, raise to 4 = (4 - 1.2) / (7.3 + 1.2) = 32.9 %;
//! - totals are rounded to `chip_unit` (whole chips by default), an all-in is the whole stack;
//! - `allin_threshold` (Pio): a bet that leaves less than that share of the pot after the bet behind is an all-in;
//! - `allin_commit` (GTO Wizard): a bet that puts in at least that share of the chips behind is an all-in;
//! - `caps.min_bet`: no-limit's minimum raise (a raise is at least the last bet or raise again).
//!
//! `Action::Bet(x)`: x is the actor's total on this street after the action.

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{find, Action, Node, StreetCaps, StreetSizes, TreeConfig};
use theta_postflop::Game;

fn menu(bet: &[f64], raise: &[f64], allin: bool) -> StreetSizes {
    StreetSizes {
        bet: bet.to_vec(),
        raise: raise.to_vec(),
        reraise: vec![],
        donk: None,
        allin,
    }
}

fn game(cfg: TreeConfig) -> Game {
    let r = [
        Range::parse("AA,KK,QQ,AK,72o").unwrap(),
        Range::parse("JJ,TT,AQ,KQ,65s").unwrap(),
    ];
    Game::with_options(
        cfg,
        [&r[0], &r[1]],
        BuildOptions {
            compressed: false,
            isomorphic: false,
        },
    )
    .unwrap()
}

/// The bet and raise totals offered at `path` (street totals of the actor).
fn bets(g: &Game, path: &str) -> Vec<f64> {
    match find(&g.root, path).unwrap() {
        Node::Action(a) => a
            .actions
            .iter()
            .filter_map(|x| {
                if let Action::Bet(t) = x {
                    Some(*t)
                } else {
                    None
                }
            })
            .collect(),
        _ => panic!("{path} is not a decision"),
    }
}

/// `got` equals `want` to a millionth of a chip (hundredths are not exact in binary).
fn near(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6)
}

fn river(pot: f64, stack: f64, oop: StreetSizes, ip: StreetSizes) -> TreeConfig {
    let mut cfg = TreeConfig {
        board: parse_board("Ks7d2c4h9s").unwrap(),
        pot,
        eff_stack: stack,
        cap: 4,
        ..Default::default()
    };
    cfg.sizes[0][2] = oop;
    cfg.sizes[1][2] = ip;
    cfg
}

#[test]
fn bets_are_a_share_of_the_pot_including_dead_money() {
    // Pot 600 (blinds, antes and the earlier streets are all dead money at the root), stack 9000.
    let g = game(river(
        600.0,
        9000.0,
        menu(&[20.0, 33.0, 75.0, 125.0], &[], true),
        menu(&[50.0], &[], false),
    ));
    // 0.20 x 600 = 120, 0.33 x 600 = 198, 0.75 x 600 = 450, 1.25 x 600 = 750, all-in 9000.
    assert_eq!(bets(&g, "r:0"), vec![120.0, 198.0, 450.0, 750.0, 9000.0]);
    // IP after a check: the same pot.
    assert_eq!(bets(&g, "r:0:c"), vec![300.0]);
}

#[test]
fn raises_are_the_call_plus_a_share_of_the_pot_after_calling() {
    let mut oop = menu(&[33.0], &[50.0], false);
    oop.set_raise_level(2, vec![50.0]);
    let ip = menu(&[], &[33.0, 55.0, 100.0], true);
    let g = game(river(600.0, 9000.0, oop, ip));
    // OOP bets 198. Facing it IP calls 198 into a pot of 600 + 198 = 798: pot after calling 996.
    // r33: 198 + 0.33 x 996 = 526.68 -> 527; r55: 198 + 547.8 = 745.8 -> 746; r100: 198 + 996 = 1194; all-in 9000.
    assert_eq!(bets(&g, "r:0:b198"), vec![527.0, 746.0, 1194.0, 9000.0]);
    // OOP re-raises (level 2) after IP raised to 1194: OOP calls 996 more into 600 + 198 + 1194 = 1992, pot after
    // calling 2988; r50: 1194 + 1494 = 2688.
    assert_eq!(bets(&g, "r:0:b198:b1194"), vec![2688.0]);
}

#[test]
fn gto_wizard_raise_example_matches() {
    // GTO Wizard's library node: pot 6.1 before a 1.2 bet; its raise to 4.0 is 32.9 % of the pot after calling.
    let ip = menu(&[], &[32.94], false);
    let mut cfg = river(6.1, 40.0, menu(&[19.672], &[], false), ip);
    cfg.chip_unit = 0.01;
    let g = game(cfg);
    let open = bets(&g, "r:0");
    assert!(near(&open, &[1.2]), "{open:?}");
    let raise = bets(&g, "r:0:b1.20");
    assert!((raise[0] - 4.0).abs() < 0.006, "{raise:?}");
}

#[test]
fn later_streets_count_the_earlier_streets_bets_in_the_pot() {
    // Flop root: pot 600, flop b33 (198) and a call make the turn pot 996; turn b50 = 498 on the street.
    let mut cfg = TreeConfig {
        board: parse_board("Ks7d2c").unwrap(),
        pot: 600.0,
        eff_stack: 9000.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        cfg.sizes[p][0] = menu(&[33.0], &[], false);
        cfg.sizes[p][1] = menu(&[50.0], &[], false);
        cfg.sizes[p][2] = menu(&[75.0], &[], false);
    }
    cfg.sizes[0][1].donk = Some(vec![25.0]);
    let g = game(cfg);
    assert_eq!(bets(&g, "r:0"), vec![198.0]);
    // Tokens name the bettor's chips since the root: OOP bet 198, IP called; turn card 4h.
    assert_eq!(bets(&g, "r:0:b198:c:4h"), vec![498.0]);
    // Turn b50 called: the river pot is 996 + 996 = 1992; b75 = 1494.
    assert_eq!(bets(&g, "r:0:b198:c:4h:b696:c:9s"), vec![1494.0]);
    // IP bet the flop (after a check), OOP called: OOP leads the turn with its donk menu, 25 % of 996 = 249.
    assert_eq!(bets(&g, "r:0:c:b198:c:4h"), vec![249.0]);
}

#[test]
fn chip_unit_keeps_small_pots_exact() {
    let mut cfg = river(
        10.0,
        100.0,
        menu(&[33.0, 75.0], &[], false),
        menu(&[], &[], false),
    );
    assert_eq!(
        bets(&game(cfg.clone()), "r:0"),
        vec![3.0, 8.0],
        "whole chips: 3.3 -> 3, 7.5 -> 8"
    );
    cfg.chip_unit = 0.01;
    let b = bets(&game(cfg.clone()), "r:0");
    assert!(near(&b, &[3.3, 7.5]), "{b:?}");
    cfg.chip_unit = 0.05;
    let b = bets(&game(cfg), "r:0");
    assert!(near(&b, &[3.3, 7.5]), "{b:?}");
}

#[test]
fn pio_allin_threshold_looks_at_the_pot_left_behind() {
    // Pot 600, stack 900. b33 = 198 leaves 702 behind, more than 0.67 x (600 + 198) = 534.7: kept.
    // b75 = 450 leaves 450 behind, less than 0.67 x (600 + 450) = 703.5: all-in 900.
    let mut cfg = river(
        600.0,
        900.0,
        menu(&[33.0, 75.0], &[], false),
        menu(&[], &[], false),
    );
    cfg.allin_threshold = 0.67;
    assert_eq!(bets(&game(cfg), "r:0"), vec![198.0, 900.0]);
}

#[test]
fn gto_wizard_allin_commit_looks_at_the_chips_behind() {
    // Stack 900, commit 0.65: a bet of 585 or more is an all-in. b75 = 450 stays; b100 = 600 becomes all-in.
    let mut cfg = river(
        600.0,
        900.0,
        menu(&[75.0, 100.0], &[], false),
        menu(&[], &[], false),
    );
    cfg.allin_commit = [0.65; 3];
    assert_eq!(bets(&game(cfg), "r:0"), vec![450.0, 900.0]);
}

#[test]
fn min_raise_with_caps_min_bet() {
    // OOP overbets 2x pot (200 into 100). IP's r33 = 200 + 0.33 x 500 = 365 raises by 165, less than the 200 bet;
    // no-limit's minimum raise is to 400. `caps.min_bet` (no-limit's min-raise) lifts it to 400.
    let mut cfg = river(
        100.0,
        1000.0,
        menu(&[200.0], &[], false),
        menu(&[], &[33.0, 100.0], false),
    );
    cfg.caps = StreetCaps {
        min_bet: Some(1.0),
        ..Default::default()
    };
    // r100 = 200 + 500 = 700.
    assert_eq!(bets(&game(cfg), "r:0:b200"), vec![400.0, 700.0]);
}

#[test]
fn a_fractional_stack_is_the_all_in() {
    // 97.5 behind: the all-in puts in 97.5, not 97 (a tree built straight from `TreeConfig`).
    let mut cfg = river(6.5, 97.5, menu(&[50.0], &[], true), menu(&[], &[], false));
    cfg.chip_unit = 0.01;
    let b = bets(&game(cfg), "r:0");
    assert!(near(&b, &[3.25, 97.5]), "{b:?}");
}
