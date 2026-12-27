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

/// Which player gets which range, and which result: from a preflop tree to a known river solution, by seat. Two players
/// with very different ranges, small blind KK or 76o, big blind 33, on Ks8d4c2h2c with only an all-in: the polarized
/// player in position bets KK and bluffs as often as makes 33 indifferent, so he takes n (1 + B / (P + B)) of the pot
/// (n = 0.2, his share of nuts; P the pot, B behind) and the other the rest. With two dealt the small blind is in
/// position; the same call made by hand through `postflop_solve` gives the same. Swapped ranges, seats or results
/// would give the small blind the other share.
#[test]
fn each_seat_gets_the_value_of_its_own_range() {
    use theta_preflop::betting::{ActionKind, HandSetup};
    use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
    let setup = HandSetup::new(vec![200_000; 2], 10_000, 5_000, 0);
    let rules = theta_preflop::tree::TreeRules::General(Default::default());
    let mut solver = McSolver::new(setup, theta_preflop::nash::EquityModel::ChipEv { rake: None }, 2, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
    // The small blind raises (the smallest raise) KK and 76o, the big blind calls 33.
    let mut at = 0;
    for (kind, range) in [(ActionKind::Raise, &["KK", "76o"][..]), (ActionKind::Call, &["33"][..])] {
        let children = solver.nodes[at].decision().unwrap().children.clone();
        let action = (0..children.len())
            .filter(|&a| solver.nodes[children[a]].edge[0].kind == kind)
            .min_by_key(|&a| solver.nodes[children[a]].edge[0].amount)
            .unwrap();
        let mut played = vec![0.0; NUM_CLASSES];
        range.iter().for_each(|c| played[class_index(c).unwrap()] = 1.0);
        let NodeKind::Decision(d) = &mut solver.nodes[at].kind else { unreachable!() };
        d.lock(action, &played).unwrap();
        at = children[action];
    }
    let s = theta_preflop::realize::spots(&solver).unwrap().into_iter().find(|s| s.node == at).unwrap();
    let settings = Settings {
        bets: Bets { flop: vec![], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 2 },
        ..exact(3000)
    };
    let r = solve_heads_up(&s, &[("Ks8d4c2h2c".into(), 1.0)], &settings, &realize_solve_flop).unwrap();
    let share = |seat: usize| r.postflop[s.players.iter().position(|&p| p == seat).unwrap()];
    let (pot, behind) = (s.pot, s.behind[0]);
    let small_blind = 0.2 * (1.0 + behind / (pot + behind));
    assert!((share(0) - small_blind).abs() < 0.004, "small blind {}, not {small_blind}", share(0));
    assert!((share(1) - (1.0 - small_blind)).abs() < 0.004, "big blind {}, not {}", share(1), 1.0 - small_blind);
    let by_hand = theta_api::call(
        "postflop_solve",
        &serde_json::json!({"board": "Ks8d4c2h2c", "pot": pot, "ante": 0, "stack": behind, "oop_range": "33", "ip_range": "KK,76o",
                            "bets": {"river": {"bet": "a", "raise": ""}}, "accuracy": 0.05, "max_iterations": 3000, "threads": 1}),
    )
    .unwrap()
    .json;
    for (seat, who) in [(0, "ip"), (1, "oop")] {
        let v = by_hand["game_value"][who].as_f64().unwrap() / pot;
        assert!((share(seat) - v).abs() < 0.01, "seat {seat}: {} of the pot, {v} solved by hand", share(seat));
    }
    theta_api::call("postflop_close", &serde_json::json!({"handle": by_hand["handle"]})).unwrap();
}
