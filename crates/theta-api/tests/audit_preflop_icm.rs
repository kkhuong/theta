//! Preflop / ICM audit, 2026-12-22: Monte Carlo EVs after locks.

use serde_json::{json, Value};

/// theta's own behaviour, as users get it: `cargo test` sets THETA_COMPAT=hrc (.cargo/config.toml).
fn fixed() {
    std::env::remove_var("THETA_COMPAT");
}

fn nash(args: Value) -> Value {
    fixed();
    theta_api::call("nash", &args).unwrap().json
}

/// The seats' EVs of a Monte Carlo solve with locks applied after `lock_after` deals are those of the locked game:
/// the deals before the locks were played in another game. A small blind locked to fold every hand loses its small
/// blind on every deal after the locks.
#[test]
fn mc_ev_after_locks_counts_only_the_locked_game() {
    for threads in [1, 2] {
        let out = nash(json!({
            "stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo",
            "iterations": 20000, "lock_after": 20000, "seed": 3, "threads": threads,
            "locks": [{"node": 0, "action": 0, "range": "100.0%"}],
        }));
        assert_eq!(out["nodes"][0]["actions"][0]["action"], "F, X", "{}", out["nodes"][0]);
        let ev: Vec<f64> = out["ev"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        // Within 0.001 (old code: 9.738): that the locked hand plays its lock exactly is mc_a_locked_hand_plays_its_lock.
        assert!((ev[0] - 9.5).abs() < 1e-3 && (ev[1] - 10.5).abs() < 1e-3, "threads {threads}: ev {ev:?}, want [9.5, 10.5]");
    }
}

/// A hand whose every action is locked plays its lock on every deal: a small blind locked to fold every hand gets
/// exactly 9.5 big blinds (until 2026-12-22 the sampling explored it, so it jammed or limped now and then: 9.5005).
#[test]
fn mc_a_locked_hand_plays_its_lock() {
    for threads in [1, 2] {
        let out = nash(json!({
            "stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo",
            "iterations": 20000, "lock_after": 20000, "seed": 3, "threads": threads,
            "locks": [{"node": 0, "action": 0, "range": "100.0%"}],
        }));
        let ev: Vec<f64> = out["ev"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!((ev[0] - 9.5).abs() < 1e-9 && (ev[1] - 10.5).abs() < 1e-9, "threads {threads}: ev {ev:?}, want [9.5, 10.5]");
    }
}

/// Hands the engine cannot set up are refused with a message, not a panic.
#[test]
fn bad_tables_are_refused() {
    for (what, args) in [
        ("one player", json!({"stacks": [10], "big_blind": 1, "small_blind": 0.5, "ante": 0})),
        ("eleven players", json!({"stacks": vec![10; 11], "big_blind": 1, "small_blind": 0.5, "ante": 0})),
        ("no big blind", json!({"stacks": [10, 10, 10], "big_blind": 0, "small_blind": 0, "ante": 0})),
        ("negative stack", json!({"stacks": [10, -5, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0})),
        ("negative ante", json!({"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": -1, "ante_type": "regular"})),
    ] {
        fixed();
        let got = std::panic::catch_unwind(|| theta_api::call("nash", &args));
        match got {
            Ok(Err(_)) => {}
            Ok(Ok(out)) => panic!("{what}: solved, ev {}", out.json["ev"]),
            Err(_) => panic!("{what}: panicked"),
        }
    }
}

/// Locks with nothing dealt after them: the EVs stay those of the deals there are (not zeros).
#[test]
fn mc_locks_without_more_deals_keep_the_evs() {
    let out = nash(json!({
        "stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo",
        "iterations": 0, "lock_after": 20000, "seed": 3, "threads": 1,
        "locks": [{"node": 0, "action": 0, "range": "100.0%"}],
    }));
    let ev: Vec<f64> = out["ev"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!((ev[0] + ev[1] - 20.0).abs() < 1e-9 && ev[0] > 9.0, "ev {ev:?}");
}

/// A straddle is posted by a seat that is not a blind: tables too short for one are refused with a message, not
/// solved with a blind posting the straddle (or a panic: a double straddle heads-up made seat 2 act first).
#[test]
fn straddles_need_seats_besides_the_blinds() {
    for (players, skip_sb, straddle, ok) in [
        (2, false, "single", false),
        (2, false, "double", false),
        (2, false, "button", false),
        (3, false, "single", true),
        (3, false, "double", false),
        (3, false, "button", true),
        (4, false, "double", true),
        (2, true, "single", true),
        (2, true, "double", false),
        (3, true, "double", true),
    ] {
        fixed();
        let args = json!({"stacks": vec![20; players], "big_blind": 1, "small_blind": 0.5, "ante": 0, "skip_sb": skip_sb,
                          "straddle": straddle, "iterations": 0});
        let got = std::panic::catch_unwind(|| theta_api::call("nash", &args));
        match got {
            Err(_) => panic!("{players} players, skip_sb {skip_sb}, {straddle}: panicked"),
            Ok(r) => assert_eq!(r.is_ok(), ok, "{players} players, skip_sb {skip_sb}, {straddle}: {:?}", r.err()),
        }
    }
}
