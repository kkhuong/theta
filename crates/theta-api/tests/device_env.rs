//! `THETA_DEVICE=both` (the environment, not the `device` argument) with a storage the CPU+GPU split cannot hold. Its own
//! test program: the environment is read once per process. No ante (the pot is dead money at the root).

use serde_json::{json, Value};

/// Storage 16bit: refused with the reason and solved on the CPU, the same answer as `device: "cpu"` (review
/// 2026-12-21: the split took the 16-bit tree and never added to its top decisions' strategy sums).
#[test]
fn theta_device_both_with_16bit_storage_solves_on_the_cpu() {
    // The only test of this program, before anything reads the environment.
    std::env::set_var("THETA_DEVICE", "both");
    std::env::set_var("THETA_TUNE", "off");
    let r = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";
    let solve = |device: Option<&str>| -> Value {
        let mut a = json!({"board": "Ks7d2c5h", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r,
            "bets": {"turn": {"bet": "50,a", "raise": "a"}, "river": {"bet": "50,a", "raise": "a"}}, "cap": 2,
            "accuracy": 0, "max_iterations": 60, "check_every": 60, "threads": 2, "storage": "16bit", "cache": false});
        if let Some(d) = device {
            a["device"] = json!(d);
        }
        theta_api::call("postflop_solve", &a).unwrap_or_else(|e| panic!("{e}")).json
    };
    let (env, cpu) = (solve(None), solve(Some("cpu")));
    assert_eq!(env["run"]["estimate"]["storage"], "16bit", "{}", env["run"]);
    assert_eq!(cpu["run"]["device"], "cpu");
    assert_eq!(env["run"]["device"], "cpu", "{}", env["run"]);
    let note = env["run"]["device_note"].as_str().unwrap_or_default();
    assert!(note.contains("storage 16bit is not on the CPU+GPU split"), "{}", env["run"]);
    // The same as asking for it by the argument.
    assert_eq!(solve(Some("both"))["run"]["device_note"], env["run"]["device_note"]);
    assert_eq!(env["game_value"], cpu["game_value"]);
    assert_eq!(env["exploitability"], cpu["exploitability"]);
}
