//! The app's own solve loop (`spots::run_solver_loop`) as it stops and answers today (results/cleanup_2026-12-25): what theta-api's
//! goldens do not go through (they have the default f32 solve): the other storages with their spike guard, fixed and own check
//! spacings, the settled-root check and its early stop, a limit that comes first, payouts, Pio's algorithm. The table and how it is compared:
//! theta-postflop `tests/pinned_answers.rs`.
//!
//! Not here: the clock and a cancel (they stop where the machine stands), the GPU and both devices (theta-postflop's GPU tests).
//!
//! Record again: `PINS_UPDATE=1 cargo test --profile fast-test -p theta-study --test pinned_answers`.

use serde_json::{json, Value};
use theta_runtime::gains::Rule;
use theta_study::spots;

#[path = "../../theta-postflop/tests/common/pins.rs"]
mod pins;
use pins::{Hash, Row, Table};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pinned_answers.tsv");

/// Every number under `v`, in its order, as bits.
fn bits(v: &Value, h: &mut Hash) {
    match v {
        Value::Number(n) => h.add(n.as_f64().unwrap().to_bits()),
        Value::Array(a) => a.iter().for_each(|x| bits(x, h)),
        Value::Object(m) => m.values().for_each(|x| bits(x, h)),
        _ => {}
    }
}

#[test]
fn the_apps_loop() {
    let mut t = Table::open(FILE, "study");
    let base = json!({"board": "Ks7s2c4c", "pot": 100, "stack": 250, "oop_range": "TT+,AQs+,AQo+,KQs,A5s", "ip_range": "99+,AJs+,KQs,AKo,87s",
        "bets": {"turn": {"bet": "75", "raise": "60,a"}, "river": {"bet": "75", "raise": "60,a"}}, "device": "cpu", "threads": 2, "accuracy": 0.5});
    let icm = json!({"model": "icm", "payouts": [50.0, 30.0, 20.0]});
    let cases = [
        ("f32-fixed", json!({"check_timing": "fixed"})),
        ("f32-every-7", json!({"check_every": 7})),
        ("f32-settle", json!({"settle": true})),
        ("f32-settle-early", json!({"settle": "early", "accuracy": 0.02, "max_iterations": 400})),
        ("f32-limit", json!({"accuracy": 0.001, "max_iterations": 33})),
        ("f32-icm", json!({"equity": icm, "table": {"stacks": [300, 250], "other_stacks": [400, 90]}, "bunching": "none"})),
        ("16bit", json!({"storage": "16bit"})),
        ("low_memory", json!({"low_memory": true})),
        ("low_memory-limit", json!({"low_memory": true, "accuracy": 0.001, "max_iterations": 60})),
        ("compact", json!({"storage": "compact"})),
        ("compact_avg", json!({"storage": "compact_avg"})),
        ("full-tree", json!({"isomorphic": false})),
        ("pio", json!({"algorithm": "original_pio", "accuracy": 1.0, "max_iterations": 100})),
    ];
    // By both rules. The rows of the mean are those from before the setting (until 2026-12-28): it answers to the bit as then.
    for ((name, more), rule) in cases.iter().flat_map(|c| [Rule::Average, Rule::Worst].map(|r| (c, r))) {
        let name = &format!("{name}{}", if rule == Rule::Average { "" } else { "/largest-gain" });
        let handle = format!("pin-{name}");
        let mut args = base.clone();
        let m = args.as_object_mut().unwrap();
        m.extend(more.as_object().unwrap().clone());
        m.insert("handle".into(), json!(handle));
        m.insert(Rule::KEY.into(), json!(rule));
        let out = spots::solve(&args).unwrap_or_else(|e| panic!("{name}: {e}")).json;
        let run = &out["run"];
        assert_eq!(run["device"], "cpu", "{name}");
        // Pio's algorithms stop by the average whatever is asked, and say so.
        assert_eq!(run[Rule::KEY], json!(if name.starts_with("pio") { Rule::Average } else { rule }), "{name}");
        let mut row = Row::new(&format!("study/{name}"));
        row.count("iterations", run["iterations"].as_u64().unwrap()).count("checks", run["checks"].as_array().unwrap().len() as u64);
        row.text("converged", run["converged"].to_string()).text("reduced", out["isomorphic"].to_string());
        for k in ["settle", "spike_guard", "accuracy_warning"] {
            row.text(k, if run.get(k).is_some() { "yes".into() } else { "no".into() });
        }
        let num = |v: &Value| v.as_f64().unwrap_or_else(|| panic!("{name}: {v}"));
        row.num("exploitability", num(&out["exploitability"])).nums("ev", &[num(&out["game_value"]["oop"]), num(&out["game_value"]["ip"])]);
        row.nums("gain", &[num(&out["gain"]["oop"]), num(&out["gain"]["ip"])]);
        // The first two decisions as the app reads them: frequencies and EVs.
        let mut h = Hash::default();
        for line in ["", "x"] {
            let node = spots::node(&json!({"handle": handle, "line": line})).unwrap_or_else(|e| panic!("{name} '{line}': {e}")).json;
            assert!(node["actions"].as_array().is_some_and(|a| a.len() > 1), "{name}: {node}");
            bits(&node["actions"], &mut h);
            bits(&node["grid"], &mut h);
        }
        row.text("strategies", h.text());
        spots::close(&json!({"handle": handle})).unwrap();
        t.row(row);
    }
    t.done();
}
