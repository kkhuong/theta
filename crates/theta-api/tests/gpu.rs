//! postflop_solve's `device`: with the `gpu` feature (macOS), the GPU and the CPU agree within
//! the exploitability bound on a river and a turn spot, in f32 storage and in the last-iterate modes (low_memory,
//! compact); unsupported settings fall back to the CPU with a note. Without the feature, "gpu" falls back with a
//! note.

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
fn agree(board: &str, iterations: u64, kernel: &str) {
    let cpu = call("postflop_solve", spot(board, "cpu", iterations));
    let gpu = call("postflop_solve", spot(board, "gpu", iterations));
    assert_eq!(cpu["run"]["device"], "cpu");
    assert_eq!(gpu["run"]["device"], "gpu", "{}", gpu["run"]);
    // Turns and big rivers run on the breadth-first kernel, small rivers on the subtree kernel, the faster one for each
    // (results/gpu_speed_2026-12-20); CPU runs name none.
    assert_eq!(gpu["run"]["gpu_kernel"], kernel, "{}", gpu["run"]);
    assert!(cpu["run"].get("gpu_kernel").is_none(), "{}", cpu["run"]);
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
    agree("Ks 7d 2c 5h 9s", 200, "subtree");
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn gpu_and_cpu_agree_on_a_turn() {
    agree("Ks 7d 2c 5h", 120, "breadth_first");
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
    // Exact bunching runs on the breadth-first kernel, which says why.
    assert_eq!(auto["run"]["gpu_kernel"], "breadth_first", "{}", auto["run"]);
    assert!(auto["run"]["gpu_kernel_note"].as_str().unwrap_or("").contains("bunching"), "{}", auto["run"]);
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
    // auto on a small river keeps the CPU.
    let auto = call("postflop_solve", spot("Ks 7d 2c 5h 9s", "auto", 10));
    assert_eq!(auto["run"]["device"], "cpu", "{}", auto["run"]);
}

/// A lock after a GPU solve re-solves on the GPU (2026-12-21: locks on the Metal kernels), and agrees with the same
/// lock after a CPU solve: game values within the sum of the exploitabilities, the locked frequency exact on both.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn a_lock_after_a_gpu_solve_runs_on_the_gpu() {
    let lock = |device: &str| {
        let solved = call("postflop_solve", spot("Ks 7d 2c 5h 9s", device, 60));
        assert_eq!(solved["run"]["device"], if device == "cpu" { "cpu" } else { "gpu" }, "{}", solved["run"]);
        let h = solved["handle"].as_str().unwrap();
        call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "max_iterations": 100}))
    };
    let (cpu, gpu) = (lock("cpu"), lock("gpu"));
    assert_eq!(gpu["run"]["device"], "gpu", "a locked spot solves on the GPU: {}", gpu["run"]);
    assert_eq!(cpu["run"]["device"], "cpu", "{}", cpu["run"]);
    let after = |r: &Value| r["after"].clone();
    let (ac, ag) = (after(&cpu), after(&gpu));
    let (ec, eg) = (f(&ac["exploitability"]), f(&ag["exploitability"]));
    let bound = ec + eg + 0.002 * 100.0;
    for p in ["oop", "ip"] {
        let (a, b) = (f(&ac["game_value"][p]), f(&ag["game_value"][p]));
        assert!((a - b).abs() <= bound, "{p}: cpu {a} gpu {b}, bound {bound}");
    }
}

/// Auto keeps a locked solve on the CPU, with the reason, until locked solves are measured on the GPU; the same spot
/// unlocked is back on auto's device. Exact bunching: the class auto sends to the GPU without a tuning file
/// (THETA_TUNE=off, the test suite's setting).
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn auto_keeps_a_locked_solve_on_the_cpu() {
    let mut s = spot("Ks 7d 2c 5h 9s", "auto", 20);
    s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    let solved = call("postflop_solve", s);
    assert_eq!(solved["run"]["device"], "gpu", "{}", solved["run"]);
    let h = solved["handle"].as_str().unwrap();
    let locked = call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "max_iterations": 20}));
    assert_eq!(locked["run"]["device"], "cpu", "{}", locked["run"]);
    assert!(locked["run"]["device_note"].as_str().unwrap().contains("node locks"), "{}", locked["run"]);
    let unlocked = call("postflop_lock", json!({"handle": h, "line": "", "unlock": true, "max_iterations": 20}));
    assert_eq!(unlocked["run"]["device"], "gpu", "{}", unlocked["run"]);
    assert_eq!(unlocked["run"]["device_note"], solved["run"]["device_note"]);
}

