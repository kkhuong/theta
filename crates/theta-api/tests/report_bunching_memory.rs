//! A postflop_report that knows who folded (bunching on by default there) stays inside the memory it plans: the weights are counted,
//! and the tree is built once, without dead-card rivers. The peak of a report solved in a process of its own, as
//! `report_model_memory.rs` does for player models. Linux reads the peak (`VmHWM`). No ante (the pot is dead money). CPU only.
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
    let mut a = json!({"flops": [flop], "refresh": true, "lead_raise": "", "device": "cpu", "spot": {"pot": 1000, "stack": 4000, "oop_range": "AA-88,AK,AQs,KQs,QJs,JTs,T9s",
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
    let r = call("postflop_report", &serde_json::from_str(&a).unwrap());
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = status.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap().trim().trim_end_matches(" kB").parse().unwrap();
    println!("\nPEAK {} {} {}", r["flops"][0]["storage"].as_str().unwrap(), r["bunching"]["method"].as_str().unwrap(), kb * 1024.0 / 1e6);
}

/// Storage, bunching method and peak (MB) of a process that solves only the report `a`.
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

#[test]
fn a_report_with_the_seats_folds_stays_inside_its_plan() {
    for (storage, model) in [("f32", None), ("16bit", None), ("compact", None), ("f32", Some("station")), ("compact_avg", Some("station"))] {
        let mut a = args("Js8s4d", storage, true, model);
        let mut e = a.clone();
        e["estimate_only"] = json!(true);
        let e = call("postflop_report", &e)["estimate"].clone();
        assert!(e["memory_parts"]["bunching"].as_u64().unwrap() > 0, "{e}");
        let os = theta_postflop::estimate::os_overhead(theta_postflop::estimate::Platform::Linux, e["threads"].as_u64().unwrap() as usize, true);
        let mb = (e["memory_bytes"].as_u64().unwrap() + os) as f64 / 1e6;
        a["spot"]["memory_mb"] = json!(mb + 0.01);
        let (used, method, peak) = took(&a);
        println!("{storage} {model:?}: planned {mb:.0} MB, took {peak:.0} MB");
        assert_eq!((used.as_str(), method.as_str()), (storage, "marginal"));
        assert!(peak <= mb, "{storage} {model:?}: planned {mb:.0} MB, took {peak:.0} MB");
    }
}
