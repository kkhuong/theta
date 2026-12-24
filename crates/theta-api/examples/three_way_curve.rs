//! Convergence curve of one 3-way quality-suite spot (results/three_way_turn_accuracy_2026-12-23): the spot's own solve
//! step with the iteration count, check interval and storage overridden, no early stop. Same fixed settings as the
//! quality suite (THETA_THREADS=4, cache off). Prints iteration, seconds and the largest player's gain in % of the pot.
//!
//!   three_way_curve SPOT ITERATIONS [CHECK_EVERY] [compress=true|false|auto] [algorithm=NAME]
use serde_json::Value;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let name = a.get(1).expect("spot name");
    let iters: u64 = a.get(2).and_then(|s| s.parse().ok()).expect("iterations");
    let every: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(25);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/quality_suite/spots.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let spot = v["spots"].as_array().unwrap().iter().find(|s| s["name"] == name.as_str()).expect("no such spot");
    let step = &spot["steps"][0];
    let mut args = step["args"].clone();
    args["iterations"] = iters.into();
    args["check_every"] = every.into();
    args["target_exploitability"] = 0.0.into();
    for kv in a.iter().skip(4) {
        let (k, val) = kv.split_once('=').expect("key=value");
        args[k] = match val {
            "true" => true.into(),
            "false" => false.into(),
            s => s.into(),
        };
    }
    let r = theta_api::call(step["op"].as_str().unwrap(), &args).expect("solve").json;
    println!("{name}: compressed={} algorithm={} evaluator={} memory_mb={:.0} seconds={:.1}", r["compressed"], r["algorithm"], r["evaluator"], r["memory_mb"].as_f64().unwrap_or(0.0), r["seconds"].as_f64().unwrap_or(0.0));
    println!("iteration seconds max_gain_pct_pot");
    for c in r["convergence"].as_array().unwrap() {
        println!("{} {:.1} {:.4}", c["iteration"], c["seconds"].as_f64().unwrap_or(0.0), c["max_gain_pct_pot"].as_f64().unwrap_or(f64::NAN));
    }
}
