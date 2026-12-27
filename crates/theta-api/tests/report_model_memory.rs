//! A postflop_report against a player model stays inside its memory limit, or is refused before anything is solved: the peak of
//! a report solved in a process of its own, held against the plan (`estimate.memory_bytes`), in every storage these reports
//! use. Linux reads the peak (`VmHWM`). No ante (the pot is dead money). CPU only.
#![cfg(target_os = "linux")]

use serde_json::{json, Value};

const CHILD: &str = "THETA_TEST_REPORT";

/// Pot 1000, 4000 behind, bets of 75 % and all-in raises on every street; 4 iterations: the peak does not grow with them.
fn args(flop: &str, model: Value, extra: Value) -> Value {
    let size = json!({"bet": "33,75", "raise": "a"});
    let mut spot = json!({"pot": 1000, "ante": 0, "stack": 4000, "oop_range": "AA-88,AK,AQs,KQs,QJs,JTs,T9s", "ip_range": "AA-88,AK,AQs,KQs,QJs,JTs,98s",
        "bets": {"flop": size, "turn": size, "river": size}, "cap": 2, "accuracy": 0, "max_iterations": 4, "settle": false, "threads": 2});
    for (k, v) in extra.as_object().unwrap() {
        spot[k] = v.clone();
    }
    json!({"spot": spot, "flops": [flop], "refresh": true, "lead_raise": "", "device": "cpu", "villain_model": {"model": model, "player": "ip"}})
}

/// The child of [`solved_alone`]: solves the report given in the environment and prints the storage and the peak, MB.
#[test]
fn child() {
    let Ok(a) = std::env::var(CHILD) else { return };
    let a: Value = serde_json::from_str(&a).unwrap();
    let r = theta_api::call("postflop_report", &a).unwrap().json;
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .unwrap()
        .trim()
        .trim_end_matches(" kB")
        .parse()
        .unwrap();
    println!(
        "\nPEAK {} {}",
        r["flops"][0]["storage"].as_str().unwrap(),
        kb * 1024.0 / 1e6
    );
}

/// The report's storage and the peak memory of a process that solves only it, MB. (The estimate with Linux's own overhead, which
/// the tests' environment leaves out.)
fn solved_alone(a: &Value) -> (String, f64) {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture"])
        .env(CHILD, a.to_string())
        .env_remove("THETA_MEMORY_OVERHEAD")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text
        .lines()
        .find_map(|l| l.strip_prefix("PEAK "))
        .unwrap_or_else(|| panic!("{text}{}", String::from_utf8_lossy(&out.stderr)));
    let (storage, mb) = line.split_once(' ').unwrap();
    (storage.to_string(), mb.parse().unwrap())
}

/// The plan of a report, MB, as this machine's process takes it.
fn plan(a: &Value) -> f64 {
    let mut a = a.clone();
    a["estimate_only"] = json!(true);
    let e = theta_api::call("postflop_report", &a).unwrap().json["estimate"].clone();
    let threads = e["threads"].as_u64().unwrap() as usize;
    let os = theta_postflop::estimate::os_overhead(
        theta_postflop::estimate::Platform::Linux,
        threads,
        true,
    );
    (e["memory_bytes"].as_u64().unwrap() + os) as f64 / 1e6
}

/// At a limit of exactly the plan the report is solved in `storage`, and its peak is inside.
fn stays_inside(storage: &str, flops: &[&str], trust: Option<f64>) {
    for flop in flops {
        let mut a = args(flop, json!("station"), json!({"storage": storage}));
        if let Some(t) = trust {
            a["villain_model"]["trust"] = json!(t);
        }
        let mb = plan(&a);
        a["spot"]["memory_mb"] = json!(mb + 0.01);
        let (used, peak) = solved_alone(&a);
        println!("{flop} {storage} {trust:?}: planned {mb:.0} MB, took {peak:.0} MB");
        assert_eq!(used, storage);
        assert!(
            peak <= mb,
            "{flop} {storage}: planned {mb:.0} MB, took {peak:.0} MB"
        );
        // A plan far over the peak would refuse reports that fit. The plan takes every decision as nodelocked at the most a lock can
        // hold, so the peak lies under it by a different share on each processor: Ah9h5h in compact took 177 of 255 MB (0.69) on
        // Linux arm64 (public CI, 2026-12-24).
        assert!(
            peak > 0.6 * mb,
            "{flop} {storage}: planned {mb:.0} MB, took {peak:.0} MB"
        );
    }
}

/// Before 2026-12-24 f32 was planned without the nodelocks ("station" fixes every decision: 2,392 MB under a limit of 2,014).
#[test]
fn f32_stays_inside_its_limit() {
    stays_inside("f32", &["Js8s4d", "Ah9h5h"], None);
}

/// A model trusted by half: the free villain's own rows beside the read's.
#[test]
fn a_partly_trusted_read_stays_inside_its_limit() {
    stays_inside("f32", &["Js8s4d"], Some(0.5));
}

/// On boards with suit twins: before 2026-12-24 a model on 8-bit rows built the full tree beside the reduced one.
#[test]
fn the_compact_storages_stay_inside_their_limit() {
    stays_inside("compact_avg", &["Js8s4d", "Ah9h5h"], None);
    stays_inside("compact", &["Js8s4d", "Ah9h5h"], None);
}

/// A limit the f32 tree meets and its nodelocks do not: solved in compact_avg inside it, and with f32 asked for refused before
/// any solve.
#[test]
fn a_limit_only_the_bare_tree_meets() {
    let a = args("Js8s4d", json!("station"), json!({"storage": "f32"}));
    let with = plan(&a);
    let mut bare = a.clone();
    bare.as_object_mut().unwrap().remove("villain_model");
    let limit = (with + plan(&bare)) / 2.0;
    let mut refused = a.clone();
    // The test process's own estimate leaves Linux's overhead out: a limit in its terms.
    let os =
        theta_postflop::estimate::os_overhead(theta_postflop::estimate::Platform::Linux, 2, true)
            as f64
            / 1e6;
    refused["spot"]["memory_mb"] = json!(limit - os);
    let e = theta_api::call("postflop_report", &refused)
        .map(|o| o.json)
        .unwrap_err()
        .to_string();
    assert!(e.contains("more than the memory limit"), "{e}");
    let mut auto = a;
    (auto["spot"]["storage"], auto["spot"]["memory_mb"]) = (json!("auto"), json!(limit));
    let (storage, peak) = solved_alone(&auto);
    assert_eq!(storage, "compact_avg");
    assert!(peak <= limit, "limit {limit:.0} MB, took {peak:.0} MB");
}
