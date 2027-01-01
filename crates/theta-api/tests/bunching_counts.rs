//! What the "Bunching" tab counts: every player holds cards, and the samples are those asked for.

use serde_json::{json, Value};

fn bunching(node: &str, action: Option<u64>, samples: u64) -> Value {
    let path = format!("{}/../../fixtures/selfplay_3way_pko.hrcz", env!("CARGO_MANIFEST_DIR"));
    let mut args = json!({"path": path, "node": node, "samples": samples, "rng_state": [5, 6, 7, 8]});
    if let Some(action) = action {
        args["action"] = json!(action);
    }
    theta_api::call("bunching", &args).unwrap().json
}

fn sum(v: &Value) -> f64 {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum()
}

#[test]
fn every_player_holds_cards() {
    // Three players, and the line is the button's first action. (HRC has dealt only his hand.)
    for action in [0, 1] {
        let step = &bunching("0", Some(action), 20_000)["steps"][0];
        assert_eq!(step["unknown_cards"], 46, "the deck after three hands");
        // What is counted per rank adds up to the cards of the deck in every sample.
        assert!((sum(&step["remaining"]) - 46.0).abs() < 1e-9);
        assert_eq!(step["baseline_remaining"].as_f64().unwrap(), 4.0 * 46.0 / 52.0);
    }
}

#[test]
fn counter_counts_the_samples() {
    let counted = bunching("0", Some(1), 1000);
    assert_eq!(counted["samples"], 1000);
    // The first row's "Samples Passed" ("Start of Hand").
    assert!(counted["text"].as_str().unwrap().contains("\tStart of Hand\t\t\t\t1000\t52\n"));
}

#[test]
fn a_longer_line() {
    // Every action on the way to a node further down: the deck is 46 cards at every row.
    let counted = bunching("1", Some(1), 5000);
    assert!(counted["steps"].as_array().unwrap().len() >= 2, "{counted}");
    for step in counted["steps"].as_array().unwrap() {
        assert_eq!(step["unknown_cards"], 46);
        if step["passed"].as_u64().unwrap() > 0 {
            assert!((sum(&step["remaining"]) - 46.0).abs() < 1e-9);
        }
    }
}
