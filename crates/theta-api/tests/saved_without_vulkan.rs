//! A saved spot on a machine without a usable GPU, opened for `gpu_only` (docs/reference/saves.md): it opens and reads; a solve that goes on from it is
//! refused with the reason the machine gives; for `gpu` the CPU goes on and says that reason. The GPU is taken away with `WGPU_BACKEND=dx12`, a
//! setting from before 2026-12-25 (results/drop_dx12_2026-12-25). A test program of its own: the device is looked for once in a process.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Result<Value, String> {
    theta_api::call(op, &args).map(|o| o.json)
}

#[test]
fn a_save_opens_for_gpu_only_without_a_gpu_and_solving_on_says_why() {
    if cfg!(all(target_os = "macos", any(feature = "gpu", feature = "gpu-cubecl"))) {
        return; // (Metal: the variable takes no GPU away.)
    }
    std::env::set_var("WGPU_BACKEND", "dx12");
    let cuda = cfg!(feature = "gpu-cubecl-cuda") && theta_study::spots::gpu_ready();
    if cuda {
        eprintln!("CUDA started: skipped");
        return;
    }
    // What the machine says, in this build.
    let why = if cfg!(feature = "gpu-cubecl") { "WGPU_BACKEND=dx12: Theta runs on Vulkan and no longer on DirectX 12" } else { "built without the GPU" };
    assert!(!theta_study::spots::gpu_ready());
    let d = theta_runtime::tempdir::TempDir::new("saved-without-vulkan");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    let spot = |device: &str| {
        json!({"board": "Ks7d2c5h9s", "pot": 100, "ante": 0, "stack": 150, "oop_range": "AA,KK,77,AK,KQ,QJ,T9s", "ip_range": "AA,QQ,77,AK,KJ,QJ,98s",
            "bets": {"river": {"bet": "50", "raise": "100"}}, "max_iterations": 40, "accuracy": 0, "threads": 1, "cache": false, "device": device})
    };
    let mut first = spot("cpu");
    (first["save"], first["handle"]) = (json!(file), json!("written"));
    let solved = call("postflop_solve", first).unwrap();
    let node = |handle: &str| call("postflop_node", json!({"handle": handle, "line": ""})).unwrap()["actions"].clone();
    let want = node("written");
    assert!(want.as_array().is_some_and(|a| !a.is_empty()));

    let e = call("postflop_solve", spot("gpu_only")).unwrap_err();
    assert!(e.contains(why), "a new solve: {e}");
    for device in ["gpu_only", "gpu", "auto"] {
        let open = call("postflop_load", json!({"file": file, "handle": device, "device": device})).unwrap_or_else(|e| panic!("{device}: {e}"));
        assert_eq!(open["exploitability"], solved["exploitability"], "{device}: {open}");
        assert_eq!(node(device), want, "{device}");
        let on = call("postflop_resolve", json!({"handle": device, "max_iterations": 20, "accuracy": 0}));
        match (device, on) {
            ("gpu_only", Err(e)) => assert!(e.contains(why) && e.contains("gpu_only"), "{e}"),
            ("gpu" | "auto", Ok(r)) => {
                let run = &r["run"];
                assert_eq!((&run["device"], &run["total_iterations"]), (&json!("cpu"), &json!(60)), "{device}: {run}");
                assert!(device == "auto" || run["device_note"].as_str().is_some_and(|n| n.contains(why)), "{device}: {run}");
            }
            (_, r) => panic!("{device}: {r:?}"),
        }
        // Refused or not, it still reads.
        assert_eq!(node(device).as_array().map(Vec::len), want.as_array().map(Vec::len), "{device}");
    }
}
