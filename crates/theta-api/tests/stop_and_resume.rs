//! Solves stopped after 0, 1 or 2 iterations, saved, loaded and gone on with: finite values, the iterations they say, and
//! after 20 in all the answer of the solve that never stopped. 2-way in every storage, 3-way in f32 and 16-bit.
//! No ante: the pot is dead money at the root; chip EV.

use serde_json::{json, Value};
use theta_api::postflop::multiway::solve;
use theta_postflop::multiway::save::Index;
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// The values of an answer (a number that is not finite would be null: none is).
fn values(v: &Value, what: &str) -> Value {
    let r = if v["game_value"].is_null() { &v["results"] } else { v };
    let out = json!([r["game_value"]["oop"], r["game_value"]["ip"], r["exploitability"], r["gain"]["oop"], r["gain"]["ip"]]);
    assert!(out.as_array().unwrap().iter().all(Value::is_number), "{what}: {out}");
    out
}

#[test]
fn two_way_solves_stop_and_go_on() {
    let dir = TempDir::new("stop-and-resume");
    for storage in ["f32", "16bit", "compact", "compact_avg", "low"] {
        let spot = |n: u64, handle: &str| {
            let mut a = json!({"board": "Ks7s2h5h", "pot": 100, "stack": 200, "oop_range": "AA,KQ,76s,55", "ip_range": "QQ,AK,JTs,98s",
                "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}}, "accuracy": 0, "threads": 2, "device": "cpu",
                "max_iterations": n, "handle": handle});
            if storage == "low" { a["low_memory"] = json!(true) } else { a["storage"] = json!(storage) }
            a
        };
        let _ = theta_api::call("postflop_close", &json!({"handle": "straight"}));
        let straight = call("postflop_solve", spot(20, "straight"));
        for n in [0u64, 1, 2] {
            // A handle still open would give its solve as a head start.
            for h in ["first", "again"] {
                let _ = theta_api::call("postflop_close", &json!({"handle": h}));
            }
            let first = call("postflop_solve", spot(n, "first"));
            assert_eq!(first["run"]["iterations"], n, "{storage}");
            let stopped = values(&first, storage);
            let path = dir.file(&format!("{storage}{n}.theta"));
            call("postflop_save", json!({"handle": "first", "save": path}));
            let loaded = call("postflop_load", json!({"file": path, "handle": "again"}));
            assert_eq!(values(&loaded, storage), stopped, "{storage} loaded after {n}");
            for h in ["first", "again"] {
                let on = call("postflop_resolve", json!({"handle": h, "accuracy": 0, "max_iterations": 20 - n}));
                assert_eq!(on["results"]["iterations"], 20, "{storage}, {n} iterations first, {h}: {}", on["run"]);
                assert_eq!(values(&on, storage), values(&straight, storage), "{storage}, {n} iterations first, {h}");
            }
        }
    }
}

#[test]
fn three_way_solves_stop_and_go_on() {
    let dir = TempDir::new("stop-and-resume-3");
    for compress in [false, true] {
        let spot = |n: u64| {
            json!({"board": "Kc Qd 7h 4s", "pot": 30, "compress": compress, "threads": 2, "iterations": n, "check_every": 1000, "target_exploitability": 0,
                "players": [{"name": "A", "stack": 100, "range": "KK,AQ,65s"}, {"name": "B", "stack": 80, "range": "AA,KJ,98s"}, {"name": "C", "stack": 60, "range": "TT,QJ,A4s"}],
                "bets": {"bet": [50], "allin": true}, "cap": 1})
        };
        let straight = solve(spot(20)).unwrap();
        for n in [0u64, 1, 2] {
            let path = dir.file(&format!("{compress}{n}.theta"));
            let mut a = spot(n);
            a["save"] = json!(path);
            let first = solve(a).unwrap();
            assert_eq!(first["iterations"], n, "16-bit {compress}");
            for p in first["players"].as_array().unwrap() {
                assert!(p["ev"].is_number() && p["best_response_gain"].is_number(), "16-bit {compress} after {n}: {p}");
            }
            let mut a = Index::read_file(&path).unwrap().settings().clone();
            a["load"] = json!(path);
            a["iterations"] = json!(20);
            let on = solve(a).unwrap();
            assert_eq!(on["iterations"], 20);
            assert_eq!(on["players"], straight["players"], "16-bit {compress}, {n} iterations first");
        }
    }
}
