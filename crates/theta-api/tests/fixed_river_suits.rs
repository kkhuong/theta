//! HRC bug fixed: the "relaxed" river of a postflop calculation from the
//! flop now names the river card's suit in canonical suits
//! (`theta_preflop::abstraction::Rule::RiverRelaxedCanonical`). A saved
//! calculation records the bucket count of every node, so the rule a file
//! was solved with must stay the rule it is continued with: the port marks
//! its own files (`"pieRiverSuits": "canonical"` in the subtree settings,
//! which HRC ignores), files without the mark keep HRC's rule in either
//! mode, and HRC refuses a marked file on its bucket counts.
//!
//! One test: it switches the process-wide compatibility mode to write a file
//! as HRC would.

use theta_hrc::HrcSave;
use theta_api::call;
use theta_preflop::compat::{self, Compat};
use theta_hrc::settings::RIVER_SUITS_KEY;
use theta_save::Save;
use serde_json::{json, Value};

fn temp(name: &str) -> String {
    std::env::temp_dir().join(format!("pie-river-suits-{}-{name}.hrcz", std::process::id())).to_str().unwrap().to_string()
}

fn calculation(save: &str) -> Value {
    json!({
        "stacks": [3000, 3000], "big_blind": 100, "small_blind": 50,
        "engine": "monte_carlo", "threads": 1, "iterations": 1500, "rng_state": [11, 22, 33, 44],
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

/// Loads a file and solves it further, as `pie load` does.
fn continues(path: &str) -> Result<Value, String> {
    call("load", &json!({"path": path, "iterations": 300, "threads": 1, "rng_state": [5, 6, 7, 8]})).map(|o| o.json)
}

#[test]
fn files_keep_the_river_rule_they_were_solved_with() {
    let (hrc_file, fixed_file) = (temp("hrc"), temp("fixed"));

    // As HRC writes it (the port in HRC mode writes the same file).
    compat::set(Compat::Hrc);
    call("nash", &calculation(&hrc_file)).unwrap();
    compat::set(Compat::Fixed);
    call("nash", &calculation(&fixed_file)).unwrap();

    let hrc = Save::read_file(&hrc_file).unwrap();
    let fixed = Save::read_file(&fixed_file).unwrap();
    assert!(hrc.settings["subtree"].get(RIVER_SUITS_KEY).is_none());
    assert_eq!(fixed.settings["subtree"][RIVER_SUITS_KEY], "canonical");
    let (h, f) = (river_counts(&hrc.settings), river_counts(&fixed.settings));
    assert!(f.iter().zip(&h).all(|(f, h)| f < h), "fixed {f:?}, HRC {h:?}");

    // Both open and go on in either mode, each with its own rule.
    for mode in [Compat::Fixed, Compat::Hrc] {
        compat::set(mode);
        for path in [&hrc_file, &fixed_file] {
            let out = continues(path).unwrap_or_else(|e| panic!("{mode:?} {path}: {e}"));
            assert_eq!(out["iterations"], 300);
        }
    }
    compat::set(Compat::Fixed);

    // Saving a loaded HRC file again keeps it HRC's: no mark, HRC's counts.
    let resaved = temp("resaved");
    call("load", &json!({"path": hrc_file, "iterations": 300, "threads": 1, "save": resaved})).unwrap();
    let again = Save::read_file(&resaved).unwrap();
    assert!(again.settings["subtree"].get(RIVER_SUITS_KEY).is_none());
    assert_eq!(river_counts(&again.settings), h);

    // What HRC makes of the port's file: it reads HRC's rule and finds other counts.
    let mut as_hrc_reads = fixed.settings.clone();
    as_hrc_reads["subtree"].as_object_mut().unwrap().remove(RIVER_SUITS_KEY);
    let config = theta_hrc::settings::abstraction_config(&as_hrc_reads).unwrap().unwrap();
    let error = theta_preflop::abstraction::build(&config, theta_preflop::abstraction::Registry::global()).err().unwrap();
    assert!(error.contains("Unexpected number of buckets"), "{error}");

    // A board where the rules do not differ in bucket counts: no mark, HRC can open it.
    let plain = temp("plain");
    let mut other = calculation(&plain);
    other["subtree"]["board"] = json!("KcQc2h");
    other["subtree"]["ranges"] = json!(["AhKh, 8h7h", "9h8h, AsQs"]);
    call("nash", &other).unwrap();
    assert!(Save::read_file(&plain).unwrap().settings["subtree"].get(RIVER_SUITS_KEY).is_none());

    for path in [hrc_file, fixed_file, resaved, plain] {
        let _ = std::fs::remove_file(path);
    }
}
