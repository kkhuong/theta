//! Stopping an operation before it has a result: while it builds its tree, the equity tables of
//! the enumerated engine, or loads a file (`theta_api::control`, `theta_preflop::interrupt`).
//!
//! The progress function runs on the thread of the operation, so a test can set the cancel flag
//! at the very moment a phase is reported and the outcome does not depend on timing.

use theta_runtime::tempdir::TempDir;
use theta_api::control::{call_with, Control};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0]},
        "postflop": {"type": "basic"}, "abstraction": "classes", "iterations": 0,
    })
}

/// Sets the flag a little later, in the middle of the work that was just reported: the work itself has to look.
fn set_soon(cancel: &Arc<AtomicBool>) {
    let (cancel, now) = (cancel.clone(), Instant::now());
    std::thread::spawn(move || {
        while now.elapsed() < Duration::from_millis(200) {
            std::thread::sleep(Duration::from_millis(20));
        }
        cancel.store(true, Ordering::Relaxed);
    });
}

fn temp(dir: &TempDir, name: &str) -> String {
    dir.file(name)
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

/// Whatever part of a call deals hears a stop, what comes after it is left out, and the answer says so and has what was dealt. (Each asks for hours of deals.)
#[test]
fn every_part_that_deals_can_be_stopped() {
    const HOURS: u64 = 20_000_000_000;
    let lock = json!({"node": 0, "action": 0, "range": "AA"});
    let later = json!({"iterate": {"iterations": HOURS}});
    for (part, more) in [
        ("the plain deals, and then a step", json!({"iterations": HOURS, "steps": [later.clone()]})),
        ("a step", json!({"steps": [{"iterate": {"iterations": 50_000}}, later.clone(), later]})),
        ("the deals before a nodelock", json!({"iterations": HOURS, "lock_after": HOURS, "locks": [lock]})),
        ("a new branch", json!({"add_branch": {"node": "", "action": "R400", "iterations": HOURS}})),
    ] {
        let mut args = monte_carlo();
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let control = Control::default();
        set_soon(&control.cancel);
        let out = call_with("nash", &args, control).unwrap_or_else(|e| panic!("{part}: {e}")).json;
        assert_eq!(out["cancelled"], true, "{part}");
        let dealt = out["iterations"].as_u64().unwrap();
        assert!(dealt > 0 && dealt < HOURS, "{part}: {dealt}");
    }
}

/// The rounds that find the ranges for flop values have no answer yet: a stop ends the call.
#[test]
fn the_rounds_before_flop_values_can_be_stopped() {
    let mut args = monte_carlo();
    args["iterations"] = json!(1_000);
    args["postflop"] = json!({"type": "leafnet", "rounds": 1, "round_iterations": 20_000_000_000u64, "cache_dir": ""});
    args.as_object_mut().unwrap().remove("abstraction");
    let control = Control::default();
    set_soon(&control.cancel);
    assert_eq!(call_with("nash", &args, control).unwrap_err(), STOPPED);
}

#[test]
fn the_enumerated_engine_can_be_stopped_before_it_iterates() {
    let hand = json!({
        "stacks": [1500, 1200, 900, 2000], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular", "iterations": 3,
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
        "stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 1,
        "equity": {"model": "fgs", "payouts": [65, 35], "depth": 2},
    });
    let (out, phases) = run("nash", &fgs, Some("tree"));
    assert_eq!(out.unwrap_err(), STOPPED);
    assert_eq!(phases, ["tree"]);
}

#[test]
fn loading_a_hand_can_be_stopped() {
    let dir = TempDir::new("cancel");
    let path = temp(&dir, "load.hrcz");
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
    let saved = temp(&dir, "load-more.hrcz");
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
}

/// Three players on the turn, more iterations than anybody waits for.
fn three_way(iterations: u64) -> Value {
    json!({
        "board": "Kc7d4h2s", "pot": 60, "iterations": iterations, "target_exploitability": 0, "device": "cpu", "ante": 0,
        "players": [{"name": "SB", "stack": 120, "range": "KQ,77"}, {"name": "BB", "stack": 120, "range": "KJ,44"}, {"name": "BTN", "stack": 120, "range": "AK,QJs"}],
        "bets": {"bet": [50, "a"], "raise": [100]},
    })
}

/// A solve of three players says how far it is and stops when told to, with what it has; being watched changes nothing of its numbers.
#[test]
fn a_solve_of_three_players_can_be_watched_and_stopped() {
    let told: Arc<Mutex<Vec<Value>>> = Arc::default();
    // Stopped at the report of this iteration.
    let watch = |stop: Option<u64>| {
        let (control, told) = (Control::default(), told.clone());
        let cancel = control.cancel.clone();
        Control { progress: Some(Arc::new(move |p: &Value| {
            told.lock().unwrap().push(p.clone());
            cancel.store(stop.is_some_and(|at| p["iterations"].as_u64() >= Some(at)), Ordering::Relaxed);
        })), ..control }
    };
    let started = Instant::now();
    let out = call_with("postflop_solve_multiway", &three_way(1_000_000), watch(Some(1))).unwrap().json;
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    assert_eq!(out["cancelled"], true);
    let done = out["iterations"].as_u64().unwrap();
    assert!((1..1_000_000).contains(&done) && out["players"][0]["ev"].is_number(), "{done}");
    let reports = std::mem::take(&mut *told.lock().unwrap());
    assert_eq!((&reports[0]["phase"], &reports[0]["building"]), (&json!("tree"), &json!(true)));
    let last = reports.last().unwrap();
    assert_eq!((&last["iterations"], &last["total"], &last["done"], &last["cancelled"]), (&json!(done), &json!(1_000_000), &json!(true), &json!(true)));
    assert!(last["fraction"].is_number() && last["exploitability_pct"].is_number() && last["status"].as_str().unwrap().contains("Iteration"), "{last}");

    let of = |out: Value| json!([out["players"], out["nodes"], out["iterations"], out["cancelled"]]);
    let watched = of(call_with("postflop_solve_multiway", &three_way(60), watch(None)).unwrap().json);
    assert_eq!(watched, of(theta_api::call("postflop_solve_multiway", &three_way(60)).unwrap().json));
    assert_eq!(watched[3], Value::Null);
    // Before its first iteration there is nothing to keep.
    let none = call_with("postflop_solve_multiway", &three_way(60), watch(Some(0)));
    assert_eq!(none.map(|o| o.json).unwrap_err(), STOPPED);
}

/// My Hands stops between two decisions, with the hands it has: it solved and explained every hand that was left after the cancel.
#[test]
fn my_hands_stops_with_what_it_has() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/my_hands.txt")).unwrap();
    let (out, _) = run("my_hands", &json!({"text": text}), Some("postflop"));
    let out = out.unwrap();
    assert_eq!(out["cancelled"], true);
    assert!(out["replays"].as_array().unwrap().len() < 3 && out["notes"].to_string().contains("stopped: "), "{}", out["notes"]);
}

