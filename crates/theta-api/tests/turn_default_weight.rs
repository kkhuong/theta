//! What a 2-way turn solve runs when the call names no averaging weight: t^4 (`dcfr-g4`, `CfrVariant::automatic`), named in
//! the answer, on every storage and after a save; flops, rivers, 3-way solves and the storages without averages do not
//! change. On the GPU (any kernel of the build; skipped without a device, a failure under THETA_GPU_TEST=1): the default
//! turn runs wherever a t^2 one does and agrees with the CPU, the exploitability measured on the CPU. No ante: every spot
//! starts postflop (the pot is dead money at the root).

use serde_json::{json, Value};

const R: &str = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn spot(board: &str, iterations: u64, more: Value) -> Value {
    let mut s = json!({"board": board, "pot": 100, "ante": 0, "stack": 150, "oop_range": R, "ip_range": R,
        "bets": {"flop": {"bet": "50"}, "turn": {"bet": "50,a", "raise": "a"}, "river": {"bet": "50,a", "raise": "a"}}, "cap": 2,
        "accuracy": 0, "max_iterations": iterations, "check_every": iterations, "threads": 2, "device": "cpu", "cache": false});
    s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    s
}

fn solve(board: &str, iterations: u64, more: Value) -> Value {
    call("postflop_solve", spot(board, iterations, more))
}

/// The answer's numbers: equal for equal solves.
fn numbers(r: &Value) -> Value {
    json!([r["game_value"], r["exploitability"], r["run"]["total_iterations"]])
}

#[test]
fn a_turn_averages_with_t4_and_says_so() {
    for storage in ["f32", "16bit"] {
        let with = |v: Option<&str>| solve("Ks7d2c5h", 40, v.map_or(json!({"storage": storage}), |v| json!({"storage": storage, "cfr_variant": v})));
        let default = with(None);
        assert_eq!(default["run"]["cfr_variant"], "dcfr-g4", "{storage}: {}", default["run"]);
        assert_eq!(numbers(&default), numbers(&with(Some("dcfr-g4"))), "{storage}");
        assert_eq!(numbers(&default), numbers(&with(Some("auto"))), "{storage}");
        assert_ne!(numbers(&default), numbers(&with(Some("dcfr"))), "{storage}");
    }
    // The other streets keep t^2; the answer names the weight only where the call did.
    let river = solve("Ks7d2c5h9s", 40, json!({}));
    assert!(river["run"].get("cfr_variant").is_none(), "{}", river["run"]);
    assert_eq!(numbers(&river), numbers(&solve("Ks7d2c5h9s", 40, json!({"cfr_variant": "dcfr"}))));
    let narrow = json!({"oop_range": "KK,77,QJs", "ip_range": "AA,AKs,T9s", "stack": 50});
    let flop = solve("Ks7d2c", 10, narrow.clone());
    let mut squared = narrow;
    squared["cfr_variant"] = json!("dcfr");
    assert_eq!(numbers(&flop), numbers(&solve("Ks7d2c", 10, squared)));
    // Pruning keeps the weight (the general kernel) and reaches the same game value.
    let (pruned, whole) = (solve("Ks7d2c5h", 200, json!({"prune": true})), solve("Ks7d2c5h", 200, json!({})));
    assert_eq!(pruned["run"]["cfr_variant"], "dcfr-g4", "{}", pruned["run"]);
    let bound = f(&pruned["exploitability"]) + f(&whole["exploitability"]);
    assert!(bound < 1.0 && (f(&pruned["game_value"]["oop"]) - f(&whole["game_value"]["oop"])).abs() <= bound, "{pruned}");
    // Without averages: dcfr+, as before.
    for more in [json!({"low_memory": true}), json!({"storage": "compact"})] {
        let mut named = more.clone();
        named["cfr_variant"] = json!("dcfr+");
        assert_eq!(numbers(&solve("Ks7d2c5h", 40, more)), numbers(&solve("Ks7d2c5h", 40, named)));
    }
}

/// Saved and loaded, a default turn goes on under t^4: a nodelock's re-solve ends on the same numbers as the solve that
/// was never saved.
#[test]
fn a_saved_turn_goes_on_with_its_weight() {
    let dir = theta_runtime::tempdir::TempDir::new("turn-weight");
    let file = dir.join("turn.theta").to_string_lossy().into_owned();
    let solved = solve("Ks7d2c5h", 60, json!({"handle": "tw"}));
    call("postflop_save", json!({"handle": "tw", "save": file}));
    call("postflop_load", json!({"file": file, "handle": "tw-loaded"}));
    let lock = |h: &str| call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "accuracy": 0, "max_iterations": 40}));
    let (a, b) = (lock("tw"), lock("tw-loaded"));
    assert_eq!(solved["run"]["cfr_variant"], "dcfr-g4");
    for r in [&a, &b] {
        assert_eq!(r["run"]["cfr_variant"], "dcfr-g4", "{}", r["run"]);
    }
    assert_eq!((&a["after"]["game_value"], &a["after"]["exploitability"]), (&b["after"]["game_value"], &b["after"]["exploitability"]));
}

