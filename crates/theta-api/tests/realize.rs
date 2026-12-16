//! Equity realization with real flop solves: theta-preflop's `realize` with the flop solver
//! theta-api gives it (theta-postflop's `realize::solve_flop_evs`). These were theta-realize's
//! unit tests (refactor phase 2); theta-preflop's own tests use a stub solver.

use theta_api::realize_solve_flop;
use theta_preflop::hands::{class_index, NUM_CLASSES};
use theta_preflop::realize::{solve_heads_up, Bets, Settings, Spot};

fn spot(ip: &[&str], oop: &[&str], pot: f64, behind: f64) -> Spot {
    let reach = |names: &[&str]| {
        let mut r = vec![0.0; NUM_CLASSES];
        for n in names {
            r[class_index(n).unwrap()] = 1.0;
        }
        r
    };
    // Seat 0 in position against the big blind (seat 7 of 8).
    Spot {
        node: 0,
        path: "toy".into(),
        players: vec![0, 7],
        order: vec![1, 0],
        pot,
        behind: vec![behind, behind],
        reach: vec![reach(ip), reach(oop)],
        frequency: 1.0,
    }
}

fn exact(max_iterations: u32) -> Settings {
    Settings { flops: 1, target_pct: 0.05, max_iterations, floor: 0.0, ..Default::default() }
}

/// Without any bet postflop play is the check-down: R = 1 for every hand.
#[test]
fn no_bets_is_the_check_down() {
    let s = spot(&["AKs", "QJo", "77"], &["T9s", "A5o", "KQo", "22"], 5.5, 17.0);
    let settings = Settings {
        bets: Bets { flop: vec![], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: false, cap: 1 },
        ..exact(20)
    };
    let r = solve_heads_up(&s, &[("Kc9d5h".into(), 1.0)], &settings, &realize_solve_flop).unwrap();
    for p in 0..2 {
        assert!(r.delta[p].iter().all(|d| d.abs() < 1e-6), "{:?}", r.delta[p]);
        assert!((r.postflop[p] - r.checkdown[p]).abs() < 1e-6);
    }
    // Means per own hand (card removal makes them add up to about 1, not exactly).
    assert!((r.checkdown[0] + r.checkdown[1] - 1.0).abs() < 0.02, "{:?}", r.checkdown);
}

/// A river where the answer is known: IP holds the nuts (KK, a full house on Ks8d4c2h2c,
/// 3 combos) or air (76o, 12 combos), OOP a bluff catcher (33). Pot 10, all-in 10 behind.
/// IP bets every nut hand and bluffs n B/(P+B); OOP calls P/(P+B) of the time:
/// IP's EV = n P (1 + B/(P+B)) = 0.2 * 10 * 1.5 = 3 (check-down: 2). KK realizes 1.5 times its
/// equity, 76o nothing, 33 gives up a tenth of the pot.
#[test]
fn polarized_river_matches_the_known_solution() {
    let s = spot(&["KK", "76o"], &["33"], 10.0, 10.0);
    let settings = Settings {
        bets: Bets { flop: vec![], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 2 },
        ..exact(3000)
    };
    let r = solve_heads_up(&s, &[("Ks8d4c2h2c".into(), 1.0)], &settings, &realize_solve_flop).unwrap();
    let kk = class_index("KK").unwrap();
    let air = class_index("76o").unwrap();
    let catcher = class_index("33").unwrap();
    assert!((r.checkdown[0] - 0.2).abs() < 1e-6, "{:?}", r.checkdown);
    assert!((r.postflop[0] - 0.3).abs() < 0.003, "{:?}", r.postflop);
    assert!((r.postflop[1] - 0.7).abs() < 0.003, "{:?}", r.postflop);
    assert!((r.delta[0][kk] - 0.5).abs() < 0.01, "{}", r.delta[0][kk]);
    assert!(r.delta[0][air].abs() < 0.01, "{}", r.delta[0][air]);
    assert!((r.delta[1][catcher] + 0.1).abs() < 0.003, "{}", r.delta[1][catcher]);
}
