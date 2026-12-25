//! The `bunching` argument of postflop_solve and postflop_solve_multiway.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// BTN vs BB at 20bb on a river (ranges as GTO Wizard's 8-max 20bb tree, roughly).
fn river(bunching: Option<Value>) -> Value {
    let mut v = json!({
        "board": "Kh7d2c5s9h", "pot": 550, "stack": 1800,
        "oop_range": "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o",
        "ip_range": "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo",
        "bets": {"river": {"bet": "33,75", "raise": "a"}}, "threads": 2, "accuracy": 0.05, "max_iterations": 2000,
    });
    if let Some(b) = bunching {
        v["bunching"] = b;
    }
    v
}

#[test]
fn random_folding_ranges_change_nothing() {
    let all = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32";
    let plain = call("postflop_solve", river(None));
    let b = call("postflop_solve", river(Some(json!({"folded": [{"seat": "U8", "range": all}, {"seat": "U7", "range": all}]}))));
    let (x, y) = (f(&plain["game_value"]["oop"]), f(&b["game_value"]["oop"]));
    assert!((x - y).abs() < 0.5, "{x} vs {y}");
    assert_eq!(b["run"]["estimate"]["bunching"]["counting"], "exact", "{}", b["run"]["estimate"]["bunching"]);
}

#[test]
fn default_table_btn_vs_bb() {
    let plain = call("postflop_solve", river(None));
    let args = river(Some(json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20})));
    let mut est = args.clone();
    est["estimate_only"] = json!(true);
    let e = call("postflop_solve", est);
    assert_eq!(e["estimate"]["bunching"]["folded"], 6, "{e}");
    assert!(f(&e["estimate"]["bunching"]["time_factor"]) > 1.0);
    let r = call("postflop_solve", args);
    let info = &r["run"]["estimate"]["bunching"];
    assert_eq!(info["folded"], json!(["U8", "U7", "LJ", "HJ", "CO", "SB"]), "{info}");
    assert_eq!(info["method"], "separable");
    // Folded hands are weak: the BB's EV moves (results/bunching_2026-12-14.md: +0.04bb = +4 chips).
    let (x, y) = (f(&plain["game_value"]["oop"]), f(&r["game_value"]["oop"]));
    assert!((y - x).abs() > 0.5 && (y - x).abs() < 30.0, "{x} -> {y}");
    // The other models agree closely on a river.
    for m in ["marginal", "exact"] {
        let mut a = river(Some(json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": m, "counting": "exact"})));
        a["accuracy"] = json!(0.05);
        let z = f(&call("postflop_solve", a)["game_value"]["oop"]);
        assert!((z - y).abs() < 2.0, "{m}: {z} vs separable {y}");
    }
}

#[test]
fn refusals() {
    let mut a = river(Some(json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20})));
    a["algorithm"] = json!("pio");
    assert!(theta_api::call("postflop_solve", &a).unwrap_err().contains("bunching"));
    let b = river(Some(json!({"default": "8max", "in_pot": ["BTN", "XX"], "depth_bb": 20})));
    assert!(theta_api::call("postflop_solve", &b).unwrap_err().contains("unknown seat"));
    let c = river(Some(json!({"folded": [{"range": "AKs"}], "default": "8max"})));
    assert!(theta_api::call("postflop_solve", &c).unwrap_err().contains("exactly one"));
}

#[test]
fn multiway_with_bunching() {
    let spot = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30,
        "players": [
            {"name": "BB", "stack": 100, "range": "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s"},
            {"name": "CO", "stack": 100, "range": "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s"},
            {"name": "BTN", "stack": 100, "range": "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true}, "iterations": 100, "threads": 2,
    });
    let mut b = spot.clone();
    b["bunching"] = json!({"default": "8max", "in_pot": ["CO", "BTN", "BB"], "depth_bb": 40});
    let r = call("postflop_solve_multiway", b);
    assert_eq!(r["bunching"]["method"], "marginal", "{}", r["bunching"]);
    assert_eq!(r["bunching"]["folded"], json!(["U8", "U7", "LJ", "HJ", "SB"]));
    let total: f64 = r["players"].as_array().unwrap().iter().map(|p| f(&p["ev"])).sum();
    assert!((total - 30.0).abs() < 0.5, "{total}");
}

/// Folded players read from a solved preflop hand (the bunching operation's line).
#[test]
fn from_a_saved_preflop_hand() {
    let dir = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let mut a = river(Some(json!({"from_preflop": {"file": format!("{dir}/pio/odd_chips.hrcz"), "node": "0", "action": 0}})));
    a["estimate_only"] = json!(true);
    let e = call("postflop_solve", a);
    let b = &e["estimate"]["bunching"];
    assert_eq!(b["folded"], 1, "{b}");
    assert_eq!(b["seats"][0]["seat"], "SB");
    // HRC's panel: the SB folds 32.0% of hands (424 of 1326 combos).
    let combos = f(&b["seats"][0]["combos"]);
    assert!((combos / 1326.0 - 0.32).abs() < 0.005, "{combos}");
}
