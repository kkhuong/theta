//! Stopping an operation before it has a result: while it builds its tree, the equity tables of
//! the enumerated engine, or loads a file (`theta_api::control`, `theta_preflop::interrupt`).
//!
//! The progress function runs on the thread of the operation, so a test can set the cancel flag
//! at the very moment a phase is reported and the outcome does not depend on timing.

use theta_api::control::{call_with, Control};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

const STOPPED: &str = "stopped before there was a result";

/// Runs the operation and sets its cancel flag when the phase `stop_at` begins (never with
/// `None`). Returns what the operation returned and the phases it reported, in order.
fn run(operation: &str, args: &Value, stop_at: Option<&'static str>) -> (Result<Value, String>, Vec<String>) {
    let control = Control::default();
    let cancel = control.cancel.clone();
    let phases: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = phases.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            let phase = p["phase"].as_str().unwrap_or("").to_string();
            if p["building"] == true {
                // A report of a phase before there is anything to show: the counters of a sampling at zero.
                assert_eq!((&p["deals"], &p["fraction"], &p["done"]), (&json!(0), &json!(0.0), &json!(false)));
                assert!(!p["status"].as_str().unwrap().is_empty());
            }
            if Some(phase.as_str()) == stop_at {
                cancel.store(true, Ordering::Relaxed);
            }
            let mut seen = seen.lock().unwrap();
            if seen.last() != Some(&phase) {
                seen.push(phase);
            }
        })),
        ..control
    };
    let out = call_with(operation, args, control).map(|o| o.json);
    let phases = phases.lock().unwrap().clone();
    (out, phases)
}

fn monte_carlo() -> Value {
    json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "engine": "monte_carlo", "threads": 1,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0]},
        "postflop": {"type": "basic"}, "abstraction": "classes", "iterations": 0,
    })
}

fn temp(name: &str) -> String {
    std::env::temp_dir().join(format!("pie-cancel-{}-{name}", std::process::id())).to_str().unwrap().to_string()
}

#[test]
fn building_a_monte_carlo_tree_can_be_stopped() {
    // Not stopped: the tree is built, and the result of a call that samples nothing is made.
    let (out, phases) = run("nash", &monte_carlo(), None);
    assert!(!out.unwrap()["nodes"].as_array().unwrap().is_empty());
    assert_eq!(phases, ["tree", "results"]);

    let (out, phases) = run("nash", &monte_carlo(), Some("tree"));
    assert_eq!(out.unwrap_err(), STOPPED);
    assert_eq!(phases, ["tree"]);

    // While the result of a hand that was only built is made: nothing is lost.
    let (out, phases) = run("nash", &monte_carlo(), Some("results"));
    assert_eq!(out.unwrap_err(), STOPPED);
    assert_eq!(phases, ["tree", "results"]);

    // A flag set before the call: nothing is built.
    let control = Control::default();
    control.cancel.store(true, Ordering::Relaxed);
    assert_eq!(call_with("nash", &monte_carlo(), control).unwrap_err(), STOPPED);
    // Without a control nothing can stop, and nothing is reported.
    assert!(theta_api::call("nash", &monte_carlo()).is_ok());
}

#[test]
fn a_sampling_that_is_stopped_keeps_its_result() {
    // Stopped while sampling, the run returns what it has, as before: the result is not given
    // up while it is made, whenever the flag was set.
    let mut args = monte_carlo();
    args["iterations"] = json!(100_000_000u64);
    let control = Control::default();
    let cancel = control.cancel.clone();
    let phases: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = phases.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            // The sampling of the whole tree reports the phase "tree" too, with deals.
            if p["deals"].as_u64() >= Some(25_000) {
                cancel.store(true, Ordering::Relaxed);
            }
            seen.lock().unwrap().push(format!("{}{}", p["phase"].as_str().unwrap(), if p["building"] == true { " (building)" } else { "" }));
        })),
        ..control
    };
    let out = call_with("nash", &args, control).unwrap().json;
    assert_eq!(out["cancelled"], true);
    assert!(out["iterations"].as_u64().unwrap() >= 25_000);
    assert!(!out["nodes"].as_array().unwrap().is_empty());
    let phases = phases.lock().unwrap();
    assert_eq!(phases[0], "tree (building)");
    assert!(phases[1..].iter().all(|p| p == "tree"), "{phases:?}");
}

