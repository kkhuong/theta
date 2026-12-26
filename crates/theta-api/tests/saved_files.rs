//! Files other days' thetas wrote (`data/saves/<day>`, made by `make.mjs` there) open for ever and give what the program that wrote them read; and
//! the 3-way and 4-way saves of today go through a round trip in every storage. The heads-up ones do in theta-study's `round_trip_tests`, with the
//! devices; a preflop hand's in `native_saves.rs`, `golden_formats.rs` and `mc_load_seed.rs`. docs/reference/saves.md lists what belongs where.

use serde_json::{json, Value};
use std::path::Path;

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

/// The first place two answers differ: numbers by more than a rounding.
fn differ(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64()?, y.as_f64()?);
            ((x - y).abs() > 1e-6 * (1.0 + x.abs().max(y.abs()))).then(|| format!("{at}: {x} then, {y} now"))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (x, y))| differ(x, y, &format!("{at}[{i}]"))),
        // A field an answer has gained since is no difference.
        (Value::Object(x), Value::Object(y)) => x.iter().find_map(|(k, v)| differ(v, &y[k], &format!("{at}.{k}"))),
        _ => (a != b).then(|| format!("{at}: {a} then, {b} now")),
    }
}

#[test]
fn files_of_earlier_days_open_and_say_the_same() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/saves");
    let (mut wrong, mut files) = (vec![], 0);
    for day in std::fs::read_dir(root).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        for about in std::fs::read_dir(&day).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
            let name = about.display().to_string();
            let about: Value = serde_json::from_slice(&std::fs::read(&about).unwrap()).unwrap();
            // (`x.cfr.theta.json`: a .cfr's settings.)
            let Some(op) = about["op"].as_str() else { continue };
            files += 1;
            let mut args = about["args"].clone();
            for k in ["file", "path"] {
                if let Some(f) = args[k].as_str().map(|f| day.join(f)) {
                    args[k] = json!(f.to_string_lossy());
                }
            }
            match call(op, &args) {
                Ok(now) => wrong.extend(differ(&about["answer"], &now, "").map(|d| format!("{name}{d}"))),
                Err(e) => wrong.push(format!("{name}: {e}")),
            }
        }
    }
    assert!(files >= 35, "{files} files");
    assert!(wrong.is_empty(), "{} of {files}:\n{}", wrong.len(), wrong.join("\n"));
}

/// The rake a 3-way file names is the one that was paid, wherever the call gave it.
#[test]
fn a_three_way_file_names_its_rake() {
    let d = theta_runtime::tempdir::TempDir::new("multiway-rake");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    let seats: Vec<Value> = [("A", "KK,QQ"), ("B", "AA,KJ"), ("C", "TT,22")].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect();
    for (more, want) in [
        (json!({}), json!("none")),
        (json!({"rake": {"fraction": 0.05, "cap": 3}}), json!({"fraction": 0.05, "cap": 3.0})),
        (json!({"rake": {"fraction": 0.05}}), json!({"fraction": 0.05, "cap": null})),
        (json!({"equity": {"model": "chip_ev", "rake": {"fraction": 0.04, "cap": 2}}, "max_memory_mb": 900}), json!({"fraction": 0.04, "cap": 2.0})),
    ] {
        let mut a = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": 5, "threads": 1, "players": seats, "save": file});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call("postflop_solve_multiway", &a).unwrap();
        let index = theta_postflop::multiway::save::Index::read_file(&file).unwrap();
        assert_eq!(index.meta["game"]["rake"], want);
        assert!(index.settings().get("max_memory_mb").is_none());
    }
}

