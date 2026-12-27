//! 3-way nodelocks and timed unlocks through the operation on every device (results/nodelock_gpu_2026-12-25). The spot: river
//! Ks8d4c7h2s, pot 9 (no ante named), stacks 40 / 25 / 60, chip EV.

use serde_json::{json, Value};

fn spot(device: &str, iterations: u32, locks: Value) -> Value {
    json!({"board": "Ks8d4c7h2s", "pot": 9, "ante": 0, "iterations": iterations, "check_every": iterations, "threads": 2, "device": device, "compress": false, "locks": locks,
        "players": [{"name": "SB", "stack": 40, "range": "AA,KK,88,AK,KQ,KJ,QJ,JT,T9s"}, {"name": "BB", "stack": 25, "range": "KQ,KT,87s,76s,A8s,QJ,JT,44"},
            {"name": "CO", "stack": 60, "range": "AK,AQ,K9s,88,77,JT,T9s,A5s"}],
        "bets": {"bet": [50], "raise": [100], "allin": true}})
}

fn call(a: Value) -> Value {
    theta_api::call("postflop_solve_multiway", &a).unwrap().json
}

fn numbers(r: &Value) -> Vec<f64> {
    r["players"].as_array().unwrap().iter().flat_map(|p| [p["ev"].as_f64().unwrap(), p["best_response_gain"].as_f64().unwrap()]).collect()
}

/// `gpu` holds the locks on the device or says why the CPU solved, never neither; `auto` keeps a locked game this small on the CPU and says
/// so where a GPU could take it: by its race, by the same tree's without locks, or by the default.
#[test]
fn nodelocks_are_held_on_every_device() {
    // SB checks AA, KK always and the rest half the time; BB's pairs of eights never call a check's follow-up bet: a
    // whole decision and part of a range, the second lifted on the way in the last case.
    let sb = json!({"player": "SB", "line": "", "strategy": {"x": "AA,KK,88:0.5,AK:0.5,KQ:0.5,KJ:0.5,QJ:0.5,JT:0.5,T9s:0.5", "b4": "88:0.5,AK:0.5,KQ:0.5,KJ:0.5,QJ:0.5,JT:0.5,T9s:0.5"}});
    let first = call(spot("cpu", 1, json!([])));
    let bet = first["nodes"][0]["actions"].as_array().unwrap().iter().map(|a| a["action"].as_str().or(a.as_str()).unwrap().to_string()).find(|t| t.starts_with('b')).unwrap();
    let mut sb = sb;
    let row = sb["strategy"]["b4"].take();
    sb["strategy"].as_object_mut().unwrap().remove("b4");
    sb["strategy"][&bet] = row;
    let mut lifted = sb.clone();
    lifted["until_iteration"] = json!(4);
    for (what, locks) in [("locked", json!([sb])), ("lifted at 4", json!([lifted]))] {
        // Few iterations: before two right solves can part.
        let ask = |device: &str| call(spot(device, 8, locks.clone()));
        let (cpu, gpu, auto) = (ask("cpu"), ask("gpu"), ask("auto"));
        let free = call(spot("cpu", 8, json!([])));
        let gap = |a: &Value, b: &Value| numbers(a).iter().zip(numbers(b)).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
        assert!(gap(&cpu, &free) > 1e-3, "{what}: the lock makes no difference");
        assert!(gap(&gpu, &cpu) < 1e-4, "{what}: {:?} on the GPU, {:?} on the CPU", numbers(&gpu), numbers(&cpu));
        assert_eq!((gap(&auto, &cpu), &auto["run"]["device"]), (0.0, &json!("cpu")), "{what}");
        let note = |r: &Value| r["run"]["device_note"].as_str().unwrap_or_default().to_string();
        if gpu["run"]["device"] == "gpu" {
            assert!(note(&auto).contains("+locked is not measured on this machine"), "{what}: {}", auto["run"]);
            let plain = "solve/3/river/small/chipev/none/f32";
            for (key, device) in [(plain.to_string(), "gpu"), (format!("{plain}+locked"), "gpu"), (format!("{plain}+locked"), "cpu")] {
                let r = theta_runtime::tuning::with_override("device", json!({ key.clone(): device }), || ask("auto"));
                assert_eq!(r["run"]["device"], device, "{what}, {key}: {}", r["run"]);
                assert!(gap(&r, &cpu) < 1e-4, "{what}, {key}");
            }
        } else {
            assert!(!note(&gpu).is_empty() && !note(&gpu).contains("lock"), "{what}: {}", gpu["run"]);
            assert!(!note(&auto).contains("lock"), "{what}: {}", auto["run"]);
        }
        eprintln!("{what}: {}", gpu["run"]);
    }
}
