//! FGS depths 0 to 20, as HRC's depth rules give them: 0 values the end states by ICM, deep
//! depths take long and can be stopped (the next hands are valued on other threads, which the
//! cancel reaches too).

use theta_api::control::{call_with, Control};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

// Nothing here is skipped: the three-way table FGS needs is built into the program (`3wh.tdat`), and looking for HRC's
// file `3wh.dat` skipped every test in each checkout without a copy of it.

fn nash(stacks: &[i64], equity: Value) -> Result<Value, String> {
    // Few iterations: the depth is in the values of the hand's ends, before the first one.
    let args = json!({"stacks": stacks, "big_blind": 100, "small_blind": 50, "iterations": 3, "equity": equity});
    theta_api::call("nash", &args).map(|o| o.json)
}

#[test]
fn depths_from_0_to_20() {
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

/// Without a depth, FGS looks ahead as HRC's rules say for the players at the table: 2 to 4 players 3 hands, 5 to 7
/// players 2, more players 1. A depth or rules of your own replace that.
#[test]
fn the_depth_is_automatic_unless_given() {
    let all = [1500, 1200, 490, 900, 1100, 700, 1300, 800];
    // The solve's EVs (bubble factors would not do: under FGS they are plain ICM's, whatever the depth).
    let ev = |players: usize, depth: Value| {
        let mut equity = json!({"model": "fgs", "payouts": [50, 30, 20]});
        for (k, v) in depth.as_object().unwrap() {
            equity[k] = v.clone();
        }
        nash(&all[..players], equity).unwrap()["ev"].clone()
    };
    for (players, auto) in [(3, 3), (4, 3), (5, 2), (8, 1)] {
        let given = ev(players, json!({"depth": auto}));
        assert_eq!(ev(players, json!({})), given, "{players} players");
        assert_eq!(ev(players, json!({"depth_rules": "auto"})), given, "{players} players");
        assert_ne!(ev(players, json!({"depth": auto - 1})), given, "{players} players: the depth makes no difference");
    }
    // Every table size, by the number a hand's settings (HRC's) name.
    let named: Vec<u64> = (2..=10)
        .map(|players| {
            let hand = json!({"stacks": vec![1000; players], "big_blind": 100, "small_blind": 50, "equity": {"model": "fgs", "payouts": [50, 30, 20]}});
            call("hand_config", json!({"nash": hand}))["settings"]["eqmodel"]["depth"].as_u64().unwrap()
        })
        .collect();
    assert_eq!(named, [3, 3, 3, 2, 2, 2, 1, 1, 1]);
    // Rules of your own.
    assert_eq!(ev(4, json!({"depth_rules": "2,10,2"})), ev(4, json!({"depth": 2})));
}

/// A deep simulation with many players runs for minutes; a cancel ends it within moments,
/// also while the next hands are being valued on other threads.
#[test]
fn a_deep_simulation_can_be_stopped() {
    let control = Control::default();
    let cancel = control.cancel.clone();
    let args = json!({
        "stacks": [1500, 1200, 490, 2000, 800, 1000, 1700], "big_blind": 100, "small_blind": 50, "iterations": 30,
        "equity": {"model": "fgs", "payouts": [40, 25, 15, 10], "depth": 20, "depth_3way": 20},
    });
    let job = std::thread::spawn(move || call_with("nash", &args, control).map(|o| o.json));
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

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}
