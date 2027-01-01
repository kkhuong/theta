//! Every field a file keeps of a hand before the flop and of a pot of three and more players, set to something else than a new one's, is the same by every
//! way back. A field added to those lists that is not set here fails. (Two players: theta-study `spots/ways_in_tests.rs`.)

use serde_json::{json, Map, Value};
use theta_api::live;
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    // (HRC shows every hand on one board.)
    theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
    theta_api::call_uncached(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn with(a: &Value, more: Value) -> Value {
    let mut a = a.clone();
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

/// The words of a file: its `settings` with `state`, and what it says beside the numbers.
fn words(file: &std::path::Path) -> Value {
    let mut words = Value::Null;
    theta_runtime::stored::mangled::meta(&std::fs::read(file).unwrap(), |m| words = m.clone());
    words
}

fn none_as_new(what: &str, said: &Map<String, Value>, new: &Value) {
    let as_new: Vec<&String> = said.iter().filter(|(k, v)| **v == new[*k]).map(|x| x.0).collect();
    assert!(as_new.is_empty(), "{what} {as_new:?}: as of a new one, so nothing is said of them here");
}

#[test]
fn a_dealt_hand() {
    let dir = TempDir::new("kept-dealt");
    let at = |n: &str| dir.path().join(n);
    let hand = json!({"stacks": [1500, 900, 2100], "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular", "engine": "monte_carlo", "threads": 1, "iterations": 0});
    call("nash", &with(&hand, json!({"save": at("new.theta")})));
    let solved = call("nash", &with(&hand, json!({"iterations": 2000, "seed": 7, "sampling": "explore", "runouts": 3, "stacks": [1500, 900, 2200], "save": at("solved.theta")})));
    // As after a pass over the rare spots.
    let bytes = std::fs::read(at("solved.theta")).unwrap();
    let pass = json!({"seed": 7, "deals_each": 100_000, "under_visits": 10_000, "finished": 3, "refused": 2, "left": 1});
    std::fs::write(at("solved.theta"), theta_runtime::stored::mangled::meta(&bytes, |m| m["settings"]["rare_spots"] = pass)).unwrap();
    // Nodelocked, and nothing dealt since.
    let lock = json!({"steps": [{"lock": {"node": 0, "action": 1, "range": "TT+"}}]});
    let locked = call("load", &with(&lock, json!({"path": at("solved.theta"), "save": at("a.theta")})));
    assert!(locked["stale"].as_str().is_some_and(|w| w.contains("without deals")) && solved.get("stale").is_none(), "{locked}");
    assert_eq!(locked["ev"], solved["ev"], "what the last deals gave");
    let (a, new) = (words(&at("a.theta")), words(&at("new.theta")));
    none_as_new("settings", a["settings"].as_object().unwrap(), &new["settings"]);
    none_as_new("method", a["settings"]["method"].as_object().unwrap(), &new["settings"]["method"]);
    none_as_new("state", a["state"].as_object().unwrap(), &new["state"]);
    let same = |how: &str, file: &str| {
        let b = words(&at(file));
        for k in ["settings", "state", "id"] {
            assert_eq!(a[k], b[k], "{how}: {k}");
        }
    };
    let opened = call("load", &json!({"path": at("a.theta"), "save": at("b.theta")}));
    assert_eq!((&opened["stale"], &opened["ev"]), (&locked["stale"], &locked["ev"]));
    same("opened", "b.theta");
    assert_eq!(call("load", &json!({"path": at("a.theta"), "lazy": true, "nodes": {"depth": 1}}))["stale"], locked["stale"]);
    // A session: opened, and one that did the same itself.
    for (file, steps) in [("a.theta", None), ("solved.theta", Some(&lock["steps"]))] {
        let id = live::create(&json!({"path": at(file)})).unwrap();
        live::wait(&id).unwrap();
        if let Some(steps) = steps {
            live::run(&id, &json!({"steps": steps, "iterations": 0, "threads": 1}), true).unwrap();
            live::wait(&id).unwrap();
        }
        live::save(&id, &json!({"path": at("c.theta")})).unwrap();
        same(&format!("a session of {file}"), "c.theta");
        assert_eq!(live::result(&id, None).unwrap()["result"]["stale"], locked["stale"], "{file}");
    }
    // Dealt on, the EVs are the strategies' own again; reset, they are not.
    assert!(call("load", &json!({"path": at("a.theta"), "iterations": 200, "threads": 1, "save": at("d.theta")})).get("stale").is_none() && words(&at("d.theta"))["settings"]["stale"].is_null());
    let reset = call("load", &json!({"path": at("d.theta"), "reset": "all", "save": at("e.theta")}));
    assert!(reset["stale"].as_str().is_some_and(|w| w.starts_with("reset")) && words(&at("e.theta"))["settings"]["stale"] == reset["stale"], "{}", reset["stale"]);
    assert!(call("load", &json!({"path": at("e.theta"), "iterations": 200, "threads": 1})).get("stale").is_none());
}

/// HRC's files do not say how a hand is dealt and have no fingerprint: a `.theta` made of one says both, those the hand's own solver has.
#[test]
fn a_hand_made_from_hrcs_file_says_what_it_is() {
    let dir = TempDir::new("kept-hrcz");
    let at = |n: &str| dir.path().join(n);
    let three = json!({"stacks": [1500, 900, 2100], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500, "seed": 1});
    let turn = json!({"stacks": [1500, 900], "subtree": {"board": "As9c7h 3h", "start": "R250, C, X, X", "ranges": ["22+,A2s+:0.7", "TT-22"]}, "postflop": {"type": "basic"}, "abstraction": "strict,strict,relaxed"});
    for (name, more) in [("push or fold", json!({})), ("a tree", json!({"tree": {"type": "general"}, "locks": [{"node": 0, "action": 0, "range": "22+"}]})), ("ICM", json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}})), ("from the turn on", turn)] {
        call("nash", &with(&with(&three, more), json!({"save": at("a.theta")})));
        call("convert", &json!({"input": at("a.theta"), "output": at("b.hrcz")}));
        call("convert", &json!({"input": at("b.hrcz"), "output": at("c.theta")}));
        let made = words(&at("c.theta"))["settings"].clone();
        assert_eq!((made["method"]["seed"].as_u64(), made["method"]["updates"].as_u64()), (Some(1), words(&at("a.theta"))["settings"]["method"]["updates"].as_u64()), "{name}");
        // Opening asks the fingerprint of the hand as it is built here.
        call("load", &json!({"path": at("c.theta"), "save": at("d.theta")}));
        assert_eq!(words(&at("d.theta"))["settings"]["fingerprint"], made["fingerprint"], "{name}");
        for k in ["method", "fingerprint"] {
            std::fs::write(at("bad.theta"), theta_runtime::stored::mangled::meta(&std::fs::read(at("c.theta")).unwrap(), |m| m["settings"][k] = Value::Null)).unwrap();
            let e = theta_api::call_uncached("load", &json!({"path": at("bad.theta")})).err().unwrap();
            assert!(e.contains("the settings"), "{name}, {k} null: {e}");
        }
    }
}

