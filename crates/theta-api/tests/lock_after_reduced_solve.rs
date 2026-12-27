//! A last-iterate solve (low_memory, storage compact) on the suit-isomorphic tree, on the CPU and (with the `gpu`
//! feature, macOS) on the GPU, then a node lock on one runout: the lock breaks the suit symmetry, so the game is
//! expanded to the full tree while it is parked between solves (theta-postflop `Game::expand_isomorphic`). The lock
//! at the node's own strategy changes nothing (game values as before), and the solve after it tracks the same flow
//! on the full tree built as such. Before 2026-12-20 the expansion lost a parked game's regrets (the compact
//! storage lost the turn rows' regrets and low_memory solved on from zero regrets), and a compact lock at a river
//! decision (8-bit rows) panicked; it is now refused with the reason.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn spot(board: &str, device: &str, storage: &str, isomorphic: bool) -> Value {
    let flop = board.split_whitespace().count() == 3;
    let mut s = json!({
        "board": board, "pot": 100, "ante": 0, "stack": 150,
        "oop_range": "AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s",
        "ip_range": "AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s",
        "bets": {"river": {"bet": "50", "raise": "100"}, "turn": {"bet": if flop { "" } else { "50" }, "raise": "100"}, "flop": {"bet": "", "raise": "100"}},
        "cap": 2, "accuracy": 0, "max_iterations": 60, "check_every": 60, "threads": 6, "device": device,
        "isomorphic": isomorphic, "spike_guard": false,
    });
    match storage {
        "low_memory" => s["low_memory"] = json!(true),
        other => s["storage"] = json!(other),
    }
    s
}

/// Solve, lock one runout's first decision at its own strategy (lock only), then solve 40 more iterations: the game
/// values right after the lock, and the exploitability after the second solve.
fn run(board: &str, line: &str, device: &str, storage: &str, isomorphic: bool) -> ([f64; 2], [f64; 2], f64, f64) {
    let r = call("postflop_solve", spot(board, device, storage, isomorphic));
    let h = r["handle"].as_str().unwrap().to_string();
    if device == "gpu" {
        assert_eq!(r["run"]["device"], "gpu", "{}", r["run"]);
    }
    let gv = |v: &Value| [f(&v["game_value"]["oop"]), f(&v["game_value"]["ip"])];
    let before = gv(&r);
    // The node's own strategy, hand by hand ("to its current strategy": no strategy given).
    let l = call("postflop_lock", json!({"handle": h, "line": line, "max_iterations": 0}));
    let after = gv(&l["after"]);
    let l2 = call("postflop_lock", json!({"handle": h, "line": line, "max_iterations": 40, "accuracy": 0, "check_every": 40}));
    let e2 = f(&l2["after"]["exploitability"]);
    call("postflop_close", json!({"handle": h}));
    (before, after, f(&r["exploitability"]), e2)
}

#[test]
fn locking_a_runout_after_a_reduced_last_iterate_solve() {
    let mut devices = vec!["cpu"];
    if cfg!(all(feature = "gpu", target_os = "macos")) {
        devices.push("gpu");
    }
    for (board, line) in [("7c 7d Ah", "check, check, 2c"), ("Kh 9h 5d 2d", "check, check, 3c")] {
        let river = board.split_whitespace().count() == 4;
        for device in &devices {
            for storage in ["low_memory", "compact"] {
                if river && storage == "compact" {
                    // The river's 8-bit rows: refused with the reason, the spot still open and readable.
                    let r = call("postflop_solve", spot(board, device, storage, true));
                    let h = r["handle"].as_str().unwrap();
                    let e = theta_api::call("postflop_lock", &json!({"handle": h, "line": line, "max_iterations": 0})).err().expect("a compact river lock");
                    assert!(e.to_string().contains("8-bit"), "{e}");
                    call("postflop_node", json!({"handle": h, "line": ""}));
                    call("postflop_close", json!({"handle": h}));
                    continue;
                }
                let (b, a, e1, e2) = run(board, line, device, storage, true);
                let (_, _, f1, f2) = run(board, line, device, storage, false);
                eprintln!("{board} {device} {storage}: values {b:?} -> {a:?}; exploitability {e1:.4} then {e2:.4} (full tree {f1:.4} then {f2:.4})");
                for p in 0..2 {
                    assert!((a[p] - b[p]).abs() <= 0.01, "{board} {device} {storage}: game values {b:?} -> {a:?} after a lock at the node's own strategy");
                }
                if *device == "cpu" && storage == "low_memory" {
                    // The CPU's reduction is exact and low_memory rounds no rows: the same numbers as the full tree.
                    assert!((e1 - f1).abs() <= 1e-9 && (e2 - f2).abs() <= 1e-9, "{board}: {e1} then {e2} vs the full tree's {f1} then {f2}");
                }
                assert!(e2 <= 1.5 * f2 + f1.max(e1) + 0.05, "{board} {device} {storage}: after the lock {e2} vs the full tree's {f2}");
            }
        }
    }
}
