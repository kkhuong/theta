//! `device: auto` on nodelocked solves (the owner 2026-12-25: they stayed on the CPU by a fixed rule although `theta tune` measures each
//! machine): the device is chosen at each solve's start, for the class the spot is in then. Its own test program: the table is
//! for the whole process. No ante (the pot is dead money at the root). Software Vulkan: THETA_GPU_FALLBACK=1.
#![cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]

use serde_json::{json, Value};
use theta_runtime::tuning::{device_test_guard, with_override};

const OPEN: &str = "solve/2/river/small/chipev/none/f32";
const LOCKED: &str = "solve/2/river/small/chipev/none/f32+locked";

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn river(device: &str) -> Value {
    let r = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";
    json!({"board": "Ks7d2c5h9s", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r, "bets": {"river": {"bet": "50,a", "raise": "a"}}, "cap": 2,
           "accuracy": 0, "max_iterations": 40, "check_every": 40, "threads": 2, "device": device, "cache": false})
}

fn no_gpu() -> bool {
    let none = !theta_study::spots::gpu_ready();
    if none {
        eprintln!("no GPU here: skipped");
    }
    none
}

fn lock(handle: &Value) -> Value {
    call("postflop_lock", json!({"handle": handle, "line": "", "strategy": {"all": [0.4, 0.3, 0.3]}, "max_iterations": 40, "accuracy": 0}))
}

/// Without numbers for a hand facing a bet: his other decisions stay free, so the spot is solved again.
fn model(handle: &Value) -> Value {
    let bettor = json!({"name": "bettor", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}});
    call("postflop_play_as_model", json!({"handle": handle, "model": bettor, "player": "ip", "max_iterations": 40, "accuracy": 0}))
}

fn device(v: &Value) -> (&str, &str) {
    (v["run"]["device"].as_str().unwrap(), v["run"]["device_note"].as_str().unwrap_or(""))
}

/// The open spot and the nodelocked one each on the device measured for it, both ways round; unlocking brings the open spot's device
/// back; a player model's nodelocks count like the user's own (they took the open spot's device before).
#[test]
fn the_device_is_chosen_again_for_a_locked_solve() {
    if no_gpu() {
        return;
    }
    let _serial = device_test_guard();
    for (open, locked) in [("cpu", "gpu"), ("gpu", "cpu")] {
        with_override("device", json!({OPEN: open, LOCKED: locked}), || {
            let solved = call("postflop_solve", river("auto"));
            let h = &solved["handle"];
            assert_eq!(device(&solved).0, open, "{}", solved["run"]);
            let l = lock(h);
            assert_eq!(device(&l).0, locked, "{}", l["run"]);
            assert!(device(&l).1.contains(LOCKED), "the note names the class: {}", l["run"]);
            // The same strategy as asked for by name on the CPU, within both exploitabilities and 0.2 % of the pot.
            let cpu = call("postflop_solve", river("cpu"));
            let c = lock(&cpu["handle"]);
            assert_eq!(device(&c), ("cpu", ""), "{}", c["run"]);
            let f = |v: &Value| v.as_f64().unwrap();
            let (a, b) = (&c["after"], &l["after"]);
            let bound = f(&a["exploitability"]) + f(&b["exploitability"]) + 0.2;
            assert!((f(&a["game_value"]["oop"]) - f(&b["game_value"]["oop"])).abs() <= bound, "{a} {b}");
            let u = call("postflop_lock", json!({"handle": h, "line": "", "unlock": true, "max_iterations": 40, "accuracy": 0}));
            assert_eq!(device(&u), device(&solved), "{}", u["run"]);
            let m = model(h);
            assert_eq!(m["run"]["exact_best_response"], false, "{}", m["run"]);
            assert_eq!(device(&m).0, locked, "a player model: {}", m["run"]);
            let off = call("postflop_play_as_model", json!({"handle": h, "off": true, "max_iterations": 40, "accuracy": 0}));
            assert_eq!(device(&off).0, open, "{}", off["run"]);
        });
    }
}

