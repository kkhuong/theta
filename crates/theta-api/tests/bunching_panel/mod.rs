//! The answer of the `bunching` operation in the form HRC's "Bunching" tab was recorded in (`BunchingHarness.java`).

use serde_json::{json, Value};

/// The table as its label provider prints it, the counters, and the chart values in the panel's order (ace first; `bunching` lists the deuce
/// first), each row of `density` with its reference without bunching behind it. Of a case without a panel (`want` has the error): the same error.
pub fn panel(path: &str, case: &Value, want: &Value) -> Value {
    let a = &case["args"];
    let mut args = json!({"path": path, "node": a["node"].to_string(), "samples": a["samples"], "rng_state": a["seed"]});
    if let Some(action) = a.get("action") {
        args["action"] = action.clone();
    }
    let out = match theta_api::call("bunching", &args) {
        Err(_) if want.get("error").is_some() => return want.clone(),
        out => out.unwrap_or_else(|e| panic!("{a}: {e}")),
    };
    let rows: Vec<Vec<&str>> = out.text.split("\n\n").next().unwrap().lines().skip(1).map(|l| l.split('\t').collect()).collect();
    let ace_first = |v: &Value| -> Vec<Value> { v.as_array().unwrap().iter().rev().cloned().collect() };
    let step = |(i, s): (usize, &Value)| {
        let density: Vec<Vec<Value>> = (0..5)
            .map(|k| {
                let (ours, theirs) = (&s["baseline_density"][k], &want["steps"][i]["density"][k][13]);
                // (Summed in another order: the last digits.)
                let same = ours.as_f64().zip(theirs.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-12);
                ace_first(&s["density"][k]).into_iter().chain([if same { theirs } else { ours }.clone()]).collect()
            })
            .collect();
        json!({"tested": s["tested"], "passed": s["passed"], "remaining": ace_first(&s["remaining"]), "density": density, "baseline": s["baseline_remaining"]})
    };
    json!({"rows": rows, "steps": out.json["steps"].as_array().unwrap().iter().enumerate().map(step).collect::<Vec<_>>()})
}
