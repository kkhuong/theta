//! The "Bunching" tab of HRC's node dialog, replayed on
//! `tests/data/pio/odd_chips.hrcz`. `tests/data/bunching_odd_chips.json`
//! holds, for six nodes and generator states, what HRC's own classes give
//! (`re/harness/compare_bunching.py --file .. --save`, `BunchingHarness.java`):
//! the table as its label provider prints it, the counters, and the chart
//! values in the panel's order (ace first; the port lists deuce first).

use serde_json::{json, Value};

#[test]
fn equals_hrc() {
    let dir = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/bunching_odd_chips.json")).unwrap()).unwrap();
    let mut compared = 0;
    for case in &cases {
        let a = &case["args"];
        let mut args = json!({"path": format!("{dir}/pio/odd_chips.hrcz"), "node": a["node"].to_string(), "samples": a["samples"], "rng_state": a["seed"]});
        if let Some(action) = a.get("action") {
            args["action"] = action.clone();
        }
        let hrc = &case["hrc"];
        let out = theta_api::call("bunching", &args);
        if hrc.get("error").is_some() {
            assert!(out.is_err(), "{a}");
            continue;
        }
        let out = out.unwrap();
        let table: Vec<String> = hrc["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>().join("\t"))
            .collect();
        let text = out.text.split("\n\n").next().unwrap();
        assert_eq!(text.lines().skip(1).collect::<Vec<_>>(), table, "{a}");
        let steps = out.json["steps"].as_array().unwrap();
        let theirs = hrc["steps"].as_array().unwrap();
        assert_eq!(steps.len(), theirs.len());
        for (ours, theirs) in steps.iter().zip(theirs) {
            assert_eq!(ours["tested"], theirs["tested"]);
            assert_eq!(ours["passed"], theirs["passed"]);
            let reversed = |v: &Value, count: usize| -> Vec<f64> { v.as_array().unwrap()[..count].iter().rev().map(|x| x.as_f64().unwrap()).collect() };
            let list = |v: &Value| -> Vec<f64> { v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
            assert_eq!(list(&ours["remaining"]), reversed(&theirs["remaining"], 13), "{a}");
            for k in 0..5 {
                assert_eq!(list(&ours["density"][k]), reversed(&theirs["density"][k], 13), "{a}");
                // The reference without bunching is the 14th value of HRC's row.
                let reference = theirs["density"][k][13].as_f64().unwrap();
                assert!((ours["baseline_density"][k].as_f64().unwrap() - reference).abs() < 1e-12);
            }
            assert_eq!(ours["baseline_remaining"], theirs["baseline"]);
        }
        compared += 1;
    }
    assert!(compared >= 4, "{compared}");
}