/// Only the open spot was measured: the nodelocked solve goes by it (by the CPU where the split won, which takes no locks, and where
/// nothing was measured), and the note says each time that it was not measured, why this device and what measures it.
#[test]
fn an_unmeasured_locked_solve_says_so() {
    if no_gpu() {
        return;
    }
    let _serial = device_test_guard();
    for (table, want, why) in [
        (json!({OPEN: "gpu"}), "gpu", "it was faster on the same tree without nodelocks"),
        (json!({OPEN: "cpu"}), "cpu", "it was faster on the same tree without nodelocks"),
        (json!({OPEN: {"both": 0.4}}), "cpu", "but that takes no nodelocks"),
        (json!({"solve/2/turn/small/chipev/none/f32": "gpu"}), "cpu", "no measurement of the GPU for this kind of solve"),
    ] {
        with_override("device", table, || {
            let solved = call("postflop_solve", river("auto"));
            for r in [lock(&solved["handle"]), model(&solved["handle"])] {
                let (d, note) = device(&r);
                assert_eq!(d, want, "{}", r["run"]);
                assert!(note.contains(&format!("{LOCKED} is not measured on this machine")) && note.contains(why) && note.contains("theta tune"), "{note}");
            }
        });
    }
}

/// Asked for by name the GPU runs the nodelocked solve, whatever the table says; a refusal wins over the table and gives its reason
/// (incentives: no GPU kernel has them).
#[test]
fn a_device_by_name_and_a_refusal_win_over_the_table() {
    if no_gpu() {
        return;
    }
    let _serial = device_test_guard();
    with_override("device", json!({OPEN: "cpu", LOCKED: "cpu"}), || {
        let solved = call("postflop_solve", river("gpu"));
        assert_eq!(device(&lock(&solved["handle"])).0, "gpu");
    });
    with_override("device", json!({OPEN: "cpu", LOCKED: "gpu"}), || {
        let solved = call("postflop_solve", river("auto"));
        call("postflop_incentives", json!({"handle": solved["handle"], "line": "", "incentives": [1.0, 0.0, 0.0]}));
        let l = call("postflop_lock", json!({"handle": solved["handle"], "line": "Check", "strategy": {"all": [0.4, 0.3, 0.3]}, "max_iterations": 40, "accuracy": 0}));
        let (d, note) = device(&l);
        assert_eq!(d, "cpu", "{}", l["run"]);
        assert!(note.contains("incentives"), "{note}");
    });
}

/// A spot opened from its file asks auto for the device of a solve that goes on, as a new one does, nodelocked or not, whatever solved it before;
/// and the file says nothing of the machine it was solved on: no device, no class, no measurement.
#[test]
fn a_loaded_spot_asks_auto_like_a_new_one() {
    if no_gpu() {
        return;
    }
    let _serial = device_test_guard();
    let dir = theta_runtime::tempdir::TempDir::new("loaded-auto");
    for (open, locked) in [("cpu", "gpu"), ("gpu", "cpu")] {
        // Solved and nodelocked on a machine where the devices were the other way round.
        let file = dir.file(&format!("{open}.theta"));
        with_override("device", json!({OPEN: locked, LOCKED: open}), || {
            let solved = call("postflop_solve", river("auto"));
            assert_eq!(device(&lock(&solved["handle"])).0, open);
            call("postflop_save", json!({"handle": solved["handle"], "save": file}));
        });
        let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
        for word in ["solve/2/", "+locked", "measured", "theta tune", "device", "gpu", "seconds_per_iteration", "speed_scale"] {
            assert!(!text.contains(word), "{word:?} is in the file");
        }
        with_override("device", json!({OPEN: open, LOCKED: locked}), || {
            let loaded = call("postflop_load", json!({"file": file}));
            let h = &loaded["handle"];
            let l = lock(h);
            assert_eq!(device(&l).0, locked, "{}", l["run"]);
            assert!(device(&l).1.contains(LOCKED), "{}", l["run"]);
            let u = call("postflop_lock", json!({"handle": h, "line": "", "unlock": true, "max_iterations": 40, "accuracy": 0}));
            assert_eq!(device(&u).0, open, "{}", u["run"]);
        });
    }
}
