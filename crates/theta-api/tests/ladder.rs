//! Exploit ladders (`postflop_ladder`, `postflop_ladders`; theta-study's spots/ladder.rs, the step's lock theta-postflop's
//! ladder.rs): the lock each step makes (the whole decision, the leak's composition in call-EV order, the player's earlier
//! decision held at theory), a small ladder end to end on a river, the ladder kept in the spot's `.theta` save, the CSV
//! export.

use serde_json::{json, Value};
use std::collections::HashMap;
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn river(handle: &str) -> Value {
    json!({
        "board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 40,
        "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
        "bets": {"river": {"bet": "50,100", "raise": "100"}},
        "threads": 2, "accuracy": 0.2, "max_iterations": 400, "handle": handle,
    })
}

/// Per hand: (weight, strategy, action EVs) at a node.
fn hands(n: &Value) -> HashMap<String, (f64, Vec<f64>, Vec<f64>)> {
    n["hands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            let v = |k: &str| h[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect::<Vec<_>>();
            (h["hand"].as_str().unwrap().to_string(), (f(&h["weight"]), v("strategy"), v("action_ev")))
        })
        .collect()
}

/// Two ladders into one folder: a step's tree is not written over by the other's.
#[test]
fn two_ladders_in_one_folder_keep_their_own_trees() {
    let dir = TempDir::new("theta-ladder-shared");
    call("postflop_solve", river("ld-shared"));
    let run = |line: &str| {
        call("postflop_ladder", json!({"handle": "ld-shared", "line": line, "steps": [5], "max_iterations": 50, "save_to": dir.path().to_string_lossy()}))["rows"][0]["file"].as_str().unwrap().to_string()
    };
    let (first, second) = (run("check, bet 50"), run("check, bet 100"));
    let locked = |file: &str| {
        call("postflop_load", json!({"file": file, "handle": "ld-shared-step"}));
        call("postflop_locks", json!({"handle": "ld-shared-step"})).to_string()
    };
    assert_ne!(first, second);
    assert_ne!(locked(&first), locked(&second));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "the private copies are gone, and lay elsewhere");
}