#[test]
fn three_players() {
    let dir = TempDir::new("kept-three");
    let at = |n: &str| dir.path().join(n);
    let seats: Vec<Value> = [("SB", "KK,QQ"), ("BB", "AA,KJ"), ("BTN", "TT,22")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    let pot = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "bets": {"bet": [50]}, "cap": 1, "threads": 1, "players": seats, "iterations": 1000, "target_exploitability": 50.0});
    call("postflop_solve_multiway", &with(&pot, json!({"save": at("new.theta")})));
    let args = json!({"iterations": 40, "target_exploitability": 0.001, "check_every": 7, "mccfr_samples": 77, "spike_guard": true, "spike_grace": 0.4, "evaluator": "general", "ante": 1.5, "ante_type": "regular",
        "equity": {"model": "icm", "payouts": [50, 30, 20]}, "locks": [{"line": "", "player": "SB", "strategy": {"x": "KK,QQ"}}], "save": at("a.theta")});
    call("postflop_solve_multiway", &with(&pot, args));
    let (a, new) = (words(&at("a.theta")), words(&at("new.theta")));
    none_as_new("settings", a["settings"].as_object().unwrap(), &new["settings"]);
    // (Three players stop by one rule only.)
    let mut target = a["settings"]["target"].as_object().unwrap().clone();
    assert_eq!(target.shift_remove("accuracy_of"), Some(json!("largest gain")));
    none_as_new("target", &target, &new["settings"]["target"]);
    let opened = call("postflop_load_multiway", &json!({"file": at("a.theta"), "threads": 1, "save": at("b.theta")}));
    assert!(opened["file_info"].get("not_known_here").is_none(), "{}", opened["file_info"]);
    let (mut a, mut b) = (a["settings"].clone(), words(&at("b.theta"))["settings"].clone());
    // (`spot` has what opening made plain besides: held to the numbers of `target`.)
    for s in [&mut a, &mut b] {
        s["spot"] = s["spot"]["locks"].clone();
    }
    assert_eq!(a, b);
}
