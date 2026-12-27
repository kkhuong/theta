//! `postflop_solve_multiway` with `algorithm: mccfr` (external sampling), three and four players: the values add up
//! to the pot, the result is close to the full-width solve, the same run repeats, and ranges without a deal are an
//! error, not a hang.

use serde_json::{json, Value};
use theta_api::postflop::multiway::solve;

fn players(n: usize) -> Value {
    let all = [("SB", 100, "KK,QQ,65s,AK"), ("BB", 100, "QQ,AK,KQ,JTs"), ("CO", 60, "AA,T9s,77,AQ"), ("BTN", 100, "77,KJs,22,A5s")];
    json!(all[..n].iter().map(|(name, stack, range)| json!({"name": name, "stack": stack, "range": range})).collect::<Vec<_>>())
}

fn args(n: usize, algorithm: &str, iterations: u32) -> Value {
    json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 40, "ante": 0, "players": players(n),
        "bets": {"bet": [50], "raise": [], "allin": true},
        "algorithm": algorithm, "compress": false, "isomorphism": false, "mccfr_samples": 2000,
        "iterations": iterations, "check_every": iterations, "threads": 1,
    })
}

fn evs(r: &Value, n: usize) -> Vec<f64> {
    (0..n).map(|p| r["players"][p]["ev"].as_f64().unwrap()).collect()
}

#[test]
fn mccfr_three_and_four_players() {
    for n in [3, 4] {
        let a = solve(args(n, "mccfr", 40)).unwrap();
        let ev = evs(&a, n);
        assert!((ev.iter().sum::<f64>() - 40.0).abs() < 1e-3, "{n} players: values add up to the pot: {ev:?}");
        // The same run repeats (a fixed seed).
        assert_eq!(evs(&solve(args(n, "mccfr", 40)).unwrap(), n), ev, "{n} players");
        // Close to the full-width solve, and not far from equilibrium.
        let full = evs(&solve(args(n, "dcfr", 300)).unwrap(), n);
        for p in 0..n {
            assert!((ev[p] - full[p]).abs() < 2.0, "{n} players, player {p}: mccfr {} vs full width {}", ev[p], full[p]);
            let g = a["players"][p]["best_response_gain"].as_f64().unwrap();
            assert!(g > -1e-3 && g < 3.0, "{n} players, player {p}: gain {g}");
        }
    }
}

/// Three players whose ranges hold only the same two cards (the last two kings): no deal exists. Until 2026-12-22
/// MCCFR's rejection sampling looked for one forever, and the full-width solve gave values that are not numbers.
#[test]
fn ranges_without_a_deal_are_an_error() {
    for algorithm in ["mccfr", "dcfr"] {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut a = args(3, algorithm, 2);
            a["board"] = json!("Kc Kd 7h 4s 2c");
            for p in 0..3 {
                a["players"][p]["range"] = json!("KK");
            }
            let _ = tx.send(solve(a));
        });
        let r = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("the solve returns (MCCFR looked for a deal forever)");
        let e = r.expect_err("an error");
        assert!(e.contains("no three hands can be dealt together on this board"), "{e}");
    }
}

/// MCCFR does not model bunching: asked for both, the solve says so (until 2026-12-22 the sampling asserted: a panic).
#[test]
fn mccfr_with_bunching_is_refused() {
    let mut a = args(3, "mccfr", 2);
    a["bunching"] = json!({"default": "8max", "in_pot": ["CO", "BTN", "BB"], "depth_bb": 40});
    for (p, name) in ["BB", "CO", "BTN"].iter().enumerate() {
        a["players"][p]["name"] = json!(name);
    }
    let r = std::panic::catch_unwind(|| theta_api::call("postflop_solve_multiway", &a));
    let e = r.expect("no panic").expect_err("an error");
    assert!(e.contains("bunching"), "{e}");
}

/// MCCFR on the turn (a chance node: the river card is sampled among the cards no player holds): the values add up to
/// the pot and are close to the full-width solve's.
#[test]
fn mccfr_on_the_turn() {
    let turn = |algorithm: &str, iterations: u32| {
        let mut a = args(3, algorithm, iterations);
        a["board"] = json!("Kc Qd 7h 4s");
        a["bets"] = json!({"bet": [50], "raise": [], "allin": false});
        a["mccfr_samples"] = json!(500);
        evs(&solve(a).unwrap(), 3)
    };
    let (m, full) = (turn("mccfr", 40), turn("dcfr", 200));
    assert!((m.iter().sum::<f64>() - 40.0).abs() < 1e-3, "{m:?}");
    for p in 0..3 {
        assert!((m[p] - full[p]).abs() < 2.0, "player {p}: mccfr {} vs full width {}", m[p], full[p]);
    }
}