#[test]
fn the_enumerated_engine_can_be_stopped_before_it_iterates() {
    let hand = json!({
        "stacks": [1500, 1200, 900, 2000], "big_blind": 100, "small_blind": 50, "ante": 10, "iterations": 3,
        "equity": {"model": "icm", "payouts": [50, 30, 20]},
    });
    let (out, phases) = run("nash", &hand, None);
    assert!(out.is_ok());
    assert_eq!(phases[..2], ["tree", "equities"]);
    for (stop_at, reported) in [("tree", vec!["tree"]), ("equities", vec!["tree", "equities"])] {
        let (out, phases) = run("nash", &hand, Some(stop_at));
        assert_eq!(out.unwrap_err(), STOPPED, "stopped at {stop_at}");
        assert_eq!(phases, reported);
    }
    // A Future Game Simulation values the end nodes while the tree is built, and stops with it.
    let fgs = json!({
        "stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "iterations": 1,
        "equity": {"model": "fgs", "payouts": [65, 35], "depth": 2},
    });
    let (out, phases) = run("nash", &fgs, Some("tree"));
    assert_eq!(out.unwrap_err(), STOPPED);
    assert_eq!(phases, ["tree"]);
}

#[test]
fn loading_a_hand_can_be_stopped() {
    let path = temp("load.hrcz");
    let mut args = monte_carlo();
    args["iterations"] = json!(20_000);
    args["save"] = json!(path);
    theta_api::call("nash", &args).unwrap();

    let load = json!({"path": path});
    let (out, phases) = run("load", &load, None);
    // Every deal passes the first decision.
    let deals = |result: &Value| result["nodes"][0]["visits"].as_u64().unwrap();
    assert_eq!(deals(&out.unwrap()), 20_000);
    assert_eq!(phases, ["loading", "tree", "results"]);
    for (stop_at, reported) in [("loading", vec!["loading"]), ("tree", vec!["loading", "tree"]), ("results", vec!["loading", "tree", "results"])] {
        let (out, phases) = run("load", &load, Some(stop_at));
        // The reading of the file names the file.
        assert!(out.unwrap_err().ends_with(STOPPED), "stopped at {stop_at}");
        assert_eq!(phases, reported);
    }
    // Loaded to sample on: stopped while sampling, it returns what it has and writes it.
    let saved = temp("load-more.hrcz");
    let control = Control::default();
    let cancel = control.cancel.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            if p["building"] != true && p["deals"].as_u64() >= Some(25_000) {
                cancel.store(true, Ordering::Relaxed);
            }
        })),
        ..control
    };
    let more = json!({"path": path, "iterations": 100_000_000u64, "threads": 1, "save": saved});
    let out = call_with("load", &more, control).unwrap().json;
    assert_eq!(out["cancelled"], true);
    let sampled = out["iterations"].as_u64().unwrap();
    assert!(sampled >= 25_000, "{sampled}");
    assert_eq!(deals(&out), 20_000 + sampled);
    assert_eq!(deals(&theta_api::call("load", &json!({"path": saved})).unwrap().json), 20_000 + sampled);

    // A postflop calculation made from the hand builds a tree as well.
    let from = json!({"path": path, "node": "R250, C", "board": "As9c7h", "abstraction": "strict", "iterations": 0});
    if theta_api::call("subtree_from", &from).is_ok() {
        let (out, phases) = run("subtree_from", &from, Some("tree"));
        assert_eq!(out.unwrap_err(), STOPPED);
        assert_eq!(phases.last().map(String::as_str), Some("tree"));
    }
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(saved);
}