/// The models of trust the read are measured against an equilibrium that is solved first: a stop ends that solve too.
#[test]
fn the_solve_before_the_models_can_be_stopped() {
    let hand = json!({
        "stacks": [1500, 1500, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 1_000_000, "threads": 2,
        "tree": {"type": "push_fold"}, "models": {"seats": {"BB": "station"}, "hero": "SB"},
    });
    let control = Control::default();
    let cancel = control.cancel.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            if p["phase"] == "equilibrium" {
                set_soon(&cancel);
            }
        })),
        ..control
    };
    let out = call_with("preflop_trust", &json!({"hand": hand, "sweep": true}), control);
    assert_eq!(out.map(|o| o.json).unwrap_err(), STOPPED);
}

/// A report that is stopped while its second flop is still being built is the report of the first.
#[test]
fn a_stopped_report_keeps_the_flops_it_has() {
    let args = json!({
        "spot": {"pot": 10, "stack": 20, "ante": 0, "oop_range": "AA,KK,QJs", "ip_range": "QQ,JJ,AK", "max_iterations": 20, "bets": {"flop": {"bet": "50"}}},
        "flops": ["Ks7d2c", "9s8s7s", "AsKd3c"], "refresh": true, "device": "cpu",
    });
    let control = Control::default();
    let cancel = control.cancel.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            if p["status"].as_str().is_some_and(|s| s.starts_with("flop 2/3")) {
                cancel.store(true, Ordering::Relaxed);
            }
        })),
        ..control
    };
    let out = call_with("postflop_report", &args, control).unwrap().json;
    assert_eq!((&out["cancelled"], out["flops"].as_array().map(Vec::len)), (&json!(true), Some(1)), "{out}");
}