/// A lock under device both solves on the CPU with the reason; unlocked, the spot is back on both, without the note.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn an_unlocked_spot_is_back_on_device_both() {
    let solved = call("postflop_solve", spot("Ks 7d 2c 5h", "both", 20));
    assert_eq!(solved["run"]["device"], "both", "{}", solved["run"]);
    let h = solved["handle"].as_str().unwrap();
    let locked = call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "max_iterations": 20}));
    assert_eq!(locked["run"]["device"], "cpu", "{}", locked["run"]);
    assert!(locked["run"]["device_note"].as_str().unwrap().contains("node locks"), "{}", locked["run"]);
    let unlocked = call("postflop_lock", json!({"handle": h, "line": "", "unlock": true, "max_iterations": 20}));
    assert_eq!(unlocked["run"]["device"], "both", "{}", unlocked["run"]);
    assert!(!unlocked["run"]["device_note"].as_str().unwrap_or_default().contains("node locks"), "{}", unlocked["run"]);
}

/// low_memory and storage compact (DCFR+, the last iterate, no strategy sums) on the GPU: the solve runs there, with
/// the spike guard's checks at the same iterations as the CPU's, and agrees with the CPU: game values within the sum
/// of the two exploitabilities (each answer is an epsilon-equilibrium), exploitability within a quarter of the larger
/// plus 0.2 % of the pot (the last iterate oscillates; theta-postflop's `gpu::tests` compare closer, against the
/// CPU's own rounding noise).
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn low_memory_and_compact_on_the_gpu_agree_with_the_cpu() {
    for (key, value) in [("low_memory", json!(true)), ("storage", json!("compact"))] {
        let solve = |device: &str| {
            let mut s = spot("Ks 7d 2c 5h", device, 120);
            s[key] = value.clone();
            s["check_every"] = json!(20);
            call("postflop_solve", s)
        };
        let (cpu, gpu) = (solve("cpu"), solve("gpu"));
        assert_eq!(cpu["run"]["device"], "cpu");
        assert_eq!(gpu["run"]["device"], "gpu", "{key}: {}", gpu["run"]);
        // low_memory (f32 rows) and compact (8-bit river rows) on the breadth-first kernel (results/gpu_speed_2026-12-20).
        assert_eq!(gpu["run"]["gpu_kernel"], "breadth_first", "{key}: {}", gpu["run"]);
        assert_eq!(gpu["run"]["estimate"]["low_memory"], true, "{key}");
        if key == "storage" {
            assert_eq!(gpu["run"]["estimate"]["storage"], "compact");
        }
        let checks = |r: &Value| r["run"]["checks"].as_array().unwrap().iter().map(|c| c["iteration"].as_u64().unwrap()).collect::<Vec<_>>();
        assert_eq!(checks(&gpu), checks(&cpu), "{key}: the guard's checks");
        assert_eq!(checks(&gpu), vec![20, 40, 60, 80, 100, 120], "{key}");
        assert_eq!(gpu.get("accuracy_warning").is_some(), cpu.get("accuracy_warning").is_some(), "{key}");
        let (ec, eg) = (f(&cpu["exploitability"]), f(&gpu["exploitability"]));
        let bound = ec + eg + 0.002 * 100.0;
        for p in ["oop", "ip"] {
            let (a, b) = (f(&cpu["game_value"][p]), f(&gpu["game_value"][p]));
            assert!((a - b).abs() <= bound, "{key} {p}: cpu {a} gpu {b}, bound {bound}");
        }
        assert!((ec - eg).abs() <= 0.002 * 100.0 + 0.25 * ec.max(eg), "{key}: exploitability cpu {ec} gpu {eg}");
    }
}

/// auto in the last-iterate modes: exact bunching goes to the GPU (4-7x faster there, results/gpu_compact_2026-12-18),
/// chip EV stays on the CPU (faster there); the GPU's options outside dcfr+ fall back with a note.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn last_iterate_auto_and_fallbacks() {
    let mut s = spot("Ks 7d 2c 5h 9s", "auto", 40);
    s["storage"] = json!("compact");
    s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    let r = call("postflop_solve", s);
    assert_eq!(r["run"]["device"], "gpu", "{}", r["run"]);
    let mut s = spot("Ks 7d 2c 5h 9s", "auto", 20);
    s["low_memory"] = json!(true);
    let r = call("postflop_solve", s);
    assert_eq!(r["run"]["device"], "cpu", "{}", r["run"]);
    // Another variant or pruning: the CPU, with the reason.
    let mut s = spot("Ks 7d 2c 5h 9s", "gpu", 20);
    s["low_memory"] = json!(true);
    s["cfr_variant"] = json!("pcfr+");
    let r = call("postflop_solve", s);
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].as_str().unwrap_or("").contains("cfr_variant"), "{}", r["run"]);
    // 16-bit storage (2026-12-21): the subtree kernel; with bunching, the CPU with the reason.
    let mut s = spot("Ks 7d 2c 5h 9s", "gpu", 20);
    s["storage"] = json!("16bit");
    let r = call("postflop_solve", s.clone());
    assert_eq!((&r["run"]["device"], &r["run"]["gpu_kernel"]), (&json!("gpu"), &json!("subtree")), "{}", r["run"]);
    s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    let r = call("postflop_solve", s);
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].as_str().unwrap_or("").contains("16bit"), "{}", r["run"]);
}

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl")))]
#[test]
fn gpu_without_the_feature_falls_back() {
    let r = call("postflop_solve", spot("Ks 7d 2c 5h 9s", "gpu", 10));
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].as_str().unwrap().contains("--features gpu"), "{}", r["run"]);
}