#[test]
fn an_overfold_ladder_locks_the_whole_node_by_call_ev_and_the_earlier_node_at_theory() {
    let dir = TempDir::new("theta-ladder");
    call("postflop_solve", river("ld-1"));
    // OOP checks, IP bets 50 % of the pot, OOP to act: fold / call / raise.
    let line = "check, bet 50";
    let base = call("postflop_node", json!({"handle": "ld-1", "line": line, "hands": true}));
    assert_eq!(base["player"], "OOP");
    let acts: Vec<Value> = base["actions"].as_array().unwrap().clone();
    let fold = acts.iter().position(|a| a["action"] == "fold").unwrap();
    let callk = acts.iter().position(|a| a["action"] == "call").unwrap();
    let root = call("postflop_node", json!({"handle": "ld-1", "line": "", "hands": true}));
    let r = call("postflop_ladder", json!({"handle": "ld-1", "line": line, "steps": [10, 5], "max_iterations": 200,
                                         "save_to": dir.path().join("steps").to_string_lossy(), "precision": "f32"}));
    assert_eq!(r["leak"], "overfold");
    assert_eq!(r["player"], "OOP");
    assert_eq!(r["steps"], json!([5.0, 10.0]), "steps sorted");
    assert_eq!(r["to"], "f");
    assert_eq!(r["earlier_locked"], json!(["r:0"]), "OOP's check at the root held at theory");
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let theory_fold = f(&base["actions"][fold]["frequency"]);
    for (row, pts) in rows.iter().zip([5.0, 10.0]) {
        assert!((f(&row["applied"]) - pts).abs() < 1e-6, "{row}");
        // OOP's range at the decision is fixed (his only earlier decision is held), so the fold rises by the points.
        let fold_now = f(&row["node"][fold]["frequency"]);
        assert!((fold_now - theory_fold - pts / 100.0).abs() < 2e-3, "fold {theory_fold} -> {fold_now} at +{pts}");
        // Both EVs and their change against theory; the change is the difference of the game values.
        for p in ["oop", "ip"] {
            let d = f(&row["game_value"][p]) - f(&r["theory"]["game_value"][p]);
            assert!((d - f(&row["change"][p])).abs() < 1e-4);
        }
        // IP's replies: his bet before (at OOP's check) and after OOP's call / raise.
        let replies = row["replies"].as_array().unwrap();
        assert_eq!(replies[0]["at"], "before");
        assert_eq!(replies[0]["player"], "IP");
        assert!(!replies[0]["grid"].as_object().unwrap().is_empty(), "per hand class");
        assert!(row["file"].as_str().unwrap().ends_with(&format!("step-{pts}.theta")));
    }
    // Against an over-folder IP bets more often, and gains.
    let bet_freq = |rep: &Value| -> f64 { rep["actions"].as_array().unwrap().iter().filter(|a| a["short"].as_str().unwrap().starts_with('b')).map(|a| f(&a["frequency"])).sum() };
    let before0 = bet_freq(&r["theory"]["replies"][0]);
    let before2 = bet_freq(&rows[1]["replies"][0]);
    assert!(before2 > before0, "IP bets {before0} -> {before2} at +10");
    assert!(f(&rows[1]["change"]["ip"]) > 0.0, "IP gains against the over-folder");

    // The step's tree: the decision and OOP's check are locked; hands moved in call-EV order, the rest as solved.
    let step = call("postflop_load", json!({"file": rows[1]["file"], "handle": "ld-1s"}));
    let locks = call("postflop_locks", json!({"handle": step["handle"]}));
    let locked: Vec<&str> = locks["locked"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    let path = r["path"].as_str().unwrap();
    assert!(locked.contains(&"r:0") && locked.contains(&path), "{locked:?}");
    let now = hands(&call("postflop_node", json!({"handle": "ld-1s", "line": path, "hands": true})));
    let then = hands(&base);
    let mut moved: Vec<(f64, f64)> = Vec::new(); // (call EV over the fold, share of the call moved)
    let mut kept: Vec<f64> = Vec::new();
    for (hand, (w, s0, ev)) in &then {
        let (_, s1, _) = &now[hand];
        if *w <= 0.0 {
            continue;
        }
        // Raises never change: only calls fold.
        for k in 0..s0.len() {
            if k != fold && k != callk {
                assert!((s1[k] - s0[k]).abs() < 1e-5, "{hand}: action {k} {} -> {}", s0[k], s1[k]);
            }
        }
        let key = ev[callk] - ev[fold];
        let lost = s0[callk] - s1[callk];
        assert!((s1[fold] - s0[fold] - lost).abs() < 1e-5, "{hand}: the call's share goes to the fold");
        if lost > 1e-5 {
            moved.push((key, lost / s0[callk]));
        } else if s0[callk] > 1e-5 {
            kept.push(key);
        }
    }
    assert!(!moved.is_empty());
    // Composition: every hand that folded had a worse call than every calling hand that kept its call.
    let worst_kept = kept.iter().cloned().fold(f64::INFINITY, f64::min);
    let full: Vec<f64> = moved.iter().filter(|m| m.1 > 1.0 - 1e-4).map(|m| m.0).collect();
    for k in &full {
        assert!(*k <= worst_kept + 1e-6, "a hand with call EV {k} folded before one with {worst_kept}");
    }
    assert!(moved.iter().filter(|m| m.1 < 1.0 - 1e-4).count() <= 1, "at most one hand folds in part");
    // OOP's check at the root as solved.
    let root_now = hands(&call("postflop_node", json!({"handle": "ld-1s", "line": "", "hands": true})));
    for (hand, (_, s0, _)) in hands(&root) {
        let s1 = &root_now[&hand].1;
        for k in 0..s0.len() {
            assert!((s1[k] - s0[k]).abs() < 1e-5, "root {hand}");
        }
    }
    call("postflop_close", json!({"handle": "ld-1s"}));

    // The spot itself is untouched.
    let after = call("postflop_node", json!({"handle": "ld-1", "line": line}));
    assert!((f(&after["actions"][fold]["frequency"]) - theory_fold).abs() < 1e-9);
    assert_eq!(after["locked"], false);

    // Kept with the spot, exported, saved and read back.
    let list = call("postflop_ladders", json!({"handle": "ld-1"}));
    assert_eq!(list["ladders"].as_array().unwrap().len(), 1);
    let csv_file = dir.path().join("ladder.csv");
    let csv = theta_api::call("postflop_ladders", &json!({"handle": "ld-1", "index": 0, "format": "csv", "file": csv_file.to_string_lossy()})).unwrap();
    let lines: Vec<&str> = csv.text.lines().collect();
    assert_eq!(lines.len(), 4, "header, theory, two steps:\n{}", csv.text);
    assert!(lines[0].starts_with("step,points,applied,OOP f,") && lines[1].starts_with("theory,") && lines[3].starts_with("+10,"));
    assert_eq!(std::fs::read_to_string(&csv_file).unwrap(), csv.text);
    let json_file = dir.path().join("ladder.json");
    let export = call("postflop_ladders", json!({"handle": "ld-1", "index": 0, "file": json_file.to_string_lossy()}));
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&json_file).unwrap()).unwrap();
    assert!(written["quality"]["text"].is_string() && written["quality"] == export["quality"], "{written}");
    let save = dir.path().join("spot.theta");
    call("postflop_save", json!({"handle": "ld-1", "save": save.to_string_lossy()}));
    call("postflop_load", json!({"file": save.to_string_lossy(), "handle": "ld-1b"}));
    let back = call("postflop_ladders", json!({"handle": "ld-1b", "index": 0}));
    // All of it but where this computer keeps the steps' trees (docs/reference/saves.md).
    let mut rows = r["rows"].clone();
    rows.as_array_mut().unwrap().iter_mut().for_each(|r| r["file"] = Value::Null);
    assert_eq!((&back["ladder"]["rows"], &back["ladder"]["theory"]), (&rows, &r["theory"]));
    assert!(back["ladder"].get("save_to").is_none());
    call("postflop_ladders", json!({"handle": "ld-1b", "index": 0, "remove": true}));
    assert_eq!(call("postflop_ladders", json!({"handle": "ld-1b"}))["ladders"], json!([]));
    call("postflop_close", json!({"handle": "ld-1b"}));
    call("postflop_close", json!({"handle": "ld-1"}));
}