/// One iteration of a wide flop is long: a stop in the first one does not wait for its end.
#[test]
fn the_first_iteration_of_three_players_can_be_given_up() {
    for soon in [true, false] {
        give_up_a_wide_flop(soon);
    }
}

/// `soon`: a little into the iteration; else before it begins.
fn give_up_a_wide_flop(soon: bool) {
    let wide = "55+,A8s+,KTs+,QJs,AJo+";
    let flop = json!({
        "board": "Ks7d2c", "pot": 60, "ante": 0, "iterations": 1000, "bets": {"bet": [50, "a"], "raise": []},
        "players": [{"name": "SB", "stack": 400, "range": wide}, {"name": "BB", "stack": 400, "range": wide}, {"name": "BTN", "stack": 400, "range": wide}],
    });
    let control = Control::default();
    let (cancel, asked) = (control.cancel.clone(), Arc::new(Mutex::new(None)));
    let at = asked.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            if p["iterations"] == 0 && at.lock().unwrap().is_none() && p["building"] != true {
                *at.lock().unwrap() = Some(Instant::now());
                if soon { set_soon(&cancel) } else { cancel.store(true, Ordering::Relaxed) }
            }
        })),
        ..control
    };
    let out = call_with("postflop_solve_multiway", &flop, control);
    assert_eq!(out.map(|o| o.json).unwrap_err(), STOPPED);
    let took = asked.lock().unwrap().expect("the solve said that it begins").elapsed();
    assert!(took.as_secs() < 20, "{took:?}");
}

/// One seed on one thread is one answer, whoever asks: a job, a request over HTTP that can be stopped, or a plain call.
#[test]
fn a_sampling_that_is_watched_deals_what_a_plain_one_deals() {
    let args = json!({
        "stacks": [2500, 2500, 2500, 2500], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular", "engine": "monte_carlo", "threads": 1, "seed": 7,
        "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "3x", "all-in"]}, "iterations": 60_000,
        "solve_branch": {"node": 1, "iterations": 60_000},
    });
    let plain = theta_api::call("nash", &args).unwrap().json;
    let (watched, _) = run("nash", &args, None);
    let watched = watched.unwrap();
    assert_eq!(plain["iterations"], 60_000);
    assert_eq!(plain["ev"], watched["ev"]);
    assert!(plain["nodes"] == watched["nodes"], "the strategies are others");
}

/// A best size that is stopped ranks only flops it has at every size, and says that it was stopped.
#[test]
fn a_stopped_best_size_ranks_what_it_measured() {
    let spot = json!({"pot": 10, "stack": 10, "ante": 0, "oop_range": "AA,KK,AK", "ip_range": "QQ,JJ,AK", "accuracy": 5, "max_iterations": 25, "bets": {"turn": {"bet": ""}, "river": {"bet": ""}}});
    let args = json!({"spot": spot, "flops": ["As8s3d", "Kd7h2c", "QsJs4h"], "sizes": [33, 100], "threads": 1});
    for stop_at in ["(1 of 2)", "(2 of 2)"] {
        let control = Control::default();
        let cancel = control.cancel.clone();
        let (seen, looks) = (Arc::new(Mutex::new(0)), 2);
        let progress = Arc::new(move |p: &Value| {
            let mut seen = seen.lock().unwrap();
            *seen += i32::from(p["status"].as_str().is_some_and(|s| s.contains(stop_at)));
            if *seen >= looks {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        match call_with("postflop_best_size", &args, Control { progress: Some(progress), ..control }) {
            Ok(out) => {
                let flops = out.json["flops"].as_array().unwrap();
                assert!(out.json["cancelled"] == true && !flops.is_empty() && flops.iter().all(|f| f["sizes"].as_array().unwrap().len() == 2), "{stop_at}: {}", out.json);
            }
            Err(e) => assert_eq!(e, STOPPED, "{stop_at}"),
        }
    }
}

/// A trusted read of a hand that is not to be solved is the hand as it is, not one that was stopped.
#[test]
fn a_trusted_read_without_iterations_is_an_answer() {
    let hand = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 0, "models": {"seats": {"BB": "station"}, "hero": "SB"}});
    let out = theta_api::call("preflop_trust", &json!({"hand": hand, "trust": 0.5})).unwrap().json;
    assert_eq!((&out["cancelled"], &out["trust"], &out["result"]["iterations"]), (&json!(false), &json!(0.5), &json!(0)));
}
