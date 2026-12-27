//! The check timing of postflop_solve (theta_postflop::check_timing; results/check_timing_2026-12-22): the predicted
//! plan checks a subset of the plain spacing's checks, with the same numbers there, and stops at the same check or a
//! later one, never earlier; `check_timing: "fixed"` and a call's own `check_every` keep every check.

use serde_json::{json, Value};

fn toy(extra: Value) -> Value {
    let r = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";
    let mut a = json!({"board": "Kh7h2h5d", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r,
        "bets": {"turn": {"bet": "50,a", "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}}, "cap": 2,
        "threads": 2, "accuracy": 0.05, "max_iterations": 3000, "cache": false, "device": "cpu"});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn solve(args: Value) -> Value {
    theta_api::call("postflop_solve", &args).unwrap_or_else(|e| panic!("postflop_solve: {e}")).json
}

fn checks(r: &Value) -> Vec<(u64, f64)> {
    r["run"]["checks"].as_array().unwrap().iter().map(|c| (c["iteration"].as_u64().unwrap(), c["exploitability_pct"].as_f64().unwrap())).collect()
}

#[test]
fn predicted_checks_are_a_subset_and_never_stop_earlier() {
    for storage in ["f32", "16bit"] {
        let fixed = solve(toy(json!({"storage": storage, "check_timing": "fixed"})));
        let pred = solve(toy(json!({"storage": storage, "check_timing": "predict"})));
        let (cf, cp) = (checks(&fixed), checks(&pred));
        let (sf, sp) = (fixed["run"]["iterations"].as_u64().unwrap(), pred["run"]["iterations"].as_u64().unwrap());
        assert_eq!(fixed["run"]["converged"], true, "{storage}: the toy reaches its target");
        assert_eq!(pred["run"]["converged"], true, "{storage}");
        assert!(sp >= sf, "{storage}: predict stopped at {sp}, before the plain spacing's {sf}");
        assert!(cp.len() < cf.len(), "{storage}: {} checks vs {}", cp.len(), cf.len());
        // Every predicted check is one of the plain spacing's (up to its stop), with the same exploitability.
        for &(it, pct) in cp.iter().filter(|c| c.0 <= sf) {
            let same = cf.iter().find(|c| c.0 == it).unwrap_or_else(|| panic!("{storage}: check at {it} is not on the grid {cf:?}"));
            assert_eq!(same.1, pct, "{storage}: check at {it}");
        }
        // Only the last check meets the target; at the same stop the answers are the same.
        assert!(cp[..cp.len() - 1].iter().all(|c| c.1 > 0.05) && cp.last().unwrap().1 <= 0.05);
        if sp == sf {
            assert_eq!(pred["game_value"], fixed["game_value"], "{storage}");
        }
        // The answer's exploitability is the last check's.
        assert_eq!(pred["exploitability_pct"].as_f64(), Some(cp.last().unwrap().1));
    }
}

#[test]
fn fixed_and_own_spacing_check_every_chunk() {
    let plain: Vec<u64> = std::iter::successors(Some(0u64), |&d| Some(d + (d / 4).clamp(10, 50))).skip(1).take(6).collect();
    let fixed = solve(toy(json!({"check_timing": "fixed", "max_iterations": 60, "accuracy": 0.0})));
    assert_eq!(checks(&fixed).iter().map(|c| c.0).collect::<Vec<_>>(), plain[..plain.iter().position(|&x| x >= 60).unwrap() + 1].iter().map(|&x| x.min(60)).collect::<Vec<_>>());
    let own = solve(toy(json!({"check_every": 15, "max_iterations": 60, "accuracy": 0.0})));
    assert_eq!(checks(&own).iter().map(|c| c.0).collect::<Vec<_>>(), vec![15, 30, 45, 60]);
    // The limit is always a check.
    let pred = solve(toy(json!({"max_iterations": 300, "accuracy": 0.0001})));
    assert_eq!(checks(&pred).last().unwrap().0, 300);
    assert!(theta_api::call("postflop_solve", &toy(json!({"check_timing": "sometimes"}))).is_err());
}

/// Metal: the GPU's rows reach the game only at checks; the plan's checks agree with the plain spacing's there.
#[test]
fn on_the_gpu_too() {
    let fixed = solve(toy(json!({"device": "gpu", "check_timing": "fixed"})));
    if fixed["run"]["device"] != "gpu" {
        eprintln!("no GPU solve here ({}): skipped", fixed["run"]["device_note"]);
        return;
    }
    let pred = solve(toy(json!({"device": "gpu", "check_timing": "predict"})));
    assert_eq!(pred["run"]["device"], "gpu");
    let (cf, cp) = (checks(&fixed), checks(&pred));
    let sf = fixed["run"]["iterations"].as_u64().unwrap();
    assert!(pred["run"]["iterations"].as_u64().unwrap() >= sf && cp.len() < cf.len(), "{cf:?} {cp:?}");
    for &(it, pct) in cp.iter().filter(|c| c.0 <= sf) {
        let same = cf.iter().find(|c| c.0 == it).unwrap_or_else(|| panic!("check at {it} is not on the grid"));
        assert!((same.1 - pct).abs() <= 1e-9 * same.1.max(1.0), "check at {it}: {} vs {pct}", same.1);
    }
}
