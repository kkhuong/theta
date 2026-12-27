//! A shared report plans for the GPU worker (`run_device.memory.gpu_tree_mb`) what a flop on the GPU really takes, where the
//! GPU's buffers are in the host's memory (CubeCL on Mesa's lavapipe). Its own test program: it reads the process's peak.
//! No ante (the pot is dead money).
#![cfg(all(feature = "gpu-cubecl", target_os = "linux"))]

use serde_json::json;

fn status_mb(key: &str) -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = s
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    kb * 1024.0 / 1e6
}

#[test]
fn the_gpu_workers_plan_holds_what_a_flop_takes() {
    if !theta_study::spots::gpu_ready() || !theta_study::spots::gpu_copies_in_host_memory() {
        assert!(
            std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"),
            "THETA_GPU_TEST=1 and no GPU in the host's memory"
        );
        eprintln!("no GPU in the host's memory: skipped");
        return;
    }
    let report = |device: &str, flops: &[&str]| {
        let a = json!({"spot": {"pot": 1000, "ante": 0, "stack": 4000, "oop_range": "AA-77,AK,AQ,AJs,KQ,QJs,JTs,T9s", "ip_range": "AA-77,AK,AQ,AJ,KQs,QJs,JTs,98s",
                                "settle": false, "accuracy": 0, "max_iterations": 10, "check_every": 10, "threads": 4, "memory_mb": 12000},
                       "standard_sizes": true, "flops": flops, "refresh": true, "device": device});
        theta_api::call("postflop_report", &a).unwrap().json
    };
    // The flop on the GPU first, alone: the peak is its own.
    let before = status_mb("VmRSS:");
    let gpu = report("gpu", &["AhJc5d"]);
    let took = status_mb("VmHWM:") - before;
    assert_eq!(gpu["flops"][0]["device"], "gpu", "{}", gpu["run_device"]);
    let rd = report("both", &["AhJc5d", "AhJc4d", "AhJc3d"])["run_device"].clone();
    let planned = rd["memory"]["gpu_tree_mb"]
        .as_f64()
        .unwrap_or_else(|| panic!("not shared: {rd}"));
    println!("planned {planned:.0} MB, took {took:.0} MB");
    assert!(
        took <= planned,
        "planned {planned:.0} MB, took {took:.0} MB: {rd}"
    );
}
