//! The statistics of "Line EV Sampling" with HRC's definitions fixed (`compat::Fixed`), on
//! made-up lines, next to HRC's counts of the same lines. The tests take turns ([`mode`])
//! because the setting is process-wide.

use theta_preflop::betting::{Action, ActionKind};
use theta_preflop::compat::{self, Compat};
use theta_preflop::mc::linestats::{sampled_action, LineStats};
use std::sync::{Mutex, MutexGuard};

static MODE: Mutex<()> = Mutex::new(());

fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

fn a(street: u8, player: u8, kind: ActionKind) -> Action {
    Action { street, player, kind, amount: 0, all_in: false, grain: Default::default() }
}

use ActionKind::{Call, Check, Fold, Raise};

/// (PFR, VPIP, WTSD) of each player over the lines, in one mode.
fn shares(m: Compat, players: usize, lines: &[Vec<Action>]) -> Vec<(f64, f64, f64)> {
    let _guard = mode(m);
    let mut stats = LineStats::new(players, theta_preflop::compat::mode());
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
    let fixed = shares(Compat::Fixed, 3, &[line.clone()]);
    // Seat 1 did not raise before the flop; seat 2 did not put money in voluntarily before it.
    assert_eq!((fixed[1].0, fixed[1].1), (0.0, 1.0));
    assert_eq!((fixed[2].0, fixed[2].1), (0.0, 0.0));
    let hrc = shares(Compat::Hrc, 3, &[line]);
    // HRC counts the flop bet as a preflop raise and the flop call as VPIP.
    assert_eq!((hrc[1].0, hrc[1].1), (1.0, 1.0));
    assert_eq!((hrc[2].0, hrc[2].1), (0.0, 1.0));
}

#[test]
fn postflop_lines_have_no_pfr() {
    // A line of a postflop calculation has no preflop decisions.
    let line = vec![a(1, 0, Raise), a(1, 1, Fold)];
    let fixed = shares(Compat::Fixed, 2, &[line.clone()]);
    assert!(fixed[0].0.is_nan() && fixed[0].1.is_nan());
    assert_eq!(shares(Compat::Hrc, 2, &[line])[0].0, 1.0);
}

#[test]
fn wtsd_is_showdown_given_the_flop() {
    // Seat 2 is all-in from the big blind and never acts; seat 0 shoves, seat 1 folds: seats
    // 0 and 2 see the flop and go to showdown.
    let shove = vec![a(0, 0, Raise), a(0, 1, Fold)];
    // Seat 0 bets the flop, seat 1 folds: seat 1 saw the flop, no showdown.
    let flop_fold = vec![a(0, 0, Call), a(0, 1, Check), a(1, 1, Check), a(1, 0, Raise), a(1, 1, Fold)];
    let fixed = shares(Compat::Fixed, 3, &[shove.clone(), flop_fold.clone()]);
    // Seat 0: two flops, two showdowns (against the all-in seat 2 in both). Seat 1: one flop,
    // no showdown. Seat 2, all-in without a decision: two flops, two showdowns.
    assert_eq!(fixed[0].2, 1.0);
    assert_eq!(fixed[1].2, 0.0);
    assert_eq!(fixed[2].2, 1.0);
    // HRC: a showdown needs two players who acted and did not fold, so the shove (seat 2 never
    // acts) is no showdown and seat 2 is never counted.
    let hrc = shares(Compat::Hrc, 3, &[shove, flop_fold]);
    assert_eq!(hrc[0].2, 0.0);
    assert!(hrc[2].2.is_nan());
}

#[test]
fn sampled_decision_uses_the_rule_of_every_decision() {
    // A frequency hit exactly: the running sum reaches 0.5 at the first action.
    let strategy = [0.5, 0.5];
    {
        let _guard = mode(Compat::Fixed);
        assert_eq!(sampled_action(&strategy, 0.5, theta_preflop::compat::mode()), 0);
        assert_eq!(sampled_action(&strategy, 0.25, theta_preflop::compat::mode()), 0);
        assert_eq!(sampled_action(&strategy, 0.75, theta_preflop::compat::mode()), 1);
    }
    let _guard = mode(Compat::Hrc);
    assert_eq!(sampled_action(&strategy, 0.5, theta_preflop::compat::mode()), 1);
    assert_eq!(sampled_action(&strategy, 0.25, theta_preflop::compat::mode()), 0);
    assert_eq!(sampled_action(&strategy, 0.75, theta_preflop::compat::mode()), 1);
}
