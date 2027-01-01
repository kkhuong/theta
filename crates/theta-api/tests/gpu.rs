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
        "board": board, "pot": 100, "ante": 0, "stack": 150,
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

/// The default bunching, 2-way, through the operation on whatever GPU this build has (Metal, CubeCL's; none: the CPU): the answer has the
/// weights in it, in every storage. A GPU's EVs are nearer to the CPU's than a solve without the weights is; the CPU's own say why it was the CPU, and
/// a kernel that broke is not one that refused.
#[test]
fn default_bunching_is_never_solved_without_its_weights() {
    for storage in ["f32", "16bit", "compact"] {
        let ask = |device: &str, method: &str| {
            let mut s = spot("Ks 7d 2c 5h 9s", device, 20);
            s["storage"] = json!(storage);
            s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": method});
            call("postflop_solve", s)
        };
        let (cpu, plain, gpu) = (ask("cpu", "marginal"), ask("cpu", "none"), ask("gpu", "marginal"));
        assert_eq!(gpu["run"]["bunching"]["method"], "marginal", "{storage}: {}", gpu["run"]);
        assert!(gpu["run"]["gpu_failure"].is_null(), "{storage}: {}", gpu["run"]);
        let apart = |r: &Value| ["oop", "ip"].iter().map(|p| (f(&r["game_value"][p]) - f(&cpu["game_value"][p])).abs()).fold(0.0, f64::max);
        let (near, far) = (apart(&gpu), apart(&plain));
        eprintln!("{storage} on {}: {near:.6} from the CPU, without the weights {far:.4}", gpu["run"]["device"]);
        if gpu["run"]["device"] == "gpu" {
            assert!(far > 5.0 * near, "{storage}: {near} from the CPU, without the weights {far}");
        } else {
            assert!(near == 0.0 && far > 0.0 && gpu["run"]["device_note"].as_str().is_some_and(|n| !n.is_empty()), "{storage}: {}", gpu["run"]);
        }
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
    s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "separable"});
    let r = call("postflop_solve", s);
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].as_str().unwrap_or("").contains("bunching"), "{}", r["run"]);
    // The default method runs on the GPU, in every storage.
    for storage in ["f32", "16bit", "compact"] {
        let mut s = spot("Ks 7d 2c 5h 9s", "gpu", 20);
        s["storage"] = json!(storage);
        s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20});
        let r = call("postflop_solve", s);
        assert_eq!((r["run"]["device"].as_str(), r["run"]["bunching"]["method"].as_str()), (Some("gpu"), Some("marginal")), "{storage}: {}", r["run"]);
    }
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

/// Without a measurement of the locked class auto solves it on the CPU and says so; the same spot unlocked is back on auto's
/// device. Exact bunching: the class auto sends to the GPU without a tuning file (THETA_TUNE=off, the test suite's setting).
/// (With one: tests/device_locked.rs.)
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn auto_keeps_an_unmeasured_locked_solve_on_the_cpu() {
    let mut s = spot("Ks 7d 2c 5h 9s", "auto", 20);
    s["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    let solved = call("postflop_solve", s);
    assert_eq!(solved["run"]["device"], "gpu", "{}", solved["run"]);
    let h = solved["handle"].as_str().unwrap();
    let locked = call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "max_iterations": 20}));
    assert_eq!(locked["run"]["device"], "cpu", "{}", locked["run"]);
    let note = locked["run"]["device_note"].as_str().unwrap();
    assert!(note.contains("+locked is not measured on this machine") && note.contains("theta tune"), "{note}");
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

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
#[test]
fn gpu_without_the_feature_falls_back() {
    let r = call("postflop_solve", spot("Ks 7d 2c 5h 9s", "gpu", 10));
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].as_str().unwrap().contains("--features gpu"), "{}", r["run"]);
}

