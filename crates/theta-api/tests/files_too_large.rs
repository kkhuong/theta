//! A file whose tree is larger than the memory here: said before any of it is read, with what it takes and what can be done, never a crash
//! (docs/reference/saves.md). A program of its own: the memory limit is the whole program's.

use serde_json::{json, Value};
use theta_runtime::fault;

#[test]
fn a_file_larger_than_the_memory_says_what_it_takes() {
    std::env::set_var("THETA_CACHE", "off");
    an_answer_of_the_cache_says_it_too();
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("too-large");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let range = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,A7o+,KTo+,QTo+,JTo";
    let two = json!({"board": "Ks7d2c4h", "pot": 100, "ante": 0, "stack": 400, "oop_range": range, "ip_range": range, "bets": {"turn": {"bet": "33,66"}, "river": {"bet": "33,66,100"}},
        "max_iterations": 2, "accuracy": 0, "threads": 2, "device": "cpu", "save": at("two.theta")});
    theta_api::call("postflop_solve", &two).unwrap();
    let seats: Vec<Value> = ["SB", "BB", "BTN"].iter().map(|n| json!({"name": n, "stack": 200, "range": range})).collect();
    let three = json!({"board": "Kc Qd 7h 4s", "pot": 30, "ante": 0, "bets": {"bet": [66], "raise": []}, "iterations": 2, "threads": 2, "players": seats, "save": at("three.theta")});
    theta_api::call("postflop_solve_multiway", &three).unwrap();
    let hand = json!({"stacks": vec![5000; 9], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "iterations": 200, "threads": 2, "save": at("hand.theta")});
    theta_api::call("nash", &hand).unwrap();
    let open = |op: &str, k: &str, file: &str, more: Value| {
        let mut a = json!({k: at(file)});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call(op, &a).map(|o| o.json)
    };
    let all = || [open("postflop_load", "file", "two.theta", json!({})), open("postflop_load_multiway", "file", "three.theta", json!({"threads": 1})), open("load", "path", "hand.theta", json!({"threads": 1}))];
    all().into_iter().for_each(|r| drop(r.unwrap()));
    std::env::set_var("THETA_MEMORY_MB", "1");
    for (e, way) in all().into_iter().map(Result::unwrap_err).zip(["more memory", "more memory", "lazy"]) {
        assert!(e.contains(" MB") && e.contains(way) && !e.contains("fewer bet"), "{e}");
        let f = fault::of(&e).unwrap();
        assert!(f.code == fault::Code::Memory && f.plain.starts_with("This file needs"), "{e}: {f:?}");
    }
    // The hand is shown from the disk all the same.
    let shown = open("load", "path", "hand.theta", json!({"lazy": true, "nodes": {"open": ["[]"], "depth": 0}})).unwrap();
    assert!(shown["nodes"].as_array().is_some_and(|n| !n.is_empty()) && shown["file_info"]["contents"] == "full", "{shown}");
}

/// The solve cache answers with the solve's numbers; the spot it opens may be held rounded, and the answer says so.
fn an_answer_of_the_cache_says_it_too() {
    let d = theta_runtime::tempdir::TempDir::new("cache-too-large");
    std::env::set_var("THETA_CACHE_DIR", d.path());
    std::env::set_var("THETA_CACHE", "on");
    let range = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,A7o+,KTo+,QTo+,JTo";
    let mut spot = json!({"board": "Ks7d2c4h", "pot": 100, "ante": 0, "stack": 400, "oop_range": range, "ip_range": range, "bets": {"turn": {"bet": "33,66"}, "river": {"bet": "33,66,100"}},
        "max_iterations": 20, "accuracy": 0, "threads": 2, "device": "cpu", "storage": "f32", "handle": "cached"});
    let first = theta_api::call("postflop_solve", &spot).unwrap().json;
    spot["estimate_only"] = json!(true);
    let mb = |storage: &str| {
        let mut a = spot.clone();
        a["storage"] = json!(storage);
        theta_api::call("postflop_solve", &a).unwrap().json["estimate"]["memory_bytes"].as_f64().unwrap() / 1048576.0
    };
    let between = (mb("f32") + mb("16bit")) / 2.0;
    spot["estimate_only"] = json!(false);
    std::env::set_var("THETA_MEMORY_MB", format!("{between:.0}"));
    let again = theta_api::call("postflop_solve", &spot).unwrap().json;
    std::env::remove_var("THETA_MEMORY_MB");
    assert!(first.get("storage_note").is_none_or(Value::is_null) && again["cached"] == true, "{again}");
    assert_eq!(first["exploitability"], again["exploitability"]);
    assert!(again["storage_note"].as_str().is_some_and(|n| n.contains("solved in storage f32 and opened in 16bit")), "{}", again["storage_note"]);
}
