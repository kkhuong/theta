//! theta's native save files through the API: a Monte Carlo hand saved as `.theta` (nash `save`,
//! `convert`) and a postflop spot saved as `.theta` (`postflop_save`) load back exactly; a `.cfr`
//! loads back with the solved strategies (within its 16-bit precision).

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn dir(name: &str) -> TempDir {
    TempDir::new(&format!("native-api-{name}"))
}

#[test]
fn monte_carlo_hand_as_theta() {
    let d = dir("mc");
    let (hrcz, theta, back) = (d.join("hand.hrcz"), d.join("hand.theta"), d.join("back.hrcz"));
    let hand = json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "engine": "monte_carlo", "threads": 1,
        "iterations": 2000,
        "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true},
    });
    let mut args = hand.clone();
    args["save"] = json!(hrcz.to_string_lossy());
    call("nash", args);
    let c = call("convert", json!({"input": hrcz.to_string_lossy(), "output": theta.to_string_lossy()}));
    assert_eq!(c["format"], "theta");
    assert!(f(&c["output_bytes"]) < f(&c["input_bytes"]), "{c}");
    call("convert", json!({"input": theta.to_string_lossy(), "output": back.to_string_lossy()}));
    assert_eq!(std::fs::read(&back).unwrap(), std::fs::read(&hrcz).unwrap(), ".hrcz -> .theta -> .hrcz is the same file");
    // load shows the same hand from either file.
    let a = call("load", json!({"path": hrcz.to_string_lossy()}));
    let b = call("load", json!({"path": theta.to_string_lossy()}));
    assert_eq!(a["nodes"], b["nodes"]);
    // nash writes .theta itself, and load samples on from it.
    let own = d.join("own.theta");
    let mut args = hand.clone();
    args["save"] = json!(own.to_string_lossy());
    call("nash", args);
    assert!(theta_save::native::is_theta_file(&own));
    let more = call("load", json!({"path": own.to_string_lossy(), "iterations": 500, "threads": 1}));
    assert!(more["nodes"].as_array().is_some_and(|n| !n.is_empty()));
}

fn turn() -> Value {
    json!({"board": "Ks7s2h5h", "pot": 100, "stack": 200, "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
           "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}}, "max_iterations": 80, "accuracy": 0, "threads": 2})
}

fn root_frequencies(handle: &str) -> Vec<f64> {
    let n = call("postflop_node", json!({"handle": handle, "line": ""}));
    n["actions"].as_array().unwrap().iter().map(|a| f(&a["frequency"])).collect()
}

#[test]
fn postflop_spot_as_theta_and_cfr() {
    let d = dir("pf");
    let mut args = turn();
    args["handle"] = json!("nat-solved");
    let solved = call("postflop_solve", args);
    let want = root_frequencies("nat-solved");
    let value = f(&solved["game_value"]["oop"]);

    // .theta: exact.
    let file = d.join("turn.theta");
    let s = call("postflop_save", json!({"handle": "nat-solved", "save": file.to_string_lossy()}));
    assert_eq!(s["format"], "theta");
    let l = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "nat-loaded"}));
    assert_eq!(l["board"], "Ks7s2h5h");
    assert_eq!(root_frequencies("nat-loaded"), want);
    assert!((f(&l["game_value"]["oop"]) - value).abs() < 1e-9, "{} vs {value}", l["game_value"]);
    for line in ["check", "bet 50", "check, check, Ac", "bet 50, call, 3d"] {
        let a = call("postflop_node", json!({"handle": "nat-solved", "line": line, "hands": true}));
        let b = call("postflop_node", json!({"handle": "nat-loaded", "line": line, "hands": true}));
        assert_eq!(a["actions"], b["actions"], "{line}");
    }
    // 16-bit strategies: smaller, the same within the quantum.
    let small = d.join("turn16.theta");
    let s16 = call("postflop_save", json!({"handle": "nat-solved", "save": small.to_string_lossy(), "precision": "strategy16"}));
    assert!(f(&s16["bytes"]) < f(&s["bytes"]), "{s16} vs {s}");
    call("postflop_load", json!({"file": small.to_string_lossy(), "handle": "nat-small"}));
    for (a, b) in root_frequencies("nat-small").iter().zip(&want) {
        assert!((a - b).abs() < 1e-3, "{a} vs {b}");
    }

    // .cfr: the solved strategies within its 16-bit precision, game value close.
    let cfr = d.join("turn.cfr");
    call("postflop_save", json!({"handle": "nat-solved", "save": cfr.to_string_lossy()}));
    let c = call("postflop_load", json!({"file": cfr.to_string_lossy(), "handle": "nat-cfr"}));
    for (a, b) in root_frequencies("nat-cfr").iter().zip(&want) {
        assert!((a - b).abs() < 2e-3, "cfr root {a} vs solved {b}");
    }
    assert!((f(&c["game_value"]["oop"]) - value).abs() < 0.1, "cfr {} vs {value}", c["game_value"]);
    for h in ["nat-solved", "nat-loaded", "nat-small", "nat-cfr"] {
        call("postflop_close", json!({"handle": h}));
    }
}

