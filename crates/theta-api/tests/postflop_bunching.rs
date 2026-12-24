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
    // No method given: the marginal one (the owner's default, 2026-12-24), named in the run report.
    assert_eq!(info["method"], "marginal");
    assert_eq!(r["run"]["bunching"]["method"], "marginal");
    assert_eq!(r["run"]["bunching"]["folded"], info["folded"]);
    assert_eq!(plain["run"]["bunching"]["method"], "none");
    // (cargo test runs in HRC mode, .cargo/config.toml: bunching_default_fixed.rs has the mode of the built programs.)
    assert_eq!(plain["run"]["bunching"]["reason"], "HRC mode");
    // Folded hands are weak: the BB's EV moves (results/bunching_2026-12-14.md: +0.04bb = +4 chips).
    let (x, y) = (f(&plain["game_value"]["oop"]), f(&r["game_value"]["oop"]));
    assert!((y - x).abs() > 0.5 && (y - x).abs() < 30.0, "{x} -> {y}");
    // The other models agree closely on a river.
    for m in ["separable", "exact"] {
        let mut a = river(Some(json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": m, "counting": "exact"})));
        a["accuracy"] = json!(0.05);
        let z = f(&call("postflop_solve", a)["game_value"]["oop"]);
        assert!((z - y).abs() < 2.0, "{m}: {z} vs marginal {y}");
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
    for (bad, says) in [(json!("on"), "\"none\""), (json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "cheap"}), "marginal")] {
        assert!(theta_api::call("postflop_solve", &river(Some(bad))).unwrap_err().contains(says));
    }
    let d = river(Some(json!({"default": "8max", "players": 3, "in_pot": ["CO", "BB"], "depth_bb": 20})));
    assert!(theta_api::call("postflop_solve", &d).unwrap_err().contains("no seat of a 3-handed table"));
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

/// The charts in a 3-bet pot: the seats behind the 3-bettor folded to two raises, nearly every hand: left out.
#[test]
fn seats_behind_a_3_bettor_are_left_out() {
    let ask = |seat: &str| river(Some(json!({"default": "8max", "in_pot": ["HJ", "CO"], "depth_bb": 40, "three_bettor": seat})));
    let r = call("postflop_solve", ask("CO"));
    assert_eq!(r["run"]["bunching"]["folded"], json!(["U8", "U7", "LJ"]), "{}", r["run"]["bunching"]);
    // The opener, a seat that folded, no seat at all.
    for bad in ["HJ", "BB", "XX"] {
        assert!(theta_api::call("postflop_solve", &ask(bad)).unwrap_err().contains("three_bettor"), "{bad}");
    }
}

/// The EVs a node shows are the solve's: the range EV at the root is the game value and a hand mixing two actions is as
/// well off with either. (Until 2026-12-24 they left the weights out: OOP 2.102 shown for 2.082 here, hands 0.11 apart.)
/// Pio's EV commands, which know no weights, refuse.
#[test]
fn a_node_shows_the_solves_own_evs() {
    for method in ["exact", "marginal"] {
        let mut a = river(Some(json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": method})));
        (a["accuracy"], a["handle"], a["max_iterations"]) = (json!(0.02), json!("node-evs"), json!(20_000));
        let pot = f(&a["pot"]);
        let r = call("postflop_solve", a);
        let node = call("postflop_node", json!({"handle": "node-evs", "line": "", "hands": true}));
        for p in ["oop", "ip"] {
            let (shown, value) = (f(&node["players"][p]["values"]["ev"]), f(&r["game_value"][p]));
            assert!((shown - value).abs() < 1e-4 * pot, "{method} {p}: the node shows {shown}, the solve {value}");
        }
        let share = f(&node["players"]["oop"]["values"]["eq"]) + f(&node["players"]["ip"]["values"]["eq"]);
        assert!((share - 1.0).abs() < 1e-3, "equities add up to {share}");
        let (mut mixing, mut worst) = (0, 0f64);
        for h in node["hands"].as_array().unwrap() {
            let (s, e) = (h["strategy"].as_array().unwrap(), h["action_ev"].as_array().unwrap());
            let played: Vec<f64> = s.iter().zip(e).filter(|(s, _)| f(s) > 0.2).map(|(_, e)| f(e)).collect();
            if played.len() > 1 {
                mixing += 1;
                worst = played.iter().fold(worst, |m, x| m.max((x - played[0]).abs()));
            }
        }
        assert!(mixing > 5 && worst < 4e-3 * pot, "{method}: {mixing} hands mix, their actions' EVs up to {worst} chips apart");
        let upi = theta_api::call("postflop_upi", &json!({"handle": "node-evs", "commands": ["calc_ev OOP r:0"]}));
        let said = upi.map(|o| o.json.to_string()).unwrap_or_else(|e| e);
        assert!(said.contains("bunching"), "{}", &said[..said.len().min(300)]);
        call("postflop_close", json!({"handle": "node-evs"}));
    }
}

/// Off, both ways to say it: the solve without bunching, bit for bit, and the report says it was asked for.
#[test]
fn none_is_off() {
    let plain = call("postflop_solve", river(None));
    for off in [json!("none"), json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "none"})] {
        let r = call("postflop_solve", river(Some(off)));
        assert_eq!(r["game_value"], plain["game_value"]);
        assert_eq!(r["run"]["bunching"], json!({"method": "none", "reason": "off (asked for)"}));
    }
}

/// A save keeps the method it was solved with: written by name now, and `separable` in a file of before 2026-12-24 that
/// names none (its default then). A .cfr reads its EVs with the weights again.
#[test]
fn saves_keep_their_method() {
    let dir = theta_runtime::tempdir::TempDir::new("bunching-saves");
    let args = |m: Option<&str>, save: &str| {
        let mut b = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
        if let Some(m) = m {
            b["method"] = json!(m);
        }
        let mut a = river(Some(b));
        a["save"] = json!(dir.path().join(save));
        a
    };
    for save in ["marginal.theta", "marginal.cfr"] {
        let a = args(None, save);
        let solved = call("postflop_solve", a.clone());
        let back = call("postflop_load", json!({"file": a["save"]}));
        assert_eq!(back["spot"]["bunching"]["method"], "marginal", "{save}");
        let gap = (f(&solved["game_value"]["oop"]) - f(&back["game_value"]["oop"])).abs();
        assert!(gap < 0.02, "{save}: the EV loads back {gap} chips away");
    }
    // The settings of an old .cfr: no method.
    let a = args(Some("separable"), "old.cfr");
    let solved = call("postflop_solve", a.clone());
    let side = format!("{}.theta.json", a["save"].as_str().unwrap());
    let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(&side).unwrap()).unwrap();
    meta["spot"]["bunching"].as_object_mut().unwrap().remove("method");
    std::fs::write(&side, meta.to_string()).unwrap();
    let back = call("postflop_load", json!({"file": a["save"]}));
    assert_eq!(back["spot"]["bunching"]["method"], "separable");
    assert!((f(&solved["game_value"]["oop"]) - f(&back["game_value"]["oop"])).abs() < 0.02);
}

/// The solve cache's key holds the method a call is solved with, also when the call leaves it out.
#[test]
fn the_resolved_arguments_name_the_method() {
    let r = |b: Value| theta_study::inputs::resolve("postflop_solve", &json!({"board": "Kh7d2c", "bunching": b})).unwrap()["bunching"].clone();
    let of = |m: Option<&str>| {
        let mut b = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
        if let Some(m) = m {
            b["method"] = json!(m);
        }
        b
    };
    assert_eq!(r(of(None)), r(of(Some("marginal"))));
    assert_ne!(r(of(None)), r(of(Some("separable"))));
    assert_eq!(r(of(Some("none"))), json!("none"));
    // A calling program's own default gives way to HRC mode (cargo test's).
    let mut by_default = of(None);
    by_default["by_default"] = json!(true);
    assert_eq!(r(by_default), json!("none"));
}
