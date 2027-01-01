//! The size of a tree as HRC estimates it, and watching and stopping the
//! sampling of the Monte Carlo engine.
//!
//! HRC's numbers come from its own `TreeMemoryEstimate`, run by
//! `re/harness/compare_memory.py` on the same hands and files.

use theta_api::control::{call_with, Control};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

fn fixture(name: &str) -> String {
    format!("{}/../../fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// The hand of `mc_hu_postflop_basic.json`: heads-up, 20 big blinds, betting on every street.
fn postflop_hand() -> Value {
    json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0],
                 "allow_sb_complete": true},
        "postflop": {"type": "basic"}, "abstraction": "classes", "check_nodes": "fold_tree",
    })
}

/// Decisions and bytes per street, then the end nodes.
fn sizes(memory: &Value) -> (Vec<u64>, Vec<u64>) {
    let mut parts: Vec<&Value> = ["preflop", "flop", "turn", "river"].iter().map(|s| &memory["streets"][s]).collect();
    parts.push(&memory["ends"]);
    let number = |v: &Value| v.as_u64().unwrap();
    (parts.iter().map(|p| number(p.get("decisions").or(p.get("nodes")).unwrap())).collect(), parts.iter().map(|p| number(&p["bytes"])).collect())
}

#[test]
fn tree_size_as_hrc_estimates_it() {
    // HRC's tree page for this hand (McTreeBuilder walking the tree's description).
    let hrc = (vec![6, 32, 112, 274, 613], vec![55192, 135624, 445536, 1046944, 196108]);
    let mut args = postflop_hand();
    args["estimate_only"] = json!(true);
    let out = theta_api::call("nash", &args).unwrap();
    assert_eq!(out.json["estimate_only"], true);
    assert!(out.json.get("nodes").is_none());
    let memory = &out.json["memory"];
    assert_eq!(sizes(memory), hrc);
    assert_eq!(memory["decisions"], 424);
    assert_eq!(memory["bytes"], 1879404);
    assert_eq!(memory["size"], "0.00GB");
    assert!(memory.get("allocated_bytes").is_none());
    // The text leads with what this program needs; HRC's page follows as a reference.
    assert!(out.text.starts_with("Memory this program needs: "), "{}", out.text);
    let hrc_page = "\nHRC's estimate of the same tree, for reference:\nTotal Nodes: 424\nTotal Tree Size: 0.00GB\nPreflop:\n\t0.00GB, 6 nodes\n";
    assert!(out.text.contains(hrc_page), "{}", out.text);

    // The solved hand reports the same, and what this program allocated for it.
    let mut args = postflop_hand();
    args["iterations"] = json!(200);
    let solved = theta_api::call("nash", &args).unwrap();
    assert_eq!(sizes(&solved.json["memory"]), hrc);
    assert!(solved.json["memory"]["allocated_bytes"].as_u64().unwrap() > 1_000_000);

    // Only the Monte Carlo engine has such trees.
    let enumerated = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "estimate_only": true});
    assert!(theta_api::call("nash", &enumerated).unwrap_err().contains("monte_carlo"));
}

/// `memory.own` of `estimate_only` against `memory.own` of the tree built from the same
/// arguments: what is predicted on the walk must be what is measured, per street and in total.
/// Returns (this program's bytes, HRC's estimate).
fn predicted_is_measured(name: &str, hand: &Value) -> (u64, u64) {
    let mut args = hand.clone();
    args["engine"] = json!("monte_carlo");
    args["threads"] = json!(1);
    args["estimate_only"] = json!(true);
    let predicted = theta_api::call("nash", &args).unwrap_or_else(|e| panic!("{name}: {e}")).json["memory"].clone();
    args["estimate_only"] = json!(false);
    args["iterations"] = json!(30);
    let measured = theta_api::call("nash", &args).unwrap_or_else(|e| panic!("{name}: {e}")).json["memory"].clone();
    assert_eq!(predicted["own"]["measured"], false, "{name}");
    assert_eq!(measured["own"]["measured"], true, "{name}");
    let mut expected = measured["own"].clone();
    expected["measured"] = json!(false);
    assert_eq!(predicted["own"], expected, "{name}");
    assert_eq!(predicted["tables"], measured["tables"], "{name}");
    assert_eq!(predicted["total"], measured["total"], "{name}");
    let own = measured["own"]["bytes"].as_u64().unwrap();
    assert_eq!(measured["allocated_bytes"], own, "{name}");
    let parts: u64 = ["preflop", "flop", "turn", "river"].iter().map(|s| measured["own"]["streets"][s]["bytes"].as_u64().unwrap()).sum();
    assert_eq!(parts + measured["own"]["ends"]["bytes"].as_u64().unwrap(), own, "{name}");
    assert_eq!(measured["total"]["bytes"].as_u64().unwrap(), own + measured["tables"]["bytes"].as_u64().unwrap(), "{name}");
    // HRC's own figures are the same on both sides, and neither is this program's. (HRC's tree
    // page knows no frequency locks; its estimate over the built nodes does, so those differ.)
    let keys: &[&str] = if hand.get("frequency_locks").is_some() { &["decisions", "ends"] } else { &["decisions", "bytes", "size", "streets", "ends"] };
    for &key in keys {
        assert_eq!(predicted[key], measured[key], "{name}: {key}");
    }
    (own, measured["bytes"].as_u64().unwrap())
}

