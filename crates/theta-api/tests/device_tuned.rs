//! `auto` with a tuning table that says the CPU+GPU split is fastest, for a storage the split cannot hold. Its own test
//! program: the override is for the whole process. No ante (the pot is dead money at the root).
#![cfg(all(feature = "gpu", target_os = "macos"))]

use serde_json::json;

/// Storage 16bit, both measured fastest for its class: solved on the CPU, saying why.
#[test]
fn a_tuned_both_with_16bit_storage_solves_on_the_cpu() {
    if !theta_study::spots::gpu_ready() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let r = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";
    let both = json!({"both": 0.4});
    let table = json!({"turn/small/chipev-16bit": both, "turn/medium/chipev-16bit": both, "turn/large/chipev-16bit": both});
    let run = theta_runtime::tuning::with_override("postflop.device", table, || {
        let a = json!({"board": "Ks7d2c5h", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r,
            "bets": {"turn": {"bet": "50,a", "raise": "a"}, "river": {"bet": "50,a", "raise": "a"}}, "cap": 2,
            "accuracy": 0, "max_iterations": 20, "check_every": 20, "threads": 2, "storage": "16bit", "cache": false});
        theta_api::call("postflop_solve", &a).unwrap_or_else(|e| panic!("{e}")).json["run"].clone()
    });
    assert_eq!(run["estimate"]["storage"], "16bit", "{run}");
    assert_eq!(run["device"], "cpu", "{run}");
    assert!(run["device_note"].as_str().unwrap_or_default().contains("both was measured fastest"), "{run}");
    assert!(run["device_note"].as_str().unwrap_or_default().contains("storage 16bit is not on the CPU+GPU split"), "{run}");
}
