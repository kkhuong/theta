//! The settled-root check end to end (theta-postflop `settle`, theta-study `settle`): `postflop_solve` with `settle`
//! keeps going past its accuracy target until the first decisions' frequencies have settled, or flags the answer at
//! its cap (`settle_warning`); in every storage (f32, 16-bit, low_memory, compact) and on the GPU where this theta
//! has it; `postflop_report` turns it on for every flop and flags the flops that end unsettled; without it a solve
//! is the one it always was.

use serde_json::{json, Value};

/// A small turn (the spike guard's toy, tests/spike_guard.rs): Kh7h2h5d, pot 100, 150 behind, 75 % and all-in on
/// the turn and river, raises all-in, cap 2. No ante (the pot is dead money at the root).
fn toy(extra: Value) -> Value {
    let r = "AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s";
    let mut a = json!({"board": "Kh7h2h5d", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r,
        "bets": {"turn": {"bet": "75,a", "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}}, "cap": 2,
        "threads": 2, "accuracy": 1.0, "max_iterations": 1000, "cache": false,
        // The settled-root check keeps a check every chunk; the solves without it here are compared check for check.
        "check_timing": "fixed"});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn solve(args: Value) -> (Value, String) {
    let out = theta_api::call("postflop_solve", &args).unwrap_or_else(|e| panic!("postflop_solve: {e}"));
    theta_api::call("postflop_close", &json!({"handle": out.json["handle"].clone()})).unwrap();
    (out.json, out.text)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// Every snapshot's frequencies are shares of the range: each decision's sum to 1.
fn check_history(st: &Value) {
    let h = st["history"].as_array().unwrap();
    assert!(!h.is_empty());
    for s in h {
        for d in s["frequencies"].as_array().unwrap() {
            let sum: f64 = d.as_array().unwrap().iter().map(f).sum();
            assert!((sum - 1.0).abs() < 1e-3, "{s}");
        }
    }
    assert_eq!(st["decisions"], json!(["r:0", "r:0:c"]));
}

/// Settled: it went past the target (met at iteration 30) until the window held, after the floor; the checks up to
/// the old stop are the same solve; nothing flagged. Off: the old stop, no `settle` in the answer.
#[test]
fn a_spot_that_settles() {
    let (off, _) = solve(toy(json!({})));
    let (on, text) = solve(toy(json!({"settle": true})));
    let it_off = off["run"]["iterations"].as_u64().unwrap();
    let it_on = on["run"]["iterations"].as_u64().unwrap();
    assert!(off["run"].get("settle").is_none() && off.get("settle_warning").is_none());
    let st = &on["run"]["settle"];
    check_history(st);
    assert_eq!(st["settled"], true, "{st}");
    assert!(on.get("settle_warning").is_none() && !text.contains("unsettled"));
    assert!(it_on >= 100 && it_on > it_off, "{it_off} -> {it_on}");
    assert!(f(&st["movement_pp"]) <= f(&st["band_pp"]));
    assert_eq!(st["target_iteration"], it_off);
    assert!(st["settled_since"].as_u64().unwrap() <= it_on);
    assert_eq!(st["smooth"], 1);
    // Up to the old stop the two runs are one solve.
    let n = off["run"]["checks"].as_array().unwrap().len();
    assert_eq!(&on["run"]["checks"].as_array().unwrap()[..n], &off["run"]["checks"].as_array().unwrap()[..]);
    assert!(f(&on["exploitability_pct"]) <= 1.0);
    // settle: false is off.
    let (no, _) = solve(toy(json!({"settle": false})));
    assert_eq!(no["run"]["checks"], off["run"]["checks"]);
    assert_eq!(no["game_value"], off["game_value"]);
    assert!(no["run"].get("settle").is_none());
}

/// Unsettled at the cap: max_iterations under the floor (or a band nothing holds) ends flagged, in the answer, run
/// and text, and the solve still stops at its cap.
#[test]
fn a_spot_that_does_not_settle_is_flagged() {
    let (r, text) = solve(toy(json!({"settle": true, "max_iterations": 60})));
    assert_eq!(r["run"]["iterations"], 60);
    let w = &r["settle_warning"];
    assert_eq!(w, &r["run"]["settle_warning"]);
    assert_eq!((w["kind"].as_str(), w["limit"].as_str(), w["iterations"].as_u64()), (Some("unsettled"), Some("iterations"), Some(60)));
    assert_eq!(r["run"]["settle"]["settled"], false);
    assert!(text.contains("unsettled: the first decisions' frequencies"), "{text}");
    // A band no solve holds: it runs to its cap.
    let (r, _) = solve(toy(json!({"settle": {"band_pp": 0.0001, "min_iterations": 0}, "max_iterations": 200})));
    assert_eq!(r["run"]["iterations"], 200);
    assert_eq!(r["settle_warning"]["limit"], "iterations");
    assert!(f(&r["settle_warning"]["movement_pp"]) > 0.0001);
    // A clock: the warning names the time limit.
    let (r, _) = solve(toy(json!({"settle": {"band_pp": 0.0001}, "time_limit": 0.5, "max_iterations": 100000})));
    assert_eq!(r["run"]["stopped_by"], "time");
    assert_eq!(r["settle_warning"]["limit"], "time");
    // Bad settings are refused.
    assert!(theta_api::call("postflop_solve", &toy(json!({"settle": {"checks": 1}}))).is_err());
    assert!(theta_api::call("postflop_solve", &toy(json!({"settle": {"band": 2}}))).is_err());
}

/// Every storage: the check reads the stored answer (DCFR's average; the last iterate, smoothed, in low_memory and
/// compact) and the solve ends settled or flagged, never neither.
#[test]
fn every_storage() {
    for (mode, smooth) in [(json!({"storage": "f32"}), 1), (json!({"storage": "16bit"}), 1), (json!({"low_memory": true}), 3), (json!({"storage": "compact"}), 3)] {
        let mut a = toy(json!({"settle": true, "max_iterations": 400}));
        for (k, v) in mode.as_object().unwrap() {
            a[k] = v.clone();
        }
        let (r, _) = solve(a);
        let st = &r["run"]["settle"];
        check_history(st);
        assert_eq!(st["smooth"], smooth, "{mode}");
        let settled = st["settled"] == true;
        assert_eq!(settled, r.get("settle_warning").is_none(), "{mode}: {st}");
        if settled {
            assert!(f(&r["exploitability_pct"]) <= 1.0, "{mode}");
        }
        println!("{mode}: {} iterations, settled {settled}, movement {}", r["run"]["iterations"], st["movement_pp"]);
    }
}

/// The report: on by default, each row says whether its flop settled; `settle: false` in the spot is the old report.
#[test]
fn reports_flag_unsettled_flops() {
    let spot = json!({"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,KK,76s", "ip_range": "QQ,JJ,AK",
                      "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}},
                      "accuracy": 5, "threads": 2});
    let mut capped = spot.clone();
    capped["max_iterations"] = json!(40);
    let r = theta_api::call("postflop_report", &json!({"spot": capped, "flops": ["Kh7d2c", "9c8c7c"], "refresh": true})).unwrap();
    for row in r.json["flops"].as_array().unwrap() {
        assert_eq!(row["settled"], false, "{row}");
        assert_eq!(row["settle_warning"]["kind"], "unsettled");
        assert_eq!(row["iterations"], 40);
    }
    assert_eq!(r.json["unsettled_flops"], json!(["Kh7d2c", "9c8c7c"]));
    assert_eq!(r.json["spot"]["settle"], true);
    assert!(r.text.contains("unsettled (the first decisions still moving at the cap): Kh7d2c, 9c8c7c"), "{}", r.text);
    let mut roomy = spot.clone();
    roomy["max_iterations"] = json!(2000);
    let r = theta_api::call("postflop_report", &json!({"spot": roomy, "flops": ["Kh7d2c"], "refresh": true})).unwrap().json;
    let row = &r["flops"][0];
    assert_eq!(row["settled"], true, "{row}");
    assert!(row.get("settle_warning").is_none() && f(&row["root_movement_pp"]) <= 5.0);
    assert_eq!(r["unsettled_flops"], json!([]));
    let mut off = spot.clone();
    off["settle"] = json!(false);
    let r = theta_api::call("postflop_report", &json!({"spot": off, "flops": ["Kh7d2c"], "refresh": true})).unwrap().json;
    assert!(r["flops"][0].get("settled").is_none() && r.get("unsettled_flops").is_none());
}

/// The GPU (a theta built with it, macOS): the check reads the strategy sums the GPU writes back after each chunk;
/// the settled answer's frequencies agree with the CPU's.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn on_the_gpu() {
    let spot = |device: &str, extra: Value| {
        let mut a = json!({"board": "Ks 7d 2c 5h", "pot": 100, "ante": 0, "stack": 150,
            "oop_range": "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s",
            "ip_range": "AA,KK,JJ,TT,77,AK,AJ,KQ,KT,QJ,J9s,T8s,A4s,87s,54s",
            "bets": {"turn": {"bet": "50", "raise": "100"}, "river": {"bet": "50,a", "raise": "100"}},
            "cap": 2, "accuracy": 0.5, "max_iterations": 600, "threads": 4, "device": device, "settle": true, "cache": false});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    for mode in [json!({}), json!({"low_memory": true}), json!({"storage": "compact"})] {
        let (cpu, _) = solve(spot("cpu", mode.clone()));
        let (gpu, _) = solve(spot("gpu", mode.clone()));
        assert_eq!(gpu["run"]["device"], "gpu", "{mode}: {}", gpu["run"]);
        let (sc, sg) = (&cpu["run"]["settle"], &gpu["run"]["settle"]);
        check_history(sg);
        assert_eq!(sc["settled"], sg["settled"], "{mode}");
        let last = |s: &Value| s["history"].as_array().unwrap().last().unwrap()["frequencies"].clone();
        let (a, b) = (last(sc), last(sg));
        for (da, db) in a.as_array().unwrap().iter().zip(b.as_array().unwrap()) {
            for (x, y) in da.as_array().unwrap().iter().zip(db.as_array().unwrap()) {
                assert!((f(x) - f(y)).abs() <= 0.02, "{mode}: cpu {a} gpu {b}");
            }
        }
        println!("{mode}: cpu {} it, gpu {} it, settled {}", cpu["run"]["iterations"], gpu["run"]["iterations"], sg["settled"]);
    }
}

/// The early stop (`settle: "early"`, the app's Sims solves; results/sims_settled_2026-12-20): with a strict target
/// the toy stops settled before it, at or under the floor, and says so; the floor holds a settled solve that is
/// still above it; a target at or above the floor (here 1 %) is the solve without the check, checks and answer.
#[test]
fn the_early_stop() {
    // A strict target: the full solve runs to it; the early stop is settled first, under the 1 % floor.
    let (full, _) = solve(toy(json!({"accuracy": 0.02, "max_iterations": 3000})));
    let (early, _) = solve(toy(json!({"accuracy": 0.02, "max_iterations": 3000, "settle": "early"})));
    let (it_full, it_early) = (full["run"]["iterations"].as_u64().unwrap(), early["run"]["iterations"].as_u64().unwrap());
    let st = &early["run"]["settle"];
    assert_eq!(early["run"]["stopped_by"], "settled", "{}", early["run"]);
    assert_eq!((st["early"].clone(), st["stopped_early"].clone(), st["settled"].clone()), (json!(true), json!(true), json!(true)));
    assert!(it_early < it_full && it_early >= 100, "{it_early} vs {it_full}");
    assert!(f(&early["exploitability_pct"]) <= f(&st["floor_pct"]) && f(&early["exploitability_pct"]) > 0.02);
    assert!(f(&st["movement_pp"]) <= f(&st["band_pp"]) && f(&st["band_pp"]) == 2.0);
    assert!(early.get("settle_warning").is_none());
    // With a study mode (as the app sends it) the answer's accuracy says it too.
    let (m, _) = solve(toy(json!({"accuracy": 0.02, "max_iterations": 3000, "settle": "early", "mode": "default"})));
    assert_eq!(m["accuracy"]["stopped_by"], "settled", "{}", m["accuracy"]);
    assert!(m["accuracy"]["text"].as_str().unwrap().ends_with("(settled before the target 0.02 % for each player)"), "{}", m["accuracy"]);
    assert_eq!(m["run"]["iterations"], early["run"]["iterations"]);
    // The tracked decisions: the root, IP after a check and the decisions one step after them.
    let d: Vec<&str> = st["decisions"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert!(d.len() > 2 && d[..2] == ["r:0", "r:0:c"] && d[2..].iter().all(|p| p.starts_with("r:0:")), "{d:?}");
    // Up to the early stop the two runs are one solve.
    let n = early["run"]["checks"].as_array().unwrap().len();
    assert_eq!(&full["run"]["checks"].as_array().unwrap()[..n], &early["run"]["checks"].as_array().unwrap()[..]);
    // The floor: a settled solve above it goes on (a floor under anything reached: the target, as the full solve).
    let (held, _) = solve(toy(json!({"accuracy": 0.02, "max_iterations": 3000, "settle": {"early": true, "floor_pct": 0.000001}})));
    assert_eq!(held["run"]["stopped_by"], "target");
    assert_eq!(held["run"]["checks"], full["run"]["checks"]);
    assert_eq!(held["game_value"], full["game_value"]);
    assert_eq!(held["run"]["settle"]["stopped_early"], false);
    // A target at or above the floor: never early; the same solve as without the check.
    let (off, _) = solve(toy(json!({})));
    let (on, text) = solve(toy(json!({"settle": "early"})));
    assert_eq!(on["run"]["stopped_by"], "target");
    // It reached its target while the first decisions still moved: no limit stopped it, so nothing is flagged.
    assert_eq!(on["run"]["settle"]["settled"], false);
    assert!(on.get("settle_warning").is_none() && on["run"].get("settle_warning").is_none(), "{}", on["run"]);
    assert!(!text.contains("unsettled"), "{text}");
    // A limit that stops it before the target still is.
    let (cut, _) = solve(toy(json!({"accuracy": 0.0001, "max_iterations": 20, "settle": "early"})));
    assert_eq!((cut["run"]["stopped_by"].as_str(), cut["settle_warning"]["limit"].as_str()), (Some("iterations"), Some("iterations")));
    assert_eq!(on["run"]["checks"], off["run"]["checks"]);
    assert_eq!(on["game_value"], off["game_value"]);
}
