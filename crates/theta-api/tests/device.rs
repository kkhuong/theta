//! The `device` option (cpu | gpu | both | auto) of postflop_solve and postflop_report: what is refused and why, what
//! the answer says ran, and the report's GPU worker (device both on a batch of flops: rows in flop order, each with
//! the device that solved it; the CPU's rows the same bits as a CPU-only report, the GPU's within the agreement
//! bound). Without the `gpu` feature, both and gpu fall back with the reason. No ante: every spot starts postflop
//! (the pot is dead money at the root).

#![cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

const R: &str = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";

fn river(device: &str) -> Value {
    json!({"board": "Ks7d2c5h9s", "pot": 100, "ante": 0, "stack": 150, "oop_range": R, "ip_range": R,
           "bets": {"river": {"bet": "50,a", "raise": "a"}}, "cap": 2, "accuracy": 0, "max_iterations": 30,
           "check_every": 30, "threads": 2, "device": device, "cache": false})
}

/// A small flop report spot: one 75 % bet per street, raises all-in, cap 1, a fixed number of iterations.
fn report_spot() -> Value {
    json!({"pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,KK,QQ,JJ,AK,AQ,KQ,QJ,JT,T9s,98s", "ip_range": "AA,KK,TT,99,AK,AJ,KJ,QJ,J9s,87s",
           "bets": {"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
           "cap": 1, "accuracy": 0, "max_iterations": 20, "check_every": 20, "settle": false, "threads": 4})
}

const FLOPS: [&str; 3] = ["Kh7d2c", "9s8s4d", "AhJc5d"];

fn report(device: &str) -> Value {
    call("postflop_report", json!({"spot": report_spot(), "flops": FLOPS, "refresh": true, "lead_raise": "", "device": device}))
}

#[test]
fn unknown_devices_and_shares_are_refused() {
    let e = theta_api::call("postflop_solve", &river("fast")).unwrap_err();
    assert!(e.contains("auto, cpu, gpu, gpu_only or both"), "{e}");
    let mut a = river("both");
    a["gpu_share"] = json!(1.5);
    let e = theta_api::call("postflop_solve", &a).unwrap_err();
    assert!(e.contains("gpu_share"), "{e}");
    let e = theta_api::call("postflop_report", &json!({"spot": report_spot(), "flops": ["Kh7d2c"], "device": "fast"})).unwrap_err();
    assert!(e.contains("auto, cpu, gpu or both"), "{e}");
}

/// cpu is never refused and has no note. Without the GPU, both runs where auto would put it (the CPU) and the note
/// says why both was refused.
#[test]
fn both_falls_back_with_the_reason() {
    let r = call("postflop_solve", river("cpu"));
    assert_eq!(r["run"]["device"], "cpu");
    assert!(r["run"]["device_note"].is_null());
    if !theta_study::spots::gpu_ready() {
        let r = call("postflop_solve", river("both"));
        assert_eq!(r["run"]["device"], "cpu");
        assert!(r["run"]["device_note"].as_str().unwrap_or_default().starts_with("device both refused: "), "{}", r["run"]);
    }
}

/// A turn with several river subtrees: both runs (the split engine), reports its share and units, agrees with the CPU
/// within both exploitabilities + 0.2 % of the pot, and a fixed share gives the same bits twice.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn both_runs_a_turn_and_agrees_with_the_cpu() {
    if !theta_study::spots::gpu_ready() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let turn = |device: &str, share: Option<f64>| {
        let mut a = json!({"board": "Ks7d2c5h", "pot": 100, "ante": 0, "stack": 150, "oop_range": R, "ip_range": R,
            "bets": {"turn": {"bet": "50,a", "raise": "a"}, "river": {"bet": "50,a", "raise": "a"}}, "cap": 2,
            "accuracy": 0, "max_iterations": 60, "check_every": 60, "threads": 4, "device": device, "cache": false});
        if let Some(x) = share {
            a["gpu_share"] = json!(x);
        }
        call("postflop_solve", a)
    };
    let cpu = turn("cpu", None);
    let both = turn("both", Some(0.4));
    assert_eq!(both["run"]["device"], "both", "{}", both["run"]);
    assert!((f(&both["run"]["gpu_share"]) - 0.4).abs() < 0.2, "{}", both["run"]);
    assert!(both["run"]["gpu_units"]["all"].as_u64().unwrap() >= 2);
    let bound = f(&cpu["exploitability"]) + f(&both["exploitability"]) + 0.2;
    for p in ["oop", "ip"] {
        let (a, b) = (f(&cpu["game_value"][p]), f(&both["game_value"][p]));
        assert!((a - b).abs() <= bound, "{p}: cpu {a} both {b}, bound {bound}");
    }
    let again = turn("both", Some(0.4));
    assert_eq!(again["game_value"], both["game_value"]);
    assert_eq!(again["exploitability"], both["exploitability"]);
    // Calibrated in the solve: some share in (0, 1).
    let auto_share = turn("both", None);
    assert_eq!(auto_share["run"]["device"], "both");
    let x = f(&auto_share["run"]["gpu_share"]);
    assert!(x > 0.0 && x < 1.0, "{x}");
}

