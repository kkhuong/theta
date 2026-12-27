//! The native save (`.theta`, kind multiway): solve, save, load from the file's own settings:
//! strategies and values identical (f32 and 16-bit storage, isomorphic turn, locks), strategy16
//! within its quantization, and a loaded game solves on.

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};
use theta_postflop::multiway::save::{file_kind, Index};
use theta_api::postflop::multiway::solve;

const R1: &str = "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s";
const R2: &str = "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s";
const R3: &str = "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo";

fn temp(dir: &TempDir, name: &str) -> String {
    dir.file(name)
}

fn river(extra: Value) -> Value {
    let mut a = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
        "players": [{"name": "A", "stack": 100, "range": R1}, {"name": "B", "stack": 80, "range": R2}, {"name": "C", "stack": 60, "range": R3}],
        "bets": {"bet": [50], "raise": [100], "allin": true}, "cap": 2,
        "iterations": 60, "check_every": 1000, "threads": 2, "lines": ["x", "x-x"], "hand_evs": true,
    });
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

/// What must not change between a solve and its reload.
fn summary(out: &Value) -> Value {
    json!({"players": out["players"], "nodes": out["nodes"], "lines": out["lines"], "iterations": out["iterations"]})
}

/// Load the file with its own settings and no more iterations.
fn reload(path: &str) -> Value {
    go_on(path, 0)
}

/// And solve on.
fn go_on(path: &str, more: u64) -> Value {
    theta_api::call_uncached("postflop_load_multiway", &json!({"file": path, "iterations": more, "threads": 2})).unwrap().json
}

fn round_trip(extra: Value, name: &str) {
    let dir = TempDir::new("multiway-save");
    let path = temp(&dir, name);
    let mut args = river(extra);
    args["save"] = json!(path);
    let solved = solve(args).unwrap();
    assert_eq!(solved["saved"]["kind"], "multiway");
    assert_eq!(file_kind(&path), Some(2));
    let loaded = reload(&path);
    assert_eq!(loaded["loaded"]["iteration"], 60);
    assert_eq!(summary(&solved), summary(&loaded), "{name}: reload differs");
}

#[test]
fn f32_river_reloads_identically() {
    round_trip(json!({"compress": false}), "f32.theta");
}

#[test]
fn packed_river_reloads_identically() {
    round_trip(json!({}), "packed.theta");
}

#[test]
fn locked_river_reloads_identically() {
    round_trip(json!({"compress": false, "locks": [{"line": "", "player": "A", "strategy": {"x": "KK,QQ,AK", "b15": "77,65s"}}]}), "locked.theta");
}

#[test]
fn isomorphic_turn_reloads_identically_and_solves_on() {
    let dir = TempDir::new("multiway-save");
    let path = temp(&dir, "turn.theta");
    let args = json!({
        "board": "Ks 8d 4c 7h", "pot": 30, "ante": 0,
        "players": [{"name": "A", "stack": 60, "range": "AA,KK,88,AK,KQ,T9s,65s"}, {"name": "B", "stack": 60, "range": "QQ,77,AK,KJ,98s,A5s"}, {"name": "C", "stack": 60, "range": "JJ,44,AQ,KT,87s"}],
        "bets": {"bet": [75], "raise": [], "allin": false}, "cap": 1,
        "iterations": 20, "check_every": 1000, "threads": 2, "lines": ["x-x-x-/2c"], "save": path,
    });
    let solved = solve(args.clone()).unwrap();
    let index = Index::read_file(&path).unwrap();
    assert_eq!(index.meta["isomorphic"], true);
    let loaded = reload(&path);
    assert_eq!(summary(&solved), summary(&loaded));
    // Solving on from the file is solving on from memory: 20 + 10 iterations either way.
    let mut more = args.clone();
    more["iterations"] = json!(30);
    more.as_object_mut().unwrap().remove("save");
    let straight = solve(more).unwrap();
    assert_eq!(summary(&straight), summary(&go_on(&path, 10)));
}

