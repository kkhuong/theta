//! On a Mac Theta has two GPU routes, its native Metal kernels and CubeCL's Metal runtime (the owner 2026-12-24). Asking
//! for a third, CubeCL's WGSL route (wgpu), is refused with that reason on every path: `gpu_only` is an error, `gpu` and
//! `auto` solve on the CPU and say why; no path answers with another GPU route. Linux and Windows have the route: the same
//! request is not refused there. Its own test program: the environment is read once per process.
//! Preflop: a BB ante of 1bb posted first, from the stack; postflop: no ante (the pot is dead money at the root).

use serde_json::{json, Value};
use theta_runtime::device::{wgpu_refused_here, NO_WGPU_ON_MACOS};

#[test]
fn a_mac_refuses_the_wgsl_route_on_every_path() {
    // The only test of this program, before anything reads the environment.
    std::env::set_var("THETA_CUBECL_RUNTIME", "wgpu");
    std::env::set_var("THETA_TUNE", "off");
    std::env::remove_var("THETA_COMPAT");
    let r = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";
    let two = json!({"board": "Ks7d2c5h9s", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r,
        "bets": {"river": {"bet": "50,a", "raise": "a"}}, "cap": 2, "accuracy": 0, "max_iterations": 20,
        "check_every": 20, "threads": 2, "cache": false});
    let three = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "players": [
            {"name": "A", "stack": 100, "range": "KK,QQ,77,AK,AQ,KQ"},
            {"name": "B", "stack": 100, "range": "AA,KK,44,AK,KQ,KJ"},
            {"name": "C", "stack": 100, "range": "QQ,TT,22,AQ,KJ,QJ"}],
        "bets": {"bet": [50], "raise": [], "allin": true}, "cap": 2, "iterations": 20, "threads": 2, "cache": false});
    let preflop = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 100,
        "ante_type": "bb_ante_first", "iterations": 50, "threads": 2});
    let call = |op: &str, args: &Value, device: &str| {
        let mut a = args.clone();
        a["device"] = json!(device);
        theta_api::call(op, &a).map(|o| o.json)
    };
    let mac = cfg!(target_os = "macos");
    assert_eq!(wgpu_refused_here().is_some(), mac);
    let gpu_built = cfg!(any(feature = "gpu", feature = "gpu-cubecl"));
    for (op, args) in [
        ("postflop_solve", &two),
        ("postflop_solve_multiway", &three),
        ("nash", &preflop),
    ] {
        call(op, args, "cpu").unwrap_or_else(|e| panic!("{op}: the CPU is never refused: {e}"));
        if mac && gpu_built {
            let e = call(op, args, "gpu_only").expect_err(op);
            assert!(
                e.contains(NO_WGPU_ON_MACOS) && e.contains("THETA_CUBECL_RUNTIME=wgpu"),
                "{op}: {e}"
            );
            for device in ["gpu", "auto"] {
                // Preflop auto explains itself only in a build with its Metal kernel.
                if op == "nash" && device == "auto" && !cfg!(feature = "gpu") {
                    continue;
                }
                let j = call(op, args, device).unwrap_or_else(|e| panic!("{op} {device}: {e}"));
                assert_eq!(j["run"]["device"], "cpu", "{op} {device}: {}", j["run"]);
                assert!(
                    j["run"].to_string().contains("not offered on macOS"),
                    "{op} {device}: {}",
                    j["run"]
                );
            }
        } else if let Err(e) = call(op, args, "gpu_only") {
            assert!(!e.contains(NO_WGPU_ON_MACOS) || mac, "{op}: {e}");
        }
    }
    #[cfg(feature = "gpu-cubecl")]
    if mac {
        assert_eq!(theta_postflop::gpu_cubecl::runtimes(), ["metal"]);
        let e = theta_postflop::gpu_cubecl::device().err().unwrap();
        assert!(e.to_string().contains(NO_WGPU_ON_MACOS), "{e}");
    }
}