/// The CPU worker alone: every row solved on the CPU, the run_device block says so.
#[test]
fn report_on_the_cpu() {
    let r = report("cpu");
    assert_eq!(r["run_device"]["used"], "cpu", "{}", r["run_device"]);
    assert_eq!(r["run_device"]["flops_by_device"]["cpu"], 3);
    let flops: Vec<&str> = r["flops"].as_array().unwrap().iter().map(|x| x["flop"].as_str().unwrap()).collect();
    assert_eq!(flops, FLOPS);
    for row in r["flops"].as_array().unwrap() {
        assert_eq!(row["device"], "cpu");
    }
}

/// Without the GPU: both is refused with the reason and the CPU worker solves every flop.
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
#[test]
fn report_both_without_a_gpu() {
    let r = report("both");
    assert!(r["run_device"]["why"].as_str().unwrap_or_default().starts_with("both refused"), "{}", r["run_device"]);
    assert_eq!(r["run_device"]["flops_by_device"]["cpu"], 3);
}

/// A report on the GPU whose flops cannot run there (this cfr_variant is the CPU's): each says that the CPU solved it, and why.
#[test]
fn report_gpu_says_why_a_flop_ran_on_the_cpu() {
    if !theta_study::spots::gpu_ready() {
        return;
    }
    let mut spot = report_spot();
    spot["cfr_variant"] = json!("pcfr+");
    let r = call("postflop_report", json!({"spot": spot, "flops": ["Kh7d2c"], "refresh": true, "lead_raise": "", "device": "gpu"}));
    let row = &r["flops"][0];
    assert_eq!((&r["run_device"]["used"], &row["device"]), (&json!("gpu"), &json!("cpu")), "{}", r["run_device"]);
    assert!(row["device_note"].as_str().is_some_and(|n| n.contains("cfr_variant")), "{row}");
}

/// Without a GPU a report asked for it says that the CPU solved every flop, and why (until 2026-12-24 it said "gpu" and no reason).
#[test]
fn report_gpu_without_a_gpu_says_why() {
    if theta_study::spots::gpu_ready() {
        return;
    }
    let rd = report("gpu")["run_device"].clone();
    assert_eq!(rd["used"], "cpu", "{rd}");
    assert!(rd["why"].as_str().unwrap_or_default().starts_with("gpu refused: "), "{rd}");
    assert_eq!(rd["flops_by_device"]["cpu"], 3, "{rd}");
}

/// With the GPU: a GPU worker beside the CPU worker. The rows come back in flop order; each says which device
/// solved it; a CPU row is the same bits as the CPU-only report's (the kernel's answer does not depend on threads),
/// a GPU row agrees within both exploitabilities + 0.2 % of the pot.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn report_with_a_gpu_worker() {
    if !theta_study::spots::gpu_ready() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let cpu = report("cpu");
    let both = report("both");
    let rd = &both["run_device"];
    assert_eq!(rd["used"], "both", "{rd}");
    assert!(rd["workers"]["gpu"]["threads"].as_u64().unwrap() >= 1 && rd["workers"]["cpu"]["threads"].as_u64().unwrap() >= 1, "{rd}");
    let by = &rd["flops_by_device"];
    assert_eq!(f(&by["cpu"]) + f(&by["gpu"]), 3.0, "{rd}");
    for (a, b) in cpu["flops"].as_array().unwrap().iter().zip(both["flops"].as_array().unwrap()) {
        assert_eq!(a["flop"], b["flop"]);
        match b["device"].as_str().unwrap() {
            "cpu" => {
                for p in ["oop", "ip"] {
                    assert_eq!(a[p]["ev"], b[p]["ev"], "{} {p}", a["flop"]);
                }
                assert_eq!(a["exploitability_pct"], b["exploitability_pct"]);
            }
            "gpu" => {
                let bound = f(&a["exploitability_pct"]) + f(&b["exploitability_pct"]) + 0.2;
                for p in ["oop", "ip"] {
                    let (x, y) = (f(&a[p]["ev"]), f(&b[p]["ev"]));
                    assert!((x - y).abs() <= bound, "{} {p}: cpu {x} gpu {y}, bound {bound} (% of the pot 100)", a["flop"]);
                }
            }
            d => panic!("device {d}"),
        }
    }
    // One flop: nothing to share.
    let one = call("postflop_report", json!({"spot": report_spot(), "flops": ["Kh7d2c"], "refresh": true, "lead_raise": "", "device": "both"}));
    assert!(one["run_device"]["why"].as_str().unwrap_or_default().contains("one flop"), "{}", one["run_device"]);
}

