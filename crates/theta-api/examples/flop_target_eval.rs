//! The flop accuracy target (results/flop_target_2026-12-20): each flop spot solved as the app's Sims solves it
//! (`postflop_solve` with `settle: "early"`; the reference without it) to each target, and the first decisions read from every answer and
//! compared with the tightest target's answer (the reference, 0.03 % of the pot): the root and the in-position
//! player's first decision after a check.
//!
//!   cargo run --release -p theta-api --example flop_target_eval -- SPOTS.json OUT.json TARGET[,TARGET...]
//!
//! SPOTS.json: [{"id", "args"}] (results/flop_target_2026-12-20/spots.sn writes it). The last target is the reference.
//! Per spot and target: wall seconds, iterations, exploitability reached, stop reason, and per node the action
//! frequencies, the largest action-frequency difference from the reference (percentage points of the range) and the
//! share of the range played differently from the reference (half the L1 distance of each hand's strategy, weighted
//! by the hand's weight; percent).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Instant;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

const NODES: [&str; 2] = ["r:0", "r:0:c"];

/// One solve: (wall seconds, answer, the nodes read with every hand).
fn solve(args: &Value) -> (f64, Value, Vec<Value>) {
    let t = Instant::now();
    let r = call("postflop_solve", args);
    let wall = t.elapsed().as_secs_f64();
    let handle = r["handle"].clone();
    let nodes = NODES.iter().map(|p| call("postflop_node", &json!({"handle": handle, "line": p, "hands": true}))).collect();
    call("postflop_close", &json!({"handle": handle}));
    (wall, r, nodes)
}

fn freqs(n: &Value) -> Vec<(String, f64)> {
    n["actions"].as_array().map_or(vec![], |a| {
        a.iter().map(|x| (x["token"].as_str().unwrap_or("").to_string(), x["frequency"].as_f64().unwrap_or(f64::NAN))).collect()
    })
}

/// (largest action-frequency difference in points, share of the range played differently in percent).
fn compare(x: &Value, reference: &Value) -> (f64, f64) {
    let pp = freqs(x).iter().zip(freqs(reference).iter()).map(|(a, b)| (a.1 - b.1).abs() * 100.0).fold(0.0, f64::max);
    let hands = |n: &Value| -> HashMap<String, (f64, Vec<f64>)> {
        n["hands"].as_array().map_or(HashMap::new(), |a| {
            a.iter()
                .map(|h| {
                    let s = h["strategy"].as_array().map_or(vec![], |s| s.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect());
                    (h["hand"].as_str().unwrap_or("").to_string(), (h["weight"].as_f64().unwrap_or(0.0), s))
                })
                .collect()
        })
    };
    let (hx, hr) = (hands(x), hands(reference));
    let (mut diff, mut total) = (0.0, 0.0);
    for (k, (w, sr)) in &hr {
        if let Some((_, sx)) = hx.get(k) {
            let l1: f64 = sx.iter().zip(sr).map(|(a, b)| (a - b).abs()).sum();
            diff += w * 0.5 * l1;
            total += w;
        }
    }
    (pp, if total > 0.0 { 100.0 * diff / total } else { f64::NAN })
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let spots: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[1]).expect("SPOTS.json")).expect("JSON");
    let targets: Vec<f64> = a[3].split(',').map(|x| x.parse().unwrap()).collect();
    let mut out = vec![];
    for s in &spots {
        let id = s["id"].as_str().unwrap();
        // The reference first (the last target), then the others against it.
        let mut runs: Vec<(f64, f64, Value, Vec<Value>)> = vec![];
        for (i, &t) in targets.iter().rev().enumerate() {
            let mut args = s["args"].clone();
            args["accuracy"] = json!(t);
            args["max_iterations"] = json!(6000);
            args["cache"] = json!(false);
            // The reference runs to its target (an early stop would end it near the 0.5 % floor); the others as Sims.
            if i > 0 {
                args["settle"] = json!("early");
            }
            let (w, r, n) = solve(&args);
            eprintln!("{id} {t}%: {} it, {:.2} s, {:.4} % ({})", r["run"]["iterations"], w, r["exploitability_pct"].as_f64().unwrap_or(f64::NAN), r["run"]["stopped_by"]);
            runs.push((t, w, r, n));
        }
        let reference = runs[0].3.clone();
        for (t, w, r, n) in runs.iter().rev() {
            let nodes: Vec<Value> = n
                .iter()
                .zip(&reference)
                .zip(NODES)
                .map(|((x, rf), p)| {
                    let (pp, range_pct) = compare(x, rf);
                    json!({"path": p, "player": x["player"], "max_pp": pp, "range_differs_pct": range_pct,
                           "frequencies": freqs(x).iter().map(|(k, f)| json!([k, f])).collect::<Vec<_>>()})
                })
                .collect();
            out.push(json!({"id": id, "target_pct": t, "wall_s": w, "iterations": r["run"]["iterations"],
                "exploitability_pct": r["exploitability_pct"], "stopped_by": r["run"]["stopped_by"], "nodes": nodes}));
        }
        std::fs::write(&a[2], serde_json::to_string_pretty(&out).unwrap()).unwrap();
    }
}