#[test]
fn own_bytes_are_predicted_to_the_byte() {
    let simple = json!({"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true});
    let hu = json!({"stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0});
    let with = |base: &Value, more: Value| {
        let mut args = base.clone();
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    let scripts = [include_str!("../../theta-script/tests/scripts/positions.js"), include_str!("../../theta-script/tests/scripts/potmath.js")];
    let mut hands = vec![
        ("push or fold, 2 players", hu.clone()),
        ("push or fold, 4 players", json!({"stacks": [1500, 900, 2200, 1200], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular"})),
        ("push or fold, 6 players, ICM", json!({"stacks": [1500, 900, 2200, 1200, 800, 3000], "big_blind": 200, "small_blind": 100, "ante": 0,
            "equity": {"model": "icm", "payouts": [50, 30, 20]}})),
        ("push or fold, 5 players, 3 per pot", json!({"stacks": [1500, 900, 2200, 1200, 800], "big_blind": 200, "small_blind": 100, "ante": 0, "max_active": 3})),
        ("simple", with(&hu, json!({"tree": simple, "check_nodes": "fold_tree"}))),
        ("simple, 3 players", json!({"stacks": [4000, 2500, 6000], "big_blind": 100, "small_blind": 50, "ante": 0, "tree": simple})),
        ("general", with(&hu, json!({"tree": {"type": "general"}}))),
        ("general, 3 players", json!({"stacks": [3000, 2500, 4000], "big_blind": 100, "small_blind": 50, "ante": 0, "tree": {"type": "general"}})),
        ("simple with postflop, classes", postflop_hand()),
        ("simple with general postflop, classes", with(&hu, json!({"tree": simple, "postflop": {"type": "general"}, "abstraction": "classes"}))),
        ("simple with postflop, 3 players", json!({"stacks": [1500, 1500, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "tree": simple,
            "postflop": {"type": "basic"}, "abstraction": "classes"})),
        ("frequency locks", with(&hu, json!({"tree": simple, "frequency_locks": [{"node": 0, "targets": [-1, 0.2, -1]}, {"node": 5, "targets": [0.9, -1]}]}))),
        ("a frequency lock without targets", with(&hu, json!({"tree": simple, "frequency_locks": [{"node": 0, "targets": [-1, -1, -1]}]}))),
        ("locked actions", with(&hu, json!({"tree": simple, "locks": [
            {"node": "[]", "action": 0, "range": "72o, 32o"}, {"node": 0, "action": 2, "range": "AA"}, {"node": 1, "action": 1, "range": "current"}]}))),
        ("an all-in locked by two of its names", json!({"stacks": [2000, 1500], "big_blind": 100, "small_blind": 50, "ante": 0,
            "locks": [{"node": 0, "action": "R1500", "range": "AA"}, {"node": 0, "action": "R2000", "range": "AA"}]})),
        ("a frequency lock undone by a locked action", with(&hu, json!({"tree": simple,
            "frequency_locks": [{"node": 0, "targets": [-1, 0.2, -1]}], "locks": [{"node": 0, "action": 0, "range": "72o"}]}))),
        ("postflop with a preflop frequency lock", with(&postflop_hand(), json!({"frequency_locks": [{"node": 0, "targets": [-1, 0.5, -1]}]}))),
    ];
    hands.push(("scripted", with(&hu, json!({"tree": {"type": "script", "source": scripts[0]}, "abstraction": "classes"}))));
    let three = json!({"stacks": [2500, 1800, 3000], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular"});
    hands.push(("scripted, 3 players", with(&three, json!({"tree": {"type": "script", "source": scripts[1]}, "abstraction": "classes"}))));
    // The precomputed abstractions are HRC's data and may be absent.
    if theta_api::call("nash", &with(&postflop_hand(), json!({"abstraction": "default", "estimate_only": true}))).is_ok() {
        let river = json!({"board": "As9c7h4d2s", "start": "R250, C, X, X, X, X", "ranges": ["KsAh, QQ, 8s7s:0.5, 65s", "AdQd, 99, 77, Ts8s"]});
        let flop = json!({"board": "As9c7h", "start": "R250, C", "ranges": ["KsAh, QQ, 8s7s:0.5, 65s", "AdQd, 99, 77, Ts8s"]});
        let deep = json!({"stacks": [3000, 3000], "big_blind": 100, "small_blind": 50, "ante": 0, "postflop": {"type": "basic"}});
        hands.extend([
            ("postflop, default abstraction", with(&postflop_hand(), json!({"abstraction": "default"}))),
            ("postflop, 64 buckets", with(&postflop_hand(), json!({"abstraction": 64}))),
            ("postflop, 2048, 64 and 512 buckets", with(&postflop_hand(), json!({"abstraction": [2048, 64, 512]}))),
            ("postflop calculation, flop, strict", with(&deep, json!({"abstraction": "strict", "subtree": flop}))),
            ("postflop calculation, flop, default", with(&deep, json!({"subtree": flop}))),
            ("postflop calculation, flop, relaxed", with(&deep, json!({"abstraction": "relaxed", "subtree": flop}))),
            ("postflop calculation, river, perfect", with(&deep, json!({"abstraction": "perfect", "subtree": river}))),
            ("postflop calculation with a frequency lock", with(&deep, json!({"abstraction": "strict", "subtree": flop,
                "frequency_locks": [{"node": 0, "targets": [0.3, -1, -1]}]}))),
        ]);
    }
    for (name, hand) in &hands {
        let (own, hrc) = predicted_is_measured(name, hand);
        // The two figures count different things and stay near each other.
        assert!(own * 10 > hrc * 8 && own * 10 < hrc * 13, "{name}: {own} bytes here, {hrc} by HRC's estimate");
    }
}

#[test]
fn lookup_tables_are_reported_apart() {
    let mut args = postflop_hand();
    args["estimate_only"] = json!(true);
    let memory = theta_api::call("nash", &args).unwrap().json["memory"].clone();
    let parts = memory["tables"]["parts"].as_array().unwrap();
    // Buckets by hand class: no abstraction tables, only what every run has.
    let names: Vec<&str> = parts.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["hand evaluator", "hand combinations"]);
    assert_eq!(parts[0]["bytes"], 524_288);
    let sum: u64 = parts.iter().map(|p| p["bytes"].as_u64().unwrap()).sum();
    assert_eq!(memory["tables"]["bytes"], sum);
    assert_eq!(memory["total"]["bytes"].as_u64().unwrap(), sum + memory["own"]["bytes"].as_u64().unwrap());
    // HRC's figure is not touched by any of it.
    assert_eq!(memory["bytes"], 1879404);

    args["abstraction"] = json!("default");
    if let Ok(out) = theta_api::call("nash", &args) {
        let tables = &out.json["memory"]["tables"];
        let bytes = |name: &str| tables["parts"].as_array().unwrap().iter().find(|p| p["name"] == name).map(|p| p["bytes"].as_u64().unwrap());
        // One 16-bit bucket for each of 1326 hands on every canonical board of the street.
        assert_eq!(bytes("flop abstraction"), Some(1755 * 1326 * 2));
        assert_eq!(bytes("turn abstraction"), Some(16432 * 1326 * 2));
        assert_eq!(bytes("river abstraction"), Some(134459 * 1326 * 2));
        assert!(bytes("canonical boards").unwrap() >= (1755 + 16432 + 134459) * 8);
    }
}

#[test]
fn tree_size_of_saved_hands_and_frequency_locks() {
    // "Duplicate Hand" in HRC: the estimate over the nodes of a loaded file.
    let whole = theta_api::call("load", &json!({"path": fixture("mc_hu_simple_tree.hrcz")})).unwrap();
    assert_eq!(sizes(&whole.json["memory"]), (vec![6, 0, 0, 0, 11], vec![55192, 0, 0, 0, 3468]));
    let river = theta_api::call("load", &json!({"path": fixture("subtree_hu_river.hrcz")})).unwrap();
    assert_eq!(sizes(&river.json["memory"]), (vec![0, 0, 0, 14, 27], vec![0, 0, 0, 17176, 8624]));

    // The hand of `mc_hu_frequency_lock.json`: 58660 bytes; with frequency locks on a decision
    // with three actions and on one with two, HRC counts 60052 (their stores become type 63).
    let hand = json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in", null, null],
                 "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true},
        "check_nodes": "fold_tree", "iterations": 100,
    });
    let plain = theta_api::call("nash", &hand).unwrap();
    assert_eq!(plain.json["memory"]["bytes"], 58660);
    let mut locked = hand.clone();
    locked["frequency_locks"] = json!([{"node": 0, "targets": [-1, 0.2, -1]}, {"node": 5, "targets": [0.9, -1]}]);
    let locked = theta_api::call("nash", &locked).unwrap();
    assert_eq!(locked.json["memory"]["bytes"], 60052);
}

/// A saved hand with nodelocked decisions says so when it is loaded: they do not play what the solve would.
#[test]
fn a_loaded_hand_names_its_nodelocks() {
    let td = theta_runtime::tempdir::TempDir::new("load-nodelocks");
    let hand = |name: &str, more: Value| {
        let file = td.join(name).to_string_lossy().into_owned();
        let mut args = json!({
            "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 100, "save": file,
            "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in", null, null], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true},
        });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call("nash", &args).unwrap();
        theta_api::call("load", &json!({"path": file})).unwrap()
    };
    let plain = hand("plain.theta", json!({}));
    assert!(plain.json["file_info"].get("nodelocks").is_none() && !plain.text.contains("nodelocked"));
    let locked = hand("locked.theta", json!({"frequency_locks": [{"node": 0, "targets": [-1, 0.2, -1]}], "locks": [{"node": 5, "action": 0, "range": "72o"}]}));
    let locks = locked.json["file_info"]["nodelocks"].as_array().unwrap();
    assert_eq!(locks.len(), 2, "{locks:?}");
    assert_eq!((&locks[0]["path"], &locks[0]["seat"]), (&json!("[]"), &json!("SB")));
    let asked: Vec<_> = locks[0]["frequencies"].as_array().unwrap().iter().map(|f| &f["frequency"]).collect();
    assert_eq!(asked, [&Value::Null, &json!(0.2), &Value::Null], "{locks:?}");
    assert_eq!((&locks[1]["seat"], &locks[1]["ranges"][0]), (&json!("SB"), &json!("F")), "{locks:?}");
    assert!(locked.text.contains("nodelocked in the file: [] (SB); "), "{}", locked.text);
}

#[test]
fn progress_of_a_run_with_a_target() {
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let sink = seen.clone();
    let control = Control { progress: Some(Arc::new(move |p: &Value| sink.lock().unwrap().push(p.clone()))), ..Default::default() };
    let mut args = postflop_hand();
    args["iterations"] = json!(60_000);
    args["target_ci"] = json!(5.0);
    args["ci_interval"] = json!(10_000);
    args["rng_state"] = json!([1, 2, 3, 4]);
    let out = call_with("nash", &args, control).unwrap();
    assert_eq!(out.json["iterations"], 60_000);
    assert!(out.json.get("cancelled").is_none());

    let seen = seen.lock().unwrap();
    // First the building of the tree, which is a phase "tree" too (tests/cancel.rs), then the sampling.
    assert_eq!((&seen[0]["phase"], &seen[0]["building"], &seen[0]["deals"]), (&json!("tree"), &json!(true), &json!(0)));
    let seen = &seen[1..];
    assert_eq!(seen.len(), 6);
    for (at, p) in seen.iter().enumerate() {
        assert_eq!(p["phase"], "tree");
        assert!(p.get("building").is_none());
        assert_eq!(p["deals"], 10_000 * (at as u64 + 1));
        assert_eq!(p["total"], 60_000);
        assert_eq!(p["target_ci"], 5.0);
        assert_eq!(p["done"], at == 5);
        assert_eq!(p["cancelled"], false);
        assert!(p["ci"].as_f64().unwrap() > 5.0);
        let status = p["status"].as_str().unwrap();
        assert!(status.starts_with("CI: ") && status.contains("mio h/s, 0.0 m]") || status.contains("0.1 m]"), "{status}");
        // HRC has no estimate before the third look at the indicator.
        if at < 2 {
            assert_eq!(p["time_left_ms"], Value::Null);
            assert_eq!(p["eta"], "");
        }
    }
    // The indicator falls here, so from the third estimate on there is a time left, and the bar moves.
    assert!(seen[2..].iter().all(|p| p["time_left_ms"].is_u64() && p["eta"].as_str().unwrap().starts_with("ETA: ")), "{seen:?}");
    assert!(seen[5]["fraction"].as_f64().unwrap() > 0.0 && seen[5]["fraction"].as_f64().unwrap() < 1.0);
    // The result has the indicator of the last estimate.
    assert_eq!(out.json["ci"], seen[5]["ci"]);

    // Watching does not change what a single thread computes.
    let alone = theta_api::call("nash", &args).unwrap();
    assert_eq!(alone.json["nodes"], out.json["nodes"]);
    assert_eq!(alone.json["ci"], out.json["ci"]);
}

#[test]
fn a_run_can_be_stopped() {
    // Stop from the progress function once 40000 deals are done.
    let control = Control::default();
    let cancel = control.cancel.clone();
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let sink = seen.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            if p["deals"].as_u64().unwrap() >= 40_000 {
                cancel.store(true, Ordering::Relaxed);
            }
            sink.lock().unwrap().push(p.clone());
        })),
        ..control
    };
    let mut args = postflop_hand();
    args["iterations"] = json!(100_000_000u64);
    args["rng_state"] = json!([1, 2, 3, 4]);
    let out = call_with("nash", &args, control).unwrap();
    // Chunks are 25000 deals: the flag is seen after the second.
    assert_eq!(out.json["iterations"], 50_000);
    assert_eq!(out.json["cancelled"], true);
    assert!(!out.json["nodes"].as_array().unwrap().is_empty());
    let seen = seen.lock().unwrap();
    let last = seen.last().unwrap();
    assert_eq!((last["done"].clone(), last["cancelled"].clone(), last["deals"].clone()), (json!(true), json!(true), json!(50_000)));
    assert_eq!(last["fraction"], 50_000.0 / 100_000_000.0);
    assert_eq!(last["time_left_ms"], Value::Null);

    // What was sampled is what 50000 deals give, in the same two parts: each part draws the extra boards of its showdowns (`runouts`) anew.
    args["iterations"] = json!(25_000);
    args["steps"] = json!([{"iterate": {"iterations": 25_000}}]);
    let plain = theta_api::call("nash", &args).unwrap();
    assert_eq!(plain.json["nodes"], out.json["nodes"]);
    assert!(plain.json.get("cancelled").is_none());

    // A flag that is already set: not even the tree is built (tests/cancel.rs).
    let control = Control::default();
    control.cancel.store(true, Ordering::Relaxed);
    assert_eq!(call_with("nash", &args, control).unwrap_err(), "stopped before there was a result");
}

#[test]
fn jobs_run_in_the_background() {
    use theta_api::control::{cancel, forget, start, status};
    let mut args = postflop_hand();
    args["threads"] = json!(2);
    args["iterations"] = json!(4_000_000_000u64);
    args["target_ci"] = json!(0.0001);
    let job = start("nash", args).unwrap();
    // It reports while it runs ...
    let begun = std::time::Instant::now();
    loop {
        let now = status(job).unwrap();
        assert_eq!(now["state"], "running");
        if now["progress"]["deals"].as_u64().is_some_and(|d| d > 0) {
            assert_eq!(now["operation"], "nash");
            break;
        }
        assert!(begun.elapsed().as_secs() < 120, "no progress");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // ... and ends with what it has when told to stop.
    assert!(cancel(job));
    let done = loop {
        let now = status(job).unwrap();
        if now["state"] != "running" {
            break now;
        }
        assert!(begun.elapsed().as_secs() < 120, "does not stop");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(done["state"], "done");
    assert_eq!(done["result"]["cancelled"], true);
    assert!(done["result"]["iterations"].as_u64().unwrap() > 0);
    assert_eq!(done["progress"]["cancelled"], true);
    assert!(forget(job));
    assert!(status(job).is_none() && !cancel(job) && !forget(job));

    // An operation that refuses its arguments fails; one that does not exist is not started.
    let bad = start("nash", json!({"stacks": [1000]})).unwrap();
    let failed = loop {
        let now = status(bad).unwrap();
        if now["state"] != "running" {
            break now;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(failed["state"], "failed");
    assert!(failed["error"].is_string());
    assert!(start("no_such_operation", json!({})).is_err());
}

/// `estimate_only` gives up above `estimate_limit` nodes: a hundred million unless told otherwise, never with 0.
#[test]
fn the_estimate_has_a_limit_that_can_be_moved() {
    let mut args = postflop_hand();
    args["estimate_only"] = json!(true);
    // The memory limit and what is free follow the machine's live free memory: compare without them.
    fn steady(mut v: serde_json::Value) -> serde_json::Value {
        fn strip(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(m) => {
                    for k in ["available_memory", "memory_limit", "fits_in_memory", "available"] {
                        m.remove(k);
                    }
                    m.values_mut().for_each(strip);
                }
                serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
                _ => {}
            }
        }
        strip(&mut v);
        v
    }
    let whole = steady(theta_api::call("nash", &args).unwrap().json);
    let nodes = whole["memory"]["decisions"].as_u64().unwrap() + whole["memory"]["ends"]["nodes"].as_u64().unwrap();
    for (limit, fits) in [(0, true), (nodes, true), (nodes - 1, false), (100, false), (100_000_000, true)] {
        args["estimate_limit"] = json!(limit);
        match theta_api::call("nash", &args) {
            Ok(out) => {
                assert!(fits, "a limit of {limit} for {nodes} nodes");
                assert_eq!(steady(out.json), whole);
            }
            Err(e) => {
                assert!(!fits, "{e}");
                assert_eq!(e, format!("the tree has more than {limit} nodes; use fewer bet sizes"));
            }
        }
    }
    // Without a limit the walk ends when its job is cancelled: the flag is looked at every 4096
    // nodes (the_walk_fails_where_the_build_fails in theta-preflop).
}

/// The statistics of `tree_preview` are those of HRC's tree page, which counts the nodes the
/// engine's builder makes: what `estimate_only` counts and a solved hand has. The preview's list
/// has the nodes of the tree specification, where a player with one continuation is a node too.
#[test]
fn the_preview_counts_the_nodes_of_the_tree_that_is_built() {
    let simple = json!({"type": "simple", "preflop_sizes": ["2.5bb", "3x", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true});
    let three = json!({"stacks": [2000, 2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "tree": {"type": "simple"}});
    let hands = [
        ("3 players, simple tree", three.clone(), Some((7, 6))),
        ("3 players, sizes and flats", json!({"stacks": [2500, 1800, 3000], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular", "engine": "monte_carlo", "tree": simple}), None),
        ("heads-up with betting after the flop", postflop_hand(), None),
        ("4 players, push or fold", json!({"stacks": [1500, 1200, 900, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo"}), None),
        ("3 players with betting after the flop", json!({"stacks": [1500, 1500, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
            "tree": simple, "postflop": {"type": "basic"}, "abstraction": "classes"}), None),
    ];
    for (name, hand, expected) in hands {
        let preview = theta_api::call("tree_preview", &json!({"nash": hand})).unwrap().json;
        let mut estimate = hand.clone();
        estimate["estimate_only"] = json!(true);
        let memory = theta_api::call("nash", &estimate).unwrap().json["memory"].clone();
        let counts = &preview["counts"];
        for street in ["preflop", "flop", "turn", "river"] {
            assert_eq!(counts[street], memory["streets"][street]["decisions"], "{name}: {street}");
        }
        assert_eq!(counts["decisions"], memory["decisions"], "{name}");
        assert_eq!(counts["ends"], memory["ends"]["nodes"], "{name}");
        assert_eq!(counts["nodes"].as_u64(), Some(counts["decisions"].as_u64().unwrap() + counts["ends"].as_u64().unwrap()));
        // The list of the preview is longer by the positions with a single continuation.
        let listed = preview["decisions"].as_array().unwrap();
        let forced = listed.iter().filter(|d| d["actions"].as_array().unwrap().len() == 1).count();
        assert_eq!(preview["preview_decisions"].as_u64(), Some(listed.len() as u64), "{name}");
        assert_eq!(counts["decisions"].as_u64(), Some((listed.len() - forced) as u64), "{name}");
        if let Some((in_preview, in_tree)) = expected {
            assert_eq!((listed.len(), counts["preflop"].as_u64()), (in_preview, Some(in_tree)), "{name}");
            // The forced action: the big blind's check when everybody has folded.
            assert!(listed.iter().any(|d| d["path"] == "[F, F]" && d["actions"][0]["action"] == "X"));
            // The tree that is built has the counted decisions.
            let mut built = hand.clone();
            built["iterations"] = json!(0);
            let nodes = theta_api::call("nash", &built).unwrap().json["nodes"].as_array().unwrap().len() as u64;
            assert_eq!(nodes, in_tree);
        }
    }
}
