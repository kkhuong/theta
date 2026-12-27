//! A solve and a report with bunching (on by default where the folds are known) stay inside the memory they plan: the weights and the
//! folded players' tables are counted, and the tree is built once, without dead-card rivers. The peak of a call in a process of its own,
//! as `report_model_memory.rs` does for player models. Linux reads the peak (`VmHWM`). No ante (the pot is dead money). CPU only.
#![cfg(target_os = "linux")]

use serde_json::{json, Value};

const CHILD: &str = "THETA_TEST_BUNCHING_REPORT";

fn call(op: &str, a: &Value) -> Value {
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    theta_api::call(op, a).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// Pot 1000, 4000 behind, bets of 33 % and 75 %, all-in raises; 4 iterations: the peak does not grow with them.
fn args(flop: &str, storage: &str, seats: bool, model: Option<&str>) -> Value {
    let size = json!({"bet": "33,75", "raise": "a"});
    let mut a = json!({"flops": [flop], "refresh": true, "lead_raise": "", "device": "cpu", "spot": {"pot": 1000, "ante": 0, "stack": 4000, "oop_range": "AA-88,AK,AQs,KQs,QJs,JTs,T9s",
        "ip_range": "AA-88,AK,AQs,KQs,QJs,JTs,98s", "bets": {"flop": size, "turn": size, "river": size}, "cap": 2, "accuracy": 0, "max_iterations": 4, "settle": false,
        "threads": 2, "storage": storage}});
    if seats {
        a["spot"]["seats"] = json!({"oop": "BB", "ip": "BTN", "depth_bb": 25});
    }
    if let Some(m) = model {
        a["villain_model"] = json!({"model": m, "player": "ip"});
    }
    a
}

/// The child of [`took`].
#[test]
fn child() {
    let Ok(a) = std::env::var(CHILD) else { return };
    let a: Value = serde_json::from_str(&a).unwrap();
    let r = if a.get("flops").is_some() { call("postflop_report", &a) } else { call("postflop_solve", &a) };
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = status.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap().trim().trim_end_matches(" kB").parse().unwrap();
    let of = |report: &Value, solve: &Value| report.as_str().or(solve.as_str()).unwrap().to_string();
    println!("\nPEAK {} {} {}", of(&r["flops"][0]["storage"], &r["run"]["estimate"]["storage"]), of(&r["bunching"]["method"], &r["run"]["bunching"]["method"]), kb * 1024.0 / 1e6);
}

/// Storage, bunching method and peak (MB) of a process that solves only `a`.
fn took(a: &Value) -> (String, String, f64) {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture"])
        .env(CHILD, a.to_string())
        .env_remove("THETA_MEMORY_OVERHEAD")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text.lines().find_map(|l| l.strip_prefix("PEAK ")).unwrap_or_else(|| panic!("{text}{}", String::from_utf8_lossy(&out.stderr)));
    let x: Vec<&str> = line.split(' ').collect();
    (x[0].into(), x[1].into(), x[2].parse().unwrap())
}

/// The plan of an estimate, MB, as this machine's process takes it.
fn planned(e: &Value) -> f64 {
    let os = theta_postflop::estimate::os_overhead(theta_postflop::estimate::Platform::Linux, e["threads"].as_u64().unwrap() as usize, true);
    (e["memory_bytes"].as_u64().unwrap() + os) as f64 / 1e6
}

/// Every method on a turn and a river, three folded players (counted exactly, the largest tables). Under a limit of 200 MB, that the
/// tables alone are over: the program's own choice is the fast method on sampled deals, inside it; exact asked for is refused before
/// anything is built. Until 2026-12-24 such a river took 722 MB.
#[test]
fn a_solve_stays_inside_its_plan_with_every_method() {
    let spot = |board: &str, method: Option<&str>| {
        let mut b = json!({"folded": [{"seat": "HJ", "range": "KK,QQ"}, {"seat": "CO", "range": "22+,A2s+"}, {"seat": "SB", "range": "22+,A2s+,K9s+"}]});
        if let Some(m) = method {
            b["method"] = json!(m);
        }
        json!({"board": board, "pot": 1000, "ante": 0, "stack": 4000, "oop_range": "AK,88,A9s,QJs,76s", "ip_range": "KQ,66,A5s,JTs", "bets": {"turn": {"bet": "33,75", "raise": "a"}, "river": {"bet": "33,75", "raise": "a"}},
            "bunching": b, "threads": 2, "device": "cpu", "accuracy": 0, "max_iterations": 4, "cache": false})
    };
    let estimate = |a: &Value| {
        let mut a = a.clone();
        a["estimate_only"] = json!(true);
        call("postflop_solve", &a)["estimate"].clone()
    };
    for board in ["Kh7d2c5s", "Kh7d2c5s9h"] {
        for (method, runs) in [(Some("marginal"), "marginal"), (Some("separable"), "separable"), (Some("exact"), "exact"), (None, "exact")] {
            let mut a = spot(board, method);
            let e = estimate(&a);
            assert_eq!(e["bunching"]["method"], runs, "{board} {method:?}");
            let mb = planned(&e);
            a["memory_mb"] = json!(mb + 0.01);
            let (_, used, peak) = took(&a);
            println!("{board} {method:?}: planned {mb:.0} MB, took {peak:.0} MB");
            assert_eq!(used, runs, "{board} {method:?}");
            assert!(peak <= mb, "{board} {method:?}: planned {mb:.0} MB, took {peak:.0} MB");
        }
        let mut tight = spot(board, None);
        tight["memory_mb"] = json!(200);
        let (_, used, peak) = took(&tight);
        assert!(used == "marginal" && peak <= 200.0, "{board}: {used}, {peak:.0} MB");
        tight["bunching"]["method"] = json!("exact");
        let e = theta_api::call("postflop_solve", &tight).map(|_| ()).expect_err("over the limit");
        assert!(e.contains("memory limit"), "{e}");
    }
}

#[test]
fn a_report_with_the_seats_folds_stays_inside_its_plan() {
    for (storage, model) in [("f32", None), ("16bit", None), ("compact", None), ("f32", Some("station")), ("compact_avg", Some("station"))] {
        let mut a = args("Js8s4d", storage, true, model);
        let mut e = a.clone();
        e["estimate_only"] = json!(true);
        let e = call("postflop_report", &e)["estimate"].clone();
        assert!(e["memory_parts"]["bunching"].as_u64().unwrap() > 0, "{e}");
        let mb = planned(&e);
        a["spot"]["memory_mb"] = json!(mb + 0.01);
        let (used, method, peak) = took(&a);
        println!("{storage} {model:?}: planned {mb:.0} MB, took {peak:.0} MB");
        assert_eq!((used.as_str(), method.as_str()), (storage, "marginal"));
        assert!(peak <= mb, "{storage} {model:?}: planned {mb:.0} MB, took {peak:.0} MB");
    }
}
