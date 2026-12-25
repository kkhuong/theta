//! Speed knobs (theta_preflop::tuning) do not change answers: every deterministic part gives the
//! same bits with any tuned value (threads, lanes, chunks, the postflop kernel's split, the Monte
//! Carlo deal batch on one thread: crates/theta-preflop/tests/mc_threads.rs); the GPU chosen by a tuned device table agrees with the CPU
//! within the GPU tests' bound. The values are forced with calibration overrides, as `theta tune`
//! tries them (the test environment has THETA_TUNE=off, so no tuning file is read).

use serde_json::{json, Value};
use theta_preflop::tuning::with_override;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// The answer without timings, handles and run details.
fn answer(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| !["run", "handle", "estimate", "threads", "memory", "tree"].contains(&k.as_str()) && !k.contains("elapsed") && !k.contains("seconds"))
                .map(|(k, v)| (k.clone(), answer(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(answer).collect()),
        other => other.clone(),
    }
}

fn same_with(knob: &str, values: &[Value], op: &str, args: &Value) {
    let base = answer(&call(op, args));
    for v in values {
        let got = with_override(knob, v.clone(), || answer(&call(op, args)));
        assert!(got == base, "{op} with {knob} = {v}: a different answer");
    }
}

fn final_table(model: Value) -> Value {
    json!({"stacks": [1800, 1150, 2500, 1400, 950, 2100], "big_blind": 100, "small_blind": 50, "iterations": 40, "equity": model, "cache": false})
}

const PAYOUTS: [f64; 6] = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0];

#[test]
fn icm_nash_is_the_same_with_any_threads_and_lanes() {
    let args = final_table(json!({"model": "icm", "payouts": PAYOUTS}));
    same_with("threads.nash", &[json!(1), json!(3), json!(5)], "nash", &args);
    same_with("icm.lanes", &[json!(4), json!(16)], "nash", &args);
}

#[test]
fn fgs_is_the_same_with_any_threads_and_chunk() {
    let args = final_table(json!({"model": "fgs", "payouts": PAYOUTS, "depth": 1}));
    same_with("threads.fgs", &[json!(1), json!(4)], "nash", &args);
    same_with("fgs.chunk", &[json!(1), json!(16), json!(256)], "nash", &args);
}

/// DE-ICM's ends of a tree (tables side by side): its field and lanes are tested bit for bit
/// in theta-preflop (mtt_de::tests); here the whole nash with the knobs in force.
#[test]
fn de_icm_nash_is_the_same_with_any_lanes() {
    let others: Vec<u32> = (0..200).map(|i| 1000 + (i * 37) % 3000).collect();
    let payouts: Vec<f64> = (1..=40).map(|i| 100.0 / i as f64).collect();
    let mut args = final_table(json!({"model": "mtt_icm", "payouts": payouts, "other_stacks": others}));
    args["iterations"] = json!(10);
    same_with("deicm.lanes", &[json!(2), json!(8)], "nash", &args);
}

fn turn_spot(device: &str) -> Value {
    json!({
        "board": "Ks 7d 2c 5h", "pot": 100, "stack": 150,
        "oop_range": "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s",
        "ip_range": "AA,KK,JJ,TT,77,AK,AJ,KQ,KT,QJ,J9s,T8s,A4s,87s,54s",
        "bets": {"turn": {"bet": "50", "raise": "100"}, "river": {"bet": "50,a", "raise": "100"}},
        "cap": 2, "accuracy": 0, "max_iterations": 60, "check_every": 60, "device": device, "cache": false,
    })
}

#[test]
fn postflop_kernel_is_the_same_with_any_threads_and_split() {
    let args = turn_spot("cpu");
    same_with("threads.postflop", &[json!(1), json!(3)], "postflop_solve", &args);
    same_with("postflop.split", &[json!(4), json!(6)], "postflop_solve", &args);
}

/// A tuned device table decides `device: auto`; an explicit device wins over it.
#[test]
fn tuned_device_table_drives_auto() {
    let table = json!({"turn/small/chipev": "gpu", "river/small/chipev": "cpu"});
    let auto = with_override("postflop.device", table.clone(), || call("postflop_solve", &turn_spot("auto")));
    let cpu = with_override("postflop.device", table, || call("postflop_solve", &turn_spot("cpu")));
    assert_eq!(cpu["run"]["device"], "cpu");
    // A CubeCL build takes the GPU where there is one (a software one too: the table names it).
    if cfg!(all(feature = "gpu", target_os = "macos")) || cfg!(feature = "gpu-cubecl") && auto["run"]["device"] == "gpu" {
        assert_eq!(auto["run"]["device"], "gpu", "{}", auto["run"]);
        assert!(auto["run"]["device_note"].as_str().unwrap_or("").contains("theta tune"), "{}", auto["run"]);
        // Within the GPU tests' bound (crates/theta-api/tests/gpu.rs).
        let f = |v: &Value| v.as_f64().unwrap();
        let bound = f(&cpu["exploitability"]) + f(&auto["exploitability"]) + 0.2;
        for p in ["oop", "ip"] {
            assert!((f(&cpu["game_value"][p]) - f(&auto["game_value"][p])).abs() <= bound);
        }
    } else {
        // No GPU here: auto stays on the CPU, with the same answer as cpu.
        assert_eq!(auto["run"]["device"], "cpu");
        assert_eq!(answer(&auto), answer(&cpu));
    }
}
