//! postflop_solve's `device`: with the `gpu` feature (macOS), the GPU and the CPU agree within
//! the exploitability bound on a river and a turn spot; unsupported settings fall back to the
//! CPU with a note. Without the feature, "gpu" falls back with a note.

#![cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn spot(board: &str, device: &str, iterations: u64) -> Value {
    json!({
        "board": board, "pot": 100, "stack": 150,
        "oop_range": "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s",
        "ip_range": "AA,KK,JJ,TT,77,AK,AJ,KQ,KT,QJ,J9s,T8s,A4s,87s,54s",
        "bets": {"flop": {"bet": "50", "raise": "100"}, "turn": {"bet": "50", "raise": "100"}, "river": {"bet": "50,a", "raise": "100"}},
        "cap": 2, "accuracy": 0, "max_iterations": iterations, "check_every": iterations, "threads": 4, "device": device,
    })
}

/// Two solves of the same spot: game values within the sum of their exploitabilities (plus
/// float noise), exploitability close.
fn agree(board: &str, iterations: u64) {
    let cpu = call("postflop_solve", spot(board, "cpu", iterations));
    let gpu = call("postflop_solve", spot(board, "gpu", iterations));
    assert_eq!(cpu["run"]["device"], "cpu");
    assert_eq!(gpu["run"]["device"], "gpu", "{}", gpu["run"]);
    let (ec, eg) = (f(&cpu["exploitability"]), f(&gpu["exploitability"]));
    let bound = ec + eg + 0.002 * 100.0;
    for p in ["oop", "ip"] {
        let (a, b) = (f(&cpu["game_value"][p]), f(&gpu["game_value"][p]));
        assert!((a - b).abs() <= bound, "{board} {p}: cpu {a} gpu {b}, bound {bound}");
    }
    assert!((ec - eg).abs() <= 0.002 * 100.0 + 0.1 * ec.max(eg), "{board}: exploitability cpu {ec} gpu {eg}");
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn gpu_and_cpu_agree_on_a_river() {
    agree("Ks 7d 2c 5h 9s", 200);
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn gpu_and_cpu_agree_on_a_turn() {
    agree("Ks 7d 2c 5h", 120);
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn icm_on_the_gpu_agrees_with_the_cpu() {
    let icm = |device: &str| {
        let mut s = spot("Ks 7d 2c 5h", device, 120);
        s["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        s["table"] = json!({"stacks": [200, 200], "other_stacks": [300]});
        call("postflop_solve", s)
    };
    let (cpu, gpu) = (icm("cpu"), icm("gpu"));
    assert_eq!(gpu["run"]["device"], "gpu", "{}", gpu["run"]);
    let bound = f(&cpu["exploitability"]) + f(&gpu["exploitability"]) + 0.01;
    for p in ["oop", "ip"] {
        let (a, b) = (f(&cpu["game_value"][p]), f(&gpu["game_value"][p]));
        assert!((a - b).abs() <= bound, "{p}: cpu {a} gpu {b}, bound {bound}");
    }
}

/// Exact bunching: auto puts it on the GPU (where it measured 4-8x faster), and the GPU and the
/// CPU agree.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn exact_bunching_goes_to_the_gpu_and_agrees() {
    let bunched = |device: &str| {
        let mut s = spot("Ks 7d 2c 5h 9s", device, 150);
        s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
        call("postflop_solve", s)
    };
    let (cpu, auto) = (bunched("cpu"), bunched("auto"));
    assert_eq!(auto["run"]["device"], "gpu", "{}", auto["run"]);
    let bound = f(&cpu["exploitability"]) + f(&auto["exploitability"]) + 0.2;
    for p in ["oop", "ip"] {
        let (a, b) = (f(&cpu["game_value"][p]), f(&auto["game_value"][p]));
        assert!((a - b).abs() <= bound, "{p}: cpu {a} gpu {b}, bound {bound}");
    }
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn unsupported_settings_fall_back_to_the_cpu() {
    let mut s = spot("Ks 7d 2c 5h 9s", "gpu", 20);
    s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
    let r = call("postflop_solve", s);
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].as_str().unwrap_or("").contains("bunching"), "{}", r["run"]);
    // A lock after a GPU solve: the new solve runs on the CPU.
    let solved = call("postflop_solve", spot("Ks 7d 2c 5h 9s", "gpu", 20));
    assert_eq!(solved["run"]["device"], "gpu");
    let h = solved["handle"].as_str().unwrap();
    let locked = call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "max_iterations": 10}));
    let text = locked.to_string();
    assert!(!text.contains("\"device\":\"gpu\""), "a locked spot solves on the CPU: {text}");
    // auto on a small river keeps the CPU.
    let auto = call("postflop_solve", spot("Ks 7d 2c 5h 9s", "auto", 10));
    assert_eq!(auto["run"]["device"], "cpu", "{}", auto["run"]);
}

#[cfg(not(all(feature = "gpu", target_os = "macos")))]
#[test]
fn gpu_without_the_feature_falls_back() {
    let r = call("postflop_solve", spot("Ks 7d 2c 5h 9s", "gpu", 10));
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].as_str().unwrap().contains("--features gpu"), "{}", r["run"]);
}
