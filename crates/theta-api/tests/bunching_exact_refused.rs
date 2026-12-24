//! Folds too narrow for the cheap bunching method where exact cannot run (its weights over `THETA_BUNCHING_EXACT_MB`): the cheap
//! method's answer, and everything kept of it, is the cheap method's. One test: it sets the environment of its process.

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// KK folded, AK and 88 against KQ and 66 on a king: OOP's EV is 78.3 with the cheap method and 67.8 with exact. A save of the first,
/// opened where exact runs, was read under exact's weights. Pot 100, 150 behind, no ante.
#[test]
fn a_refused_exact_is_kept_as_what_was_solved() {
    let td = theta_runtime::tempdir::TempDir::new("exact-refused");
    std::env::set_var("THETA_CACHE", "on");
    std::env::set_var("THETA_CACHE_DIR", td.path().join("cache"));
    compat::set(Compat::Fixed);
    let ev = |r: &Value| r["game_value"]["oop"].as_f64().unwrap_or_else(|| panic!("{r}"));
    for board in ["Kh7d2c5s9h", "Kh7d2c5s"] {
        let spot = |more: Value| {
            let mut a = json!({"board": board, "pot": 100, "stack": 150, "oop_range": "AK,88", "ip_range": "KQ,66", "bets": {"turn": {"bet": "a"}, "river": {"bet": "75", "raise": "a"}},
                "bunching": {"folded": [{"seat": "HJ", "range": "KK"}]}, "accuracy": 0.05, "threads": 2, "device": "cpu"});
            for (k, v) in more.as_object().unwrap() {
                a[k] = v.clone();
            }
            a
        };
        let file = |ext: &str| td.path().join(format!("{board}{ext}")).to_string_lossy().into_owned();
        std::env::set_var("THETA_BUNCHING_EXACT_MB", "0");
        let saved = call("postflop_solve", spot(json!({"save": file(".theta"), "handle": "a"})));
        call("postflop_save", json!({"handle": "a", "save": file(".cfr")}));
        // And the way the cache takes: a file of its own.
        let plain = call("postflop_solve", spot(json!({})));
        for r in [&saved, &plain] {
            let used = &r["run"]["bunching"];
            assert_eq!(used["method"], "marginal", "{board}");
            assert!(used["why_not_exact"].is_string() && used["warning"].as_str().unwrap().contains("could not run here") && used.get("why_exact").is_none(), "{used}");
        }
        std::env::remove_var("THETA_BUNCHING_EXACT_MB");
        for ext in [".theta", ".cfr"] {
            let back = call("postflop_load", json!({"file": file(ext), "handle": format!("back{ext}")}));
            assert!((ev(&back) - ev(&saved)).abs() < 0.05, "{board}{ext}: opened again {} for {}", ev(&back), ev(&saved));
            let again = call("postflop_load", json!({"file": file(ext), "resolve": true}));
            assert!((ev(&again) - ev(&saved)).abs() < 0.3, "{board}{ext}: solved again {} for {}", ev(&again), ev(&saved));
        }
        // The same question where exact runs is not answered with the cheap answer; that answer is kept, and is exact's.
        let exact = call("postflop_solve", spot(json!({})));
        assert_eq!((&exact["run"]["bunching"]["method"], exact.get("cached")), (&json!("exact"), None), "{board}");
        assert!((ev(&exact) - ev(&saved)).abs() > 3.0, "{} {}", ev(&exact), ev(&saved));
        let kept = call("postflop_solve", spot(json!({"handle": "kept"})));
        assert_eq!((&kept["cached"], &kept["run"]["bunching"]["method"], ev(&kept)), (&json!(true), &json!("exact"), ev(&exact)));
        // Its spot, opened from the cache's file, is exact's too.
        let go_on = call("postflop_resolve", json!({"handle": "kept", "max_iterations": 20, "accuracy": 0}));
        assert!((ev(&go_on["results"]) - ev(&exact)).abs() < 0.3, "{board}: {} for {}", ev(&go_on["results"]), ev(&exact));
    }
}