/// Solves `args` with the GPU failing `skip` steps into it.
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn failing(skip: u32, fault: theta_postflop::gpu_fault::Fault, args: &Value) -> Result<Value, String> {
    use theta_postflop::gpu_fault::inject;
    inject(Some((skip, fault)));
    let r = theta_study::spots::with_device_warnings(|| theta_api::call("postflop_solve", args));
    assert_eq!(inject(None), None, "the failure was never reached: {args}");
    r.map(|o| o.json)
}

/// The GPU fails at the start, midway, at the last iteration, or when its rows are read for an exploitability check or
/// at the end: device gpu and both give the CPU's own answer to the bit and say what happened; gpu_only is an error.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn a_gpu_failure_is_solved_again_on_the_cpu_and_said() {
    use theta_postflop::gpu_fault::Fault::*;
    if !theta_study::spots::gpu_ready() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let args = |board: &str, storage: &str, device: &str| {
        let mut s = spot(board, device, 40);
        (s["check_every"], s["storage"], s["cache"]) = (json!(10), json!(storage), json!(false));
        s
    };
    for (board, storage, device, per_check) in [
        // Steps between two checks: one command of 10 iterations, or the split's two passes an iteration.
        ("Ks 7d 2c 5h 9s", "f32", "gpu", 1),
        ("Ks 7d 2c 5h", "f32", "gpu", 1),
        ("Ks 7d 2c 5h 9s", "low_memory", "gpu", 1),
        ("Ks 7d 2c 5h", "f32", "both", 20),
    ] {
        let cpu = call("postflop_solve", args(board, storage, "cpu"));
        for (skip, fault) in [(0, Error), (0, Silent), (2 * per_check, LateError), (2 * per_check, Silent), (4 * per_check - 1, Error), (4 * per_check - 1, Silent), (per_check, CopyBack)] {
            let what = format!("{board} {storage} {device} {fault:?} after {skip}");
            let r = failing(skip, fault, &args(board, storage, device)).unwrap_or_else(|e| panic!("{what}: {e}"));
            let run = &r["run"];
            assert_eq!((&run["device"], &run["iterations"], &run["gpu_failure"]["device"]), (&json!("cpu"), &json!(40), &json!(device)), "{what}: {run}");
            assert!(run.get("gpu_kernel").is_none(), "{what}: {run}");
            for k in ["game_value", "exploitability", "best_response", "iterations"] {
                assert_eq!(r[k], cpu[k], "{what}: {k}");
            }
            let note = run["device_note"].as_str().unwrap_or_default();
            assert!(note.contains("the GPU failed during the solve") && note.contains("solved again from the start on the CPU"), "{what}: {run}");
            assert!(r["warnings"].to_string().contains("the GPU failed during the solve"), "{what}: {}", r["warnings"]);
        }
    }
    let e = failing(1, Silent, &args("Ks 7d 2c 5h 9s", "f32", "gpu_only")).unwrap_err();
    assert!(e.contains("device refused: gpu_only: the GPU failed during the solve"), "{e}");
    let e = theta_study::spots::with_required_device(|| failing(1, Error, &args("Ks 7d 2c 5h", "f32", "both"))).unwrap_err();
    assert!(e.contains("device refused: both: the GPU failed during the solve"), "{e}");
}

/// `auto` that chose the GPU does the same.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn auto_solves_again_on_the_cpu_after_a_gpu_failure() {
    use theta_postflop::gpu_fault::Fault;
    let gpu = json!("gpu");
    let table = json!({"turn/small/chipev": gpu, "turn/medium/chipev": gpu, "turn/large/chipev": gpu});
    let mut a = spot("Ks 7d 2c 5h", "auto", 40);
    a["cache"] = json!(false);
    theta_runtime::tuning::with_override("postflop.device", table, || {
        let good = call("postflop_solve", a.clone());
        if good["run"]["device"] != "gpu" {
            eprintln!("auto does not choose the GPU here ({}): skipped", good["run"]["device_note"]);
            return;
        }
        let r = failing(0, Fault::Silent, &a).unwrap();
        assert_eq!((&r["run"]["device"], &r["run"]["gpu_failure"]["device"]), (&json!("cpu"), &json!("gpu")), "{}", r["run"]);
    });
}
