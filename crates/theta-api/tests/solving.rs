//! Work a calibration in the background has to stop for, that no `nash` or `postflop_solve` call is (its own process: it has a tuning file of
//! its own, whose lock says that something solves).

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use theta_runtime::tuning::anyone_solving;

/// Whether something was marked as solving while `f` ran. One answer of `anyone_solving` is four looks with waits between them, which macOS
/// stretches for a program in the background (3 ms become 19): a small solve can be over before the fourth, every time. So each try is given
/// more work than the one before, by the factor `f` gets (1, 2, 4 ... 64).
fn marked(mut f: impl FnMut(u64)) -> bool {
    (0..12).any(|k| marked_once(|| f(1 << k.min(6))))
}

fn marked_once(f: impl FnOnce()) -> bool {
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
    let state = theta_api::live::wait(id).expect("a session");
    assert_eq!(state["state"], "idle", "{state}");
}

#[test]
fn live_hands_and_spots_solved_again_are_marked() {
    let dir = theta_runtime::tempdir::TempDir::new("solving");
    // The only test of this process, before any tuning is read.
    std::env::set_var("THETA_TUNING_FILE", dir.join("tuning.json"));
    std::env::remove_var("THETA_TUNE");
    theta_api::tune::set_auto(false);
    // A live hand's first run, then a step.
    let hand = json!({"stacks": [1800, 1150, 2500, 1400], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 300});
    let mut id = String::new();
    assert!(marked(|more| {
        let mut hand = hand.clone();
        hand["iterations"] = json!(300 * more);
        id = theta_api::live::create(&hand).unwrap();
        wait_idle(&id);
    }), "a live hand's first run");
    assert!(marked(|more| {
        theta_api::live::apply(&id, &json!([{"iterate": {"iterations": 300 * more}}])).unwrap_or_else(|e| panic!("{e:?}"));
        wait_idle(&id);
    }), "a live hand's step");
    // Monte Carlo.
    let mut id = String::new();
    let mut mc = hand.clone();
    mc["engine"] = json!("monte_carlo");
    assert!(marked(|more| {
        mc["iterations"] = json!(200_000 * more);
        id = theta_api::live::create(&mc).unwrap();
        wait_idle(&id);
    }), "a live Monte Carlo hand");
    assert!(marked(|more| drop(theta_api::live::run(&id, &json!({"iterations": 200_000 * more}), true).unwrap_or_else(|e| panic!("{e:?}")))), "a live Monte Carlo run");
    // A saved spot: read, nothing solves; solved again, it does.
    let file = dir.file("spot.theta");
    let call = |op: &str, a: Value| theta_api::call(op, &a).unwrap_or_else(|e| panic!("{op}: {e}")).json;
    let save = |iterations: u64| {
        let solved = call("postflop_solve", json!({"board": "Kh7d2c5s9h", "pot": 100, "ante": 0, "stack": 300, "oop_range": "22+,A2s+,KTs+", "ip_range": "22+,A2s+,KTs+", "max_iterations": iterations, "accuracy": 0, "cache": false}));
        call("postflop_save", json!({"handle": solved["handle"], "save": file}));
    };
    save(1500);
    assert!(!marked_once(|| drop(call("postflop_load", json!({"file": file})))), "a spot read from its file");
    // (More work here is a file of a longer solve, and that solve, marked itself, is not watched.)
    let again = (0..6).any(|k| {
        if k > 0 {
            save(1500 << k);
        }
        marked_once(|| drop(call("postflop_load", json!({"file": file, "resolve": true}))))
    });
    assert!(again, "a spot solved again");
}
