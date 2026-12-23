//! `nash` with `device` (class `preflop.nash`, theta-preflop `nash_gpu`; 2026-12-22): the enumerated engine's three-way
//! updates on the GPU, the answer's `run` block, refusals. Ante: a BB ante of 1bb posted first, from the stack; one
//! spot with a dead small blind and a regular ante.

use serde_json::{json, Value};

fn spot(device: Option<&str>) -> Value {
    let mut a = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 100,
        "ante_type": "bb_ante_first", "iterations": 150});
    if let Some(d) = device {
        a["device"] = json!(d);
    }
    a
}

/// theta's own mode, as users get it (`cargo test` sets THETA_COMPAT=hrc, .cargo/config.toml; HRC mode stays on the
/// CPU). Every test calls it before the first solve, so the process-wide mode is read after it.
fn own_mode() {
    std::env::remove_var("THETA_COMPAT");
}

fn solve(a: &Value) -> Result<Value, String> {
    own_mode();
    theta_api::call("nash", a).map(|o| o.json)
}

fn gpu_ready() -> bool {
    theta_preflop::nash_gpu::ready().is_ok()
}

/// `device: "cpu"` gives the CPU and says so; auto with nothing to tell writes no `run` block (answers as before).
#[test]
fn cpu_and_auto() {
    std::env::set_var("THETA_TUNE", "off");
    std::env::set_var("THETA_DEVICE_WARNINGS", "off");
    let cpu = solve(&spot(Some("cpu"))).unwrap();
    assert_eq!(cpu["run"]["device"], "cpu", "{}", cpu["run"]);
    let auto = solve(&spot(None)).unwrap();
    assert_eq!(
        auto["ev"], cpu["ev"],
        "auto without a tuning file: the CPU, the same bits"
    );
    if auto.get("run").is_some() {
        assert_eq!(auto["run"]["device"], "cpu", "{}", auto["run"]);
    }
}

/// The Monte Carlo engine has a GPU path since 2026-12-23 (class `preflop.mc`, theta-preflop `mc_gpu`; until then a GPU device
/// was an error). Without a kernel or a device (this default build, a machine without Metal) `gpu` runs on the CPU and
/// says why, `gpu_only` is an error, `cpu` and `auto` are the CPU as before.
#[test]
fn monte_carlo_device() {
    std::env::set_var("THETA_TUNE", "off");
    std::env::set_var("THETA_DEVICE_WARNINGS", "off");
    let mut a = spot(Some("gpu"));
    a["engine"] = json!("monte_carlo");
    a["iterations"] = json!(2000);
    a["threads"] = json!(1);
    let on_gpu = theta_preflop::mc_gpu::ready().is_ok();
    if !on_gpu {
        let out = solve(&a).unwrap();
        assert_eq!(out["run"]["device"], "cpu", "{}", out["run"]);
        assert!(out["run"]["device_note"].is_string() || out["run"]["device_warning"].is_string(), "{}", out["run"]);
        a["device"] = json!("gpu_only");
        assert!(solve(&a).is_err());
    }
    a["device"] = json!("cpu");
    assert!(solve(&a).is_ok());
}

/// `gpu_only` fails loudly where the GPU cannot run (no kernel in this build, no device); `gpu` falls back with the
/// reason.
#[test]
fn gpu_only_fails_loudly_when_refused() {
    std::env::set_var("THETA_TUNE", "off");
    if gpu_ready() {
        return;
    }
    let err = solve(&spot(Some("gpu_only"))).unwrap_err();
    assert!(
        err.starts_with(theta_runtime::device::DEVICE_REFUSED),
        "{err}"
    );
    let fell = solve(&spot(Some("gpu"))).unwrap();
    assert_eq!(fell["run"]["device"], "cpu", "{}", fell["run"]);
    assert!(
        fell["run"]["device_note"]
            .as_str()
            .is_some_and(|n| n.contains("preflop GPU kernel") || n.contains("Metal")),
        "{}",
        fell["run"]
    );
}

/// On a machine with the kernel: the GPU's answer matches the CPU's (EVs within the kernel's bar), the `run` block names
/// the device and kernel; a dead small blind with a regular ante under ICM too.
#[test]
fn gpu_matches_the_cpu() {
    std::env::set_var("THETA_TUNE", "off");
    if !gpu_ready() {
        eprintln!("no preflop GPU kernel here; skipping");
        return;
    }
    let mut icm = json!({"stacks": [1200, 600, 300, 900], "big_blind": 100, "small_blind": 50, "ante": 12.5,
        "skip_sb": true, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "iterations": 150});
    for base in [spot(None), icm.take()] {
        let mut a = base.clone();
        // The kernel reads the plain three-way tables: the bunching effect (on by default) keeps a solve on the CPU.
        a["bunching"] = json!("none");
        a["device"] = json!("cpu");
        let cpu = solve(&a).unwrap();
        a["device"] = json!("gpu_only");
        let gpu = solve(&a).unwrap();
        assert_eq!(gpu["run"]["device"], "gpu", "{}", gpu["run"]);
        assert_eq!(gpu["run"]["gpu_kernel"], "metal-nash3");
        assert!(gpu["run"].get("gpu_failure").is_none());
        let (c, g) = (cpu["ev"].as_array().unwrap(), gpu["ev"].as_array().unwrap());
        let scale = c
            .iter()
            .map(|x| x.as_f64().unwrap().abs())
            .fold(1e-12, f64::max);
        for (x, y) in c.iter().zip(g) {
            let gap = (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() / scale;
            assert!(
                gap <= theta_preflop::nash_gpu::SOLVE_EV_TOLERANCE,
                "EV gap {gap:e}: cpu {c:?} gpu {g:?}"
            );
        }
    }
}
