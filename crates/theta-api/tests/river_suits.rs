//! The "relaxed" river of a postflop calculation from the flop names the river card's suit in canonical suits
//! (`theta_preflop::abstraction::Rule::RiverRelaxedCanonical`), and HRC's does not. A saved calculation records the bucket count of
//! every node, so a file goes on with the rule it was solved with: Theta marks its own (`"pieRiverSuits": "canonical"` in the subtree
//! settings, which HRC ignores), a file without the mark keeps HRC's rule, and HRC refuses a marked file on its bucket counts.

use theta_runtime::tempdir::TempDir;
use theta_hrc::HrcSave;
use theta_api::call;
use theta_hrc::settings::RIVER_SUITS_KEY;
use theta_save::Save;
use serde_json::{json, Value};

/// The hand of [`calculation`] with HRC's rule.
const HRCS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/hrc_rules/river_suits.hrcz");

fn calculation(save: &str) -> Value {
    json!({
        "stacks": [500, 500], "big_blind": 100, "small_blind": 50, "ante": 0,
        "engine": "monte_carlo", "threads": 1, "iterations": 300, "rng_state": [11, 22, 33, 44],
        "postflop": {"type": "basic"}, "abstraction": "strict,relaxed,relaxed",
        "subtree": {"board": "AhAd7c", "start": "R250, C", "ranges": ["KhQh, KdQd", "9h8h, 9d8d"]},
        "save": save,
    })
}

/// Each player's river bucket count recorded in a file's settings.
fn river_counts(settings: &Value) -> Vec<i64> {
    let entry = &settings["engine"]["configuration"]["abstractions"][3];
    entry["effective"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect()
}

/// Saves the file solved on, in `to`.
fn goes_on(path: &str, to: &str) -> Value {
    let out = call("load", &json!({"path": path, "iterations": 300, "threads": 1, "rng_state": [5, 6, 7, 8], "save": to})).unwrap_or_else(|e| panic!("{path}: {e}")).json;
    assert_eq!(out["iterations"], 300);
    Save::read_file(to).unwrap().settings
}

#[test]
fn files_keep_the_river_rule_they_were_solved_with() {
    let dir = TempDir::new("river-suits");
    let own_file = dir.file("own.hrcz");
    call("nash", &calculation(&own_file)).unwrap();
    let [hrc, own] = [HRCS, &own_file].map(|f| Save::read_file(f).unwrap().settings);
    assert!(hrc["subtree"].get(RIVER_SUITS_KEY).is_none());
    assert_eq!(own["subtree"][RIVER_SUITS_KEY], "canonical");
    let (h, o) = (river_counts(&hrc), river_counts(&own));
    assert!(o.iter().zip(&h).all(|(o, h)| o < h), "Theta's {o:?}, HRC's {h:?}");

    // Both open and go on, each with its own rule, and are saved again as what they are.
    for (path, was) in [(HRCS, &hrc), (&own_file, &own)] {
        let again = goes_on(path, &dir.file("again.hrcz"));
        assert_eq!(again["subtree"].get(RIVER_SUITS_KEY), was["subtree"].get(RIVER_SUITS_KEY));
        assert_eq!(river_counts(&again), river_counts(was));
    }

    // What HRC makes of Theta's file: it reads HRC's rule and finds other counts.
    let mut as_hrc_reads = own.clone();
    as_hrc_reads["subtree"].as_object_mut().unwrap().remove(RIVER_SUITS_KEY);
    let config = theta_hrc::settings::abstraction_config(&as_hrc_reads).unwrap().unwrap();
    let error = theta_preflop::abstraction::build(&config, theta_preflop::abstraction::Registry::global()).err().unwrap();
    assert!(error.to_string().contains("Unexpected number of buckets"), "{error}");

    // A board where the rules do not differ in bucket counts: no mark, HRC can open it.
    let plain = dir.file("plain.hrcz");
    let mut other = calculation(&plain);
    other["subtree"]["board"] = json!("KcQc2h");
    other["subtree"]["ranges"] = json!(["AhKh, 8h7h", "9h8h, AsQs"]);
    call("nash", &other).unwrap();
    assert!(Save::read_file(&plain).unwrap().settings["subtree"].get(RIVER_SUITS_KEY).is_none());
}
