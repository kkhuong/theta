//! `postflop_solve`'s spike guard end to end (theta-postflop `convergence`, theta-study `spike_guard`): the small
//! turn toy whose last iterate spikes (results/speed_pass_2026-12-17), solved in the last-iterate modes with low
//! `max_iterations`. Without the guard some caps end mid-spike; with it (the default there) none do unless the
//! answer is flagged; the checks, the extension and the flag are in the result, the text and the job progress.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use theta_api::control::{call_with, Control};

/// The toy of theta-postflop's `compact_storage_on_an_isomorphic_tree`: Kh7h2h5d, pot 100, 150 behind, 75 % and
/// all-in on the turn and river, raises all-in, cap 2. No ante (the pot is dead money at the root).
fn toy(extra: Value) -> Value {
    let r = "AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s";
    let mut a = json!({"board": "Kh7h2h5d", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r,
        "bets": {"turn": {"bet": "75,a", "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}}, "cap": 2,
        "threads": 2, "accuracy": 0.01, "check_every": 10, "cache": false});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn solve(args: Value) -> (Value, String) {
    let out = theta_api::call("postflop_solve", &args).unwrap_or_else(|e| panic!("postflop_solve: {e}"));
    let handle = out.json["handle"].clone();
    theta_api::call("postflop_close", &json!({"handle": handle})).unwrap();
    (out.json, out.text)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// Mid-spike by a rule independent of the detector: the final check at least 3x the best before it and 0.5 % of
/// the pot above it.
fn mid_spike(checks: &[Value]) -> bool {
    let (last, before) = checks.split_last().unwrap();
    let best = before.iter().map(|c| f(&c["exploitability_pct"])).fold(f64::INFINITY, f64::min);
    let last = f(&last["exploitability_pct"]);
    last >= 3.0 * best && last - best >= 0.5
}

#[test]
fn last_iterate_solves_never_end_mid_spike_unflagged() {
    for mode in [json!({"low_memory": true}), json!({"storage": "compact"})] {
        let (mut unguarded, mut extended) = (vec![], 0);
        for cap in (60..=300).step_by(20) {
            let with = |g: Value| {
                let mut a = toy(json!({"max_iterations": cap, "spike_guard": g}));
                for (k, v) in mode.as_object().unwrap() {
                    a[k] = v.clone();
                }
                if a["spike_guard"].is_null() {
                    a.as_object_mut().unwrap().remove("spike_guard");
                }
                solve(a)
            };
            let (off, _) = with(json!(false));
            let checks = off["run"]["checks"].as_array().unwrap();
            assert_eq!(off["run"]["iterations"], cap);
            assert_eq!(checks.last().unwrap()["iteration"], cap);
            assert_eq!(f(&checks.last().unwrap()["exploitability_pct"]), f(&off["exploitability_pct"]));
            assert!(off["run"].get("spike_guard").is_none() && off.get("accuracy_warning").is_none());
            if mid_spike(checks) {
                unguarded.push(cap);
            }
            // The default for the last-iterate modes: on.
            let (on, text) = with(Value::Null);
            let checks = on["run"]["checks"].as_array().unwrap();
            let it = on["run"]["iterations"].as_u64().unwrap();
            assert_eq!(checks.last().unwrap()["iteration"], it);
            // Up to the cap, the same checks as without the guard.
            assert_eq!(&checks[..cap as usize / 10], &off["run"]["checks"].as_array().unwrap()[..], "cap {cap}");
            match on["run"].get("spike_guard") {
                None => assert_eq!(it, cap),
                Some(g) => {
                    extended += 1;
                    assert!(it > cap && it <= g["max_iterations"].as_u64().unwrap(), "{g}");
                    assert_eq!(g["at_iteration"], cap);
                    assert_eq!(g["grace_iterations"], it - cap as u64);
                    // From the cap on the checks are 5 iterations apart (check_every 10, halved).
                    for w in checks[cap as usize / 10 - 1..].windows(2) {
                        assert_eq!(w[1]["iteration"].as_u64().unwrap() - w[0]["iteration"].as_u64().unwrap(), 5);
                    }
                    assert!(text.contains("spike guard: ") || text.contains("accuracy warning: "), "{text}");
                }
            }
            match on.get("accuracy_warning") {
                Some(w) => {
                    assert_eq!(w, &on["run"]["accuracy_warning"]);
                    assert_eq!(w["kind"], "spike");
                    assert_eq!(on["run"]["spike_guard"]["ending"], "grace_exhausted");
                    assert!(text.contains("accuracy warning: unstable solve"), "{text}");
                }
                None => assert!(!mid_spike(checks), "{mode} cap {cap}: ended mid-spike unflagged: {checks:?}"),
            }
            println!("{mode} cap {cap}: off {:.3}%{}; on {it} it {:.3}% {}", f(&off["exploitability_pct"]),
                     if mid_spike(off["run"]["checks"].as_array().unwrap()) { " MID-SPIKE" } else { "" },
                     f(&on["exploitability_pct"]), on["run"]["spike_guard"]["ending"]);
        }
        println!("{mode}: mid-spike without the guard at caps {unguarded:?}; {extended} runs extended");
        assert!(!unguarded.is_empty(), "{mode}: no cap ended mid-spike without the guard");
        assert!(extended >= unguarded.len());
    }
}

/// DCFR's average (the default) has the guard off: only the checks are new; `spike_guard: true` turns it on.
#[test]
fn the_default_solve_reports_its_checks_and_takes_the_guard_on_request() {
    let (r, _) = solve(toy(json!({"accuracy": 0.5, "max_iterations": 1000, "check_every": null})));
    assert!(f(&r["exploitability_pct"]) <= 0.5);
    let checks = r["run"]["checks"].as_array().unwrap();
    assert!(checks.len() >= 2);
    assert_eq!(checks.last().unwrap()["iteration"], r["run"]["iterations"]);
    assert!(r["run"].get("spike_guard").is_none() && r.get("accuracy_warning").is_none());
    let (on, _) = solve(toy(json!({"accuracy": 0.5, "max_iterations": 1000, "check_every": null, "spike_guard": true, "spike_grace": 0.5})));
    // It reached its target: the same solve.
    assert_eq!(on["run"]["checks"], r["run"]["checks"]);
    assert_eq!(on["game_value"], r["game_value"]);
    assert!(theta_api::call("postflop_solve", &toy(json!({"spike_grace": -1}))).is_err());
}

/// The device's message and the guard's flag stay apart: a solve asked for the GPU that falls back to the CPU (`prune`
/// is CPU only) says so in run.device_warning alone, and accuracy_warning is the guard's, the same as the CPU solve's;
/// absent when the solve did not spike. (The device's message needs a GPU in the machine; the rest holds anywhere.)
#[test]
fn a_device_message_is_never_the_accuracy_warning() {
    let gpu_here = theta_study::spots::any_gpu();
    // Without the wall-clock field, which differs from run to run.
    let flag = |v: &Value| {
        let mut w = v.get("accuracy_warning").cloned();
        if let Some(m) = w.as_mut().and_then(Value::as_object_mut) {
            assert!(m.remove("grace_seconds").is_some());
        }
        w
    };
    let (mut flagged, mut clean) = (0, 0);
    for cap in (60..=300).step_by(20) {
        // Grace 0: a spike at the cap is flagged at once.
        let on = |device: &str| solve(toy(json!({"low_memory": true, "prune": true, "spike_grace": 0, "max_iterations": cap, "device": device}))).0;
        let (cpu, fell_back) = theta_study::spots::with_device_warnings(|| (on("cpu"), on("gpu")));
        assert_eq!(fell_back["run"]["device"], "cpu", "{}", fell_back["run"]);
        assert!(cpu["run"].get("device_warning").is_none(), "{}", cpu["run"]);
        match fell_back["run"].get("device_warning") {
            Some(w) => assert!(gpu_here && w.as_str().unwrap().starts_with("GPU not used"), "{w}"),
            None => assert!(!gpu_here, "a GPU left unused: {}", fell_back["run"]),
        }
        assert_eq!(flag(&fell_back["run"]), flag(&cpu["run"]), "cap {cap}");
        assert_eq!(flag(&fell_back), flag(&cpu), "cap {cap}");
        match fell_back["run"].get("accuracy_warning") {
            Some(w) => {
                assert_eq!(w["kind"], "spike", "{w}");
                flagged += 1;
            }
            None => clean += 1,
        }
    }
    println!("GPU here: {gpu_here}; {flagged} caps flagged, {clean} clean");
    assert!(flagged > 0 && clean > 0, "both cases must occur: {flagged} flagged, {clean} clean");
}

/// As a job: the progress has the checks so far, the latest check's state with the guard on, and at the end the flag.
#[test]
fn progress_has_the_checks() {
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let sink = seen.clone();
    let control = Control { progress: Some(Arc::new(move |p: &Value| sink.lock().unwrap().push(p.clone()))), ..Default::default() };
    let out = call_with("postflop_solve", &toy(json!({"low_memory": true, "max_iterations": 100})), control).unwrap();
    theta_api::call("postflop_close", &json!({"handle": out.json["handle"]})).unwrap();
    let seen = seen.lock().unwrap();
    let solving: Vec<&Value> = seen.iter().filter(|p| p["phase"] == "postflop").collect();
    let last = solving.last().unwrap();
    assert_eq!(last["done"], true);
    assert_eq!(last["checks"], out.json["run"]["checks"]);
    assert!(last["convergence"].is_string());
    assert_eq!(last.get("accuracy_warning"), out.json.get("accuracy_warning"));
    // Every report lists every check so far: none is later than the report, and none is lost again.
    let mut before = 0;
    for p in &solving {
        let checks = p["checks"].as_array().unwrap();
        assert!(checks.len() >= before && checks.iter().all(|c| c["iteration"].as_u64() <= p["iterations"].as_u64()), "{p}");
        before = checks.len();
    }
}

/// 3-way, too: low memory above its target says why and what gets nearer, among the answer's warnings; f32 and a target that was reached say nothing.
#[test]
fn a_three_way_last_iterate_above_its_target_says_so() {
    let said = |low_memory: bool, target: f64| {
        let players: Vec<Value> = ["AA,87s", "KK,65s", "QQ,AK"].iter().enumerate().map(|(i, r)| json!({"name": format!("P{i}"), "range": r, "stack": 20})).collect();
        let out = theta_api::call(
            "postflop_solve_multiway",
            &json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "players": players, "bets": {"river": {"bet": [50]}}, "iterations": 20, "target_exploitability": target, "low_memory": low_memory, "spike_guard": false, "threads": 1}),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        out.json["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|w| w.contains("low_memory keeps no average strategy") && w.contains("16bit"))
    };
    assert_eq!([said(true, 1e-9), said(true, 1000.0), said(false, 1e-9)], [true, false, false]);
}

/// Three players without sums: saved after some iterations and gone on with, a solve ends where one long solve does, as the file has its checks.
#[test]
fn three_players_gone_on_with_from_a_file_end_where_a_long_solve_does() {
    let dir = theta_runtime::tempdir::TempDir::new("guard-from-a-file");
    let file = dir.join("half.theta");
    let (mut extended, mut compared) = (0, 0);
    for (board, ranges) in [
        ("Kh7d2c5s9h", ["KK,AK,QJs,A5s", "77,KQ,JTs,98s", "55,A9s,KJs,T8s"]),
        ("QsJs4d3c", ["QQ,AQ,KTs,76s", "JJ,QT,T9s,A4s", "44,AJs,98s,KQ"]),
        ("9c8c2h2d", ["99,A9s,JTs,KQs", "88,T9s,76s,A8s", "TT,A2s,QJs,65s"]),
    ] {
        let players: Value = ["SB", "BB", "BTN"].iter().zip(ranges).map(|(name, range)| json!({"name": name, "stack": 40, "range": range})).collect();
        let args = |iterations: u32| json!({"board": board, "pot": 12, "ante": 0, "bunching": "none", "players": players, "bets": {"bet": [66, "a"], "raise": ["a"]}, "cap": 2, "low_memory": true,
            "iterations": iterations, "check_every": 5, "target_exploitability": 0, "device": "cpu", "threads": 1, "cache": false});
        let solve = |op: &str, args: &Value| theta_api::call(op, args).unwrap_or_else(|e| panic!("{args}: {e}")).json;
        for half in (10..=40).step_by(5) {
            let whole = solve("postflop_solve_multiway", &args(2 * half));
            let mut first = args(half);
            (first["save"], first["overwrite"]) = (json!(file), json!(true));
            if solve("postflop_solve_multiway", &first)["iterations"] != half {
                continue;
            }
            let rest = solve("postflop_load_multiway", &json!({"file": file, "iterations": half, "device": "cpu", "threads": 1}));
            assert_eq!((&rest["iterations"], &rest["players"]), (&whole["iterations"], &whole["players"]), "{board}, {half} and {half}");
            extended += usize::from(whole["iterations"] != 2 * half);
            compared += 1;
        }
    }
    assert!(compared > 9 && extended > 0, "{extended} of {compared} met a spike at their limit");
}
