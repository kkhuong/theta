//! `load` of a Monte Carlo hand deals new hands with the same seed (the default is the same for every call), on one thread
//! too: until 2026-12-24 `threads: 1` started every `load` from the seed alone and dealt the first run's hands again.
//! Heads-up at 10 bb, no ante, both players locked all-in: the EV depends on the cards alone.

use serde_json::{json, Value};

fn ev(name: &str, args: Value) -> f64 {
    theta_api::call(name, &args)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .json["ev"][0]
        .as_f64()
        .unwrap()
}

#[test]
fn every_load_deals_new_hands() {
    let td = theta_runtime::tempdir::TempDir::new("mc-load-seed");
    let path = td.join("hand.theta");
    let path = path.to_str().unwrap();
    let all = "22+, A2s+, K2s+, Q2s+, J2s+, T2s+, 92s+, 82s+, 72s+, 62s+, 52s+, 42s+, 32s, A2o+, K2o+, Q2o+, J2o+, T2o+, 92o+, 82o+, 72o+, 62o+, 52o+, 42o+, 32o";
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 5000,
        "locks": [{"node": "", "action": 1, "range": all}, {"node": "[R1000]", "action": 1, "range": all}], "save": path});
    let more = json!({"path": path, "threads": 1, "iterations": 5000, "save": path});
    let mut evs = vec![ev("nash", hand.clone())];
    assert_eq!(evs[0], ev("nash", hand), "a seed repeats a new hand");
    for _ in 0..3 {
        evs.push(ev("load", more.clone()));
    }
    for i in 0..evs.len() {
        for j in 0..i {
            assert_ne!(
                evs[i], evs[j],
                "calls {j} and {i} dealt the same hands: {evs:?}"
            );
        }
    }
    // A run is still repeatable: the same file, the same call.
    let again = || {
        ev(
            "load",
            json!({"path": path, "threads": 1, "iterations": 5000}),
        )
    };
    assert_eq!(again(), again());
    // The state of a generator is taken as it is.
    let state = || {
        ev(
            "load",
            json!({"path": path, "threads": 1, "iterations": 5000, "rng_state": [1, 2, 3, 4]}),
        )
    };
    assert_eq!(state(), state());
}
