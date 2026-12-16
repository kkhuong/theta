//! The "Bunching" tab with HRC's bugs fixed (`compat::Fixed`), next to HRC mode on the same
//! hand and generator. The tests take turns ([`mode`]) because the setting is process-wide.

use theta_preflop::compat::{self, Compat};
use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard};

static MODE: Mutex<()> = Mutex::new(());

fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

fn bunching(m: Compat, node: &str, action: Option<u64>, samples: u64) -> Value {
    let path = format!("{}/../../fixtures/selfplay_3way_pko.hrcz", env!("CARGO_MANIFEST_DIR"));
    let mut args = json!({"path": path, "node": node, "samples": samples, "rng_state": [5, 6, 7, 8]});
    if let Some(action) = action {
        args["action"] = json!(action);
    }
    let _guard = mode(m);
    theta_api::call("bunching", &args).unwrap().json
}

fn sum(v: &Value) -> f64 {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum()
}

#[test]
fn every_player_holds_cards() {
    // Three players; the line is the button's first action, so HRC has dealt only his hand.
    for action in [0, 1] {
        let fixed = bunching(Compat::Fixed, "0", Some(action), 20_000);
        let hrc = bunching(Compat::Hrc, "0", Some(action), 20_000);
        let (f, h) = (&fixed["steps"][0], &hrc["steps"][0]);
        assert_eq!(f["unknown_cards"], 46, "the deck after three hands");
        assert_eq!(h["unknown_cards"], 50, "HRC: only the button's cards are out");
        // What is counted per rank adds up to the cards of the deck in every sample.
        assert!((sum(&f["remaining"]) - 46.0).abs() < 1e-9);
        assert!((sum(&h["remaining"]) - 50.0).abs() < 1e-9);
        assert_eq!(f["baseline_remaining"].as_f64().unwrap(), 4.0 * 46.0 / 52.0);
    }
}

#[test]
fn counter_counts_the_samples() {
    let fixed = bunching(Compat::Fixed, "0", Some(1), 1000);
    let hrc = bunching(Compat::Hrc, "0", Some(1), 1000);
    assert_eq!(fixed["samples"], 1000);
    assert_eq!(hrc["samples"], 1001);
    // The first row's "Samples Passed" ("Start of Hand").
    assert!(fixed["text"].as_str().unwrap().contains("\tStart of Hand\t\t\t\t1000\t52\n"));
    assert!(hrc["text"].as_str().unwrap().contains("\tStart of Hand\t\t\t\t1001\t52\n"));
}

#[test]
fn a_longer_line() {
    // Every action on the way to a node further down: the deck is 46 cards at every row.
    let fixed = bunching(Compat::Fixed, "1", Some(1), 5000);
    assert!(fixed["steps"].as_array().unwrap().len() >= 2, "{fixed}");
    for step in fixed["steps"].as_array().unwrap() {
        assert_eq!(step["unknown_cards"], 46);
        if step["passed"].as_u64().unwrap() > 0 {
            assert!((sum(&step["remaining"]) - 46.0).abs() < 1e-9);
        }
    }
}