/// Saved after 20 iterations, opened, 20 more: the 40 iterations of a solve that was never closed, to the bit, in the storage of the file.
#[test]
fn three_and_four_players_round_trip_in_every_storage() {
    let d = theta_runtime::tempdir::TempDir::new("multiway-round-trip");
    for players in [3, 4] {
        for (board, turn) in [("Kc Qd 7h 4s 2c", false), ("Ks 8d 4c 7h", true)] {
            if turn && players == 4 {
                continue; // (4-way showdowns by brute force: a turn takes minutes.)
            }
            for storage in ["f32", "16bit", "low_memory"] {
                let seats = [("A", "KK,QQ,AK"), ("B", "AA,KJ,98s"), ("C", "TT,22,87s"), ("D", "77,A5s")];
                let args = |iterations: u32| {
                    let mut a = json!({"board": board, "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": iterations, "device": "cpu", "threads": 1, "hand_evs": true,
                        "players": seats[..players].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect::<Vec<_>>()});
                    a[if storage == "low_memory" { "low_memory" } else { "compress" }] = json!(storage != "f32");
                    a
                };
                let what = format!("{players} players, {board}, {storage}");
                let file = d.join("spot.theta").to_string_lossy().into_owned();
                let mut first = args(20);
                first["save"] = json!(file);
                call("postflop_solve_multiway", &first).unwrap();
                let compressed = || theta_postflop::multiway::save::Index::read_file(&file).unwrap().meta["compressed"].clone();
                let before = compressed();
                let settings = theta_postflop::multiway::save::Index::read_file(&file).unwrap().settings().clone();
                let meta = theta_postflop::multiway::save::Index::read_file(&file).unwrap().meta;
                for k in ["players", "board", "pot", "stacks", "bets", "bets_and_raises_per_street", "chip_unit", "caps", "rake", "payoffs", "bunching", "algorithm", "answer"] {
                    assert!(!meta["game"][k].is_null(), "{what}: {k} is not named");
                }
                assert!(meta["storage"].is_string() && meta["sums"] == (storage != "low_memory"), "{what}");
                assert!(settings.get("threads").is_none() && settings.get("save").is_none(), "{what}: {settings}");
                let on = call("postflop_load_multiway", &json!({"file": file, "device": "cpu", "threads": 1, "iterations": 20, "hand_evs": true, "save": file})).unwrap_or_else(|e| panic!("{what}: {e}"));
                let whole = call("postflop_solve_multiway", &args(40)).unwrap();
                assert_eq!((&on["players"], &on["iterations"]), (&whole["players"], &whole["iterations"]), "{what}");
                assert_eq!(before, compressed(), "{what}");
            }
        }
    }
}

/// Nodelocks for the whole solve, and lifted before, at and after the save: opened they are as the file has them, and solved on the lift still comes. On a GPU too
/// where one takes 3-way solves (its kernels on software Vulkan: theta-postflop `check_lock_saves`).
#[test]
fn nodelocks_of_three_and_four_players_round_trip() {
    let d = theta_runtime::tempdir::TempDir::new("multiway-locks");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    for (players, device, storage) in [(3, "cpu", "f32"), (3, "cpu", "16bit"), (3, "cpu", "low_memory"), (3, "gpu", "f32"), (3, "gpu", "16bit"), (4, "cpu", "f32")] {
        for until in [None, Some(10), Some(20), Some(30)] {
            let what = format!("{players} players, {storage}, {device}, lifted at {until:?}");
            let seats = [("A", "KK,QQ,AK"), ("B", "AA,KJ,98s"), ("C", "TT,22,87s"), ("D", "77,A5s")];
            let args = |iterations: u32| {
                let mut lock = json!({"player": "A", "line": "", "strategy": {"x": "KK,AK:0.5", "b15": "AK:0.5"}});
                if let Some(u) = until {
                    lock["until_iteration"] = json!(u);
                }
                let mut a = json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50]}, "cap": 1, "iterations": iterations, "check_every": 1000, "threads": 1, "hand_evs": true, "device": device,
                    "locks": [lock], "players": seats[..players].iter().map(|(n, r)| json!({"name": n, "stack": 60, "range": r})).collect::<Vec<_>>()});
                a[if storage == "low_memory" { "low_memory" } else { "compress" }] = json!(storage != "f32");
                a
            };
            let mut first = args(20);
            first["save"] = json!(file);
            let solved = call("postflop_solve_multiway", &first).unwrap_or_else(|e| panic!("{what}: {e}"));
            let load = |more: u32| call("postflop_load_multiway", &json!({"file": file, "device": device, "threads": 1, "iterations": more, "check_every": 1000, "hand_evs": true})).unwrap_or_else(|e| panic!("{what}: {e}"));
            let read = load(0);
            for k in ["players", "nodes", "iterations"] {
                assert_eq!(solved[k], read[k], "{what}: {k}");
            }
            let on = load(20);
            // (KK never bets while the nodelock is on.)
            let kings = |o: &Value| o["nodes"][0]["classes"]["KK"]["strategy"][0].clone();
            assert!(until.is_some() || (kings(&on) == 1.0 && kings(&read) == 1.0), "{what}: {}", on["nodes"][0]);
            if solved["run"]["device"] == "cpu" {
                let whole = call("postflop_solve_multiway", &args(40)).unwrap();
                assert_eq!((&on["players"], &on["nodes"], &on["iterations"]), (&whole["players"], &whole["nodes"], &whole["iterations"]), "{what}");
            }
        }
    }
}