#[test]
fn leaks_that_do_not_fit_the_decision_are_refused() {
    call("postflop_solve", river("ld-2"));
    // At the root OOP checks or bets: nothing to over-fold.
    let e = theta_api::call("postflop_ladder", &json!({"handle": "ld-2", "line": "", "leak": "overfold"})).unwrap_err();
    assert!(e.contains("fold"), "{e}");
    let e = theta_api::call("postflop_ladder", &json!({"handle": "ld-2", "line": "", "steps": [0]})).unwrap_err();
    assert!(e.contains("steps"), "{e}");
    let e = theta_api::call("postflop_ladder", &json!({"handle": "ld-2", "line": "", "leak": "tilt"})).unwrap_err();
    assert!(e.contains("leak"), "{e}");
    call("postflop_close", json!({"handle": "ld-2"}));
}

#[test]
fn an_underbluff_ladder_at_the_root_checks_the_weakest_bets() {
    let dir = TempDir::new("theta-ladder-ub");
    call("postflop_solve", river("ld-3"));
    let r = call("postflop_ladder", json!({"handle": "ld-3", "line": "", "leak": "underbluff", "steps": [100], "max_iterations": 100,
                                         "keep_trees": false, "save_to": dir.path().to_string_lossy()}));
    assert_eq!(r["to"], "x");
    let row = &r["rows"][0];
    // 100 points cannot be filled: every bet is checked; the applied points are the bets the range had.
    assert!((f(&row["applied"]) - f(&row["available"])).abs() < 1e-6);
    let bets: f64 = row["node"].as_array().unwrap().iter().filter(|a| a["short"] != "x").map(|a| f(&a["frequency"])).sum();
    assert!(bets < 1e-6, "no bets left: {bets}");
    assert!(row["file"].is_null());
    assert!(r["earlier_locked"].as_array().unwrap().is_empty());
    call("postflop_close", json!({"handle": "ld-3"}));
}
