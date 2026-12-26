//! `nash` with FGS's future hands on the GPU (class `preflop.fgs`, theta-preflop `fgs::gpu`): the answer says where they were
//! solved (`run.fgs`), and is the CPU's answer. Without a kernel in the build every request runs on the CPU and says why.

use serde_json::{json, Value};

/// theta's own mode, as users get it (`cargo test` sets THETA_COMPAT=hrc, .cargo/config.toml; HRC mode stays on the CPU), and
/// no tuning file.
fn call(arguments: &Value) -> Result<Value, String> {
    std::env::remove_var("THETA_COMPAT");
    std::env::set_var("THETA_TUNE", "off");
    theta_api::call("nash", arguments).map(|o| o.json)
}

/// 4 players, BB ante 1bb posted first, from the stack, ICM 50/30/20.
fn hand(depth: usize, device: &str) -> Value {
    json!({
        "stacks": [18000, 9000, 22000, 13000], "big_blind": 2000, "small_blind": 1000, "ante": 2000, "ante_type": "bb_ante_first",
        "equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": depth}, "iterations": 60, "full": true, "device": device,
    })
}

fn has_device() -> bool {
    let ready = theta_preflop::fgs::gpu::ready();
    let wanted = std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1");
    if let Err(e) = &ready {
        assert!(
            !wanted || !cfg!(feature = "gpu-cubecl"),
            "THETA_GPU_TEST=1: {e}"
        );
    }
    ready.is_ok()
}

#[test]
fn the_answer_says_where_the_future_hands_ran() {
    let cpu = call(&hand(2, "cpu")).unwrap();
    assert_eq!(
        cpu["run"]["fgs"],
        json!({"device": "cpu"}),
        "{}",
        cpu["run"]
    );
    let mut gpu = call(&hand(2, "gpu")).unwrap();
    let fgs = gpu["run"]["fgs"].take();
    if has_device() {
        // 4 players: a few hundred hands, under the batch the GPU needs on most machines, so either device is right; the
        // answer must account for them.
        let (on_gpu, small) = (
            fgs["gpu_hands"].as_u64().unwrap(),
            fgs["cpu_small_batch_hands"].as_u64().unwrap(),
        );
        assert!(on_gpu + small > 100, "{fgs}");
        assert_eq!(fgs["device"], if on_gpu > 0 { "gpu" } else { "cpu" });
        assert!(
            on_gpu > 0
                || fgs["device_note"]
                    .as_str()
                    .unwrap()
                    .contains("future hands"),
            "{fgs}"
        );
    } else {
        assert_eq!(fgs["device"], "cpu");
        assert!(
            fgs["device_note"].as_str().unwrap().contains("kernel"),
            "{fgs}"
        );
    }
    for key in ["ev", "nodes", "start_equity"] {
        let (a, b) = (
            serde_json::to_string(&cpu[key]).unwrap(),
            serde_json::to_string(&gpu[key]).unwrap(),
        );
        assert!(
            a == b || has_device() && cfg!(target_os = "macos"),
            "{key} differs"
        );
    }
}

#[test]
fn gpu_only_is_an_error_where_it_cannot_run() {
    let answer = call(&hand(1, "gpu_only"));
    if cfg!(all(feature = "gpu", target_os = "macos")) && has_device() {
        // Metal runs the whole hand: its few future hands too, though `gpu` would leave them to the CPU as too few to pay.
        let run = &answer.unwrap()["run"];
        assert_eq!(
            (&run["device"], &run["fgs"]["device"]),
            (&json!("gpu"), &json!("gpu")),
            "{run}"
        );
        assert!(run["fgs"]["gpu_hands"].as_u64().unwrap() > 0, "{run}");
        assert_eq!(run["fgs"]["cpu_small_batch_hands"], 0, "{run}");
        return;
    }
    // Without Metal the enumerated engine itself has no GPU: said before anything is simulated.
    let e = answer.unwrap_err();
    assert!(
        e.contains("device refused") && e.contains("gpu_only"),
        "{e}"
    );
}

#[test]
fn other_models_say_nothing_of_fgs() {
    let mut a = hand(1, "cpu");
    a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
    let v = call(&a).unwrap();
    assert!(v["run"]["fgs"].is_null(), "{}", v["run"]);
    // depth 0 is plain ICM.
    a["equity"] = json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 0});
    if let Ok(v) = call(&a) {
        assert!(v["run"]["fgs"].is_null(), "{}", v["run"]);
    }
}