/// postflop_solve_multiway's `device`: the 3-way GPU kernel within the contract of the CPU on a small river; what it
/// does not run (here two players) solves on the CPU with the reason, and is an error under gpu_only.
#[test]
fn multiway_device() {
    let spot = |device: &str| {
        json!({"board": "Ks8d4c7h2s", "pot": 9, "ante": 0, "iterations": 60, "check_every": 60, "target_exploitability": 0, "threads": 4, "device": device,
            "players": [{"name": "SB", "stack": 40, "range": "AA,KK,88,AK,KQ,KJ,QJ,JT,T9s"}, {"name": "BB", "stack": 40, "range": "KQ,KT,87s,76s,A8s,QJ,JT,44"},
                {"name": "BTN", "stack": 40, "range": "AK,AQ,K9s,88,77,JT,T9s,A5s"}],
            "bets": {"bet": [50], "raise": [100], "allin": true}})
    };
    let cpu = call("postflop_solve_multiway", spot("cpu"));
    assert_eq!(cpu["run"]["device"], "cpu", "{}", cpu["run"]);
    assert!(cpu["run"]["device_note"].is_null());
    let r = call("postflop_solve_multiway", spot("gpu"));
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    let has_gpu = theta_postflop::gpu_multiway::GpuMultiway::available();
    // CubeCL runs it on CUDA and on a Vulkan card, and refuses it on software Vulkan: there the answer says so.
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    let has_gpu = {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        let cuda = var("THETA_GPU_TEST") == "1" && var("THETA_CUBECL_RUNTIME") == "cuda";
        cfg!(feature = "gpu-cubecl") && (cuda || r["run"]["device"] == "gpu")
    };
    if has_gpu {
        assert_eq!(r["run"]["device"], "gpu", "{}", r["run"]);
        let kernel = r["run"]["gpu_kernel"].as_str().unwrap_or("");
        assert!(kernel == "metal" || kernel.starts_with("cubecl-"), "{}", r["run"]);
        for p in 0..3 {
            let (a, b) = (f(&cpu["players"][p]["ev"]), f(&r["players"][p]["ev"]));
            assert!((a - b).abs() < 0.002 * 9.0, "player {p}: EV {a} on the CPU, {b} on the GPU");
        }
        // `auto` without a tuning file: a tree this small stays on the CPU by the default, and the note says that it was not measured.
        let r = call("postflop_solve_multiway", spot("auto"));
        assert_eq!(r["run"]["device"], "cpu", "{}", r["run"]);
        assert!(r["run"]["device_note"].as_str().is_some_and(|n| n.starts_with("auto chose the CPU") && n.contains("not measured on this machine")), "{}", r["run"]);
        let mut two = spot("gpu");
        two["players"].as_array_mut().unwrap().pop();
        let r = call("postflop_solve_multiway", two.clone());
        assert_eq!(r["run"]["device"], "cpu", "{}", r["run"]);
        assert!(r["run"]["device_note"].as_str().is_some_and(|n| !n.is_empty()), "{}", r["run"]);
        two["device"] = json!("gpu_only");
        let e = theta_api::call("postflop_solve_multiway", &two).unwrap_err().to_string();
        assert!(e.contains("gpu_only refused"), "{e}");
    } else {
        assert!(r["run"]["device_note"].as_str().is_some_and(|n| !n.is_empty()), "{}", r["run"]);
    }
    assert!(theta_api::call("postflop_solve_multiway", &spot("fast")).is_err());
}

/// The 3-way GPU failing at its first step, midway, at an exploitability check or when its rows are copied back: device
/// gpu gives the CPU's own answer to the bit (the game built again, solved from the start) and says so; gpu_only is an
/// error.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn multiway_gpu_failure_is_solved_again_on_the_cpu() {
    use theta_postflop::gpu_fault::{inject, Fault::*};
    if !theta_postflop::gpu_multiway::GpuMultiway::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let spot = |device: &str| {
        json!({"board": "Ks8d4c7h2s", "pot": 9, "ante": 0, "iterations": 20, "check_every": 10, "target_exploitability": 0, "threads": 2, "device": device,
            "players": [{"name": "SB", "stack": 40, "range": "AA,KK,AK,KQ,QJ"}, {"name": "BB", "stack": 40, "range": "KQ,KT,87s,44,A8s"},
                {"name": "BTN", "stack": 40, "range": "AK,AQ,88,T9s,JT"}],
            "bets": {"bet": [50], "raise": [100], "allin": true}})
    };
    let cpu = call("postflop_solve_multiway", spot("cpu"));
    // Steps: one command buffer an iteration; a check is six (EV and best response, a pass per traverser).
    for (skip, fault) in [(0, Error), (0, Silent), (5, LateError), (5, Silent), (10, Error), (12, Silent), (0, CopyBack)] {
        let what = format!("{fault:?} after {skip}");
        inject(Some((skip, fault)));
        let r = call("postflop_solve_multiway", spot("gpu"));
        assert_eq!(inject(None), None, "{what}: the failure was never reached");
        let run = &r["run"];
        assert_eq!((&run["device"], &run["gpu_failure"]["device"]), (&json!("cpu"), &json!("gpu")), "{what}: {run}");
        assert!(run["device_note"].as_str().is_some_and(|n| n.contains("the GPU failed during the solve") && n.contains("solved again from the start")), "{what}: {run}");
        for k in ["players", "iterations", "convergence"] {
            if k == "convergence" {
                let it = |v: &Value| v.as_array().unwrap().iter().map(|c| (c["iteration"].clone(), c["max_gain"].clone())).collect::<Vec<_>>();
                assert_eq!(it(&r[k]), it(&cpu[k]), "{what}: {k}");
            } else {
                assert_eq!(r[k], cpu[k], "{what}: {k}");
            }
        }
    }
    inject(Some((3, Silent)));
    let e = theta_api::call("postflop_solve_multiway", &spot("gpu_only")).unwrap_err().to_string();
    inject(None);
    assert!(e.contains("gpu_only refused: the GPU failed during the solve") && e.contains("never written"), "{e}");
    assert_eq!(theta_runtime::fault::of(&e).map(|f| f.code), Some(theta_runtime::fault::Code::Gpu), "the app has a sentence for it");
}