#[test]
fn strategy16_is_close() {
    let dir = TempDir::new("multiway-save");
    let path = temp(&dir, "s16.theta");
    let mut args = river(json!({"compress": false, "save_precision": "strategy16"}));
    args["save"] = json!(path);
    let solved = solve(args).unwrap();
    let full = std::fs::metadata(&path).unwrap().len();
    let loaded = reload(&path);
    for (a, b) in solved["nodes"][0]["frequencies"].as_array().into_iter().flatten().zip(loaded["nodes"][0]["frequencies"].as_array().into_iter().flatten()) {
        assert!((a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-3, "{a} vs {b}");
    }
    for (a, b) in solved["players"].as_array().unwrap().iter().zip(loaded["players"].as_array().unwrap()) {
        assert!((a["ev"].as_f64().unwrap() - b["ev"].as_f64().unwrap()).abs() < 0.05, "{a} vs {b}");
    }
    assert!(full > 0);
}

/// A saved pot goes on as the game its file says: a call of its own cannot take its numbers for another one. (Until 2026-12-27 `postflop_solve_multiway` had
/// `load`: with other folded players, other payouts or most other algorithms than the file's it went on without a word.)
#[test]
fn a_call_cannot_take_a_files_numbers_for_another_game() {
    let dir = TempDir::new("multiway-save");
    let path = temp(&dir, "other.theta");
    let mut args = river(json!({"compress": false}));
    args["save"] = json!(path);
    solve(args).unwrap();
    for (what, value) in [
        ("lines", json!(["x"])),
        ("bunching", json!({"folded": [{"seat": "HJ", "range": "22+,A2s+"}]})),
        ("equity", json!({"model": "icm", "payouts": [50, 30, 20]})),
        ("algorithm", json!("cfr+")),
        ("bets", json!({"bet": [33, 75], "raise": [], "allin": false})),
    ] {
        let mut call = river(json!({"compress": false, "load": path}));
        call[what] = value.clone();
        assert!(theta_api::call("postflop_solve_multiway", &call).unwrap_err().contains("postflop_load_multiway"), "{what}");
        assert!(solve(call).unwrap_err().contains("postflop_load_multiway"), "{what}");
        let own = theta_api::call("postflop_load_multiway", &json!({"file": path, what: value}));
        assert_eq!(own.is_ok(), what == "lines", "{what}: {:?}", own.err());
    }
}

/// A low-memory solve (no strategy sums, the answer is the last iterate) saves and reloads: f32 and 16-bit storage
/// identically, strategy16 within its quantization. Until 2026-12-22 its records lacked the sums (f32, 16-bit: the
/// file did not load) or the save panicked (strategy16).
#[test]
fn low_memory_saves_and_reloads() {
    for compress in [false, true] {
        round_trip(json!({"compress": compress, "low_memory": true, "spike_guard": false}), &format!("low-{compress}.theta"));
        let dir = TempDir::new("multiway-save");
        let path = temp(&dir, "low16.theta");
        let mut args = river(json!({"compress": compress, "low_memory": true, "spike_guard": false, "save_precision": "strategy16"}));
        args["save"] = json!(path);
        let solved = solve(args).unwrap();
        let loaded = reload(&path);
        let freqs = |v: &Value| v["nodes"][0]["frequencies"].as_array().cloned().unwrap_or_default();
        assert!(!freqs(&solved).is_empty());
        for (a, b) in freqs(&solved).iter().zip(freqs(&loaded).iter()) {
            assert!((a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-3, "compress {compress}: {a} vs {b}");
        }
    }
}

/// Averages weighted by t^4 (`dcfr-g4`): the save keeps the algorithm in its settings, a solve goes on under it, and the
/// halves of a stopped solve give the solve that never stopped.
#[test]
fn a_save_goes_on_with_its_own_averaging_weight() {
    let dir = TempDir::new("multiway-save");
    let path = temp(&dir, "g4.theta");
    solve(river(json!({"compress": false, "algorithm": "dcfr-g4", "save": path}))).unwrap();
    let whole = solve(river(json!({"compress": false, "algorithm": "dcfr-g4", "iterations": 100, "target_exploitability": 0}))).unwrap();
    let on = theta_api::call_uncached("postflop_load_multiway", &json!({"file": path, "iterations": 40, "target_exploitability": 0, "threads": 2})).unwrap().json;
    assert_eq!((summary(&on), &on["algorithm"]), (summary(&whole), &whole["algorithm"]));
}
