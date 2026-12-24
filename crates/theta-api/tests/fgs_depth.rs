//! FGS depths 0 to 20, as HRC's depth rules give them: 0 values the end states by ICM, deep
//! depths take long and can be stopped (the next hands are valued on other threads, which the
//! cancel reaches too).

use theta_api::control::{call_with, Control};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn have_tables() -> bool {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../theta-preflop/data/3wh.dat").exists()
}

fn nash(stacks: &[i64], equity: Value) -> Result<Value, String> {
    let args = json!({"stacks": stacks, "big_blind": 100, "small_blind": 50, "iterations": 30, "equity": equity});
    theta_api::call("nash", &args).map(|o| o.json)
}

#[test]
fn depths_from_0_to_20() {
    if !have_tables() {
        eprintln!("3wh.dat not available; skipping");
        return;
    }
    let stacks = [1500, 1200, 490];
    let payouts = json!([50, 30, 20]);
    // Depth 0: nothing is simulated, the end states are valued by ICM.
    let fgs0 = nash(&stacks, json!({"model": "fgs", "payouts": payouts, "depth": 0})).unwrap();
    let icm = nash(&stacks, json!({"model": "icm", "payouts": payouts})).unwrap();
    assert_eq!(fgs0["ev"], icm["ev"]);
    assert_eq!(fgs0["start_equity"], icm["start_equity"]);
    // Beyond HRC's old wizard limit of 6, and the depth rules' maximum.
    for depth in [7, 20] {
        let deep = nash(&[1500, 1200], json!({"model": "fgs", "payouts": payouts, "depth": depth})).unwrap();
        assert!(deep["ev"].as_array().unwrap().iter().all(|v| v.as_f64().unwrap() > 0.0), "{deep}");
    }
    let refused = nash(&stacks, json!({"model": "fgs", "payouts": payouts, "depth": 21})).unwrap_err();
    assert!(refused.contains("between 0 and 20"), "{refused}");
    // Depth rules may give 0 too.
    let ruled = nash(&stacks, json!({"model": "fgs", "payouts": payouts, "depth_rules": "2,10,0"})).unwrap();
    assert_eq!(ruled["ev"], icm["ev"]);
}

/// A deep simulation with many players runs for minutes; a cancel ends it within moments,
/// also while the next hands are being valued on other threads.
#[test]
fn a_deep_simulation_can_be_stopped() {
    if !have_tables() {
        eprintln!("3wh.dat not available; skipping");
        return;
    }
    let control = Control::default();
    let cancel = control.cancel.clone();
    let args = json!({
        "stacks": [1500, 1200, 490, 2000, 800, 1000, 1700], "big_blind": 100, "small_blind": 50, "iterations": 30,
        "equity": {"model": "fgs", "payouts": [40, 25, 15, 10], "depth": 20, "depth_3way": 20},
    });
    let job = std::thread::spawn(move || call_with("nash", &args, control).map(|o| o.json));
    // windows: a slow machine is only earlier in a simulation of minutes; the stop works at any point
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!job.is_finished(), "the simulation was expected to take longer");
    let asked = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    let out = job.join().unwrap();
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(60), "stopping took {took:?}");
    let error = out.unwrap_err();
    assert!(error.contains("stopped"), "{error}");
}
