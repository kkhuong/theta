//! `auto` after a GPU failure. Its own test program: `tuning::with_override` holds for the whole process, so beside other
//! tests it would change the device `auto` chooses for them.

#![cfg(all(feature = "gpu", target_os = "macos"))]

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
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

/// Solves `args` with the GPU failing `skip` steps into it.
fn failing(skip: u32, fault: theta_postflop::gpu_fault::Fault, args: &Value) -> Result<Value, String> {
    use theta_postflop::gpu_fault::inject;
    inject(Some((skip, fault)));
    let r = theta_study::spots::with_device_warnings(|| theta_api::call("postflop_solve", args));
    assert_eq!(inject(None), None, "the failure was never reached: {args}");
    r.map(|o| o.json)
}

/// `auto` that chose the GPU does the same.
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
