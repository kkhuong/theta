//! Break mode and Home mode (theta_study::mode): Home is the call without a mode, Break stops early and says how
//! accurate it is, and "Exact" (Home on a Break solve's handle) continues the Break solve to the very answer a Home
//! solve from scratch gives. The solve cache is off here (.cargo/config.toml); the cache side is tests/break_pack.rs.

use serde_json::{json, Value};

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// A turn spot small enough for a test, big enough that 1.5 % and 0.5 % of the pot are different iterations.
fn turn_spot() -> Value {
    json!({"board": "Kh7d2c5s", "pot": 20, "stack": 80, "threads": 2,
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
fn exact_continues_break_to_the_home_answer() {
    let home_args = turn_spot();
    let mut ha = home_args.clone();
    ha["handle"] = json!("home");
    ha["mode"] = json!("home");
    let home = call("postflop_solve", &ha);
    assert_eq!(home["mode"], "home");
    assert!(home["accuracy"]["text"].as_str().unwrap().starts_with("accurate to"), "{}", home["accuracy"]);
    // Home with mode and without: the same answer (the mode only adds its description).
    let mut plain_args = home_args.clone();
    plain_args["handle"] = json!("plain");
    let plain = call("postflop_solve", &plain_args);
    assert!(plain.get("mode").is_none() && plain.get("accuracy").is_none());
    assert_eq!(answer(&plain), answer(&home));

    let mut brk_args = home_args.clone();
    brk_args["mode"] = json!("break");
    brk_args["handle"] = json!("b");
    let brk = call("postflop_solve", &brk_args);
    assert_eq!(brk["mode"], "break");
    let acc = &brk["accuracy"];
    assert_eq!(acc["target_pct"], json!(theta_study::mode::BREAK_ACCURACY_PCT));
    assert_eq!(acc["stopped_by"], "target");
    assert_eq!(acc["exact_available"], true);
    assert!(acc["exploitability_pct"].as_f64().unwrap() <= theta_study::mode::BREAK_ACCURACY_PCT);
    let bi = brk["run"]["iterations"].as_u64().unwrap();
    let hi = home["run"]["iterations"].as_u64().unwrap();
    assert!(bi < hi, "break {bi} iterations, home {hi}");

    // Exact: Home on the Break solve's handle continues it.
    let mut exact_args = home_args.clone();
    exact_args["handle"] = json!("b");
    exact_args["mode"] = json!("home");
    let exact = call("postflop_solve", &exact_args);
    assert_eq!(exact["run"]["continued_from"], json!(bi), "{}", exact["run"]);
    assert_eq!(answer(&exact), answer(&home), "the continued solve must be the Home answer");
    for h in ["home", "plain", "b"] {
        call("postflop_close", &json!({"handle": h}));
    }
}

#[test]
fn break_stops_at_the_time_limit_and_says_so() {
    let mut a = turn_spot();
    a["mode"] = json!("break");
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

#[test]
fn nash_modes() {
    let base = json!({"stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first"});
    let plain = call("nash", &base);
    let mut h = base.clone();
    h["mode"] = json!("home");
    let home = call("nash", &h);
    assert_eq!(home["mode"], "home");
    for k in ["ev", "exploitability", "nodes", "iterations"] {
        assert_eq!(home[k], plain[k], "{k}");
    }
    let mut b = base.clone();
    b["mode"] = json!("break");
    let brk = call("nash", &b);
    assert_eq!(brk["mode"], "break");
    assert_eq!(brk["iterations"], json!(theta_study::mode::BREAK_ENUMERATED_ITERATIONS));
    let acc = &brk["accuracy"];
    // Pot: SB 50 + BB 100 + the BB's ante 100, in chips (chip EV).
    assert_eq!(acc["pot_value"], json!(250.0));
    let worst = brk["exploitability"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).fold(0.0, f64::max);
    assert!((acc["exploitability_pct"].as_f64().unwrap() - worst / 250.0 * 100.0).abs() < 1e-12);
    // The Break answer is the same question as that many iterations.
    let mut it = base.clone();
    it["iterations"] = json!(theta_study::mode::BREAK_ENUMERATED_ITERATIONS);
    assert_eq!(call("nash", &it)["ev"], brk["ev"]);
    assert!(theta_api::call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "mode": "later"})).is_err());
}
