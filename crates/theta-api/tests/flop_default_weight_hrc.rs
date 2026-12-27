//! HRC mode (`THETA_COMPAT=hrc`) keeps the averaging weight it had: t^2 on every flop, whatever is behind
//! (flop_default_weight.rs has theta's own mode). No ante: the spot starts postflop.

use serde_json::{json, Value};

#[test]
fn hrc_mode_keeps_t2_on_flops() {
    theta_runtime::compat::set(theta_runtime::compat::Compat::Hrc);
    let solve = |more: Value| {
        let mut a = json!({"board": "Ks7d2c", "pot": 100, "ante": 0, "stack": 300, "oop_range": "KK,QJs", "ip_range": "AA,KQs",
            "bets": {"flop": {"bet": "50"}, "turn": {"bet": "66"}, "river": {"bet": "66"}}, "cap": 1, "accuracy": 0, "max_iterations": 20, "check_every": 20,
            "threads": 2, "device": "cpu", "cache": false});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call("postflop_solve", &a).unwrap().json
    };
    let (auto, squared, fourth) = (solve(json!({})), solve(json!({"cfr_variant": "dcfr"})), solve(json!({"cfr_variant": "dcfr-g4"})));
    assert_eq!([&auto, &squared, &fourth].map(|r| r["run"]["cfr_variant"].as_str().unwrap()), ["dcfr", "dcfr", "dcfr-g4"]);
    assert_eq!(auto["exploitability"], squared["exploitability"]);
    // A flop solved with t^4 and saved keeps it here too.
    let dir = theta_runtime::tempdir::TempDir::new("flop-weight-hrc");
    let file = dir.join("flop.theta").to_string_lossy().into_owned();
    theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
    assert_eq!(solve(json!({"save": file}))["run"]["cfr_variant"], "dcfr-g4");
    theta_runtime::compat::set(theta_runtime::compat::Compat::Hrc);
    let loaded = theta_api::call("postflop_load", &json!({"file": file, "handle": "fw-hrc"})).unwrap().json;
    assert_eq!(loaded["spot"]["cfr_variant"], "dcfr-g4");
}
