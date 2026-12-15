//! theta's native save files through the API: a Monte Carlo hand saved as `.theta` (nash `save`,
//! `convert`) and a postflop spot saved as `.theta` (`postflop_save`) load back exactly; a `.cfr`
//! loads back with the solved strategies (within its 16-bit precision).

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("theta-native-api-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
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
    let _ = std::fs::remove_dir_all(&d);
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
    let _ = std::fs::remove_dir_all(&d);
}
