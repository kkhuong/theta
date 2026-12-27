//! The report queue through the API (refactor phase 4: was a theta-api unit test; the queue is theta-study's
//! `report_queue` now, the operation stays theta-api's).

use serde_json::{json, Value};
use theta_study::report_queue::{is_idle, knows_paces, running_id};

fn spot() -> Value {
    json!({"pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,QQ,AK,72o", "ip_range": "AA,KK,QQ,AK,JTs", "accuracy": 20, "max_iterations": 10})
}

fn wait_idle() {
    for _ in 0..600 {
        if is_idle() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the queue did not finish");
}

fn wait_running(added: &Value) {
    let begun = std::time::Instant::now();
    while running_id() != added["id"].as_u64() {
        assert!(begun.elapsed().as_secs() < 60, "{added} never ran");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn one_at_a_time_remove_stop_and_estimate() {
    // In memory only: the tests run with THETA_CACHE off (.cargo/config.toml).
    let call = |v: Value| theta_api::call("report_queue", &v).map(|o| o.json);
    let estimate = |flops: Value, standard: bool| call(json!({"action": "estimate", "args": {"spot": spot(), "flops": flops, "standard_sizes": standard}})).unwrap();
    // Nothing before the first report.
    assert!(!knows_paces());
    assert!(estimate(json!(["Kh7d2c"]), false)["kind"].is_null());

    // Small in memory (one size a street, no raises) but asked for a tiny exploitability: it runs until stopped.
    let slow = json!({"spot": {"pot": 10, "ante": 0, "stack": 100, "oop_range": "22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "ip_range": "22+,A2s+,K9s+,Q9s+,J9s+,T9s,ATo+,KJo+", "accuracy": 0.0001, "max_iterations": 1000000, "threads": 2,
                      "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}}},
                      "flops": ["Kh7d2c", "9c8c7c", "AsKd3c"], "refresh": true});
    // Four reports: the first runs until it is stopped (so the queue cannot empty behind this test's back on a slow
    // machine), the other three wait; the last is taken out.
    let first = call(json!({"action": "add", "args": slow})).unwrap();
    let a = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["Kh7d2c", "9c8c7c"], "refresh": true}})).unwrap();
    let b = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["AsKd3c"], "refresh": true}})).unwrap();
    let c = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["Qs8d3c"], "refresh": true}})).unwrap();
    assert_eq!(b["ahead"].as_u64().unwrap(), 2, "{b}");
    let l = call(json!({"action": "list"})).unwrap();
    assert_eq!(l["waiting"].as_array().unwrap().len() + usize::from(!l["running"].is_null()), 4, "{l}");
    call(json!({"action": "remove", "id": c["id"]})).unwrap();
    assert!(call(json!({"action": "remove", "id": c["id"]})).is_err(), "removed twice");
    wait_running(&first);
    call(json!({"action": "stop"})).unwrap();
    wait_idle();
    let l = call(json!({"action": "list"})).unwrap();
    let done = l["done"].as_array().unwrap();
    assert!(done.iter().any(|d| d["id"] == a["id"] && d["ok"] == true && d["flops"] == 2), "{l}");
    assert!(done.iter().any(|d| d["id"] == b["id"] && d["ok"] == true), "{l}");
    assert!(!done.iter().any(|d| d["id"] == c["id"]), "the removed report never ran");
    // a finished before b started: one at a time.
    let fin = |id: &Value| done.iter().find(|d| d["id"] == *id).unwrap()["finished"].as_f64().unwrap();
    assert!(fin(&a["id"]) <= fin(&b["id"]));
    let r = call(json!({"action": "result", "id": a["id"]})).unwrap();
    assert_eq!(r["flops"].as_array().unwrap().len(), 2);
    assert!(r["in_short"]["oop"]["lines"].as_array().is_some_and(|l| !l.is_empty()), "{}", r["in_short"]);

    // Same spot: "about" its pace times the flops; another spot (standard sizes): "roughly".
    let same = estimate(json!(["Kh7d2c", "9c8c7c", "AsKd3c", "Qs8d3c"]), false);
    assert_eq!(same["kind"], "about", "{same}");
    assert!((same["seconds"].as_f64().unwrap() - 4.0 * same["seconds_per_flop"].as_f64().unwrap()).abs() < 1e-9);
    assert_eq!(estimate(json!(["Kh7d2c"]), true)["kind"], "roughly");

    // STOP stops only the running report; the next one starts and finishes.
    let s1 = call(json!({"action": "add", "args": slow})).unwrap();
    let s2 = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["Jh5d2c"], "refresh": true}})).unwrap();
    wait_running(&s1);
    // windows: lets the report get into its solve; the stop works at any point
    std::thread::sleep(std::time::Duration::from_millis(300));
    let st = call(json!({"action": "stop"})).unwrap();
    assert_eq!(st["stopped"], s1["id"], "{}", call(json!({"action": "list"})).unwrap());
    assert_eq!(st["next"], s2["id"]);
    wait_idle();
    let l = call(json!({"action": "list"})).unwrap();
    let done = l["done"].as_array().unwrap();
    let d1 = done.iter().find(|d| d["id"] == s1["id"]).unwrap();
    assert_eq!(d1["stopped"], true, "{d1}");
    let d2 = done.iter().find(|d| d["id"] == s2["id"]).unwrap();
    assert_eq!((d2["ok"].clone(), d2["stopped"].clone()), (json!(true), json!(false)), "{d2}");
    assert!(call(json!({"action": "nope"})).is_err());
}