/// A multiway game saved by postflop_solve_multiway (with bunching and a cash preset, which only
/// theta-api knows) opens with postflop_load_multiway: same values and strategies, and solves on.
#[test]
fn multiway_game_as_theta() {
    let d = dir("multiway");
    let file = d.join("three.theta").to_string_lossy().into_owned();
    let spot = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30,
        "players": [
            {"name": "BB", "stack": 100, "range": "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s"},
            {"name": "CO", "stack": 100, "range": "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s"},
            {"name": "BTN", "stack": 100, "range": "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true}, "iterations": 40, "check_every": 1000, "threads": 2,
        "cash": "wa-1-3", "lines": ["x-x"],
        "bunching": {"default": "8max", "in_pot": ["CO", "BTN", "BB"], "depth_bb": 40},
        "save": file,
    });
    let solved = call("postflop_solve_multiway", spot);
    assert_eq!(solved["saved"]["kind"], "multiway", "{}", solved["saved"]);
    let loaded = call("postflop_load_multiway", json!({"file": file, "lines": ["x-x"]}));
    for k in ["players", "nodes", "lines", "iterations"] {
        assert_eq!(solved[k], loaded[k], "{k}");
    }
    assert_eq!(loaded["spot"]["cash"], "wa-1-3");
    assert!(loaded["bunching"].is_object(), "bunching is rebuilt from the file");
    let more = call("postflop_load_multiway", json!({"file": file, "iterations": 10}));
    assert_eq!(more["iterations"], 50);
    // The heads-up loader names the right operation.
    let e = theta_api::call("postflop_load", &json!({"file": file})).unwrap_err();
    assert!(e.contains("postflop_load_multiway"), "{e}");
}

/// `runout_bets: {"file": path}`: the save keeps the rules, not the path, so it loads back (the same tree and
/// strategies) after the rules file is gone (review 2026-12-20 #18).
#[test]
fn runout_rules_from_a_file_are_saved_as_rules() {
    let d = dir("runout");
    let rules_file = d.join("rules.json");
    let rules = json!([{"street": "river", "cards": "Ac", "oop": {"bet": "33"}}]);
    std::fs::write(&rules_file, json!({"rules": rules}).to_string()).unwrap();
    let mut args = turn();
    args["handle"] = json!("nat-runout");
    args["max_iterations"] = json!(20);
    args["runout_bets"] = json!({"file": rules_file.to_string_lossy()});
    call("postflop_solve", args);
    let want = root_frequencies("nat-runout");
    // The rule is in the tree: OOP's river bet after Ac is 33 % of the pot, elsewhere 75 %.
    let ac = call("postflop_node", json!({"handle": "nat-runout", "line": "check, check, Ac"}));
    let other = call("postflop_node", json!({"handle": "nat-runout", "line": "check, check, 3d"}));
    let pct = |n: &Value| n["actions"].as_array().unwrap().iter().filter_map(|a| a["pct_pot"].as_f64()).collect::<Vec<_>>();
    assert_eq!((pct(&ac), pct(&other)), (vec![33.0], vec![75.0]), "{ac} {other}");
    for ext in ["theta", "cfr"] {
        let file = d.join(format!("turn.{ext}"));
        call("postflop_save", json!({"handle": "nat-runout", "save": file.to_string_lossy()}));
        std::fs::remove_file(&rules_file).ok();
        let h = format!("nat-runout-{ext}");
        call("postflop_load", json!({"file": file.to_string_lossy(), "handle": h}));
        for (a, b) in root_frequencies(&h).iter().zip(&want) {
            assert!((a - b).abs() < 2e-3, "{ext}: {a} vs {b}");
        }
        let back = call("postflop_node", json!({"handle": h, "line": "check, check, Ac"}));
        assert_eq!(pct(&back), vec![33.0], "{ext}");
        call("postflop_close", json!({"handle": h}));
    }
    call("postflop_close", json!({"handle": "nat-runout"}));
}

/// Bunching without a named method is marked as the program's choice, which HRC mode (these tests' mode) turns off where a
/// caller sends it: not for a spot that was solved with it, here or in theta's own mode.
#[test]
fn a_save_keeps_its_bunching_in_hrc_mode() {
    assert!(theta_preflop::compat::hrc());
    let d = dir("hrc-bunching");
    let folds = json!({"folded": [{"seat": "HJ", "range": "22+,A2s+"}, {"seat": "SB", "range": "KK"}]});
    let two = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "stack": 60, "oop_range": "KK,AK,QJs,JTs", "ip_range": "AA,KQ,98s,A2s",
        "bets": {"river": {"bet": "50,a"}}, "max_iterations": 40, "accuracy": 0, "threads": 2, "bunching": folds});
    let three = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50], "allin": true}, "iterations": 20, "threads": 2, "bunching": folds,
        "players": [{"stack": 60, "range": "KK,AK,JTs"}, {"stack": 60, "range": "AA,KQ,98s"}, {"stack": 60, "range": "QQ,AQ,76s"}]});
    for (solve, load, args) in [("postflop_solve", "postflop_load", two), ("postflop_solve_multiway", "postflop_load_multiway", three)] {
        let file = d.join(&format!("{load}.theta")).to_string_lossy().into_owned();
        let mut args = args;
        args["save"] = json!(file);
        let solved = call(solve, args);
        let loaded = call(load, json!({"file": file}));
        for x in [&solved, &loaded] {
            let used = [&x["bunching"], &x["run"]["bunching"], &x["spot"]["bunching"]].into_iter().find(|b| b.is_object()).unwrap_or(&Value::Null);
            assert_eq!(used["method"], "marginal", "{solve}: {used}");
        }
        // The same settings as a file made in theta's own mode has them.
        let mut own = json!({"bunching": loaded["spot"]["bunching"]});
        own["bunching"]["by_default"] = json!(true);
        theta_study::spots::bunching::keep_solved(&mut own);
        assert_eq!(own["bunching"].get("by_default"), None, "{solve}");
    }
}
