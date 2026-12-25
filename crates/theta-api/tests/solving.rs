//! Work a calibration in the background has to stop for, that no `nash` or `postflop_solve` call is (its own process: it has a tuning file of
//! its own, whose lock says that something solves).

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use theta_runtime::tuning::anyone_solving;

/// Whether something was marked as solving while `f` ran.
fn marked(f: impl FnOnce()) -> bool {
    let (seen, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let watcher = std::thread::spawn({
        let (seen, done) = (seen.clone(), done.clone());
        move || {
            while !done.load(Ordering::Relaxed) {
                if anyone_solving() {
                    seen.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    });
    f();
    done.store(true, Ordering::Relaxed);
    watcher.join().unwrap();
    assert!(!anyone_solving(), "the mark outlives the work");
    seen.load(Ordering::Relaxed)
}

fn wait_idle(id: &str) {
    let start = Instant::now();
    loop {
        let state = theta_api::live::status(id).expect("a session");
        match state["state"].as_str() {
            Some("idle") => return,
            Some("failed") => panic!("{state}"),
            _ => assert!(start.elapsed() < Duration::from_secs(120), "{state}"),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn live_hands_and_spots_solved_again_are_marked() {
    let dir = std::env::temp_dir().join(format!("theta-solving-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The only test of this process, before any tuning is read.
    std::env::set_var("THETA_TUNING_FILE", dir.join("tuning.json"));
    std::env::remove_var("THETA_TUNE");
    theta_api::tune::set_auto(false);
    // A live hand's first run, then a step.
    let hand = json!({"stacks": [1800, 1150, 2500, 1400], "big_blind": 100, "small_blind": 50, "iterations": 300});
    let mut id = String::new();
    assert!(marked(|| {
        id = theta_api::live::create(&hand).unwrap();
        wait_idle(&id);
    }), "a live hand's first run");
    assert!(marked(|| {
        theta_api::live::apply(&id, &json!([{"iterate": {"iterations": 300}}])).unwrap_or_else(|e| panic!("{e:?}"));
        std::thread::sleep(Duration::from_millis(50));
        wait_idle(&id);
    }), "a live hand's step");
    // Monte Carlo.
    let mut id = String::new();
    let mut mc = hand.clone();
    mc["engine"] = json!("monte_carlo");
    mc["iterations"] = json!(200_000);
    assert!(marked(|| {
        id = theta_api::live::create(&mc).unwrap();
        wait_idle(&id);
    }), "a live Monte Carlo hand");
    assert!(marked(|| drop(theta_api::live::run(&id, &json!({"iterations": 200_000}), true).unwrap_or_else(|e| panic!("{e:?}")))), "a live Monte Carlo run");
    // A saved spot: read, nothing solves; solved again, it does.
    let file = dir.join("spot.theta").to_string_lossy().to_string();
    let call = |op: &str, a: Value| theta_api::call(op, &a).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    let solved = call("postflop_solve", json!({"board": "Kh7d2c5s9h", "pot": 100, "stack": 300, "oop_range": "22+,A2s+,KTs+", "ip_range": "22+,A2s+,KTs+", "max_iterations": 1500, "accuracy": 0, "cache": false}));
    call("postflop_save", json!({"handle": solved["handle"], "save": file}));
    assert!(!marked(|| drop(call("postflop_load", json!({"file": file})))), "a spot read from its file");
    assert!(marked(|| drop(call("postflop_load", json!({"file": file, "resolve": true})))), "a spot solved again");
    std::fs::remove_dir_all(&dir).unwrap();
}
