//! Fast mode and Default mode (theta_study::mode): Default is the call without a mode, Fast stops early and says how
//! accurate it is, and "Exact" (Default on a Fast solve's handle) continues the Fast solve to the very answer a Default
//! solve from scratch gives. The solve cache is off here (.cargo/config.toml); the cache side is tests/fast_pack.rs.

use serde_json::{json, Value};

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// A turn spot small enough for a test, big enough that 1.5 % and 0.5 % of the pot are different iterations.
fn turn_spot() -> Value {
    json!({"board": "Kh7d2c5s", "pot": 20, "ante": 0, "stack": 80, "threads": 2,
           "oop_range": "AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs,T9s,98s,87s,76s,AKo-ATo,KQo-KJo",
           "ip_range": "QQ-22,AQs-A2s,KQs-K9s,QJs-Q9s,JTs,T9s,98s,87s,AQo-ATo,KQo",
           "bets": {"turn": {"bet": "66", "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}}, "cap": 2})
}

/// Everything of a postflop_solve result that is an answer (not a timing, a handle or a note on how it ran).
fn answer(r: &Value) -> Value {
    let mut a = r.clone();
    let m = a.as_object_mut().unwrap();
    for k in ["handle", "run", "mode", "accuracy"] {
        m.remove(k);
    }
    json!({"answer": a, "iterations": r["run"]["iterations"], "converged": r["run"]["converged"]})
}

#[test]
fn exact_continues_fast_to_the_default_answer() {
    let default_args = turn_spot();
    let mut ha = default_args.clone();
    ha["handle"] = json!("default");
    ha["mode"] = json!("default");
    let dflt = call("postflop_solve", &ha);
    assert_eq!(dflt["mode"], "default");
    assert!(dflt["accuracy"]["text"].as_str().unwrap().starts_with("accurate to"), "{}", dflt["accuracy"]);
    // Default with mode and without: the same answer (the mode only adds its description).
    let mut plain_args = default_args.clone();
    plain_args["handle"] = json!("plain");
    let plain = call("postflop_solve", &plain_args);
    assert!(plain.get("mode").is_none() && plain.get("accuracy").is_none());
    assert_eq!(answer(&plain), answer(&dflt));

    let mut brk_args = default_args.clone();
    brk_args["mode"] = json!("fast");
    brk_args["handle"] = json!("b");
    let quick = call("postflop_solve", &brk_args);
    assert_eq!(quick["mode"], "fast");
    let acc = &quick["accuracy"];
    assert_eq!(acc["target_pct"], json!(theta_study::mode::FAST_ACCURACY_PCT));
    assert_eq!(acc["stopped_by"], "target");
    assert_eq!(acc["exact_available"], true);
    assert!(acc["exploitability_pct"].as_f64().unwrap() <= theta_study::mode::FAST_ACCURACY_PCT);
    let bi = quick["run"]["iterations"].as_u64().unwrap();
    let hi = dflt["run"]["iterations"].as_u64().unwrap();
    assert!(bi < hi, "fast {bi} iterations, default {hi}");

    // Exact: Default on the Fast solve's handle continues it.
    let mut exact_args = default_args.clone();
    exact_args["handle"] = json!("b");
    exact_args["mode"] = json!("default");
    let exact = call("postflop_solve", &exact_args);
    assert_eq!(exact["run"]["continued_from"], json!(bi), "{}", exact["run"]);
    assert_eq!(answer(&exact), answer(&dflt), "the continued solve must be the Default answer");
    for h in ["default", "plain", "b"] {
        call("postflop_close", &json!({"handle": h}));
    }
}

#[test]
fn fast_stops_at_the_time_limit_and_says_so() {
    let mut a = turn_spot();
    a["mode"] = json!("fast");
    a["accuracy"] = json!(0.001);
    a["time_limit"] = json!(0.000001);
    a["handle"] = json!("t");
    let r = call("postflop_solve", &a);
    assert_eq!(r["run"]["stopped_by"], "time");
    assert_eq!(r["accuracy"]["reached"], false);
    assert!(r["accuracy"]["text"].as_str().unwrap().contains("time limit"), "{}", r["accuracy"]);
    // One chunk is always done.
    assert!(r["run"]["iterations"].as_u64().unwrap() > 0);
    call("postflop_close", &json!({"handle": "t"}));
}

/// The app offers Exact by `exact_available` alone: only where Default would solve further than this answer.
#[test]
fn exact_is_offered_only_where_default_solves_on() {
    let offered = |operation: &str, question: &Value, more: Value| {
        let mut args = question.clone();
        args["mode"] = json!("fast");
        for (name, value) in more.as_object().unwrap() {
            args[name] = value.clone();
        }
        let answer = call(operation, &args);
        if operation == "postflop_solve" {
            call("postflop_close", &json!({"handle": answer["handle"]}));
        }
        (answer["accuracy"]["exact_available"].as_bool().unwrap(), answer["accuracy"].to_string())
    };
    let turn = turn_spot();
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0});
    let cases = [
        ("postflop_solve", &turn, json!({}), true),
        // The accuracy is the call's own, and it is reached.
        ("postflop_solve", &turn, json!({"accuracy": 1.0}), false),
        // Both modes stop at the call's iterations, and at its time limit.
        ("postflop_solve", &turn, json!({"accuracy": 0.001, "max_iterations": 10}), false),
        ("postflop_solve", &turn, json!({"accuracy": 0.001, "time_limit": 0.000001}), false),
        ("nash", &hand, json!({}), true),
        ("nash", &hand, json!({"iterations": 40}), false),
        ("nash", &hand, json!({"iterations": 300}), false),
        ("nash", &hand, json!({"engine": "monte_carlo", "iterations": 2000, "threads": 1}), false),
    ];
    for (operation, question, more, want) in cases {
        let (got, said) = offered(operation, question, more.clone());
        assert_eq!(got, want, "{operation} {more}: {said}");
    }
}

#[test]
fn nash_modes() {
    let base = json!({"stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first"});
    let plain = call("nash", &base);
    let mut h = base.clone();
    h["mode"] = json!("default");
    let dflt = call("nash", &h);
    assert_eq!(dflt["mode"], "default");
    for k in ["ev", "exploitability", "nodes", "iterations"] {
        assert_eq!(dflt[k], plain[k], "{k}");
    }
    let mut b = base.clone();
    b["mode"] = json!("fast");
    let quick = call("nash", &b);
    assert_eq!(quick["mode"], "fast");
    assert_eq!(quick["iterations"], json!(theta_study::mode::FAST_ENUMERATED_ITERATIONS));
    let acc = &quick["accuracy"];
    // Pot: SB 50 + BB 100 + the BB's ante 100, in chips (chip EV).
    let worst = quick["exploitability"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).fold(0.0, f64::max);
    assert!((acc["exploitability_pct"].as_f64().unwrap() - worst / 250.0 * 100.0).abs() < 1e-12);
    // The Fast answer is the same question as that many iterations.
    let mut it = base.clone();
    it["iterations"] = json!(theta_study::mode::FAST_ENUMERATED_ITERATIONS);
    assert_eq!(call("nash", &it)["ev"], quick["ev"]);
    assert!(theta_api::call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "mode": "later"})).is_err());
}