/// A required GPU that cannot run (Pio's algorithm) is an error starting with DEVICE_REFUSED, never a CPU solve:
/// what the report's GPU worker hands back to the CPU worker.
#[test]
fn a_required_device_is_an_error() {
    let mut a = river("gpu");
    a["algorithm"] = json!("pio_cfr");
    a.as_object_mut().unwrap().remove("cache");
    let e = theta_study::spots::with_required_device(|| theta_study::spots::solve(&a)).unwrap_err();
    assert!(e.starts_with(theta_study::spots::DEVICE_REFUSED), "{e}");
    // Not required: the CPU with a note.
    let r = call("postflop_solve", a);
    assert_eq!(r["run"]["device"], "cpu");
}

/// gpu_only: the GPU or an error (DEVICE_REFUSED), never a CPU solve: Pio's algorithm, and without a GPU any tree.
#[test]
fn gpu_only_refuses_instead_of_falling_back() {
    let mut a = river("gpu_only");
    a["algorithm"] = json!("pio_cfr");
    a.as_object_mut().unwrap().remove("cache");
    let e = theta_api::call("postflop_solve", &a).unwrap_err();
    assert!(e.contains(theta_study::spots::DEVICE_REFUSED), "{e}");
    if !theta_study::spots::gpu_ready() {
        let e = theta_api::call("postflop_solve", &river("gpu_only")).unwrap_err();
        assert!(e.contains(theta_study::spots::DEVICE_REFUSED), "{e}");
    }
}

/// A GPU in the machine and a solve on the CPU for a reason other than auto's measurement: run.device_warning and the
/// answer's warnings say so (off in the test suite by default, THETA_DEVICE_WARNINGS=off; turned on here). Without
/// GPU hardware there is nothing to warn about.
#[test]
fn a_gpu_left_unused_is_loud() {
    // (A software adapter, Mesa's lavapipe say, is no GPU left unused: the warning does not count it.)
    let usable = theta_study::spots::gpu_ready() && !theta_study::spots::gpu_identity().is_some_and(|g| g.software);
    let gpu_here = usable || !theta_runtime::sysinfo::gpu_hardware().is_empty();
    let mut a = river("gpu");
    a["algorithm"] = json!("pio_cfr");
    a.as_object_mut().unwrap().remove("cache");
    let quiet = theta_study::spots::solve(&a).unwrap().json;
    assert!(quiet["run"].get("device_warning").is_none(), "off in tests: {}", quiet["run"]);
    let loud = theta_study::spots::with_device_warnings(|| theta_study::spots::solve(&a)).unwrap().json;
    assert_eq!(loud["run"]["device"], "cpu");
    if gpu_here {
        let w = loud["run"]["device_warning"].as_str().unwrap_or_else(|| panic!("a warning: {}", loud["run"]));
        assert!(w.starts_with("GPU not used"), "{w}");
        assert!(loud["warnings"].as_array().unwrap().iter().any(|x| x == w), "{}", loud["warnings"]);
    } else {
        assert!(loud["run"].get("device_warning").is_none());
    }
    // An explicit CPU solve is never a warning.
    let cpu = theta_study::spots::with_device_warnings(|| theta_api::call("postflop_solve", &river("cpu"))).unwrap().json;
    assert!(cpu["run"].get("device_warning").is_none());
}

/// The GPU probe runs once per process: asked hundreds of times (as a theta tune does) it gives the same answer at
/// once (an NVIDIA container's wgpu probe failed after many fresh instances; results/gpu_cloud_2026-12-20_*). And the
/// CPU side's thread count is the cgroup quota's (available_parallelism), as rayon's own default.
#[test]
fn the_gpu_probe_is_stable_and_cheap_and_threads_follow_the_quota() {
    let first = theta_study::spots::gpu_ready();
    let id = theta_study::spots::gpu_identity().map(|g| g.text);
    let t = std::time::Instant::now();
    for _ in 0..500 {
        assert_eq!(theta_study::spots::gpu_ready(), first);
        assert_eq!(theta_study::spots::gpu_identity().map(|g| g.text), id);
    }
    // windows: the answers are kept in memory (one probe a process); the bar leaves 10 ms for each of 500
    assert!(t.elapsed().as_secs_f64() < 5.0, "500 probes took {:?}", t.elapsed());
    assert_eq!(theta_runtime::sysinfo::cores(), std::thread::available_parallelism().map_or(1, |n| n.get()));
}
