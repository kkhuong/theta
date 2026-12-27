//! Preflop audit 2026-12-22: the solve cache and player models named by file. A process of its own (it sets
//! THETA_CACHE, THETA_CACHE_DIR and THETA_MODELS_DIR).

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap().json
}

fn rfi_raise(out: &Value) -> f64 {
    let rfi = out["models"]["nodes"].as_array().unwrap().iter().find(|n| n["spot"] == "rfi").unwrap();
    rfi["frequencies"]["raise"].as_f64().unwrap()
}

/// A `nash` with a model named by its file is answered from the cache only while that file says the same: an edited
/// profile, or the same name in another models folder, is solved again (the names become the profiles before the key
/// is made: theta_study::models::inline). Audit check; passed on the code it was written against.
#[test]
fn the_solve_cache_knows_the_models_on_seats() {
    let td = TempDir::new("audit-models-cache");
    std::env::remove_var("THETA_COMPAT");
    std::env::set_var("THETA_CACHE", "on");
    std::env::set_var("THETA_CACHE_DIR", td.file("cache"));
    let (first_dir, second_dir) = (td.file("models"), td.file("models2"));
    std::env::set_var("THETA_MODELS_DIR", &first_dir);
    let profile = |raise: f64| json!({"preflop": {"SB": {"rfi": {"raise": raise, "call": 0.2}}}});
    call("model_save", &json!({"name": "villain", "profile": profile(0.3)}));
    call("model_save", &json!({"dir": second_dir, "name": "villain", "profile": profile(0.5)}));
    let nash = json!({"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 0, "equity": {"model": "chip_ev"}, "iterations": 300,
                      "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]},
                      "models": {"seats": {"SB": "villain"}}});
    let first = call("nash", &nash);
    assert!((rfi_raise(&first) - 0.3).abs() < 1e-3);
    let again = call("nash", &nash);
    assert_eq!(again["cached"], true, "the same model: answered from the cache");

    call("model_save", &json!({"name": "villain", "profile": profile(0.4), "overwrite": true}));
    let edited = call("nash", &nash);
    assert!((rfi_raise(&edited) - 0.4).abs() < 1e-3, "the edited model: cached {}, raise {}", edited["cached"], rfi_raise(&edited));

    std::env::set_var("THETA_MODELS_DIR", &second_dir);
    let other = call("nash", &nash);
    assert!((rfi_raise(&other) - 0.5).abs() < 1e-3, "another folder: cached {}, raise {}", other["cached"], rfi_raise(&other));
}
