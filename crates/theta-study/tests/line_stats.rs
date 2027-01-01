//! The statistics of "Line EV Sampling" on made-up lines: PFR and VPIP count before the flop, WTSD is showdown given the flop
//! (HRC's definitions are its own: docs/reference/hrc-differences.md).

use theta_preflop::betting::{Action, ActionKind};
use theta_study::linestats::sampling::LineStats;

fn a(street: u8, player: u8, kind: ActionKind) -> Action {
    Action { street, player, kind, amount: 0, all_in: false, grain: Default::default() }
}

use ActionKind::{Call, Check, Fold, Raise};

/// (PFR, VPIP, WTSD) of each player over the lines.
fn shares(players: usize, lines: &[Vec<Action>]) -> Vec<(f64, f64, f64)> {
    let mut stats = LineStats::new(players);
    for line in lines {
        stats.add(line);
    }
    stats.players.iter().map(|p| (p.pfr_share(), p.vpip_share(), p.wtsd())).collect()
}

#[test]
fn pfr_and_vpip_count_preflop_only() {
    // Three players. Seat 0 folds preflop; seat 1 limps (calls) preflop and bets the flop;
    // seat 2 checks preflop and calls the flop bet, then both check down.
    let line = vec![
        a(0, 0, Fold),
        a(0, 1, Call),
        a(0, 2, Check),
        a(1, 2, Check),
        a(1, 1, Raise),
        a(1, 2, Call),
        a(2, 2, Check),
        a(2, 1, Check),
        a(3, 2, Check),
        a(3, 1, Check),
    ];
    let seats = shares(3, &[line]);
    // Seat 1 did not raise before the flop; seat 2 did not put money in voluntarily before it.
    assert_eq!((seats[1].0, seats[1].1), (0.0, 1.0));
    assert_eq!((seats[2].0, seats[2].1), (0.0, 0.0));
}

#[test]
fn postflop_lines_have_no_pfr() {
    // A line of a postflop calculation has no preflop decisions.
    let line = vec![a(1, 0, Raise), a(1, 1, Fold)];
    let seats = shares(2, &[line]);
    assert!(seats[0].0.is_nan() && seats[0].1.is_nan());
}

#[test]
fn wtsd_is_showdown_given_the_flop() {
    // Seat 2 is all-in from the big blind and never acts; seat 0 shoves, seat 1 folds: seats
    // 0 and 2 see the flop and go to showdown.
    let shove = vec![a(0, 0, Raise), a(0, 1, Fold)];
    // Seat 0 bets the flop, seat 1 folds: seat 1 saw the flop, no showdown.
    let flop_fold = vec![a(0, 0, Call), a(0, 1, Check), a(1, 1, Check), a(1, 0, Raise), a(1, 1, Fold)];
    let seats = shares(3, &[shove, flop_fold]);
    // Seat 0: two flops, two showdowns (against the all-in seat 2 in both). Seat 1: one flop,
    // no showdown. Seat 2, all-in without a decision: two flops, two showdowns.
    assert_eq!(seats[0].2, 1.0);
    assert_eq!(seats[1].2, 0.0);
    assert_eq!(seats[2].2, 1.0);
}