#[test]
fn the_gpu_takes_every_default_turn_it_took_with_t2() {
    if !theta_study::spots::gpu_ready() {
        assert!(std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no GPU");
        eprintln!("skipped: no GPU in this build or machine");
        return;
    }
    let board = "Ks7d2c5h";
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 200], "other_stacks": [300]}});
    let bunching = json!({"bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"}});
    let cases = [
        ("plain", json!({})),
        ("full tree", json!({"isomorphic": false})),
        ("rake", json!({"rake": {"fraction": 0.05, "cap": 8}})),
        ("icm", icm),
        ("bunching", bunching),
        ("16bit", json!({"storage": "16bit"})),
        ("low_memory", json!({"low_memory": true})),
        ("compact", json!({"storage": "compact"})),
        ("both", json!({"device": "both"})),
    ];
    for (name, more) in cases {
        let on = |device: &str, variant: Option<&str>| {
            let mut m = more.clone();
            if m.get("device").is_none() || device == "cpu" {
                m["device"] = json!(device);
            }
            if let Some(v) = variant {
                m["cfr_variant"] = json!(v);
            }
            solve(board, 120, m)
        };
        // The storages without averages run dcfr+ in both; the others are t^4 against t^2.
        let before = if ["low_memory", "compact"].contains(&name) { "dcfr+" } else { "dcfr" };
        let (cpu, new, old) = (on("cpu", None), on("gpu", None), on("gpu", Some(before)));
        assert_eq!(new["run"]["device"], old["run"]["device"], "{name}: {} against {}", new["run"], old["run"]);
        assert_eq!(new["run"].get("gpu_kernel"), old["run"].get("gpu_kernel"), "{name}");
        let used = &new["run"]["cfr_variant"];
        assert_eq!(used, &if before == "dcfr" { json!("dcfr-g4") } else { Value::Null }, "{name}: {}", new["run"]);
        let bound = f(&cpu["exploitability"]) + f(&new["exploitability"]) + 0.2;
        for p in ["oop", "ip"] {
            let (a, b) = (f(&cpu["game_value"][p]), f(&new["game_value"][p]));
            assert!((a - b).abs() <= bound, "{name} {p}: cpu {a}, gpu {b}, bound {bound}");
        }
        let (a, b) = (f(&cpu["exploitability"]), f(&new["exploitability"]));
        println!("{name}: {} {}, exploitability {b:.4} against the CPU's {a:.4}", new["run"]["device"], new["run"]["gpu_kernel"]);
        // A last iterate jumps from check to check, each device at its own iterations: no comparison of single checks there.
        assert!(before == "dcfr+" || (a - b).abs() <= 0.2 + 0.1 * a.max(b), "{name}: exploitability cpu {a}, gpu {b}");
    }
    assert_eq!(solve(board, 20, json!({"device": "gpu"}))["run"]["device"], "gpu");
    // A nodelock after the solve stays on the GPU too.
    let locked = |v: &str| {
        let h = format!("tw-lock-{v}");
        solve(board, 60, json!({"device": "gpu", "cfr_variant": v, "handle": h}));
        call("postflop_lock", json!({"handle": h, "line": "", "frequency": {"action": "Check", "frequency": 0.3}, "max_iterations": 100}))
    };
    let (new, old) = (locked("auto"), locked("dcfr"));
    assert_eq!((&new["run"]["device"], &new["run"]["cfr_variant"]), (&old["run"]["device"], &json!("dcfr-g4")), "{}", new["run"]);
    // A long solve: the GPU's exploitability, measured on the CPU, keeps falling with the CPU's.
    let long = |device: &str, n: u64| f(&solve(board, n, json!({"device": device}))["exploitability"]);
    let (early, late, cpu) = (long("gpu", 200), long("gpu", 1500), long("cpu", 1500));
    println!("long: gpu {early:.5} at 200, {late:.5} at 1500; cpu {cpu:.5} at 1500 (pot 100)");
    assert!(late < early && late <= 2.0 * cpu + 0.02, "gpu {early} then {late}, cpu {cpu}");
}