/// The device's note and the spike guard's warning are separate fields: a 3-way solve the GPU refuses that also stops
/// on a spike reports both. (The last iterate of a small river checked every iteration spikes within a few tries.)
#[test]
fn multiway_device_note_beside_accuracy_warning() {
    let found = (10..200).step_by(3).find_map(|iterations| {
        let r = call("postflop_solve_multiway", json!({"board": "Ks8d4c7h2s", "pot": 9, "ante": 0, "iterations": iterations, "check_every": 1,
            "target_exploitability": 0, "threads": 2, "low_memory": true, "spike_grace": 0, "device": "gpu", "evaluator": "general",
            "players": [{"name": "SB", "stack": 40, "range": "AA,KK,AK,KQ"}, {"name": "BB", "stack": 40, "range": "KQ,KT,87s,44"}, {"name": "BTN", "stack": 40, "range": "AK,AQ,88,T9s"}],
            "bets": {"bet": [50], "raise": [], "allin": true}}));
        assert_eq!(r["run"]["device"], "cpu", "{}", r["run"]);
        assert!(r["run"]["device_note"].as_str().is_some_and(|n| n.contains("evaluator")), "{}", r["run"]);
        r.get("accuracy_warning").is_some_and(Value::is_object).then_some(r)
    });
    let r = found.expect("no spike in any of the runs");
    assert!(r["run"]["device_note"].is_string() && r["accuracy_warning"].is_object(), "{r}");
}

/// Solves `args` with the GPU failing once, in the step `when` names.
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn failing(when: theta_postflop::gpu_fault::When, fault: theta_postflop::gpu_fault::Fault, args: &Value) -> Result<Value, String> {
    use theta_postflop::gpu_fault::{inject, inject_when};
    inject_when(Some((when, fault)));
    let r = theta_study::spots::with_device_warnings(|| theta_api::call("postflop_solve", args));
    assert_eq!(inject(None), None, "the failure was never reached: {args}");
    r.map(|o| o.json)
}

/// The GPU fails at the start, midway, at the last iteration, or when its rows are read for an exploitability check or
/// at the end: device gpu and both give the CPU's own answer to the bit and say what happened; gpu_only is an error.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn a_gpu_failure_is_solved_again_on_the_cpu_and_said() {
    use theta_postflop::gpu_fault::{Fault::*, When::*};
    if !theta_study::spots::gpu_ready() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let args = |board: &str, storage: &str, device: &str| {
        let mut s = spot(board, device, 40);
        (s["check_every"], s["cache"]) = (json!(10), json!(false));
        if storage == "low_memory" {
            s["low_memory"] = json!(true);
        } else {
            s["storage"] = json!(storage);
        }
        s
    };
    // 40 iterations, a check every 10. The split's steps are its passes, two an iteration, so they can be counted.
    let (on_gpu, split) = ([InIteration(21), InIteration(40)], [AfterSteps(40), AfterSteps(79)]);
    for (board, storage, device, [midway, last]) in [
        ("Ks 7d 2c 5h 9s", "f32", "gpu", on_gpu),
        ("Ks 7d 2c 5h", "f32", "gpu", on_gpu),
        ("Ks 7d 2c 5h 9s", "low_memory", "gpu", on_gpu),
        ("Ks 7d 2c 5h", "f32", "both", split),
    ] {
        let cpu = call("postflop_solve", args(board, storage, "cpu"));
        let start = AfterSteps(0);
        for (when, fault) in [(start, Error), (start, Silent), (midway, LateError), (midway, Silent), (last, Error), (last, Silent), (midway, CopyBack)] {
            let what = format!("{board} {storage} {device} {fault:?} {when:?}");
            let r = failing(when, fault, &args(board, storage, device)).unwrap_or_else(|e| panic!("{what}: {e}"));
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
    let e = failing(AfterSteps(1), Silent, &args("Ks 7d 2c 5h 9s", "f32", "gpu_only")).unwrap_err();
    assert!(e.contains("device refused: gpu_only: the GPU failed during the solve"), "{e}");
    assert_eq!(theta_runtime::fault::of(&e).map(|f| f.code), Some(theta_runtime::fault::Code::Gpu), "the app has a sentence for it");
    let e = theta_study::spots::with_required_device(|| failing(AfterSteps(1), Error, &args("Ks 7d 2c 5h", "f32", "both"))).unwrap_err();
    assert!(e.contains("device refused: both: the GPU failed during the solve"), "{e}");
}
