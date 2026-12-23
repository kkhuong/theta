//! The check-timing A/B (results/check_timing_2026-12-22): one spot solved to one target on one path, with the check
//! timing of this process (`THETA_CHECK_TIMING=fixed` or `predict`), and one JSON line of what the run did.
//!
//!   THETA_CHECK_TIMING=fixed cargo run --release -p theta-api --features gpu --example check_timing_ab -- \
//!       SPOTS.json ID TARGET_PCT PATH >> OUT.jsonl
//!
//! SPOTS.json: [{"id", "args"}] (results/check_timing_2026-12-22/spots.sn). PATH: `cpu16` (CPU, 16-bit storage),
//! `cpu32` (CPU, f32), `gpu` (Metal). Settled-root check off, `max_iterations` as the call's default.
//! Out: wall seconds of the solve call, iterations, checks, final exploitability (% of the pot), the loop's
//! milliseconds (all, iterating, the rest: mostly the checks' best-response walks), the check iterations, and per
//! check the exploitability.

use serde_json::{json, Value};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    assert!(a.len() == 4, "usage: check_timing_ab SPOTS.json ID TARGET_PCT PATH (cpu16, cpu32, gpu)");
    let spots: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[0]).expect("SPOTS.json")).expect("SPOTS.json is JSON");
    let spot = spots.iter().find(|s| s["id"] == a[1].as_str()).unwrap_or_else(|| panic!("no spot {}", a[1]));
    let target: f64 = a[2].parse().expect("TARGET_PCT");
    let mut args = spot["args"].clone();
    args["accuracy"] = json!(target);
    match a[3].as_str() {
        "cpu16" => {
            args["device"] = json!("cpu");
            args["storage"] = json!("16bit");
        }
        "cpu32" => {
            args["device"] = json!("cpu");
            args["storage"] = json!("f32");
        }
        "gpu" => args["device"] = json!("gpu"),
        p => panic!("path {p}: cpu16, cpu32 or gpu"),
    }
    let t = Instant::now();
    let r = theta_api::call("postflop_solve", &args).unwrap_or_else(|e| panic!("postflop_solve: {e}")).json;
    let wall = t.elapsed().as_secs_f64();
    let run = &r["run"];
    let checks = run["checks"].as_array().cloned().unwrap_or_default();
    let elapsed = run["elapsed_ms"].as_f64().unwrap_or(f64::NAN);
    let iterate = run["iterate_ms"].as_f64().unwrap_or(f64::NAN);
    let out = json!({
        "spot": a[1], "target_pct": target, "path": a[3],
        "timing": std::env::var("THETA_CHECK_TIMING").unwrap_or_else(|_| "predict".into()),
        "device": run["device"], "storage": run["estimate"]["storage"],
        "wall_s": (wall * 1000.0).round() / 1000.0,
        "iterations": run["iterations"],
        "checks": checks.len(),
        "exploitability_pct": checks.last().map(|c| c["exploitability_pct"].clone()),
        "converged": run["converged"],
        "loop_ms": elapsed, "iterate_ms": iterate, "rest_ms": elapsed - iterate,
        "check_list": checks,
    });
    println!("{out}");
}
