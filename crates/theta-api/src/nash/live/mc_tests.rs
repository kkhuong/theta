//! A live Monte Carlo session against the file-based way it replaces: every run of the session
//! must give what `load` with `save` gives on the working file, every view what `load` shows of
//! it, and the operations that read the hand (`"path": "live:<id>"`) what they read from the file.

use super::super::tests::serial;
use super::super::{close, create, result, status, wait, Error};
use super::{run, save, Ran};
use crate::control::{call_with, Control};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use theta_runtime::recordings::first_difference;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

fn merged(base: &Value, extra: Value) -> Value {
    let mut args = base.clone();
    for (key, value) in extra.as_object().unwrap() {
        args[key] = value.clone();
    }
    args
}

fn scratch(dir: &theta_runtime::tempdir::TempDir, name: &str) -> PathBuf {
    dir.join(name)
}

/// An operation as a job runs it (watched: its sampling goes in chunks), as `{"result", "text"}`.
fn job(operation: &str, args: &Value) -> Result<Value, String> {
    call_with(operation, args, Control::default()).map(|out| json!({"result": out.json, "text": out.text}))
}

fn random_hand(rng: &mut Random) -> Value {
    let players = rng.pick(&[2, 2, 3, 3]);
    let bb = 100;
    let stacks: Vec<u64> = (0..players).map(|_| (6 + rng.below(25)) as u64 * bb).collect();
    let mut hand = json!({"stacks": stacks, "big_blind": bb, "small_blind": bb / 2, "ante": rng.pick(&[0, 10]), "ante_type": "regular",
                          "engine": "monte_carlo", "threads": 1, "iterations": rng.pick(&[0, 3000]),
                          "rng_state": [rng.next() >> 2, rng.next() >> 2, rng.next() >> 2, rng.next() >> 2]});
    if rng.chance(50) {
        let payouts: Vec<u64> = [50, 30, 20][..(players - 1).max(1)].to_vec();
        hand["equity"] = json!({"model": "icm", "payouts": payouts});
    }
    if rng.chance(70) {
        hand["tree"] = json!({"type": "simple", "preflop_sizes": [rng.pick(&["2.2bb", "2.5bb"]), "all-in"],
                              "allowed_flats_per_raise": [rng.below(2), rng.below(2)]});
    }
    if rng.chance(30) {
        hand["postflop"] = json!({"type": "basic"});
        hand["abstraction"] = json!("classes");
    }
    if players == 2 && rng.chance(40) {
        // A postflop calculation.
        hand["postflop"] = json!({"type": "basic"});
        hand["abstraction"] = json!(rng.pick(&["balanced", "classes"]));
        hand["subtree"] = json!({"board": rng.pick(&["Ks8d3c", "7h6h2c", "AsKd5c9h"]), "start": "R250, C",
                                 "ranges": ["22+, A2s+, KTo+, QJs", "22+, A2+, K2+, Q9+, JTs"]});
        hand.as_object_mut().unwrap().remove("tree");
    }
    hand
}

/// Per decision: street and number of actions, from a result with every node.
fn decisions(result: &Value) -> Vec<(u64, usize)> {
    result["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["type"] == "decision")
        .map(|n| (n["street"].as_u64().unwrap(), n["actions"].as_array().unwrap().len()))
        .collect()
}

fn random_run(rng: &mut Random, tree: &[(u64, usize)]) -> Value {
    let ranges = ["22+, A2s+, KTo+", "TT+, AQs+", "55+, A8s+, KJs+, AJo+:0.5", "100.0%", "AA", "Kx+", "not a range"];
    let preflop: Vec<usize> = (0..tree.len()).filter(|&i| tree[i].0 == 0).collect();
    if preflop.is_empty() {
        // A postflop calculation: sampling, resets, and views on later cards.
        let mut run = json!({"iterations": rng.pick(&[0, 1500, 6000]), "threads": 1, "seed": 1 + rng.below(50)});
        if rng.chance(30) {
            run["reset"] = json!(rng.pick(&["sums", "all"]));
        }
        if rng.chance(30) {
            run["target_ci"] = json!(20.0);
            run["ci_interval"] = json!(2000);
        }
        if rng.chance(40) {
            run["runout"] = json!(rng.pick(&["2d", "Qc", "2d Qc"]));
        }
        return run;
    }
    let node = rng.pick(&preflop);
    let actions = tree[node].1;
    let state = || json!([1 + (rng_seed() % 1000), 2, 3, 4]);
    let mut run = match rng.below(12) {
        0..=2 => {
            let mut run = json!({"iterations": rng.pick(&[1000, 2500, 30000]), "threads": 1});
            if rng.chance(50) {
                run["rng_state"] = state();
            } else {
                run["seed"] = json!(1 + rng.below(50));
            }
            if rng.chance(30) {
                run["reset"] = json!(rng.pick(&["sums", "all"]));
            }
            run
        }
        3 => json!({"iterations": 60000, "threads": 1, "target_ci": rng.pick(&[2.0, 50.0]), "ci_interval": 5000}),
        4 | 5 => {
            let mut step = json!({"node": node, "action": rng.below(actions), "range": rng.pick(&ranges)});
            if rng.chance(40) {
                step["of"] = json!("range");
            }
            json!({"steps": [{"lock": step}]})
        }
        6 => json!({"steps": [{"unlock": {"node": node, "action": rng.below(actions)}}]}),
        7 => json!({"steps": [{"best_response": {"node": node, "action": rng.below(actions)}}]}),
        8 => {
            let mut wanted: Vec<Value> = vec![Value::Null; actions];
            wanted[rng.below(actions)] = json!(rng.pick(&[0.2, 0.5]));
            json!({"steps": [{"frequency_lock": {"node": node, "targets": wanted}}]})
        }
        9 => json!({"steps": [{rng.pick(&["prune", "prune_children"]): {"node": node, "action": rng.below(actions)}}]}),
        10 => json!({"solve_branch": {"node": node, "iterations": rng.pick(&[0, 2000])}, "threads": 1}),
        _ => json!({"add_branch": {"node": node, "action": rng.pick(&["F", "C", "R100000"])}}),
    };
    if rng.chance(40) {
        run["detail"] = json!(["evs", "reach", "locks"]);
    }
    if rng.chance(30) {
        run["full"] = json!(true);
    }
    run
}

fn rng_seed() -> u64 {
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(17);
    NEXT.fetch_add(7919, Ordering::Relaxed)
}

/// The result without what only a file's answer has.
fn sessions(answer: &Value) -> Value {
    let mut result = answer["result"].clone();
    result.as_object_mut().map(|m| m.remove("file_info"));
    theta_runtime::quality::Quality::take_out(&mut result);
    result
}

fn same(live: &Result<Value, String>, file: &Result<Value, String>, what: &str) {
    match (live, file) {
        (Ok(live), Ok(file)) => {
            // (What a file says of itself, a session has no file for: `file_info`, and the line that names its nodelocks.)
            // (A session remembers how far its strategies moved, a run from the file begins anew: `quality`.)
            // (Nor does an .hrcz say that its EVs are of earlier strategies: a session goes on knowing it.)
            let unsaid = file["result"].get("stale").is_none();
            let own = |v: &Value| {
                let lines = v["text"].as_str().unwrap_or("").lines();
                lines.filter(|l| !(l.starts_with("nodelocked in the file: ") || l.starts_with("quality: ") || unsaid && l.starts_with("stale: "))).collect::<Vec<_>>().join("\n").trim_end().to_string()
            };
            assert_eq!(own(live), own(file), "{what}: text");
            let (mut live, file) = (sessions(live), sessions(file));
            if let (true, Some(m)) = (unsaid, live.as_object_mut()) {
                m.remove("stale");
            }
            assert!(live == file, "{what}: the results differ at {:?}", first_difference(&live, &file, ""));
        }
        (Err(live), Err(file)) => assert_eq!(live, file, "{what}: errors"),
        _ => panic!("{what}: live {live:?}, file {file:?}"),
    }
}

fn live_run(id: &str, args: &Value) -> Result<Value, String> {
    match run(id, args, true) {
        Ok(answer) => Ok(answer.unwrap()),
        Err(Error::Rejected(message)) => Err(message),
        Err(other) => panic!("run: {other}"),
    }
}

fn live_view(id: &str, view: &Value) -> Result<Value, String> {
    match result(id, Some(view)) {
        Ok(answer) => Ok(json!({"result": answer["result"], "text": answer["text"]})),
        Err(Error::Rejected(message)) => Err(message),
        Err(other) => panic!("view: {other}"),
    }
}

/// The operations that read a saved hand, on the session's hand and on the file.
fn readers_agree(id: &str, file: &str, tree: &[(u64, usize)], rng: &mut Random, what: &str) {
    let node = rng.below(tree.len());
    let live = format!("live:{id}");
    let ops: Vec<(&str, Value)> = vec![
        ("line_stats", json!({"node": node.to_string(), "hands": 1500, "threads": 1, "rng_state": [9, 8, 7, 6]})),
        ("bunching", json!({"node": node.to_string(), "samples": 2000, "threads": 1, "rng_state": [5, 4, 3, 2]})),
        ("pio_export", json!({"node": node})),
        ("json_export", json!({"scope": "all"})),
        ("add_postflop_data", json!({"check": true})),
        ("hand_histories", json!({"hands": 3, "rng_state": [1, 2, 3, 4], "first_hand": 1000})),
    ];
    let mut ops = ops;
    if let Some(flop) = tree.iter().position(|d| d.0 == 1) {
        if tree[0].0 == 0 {
            ops.push(("subtree_from", json!({"node": flop, "board": "Ks8d3c", "postflop": {"type": "basic"}, "abstraction": "classes",
                                              "iterations": 500, "threads": 1})));
        }
    }
    for (operation, args) in ops {
        let mut on_live = job(operation, &merged(&args, json!({"path": live})));
        let mut on_file = job(operation, &merged(&args, json!({"path": file})));
        if operation == "hand_histories" {
            // The tournament's number and the time come from the clock.
            for answer in [&mut on_live, &mut on_file].into_iter().flatten() {
                *answer = serde_json::from_str(&untimed(&answer.to_string())).unwrap();
            }
        }
        same(&on_live, &on_file, &format!("{what}: {operation}"));
    }
}

/// Without the numbers of tournaments and the times of hands.
fn untimed(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("Tournament #") {
        out.push_str(&rest[..at + 12]);
        rest = rest[at + 12..].trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out.push_str(rest);
    let mut clean = String::new();
    for (i, part) in out.split(" UTC").enumerate() {
        // "- 2026/11/21 11:33:07" before each " UTC".
        clean.push_str(if i + 1 < out.split(" UTC").count() { part.rsplitn(2, " - ").last().unwrap_or(part) } else { part });
    }
    clean
}

/// 24 random hands of 8 runs each, in four tests of 6 hands (one process each under nextest, so they run side by
/// side: as one test it was the suite's longest, minutes on a busy Mac). Shard 0 starts from the seed the single test
/// used; the others from seeds of their own. Each shard is deterministic (one thread, seeded sampling).
/// (Theta's own files: an `.hrcz` cannot say that a locked action leaves a hand open, `docs/reference/hrc-differences.md`.)
fn random_runs_equal_the_working_file(shard: u64) {
    let td = theta_runtime::tempdir::TempDir::new("live-mc");
    let _guard = serial();
    // THETA_LIVE_MC_SEED tries other hands.
    let seed = theta_runtime::environment::LIVE_MC_SEED.or(0x2545_F491_4F6C_DD1D_u64);
    let mut rng = Random(if shard == 0 { seed } else { seed ^ shard.wrapping_mul(0x9E37_79B9_7F4A_7C15) });
    let (mut hands, mut runs, mut refused) = (0, 0, 0);
    while hands < 6 {
        let hand = random_hand(&mut rng);
        let work = scratch(&td, &format!("work-{hands}.theta"));
        let work = work.to_str().unwrap().to_string();
        let first = job("nash", &merged(&hand, json!({"save": work, "full": true})));
        let Ok(first) = first else { continue };
        hands += 1;
        // Half the sessions read the file, half are built from the same arguments.
        let id = if hands % 2 == 0 {
            create(&json!({"path": work, "autosave_seconds": 0})).unwrap()
        } else {
            let other = scratch(&td, &format!("built-{hands}.theta"));
            create(&merged(&hand, json!({"work": other.to_str().unwrap(), "autosave_seconds": 0}))).unwrap()
        };
        let state = wait(&id).unwrap();
        assert_eq!(state["state"], "idle", "{state}");
        let view = json!({"detail": ["evs", "reach", "locks"], "full": true});
        same(&live_view(&id, &view), &job("load", &merged(&view, json!({"path": work}))), "first view");
        let mut tree = decisions(&first["result"]);
        for index in 0..8 {
            let args = random_run(&mut rng, &tree);
            let what = format!("hand {hands}, run {index}: {args}");
            let live = live_run(&id, &args);
            let file = job("load", &merged(&args, json!({"path": work, "save": work})));
            same(&live, &file, &what);
            runs += 1;
            if file.is_err() {
                refused += 1;
            }
            let shown = live_view(&id, &view);
            same(&shown, &job("load", &merged(&view, json!({"path": work}))), &format!("{what}: view after"));
            tree = decisions(&shown.unwrap()["result"]);
            if index % 3 == 2 {
                readers_agree(&id, &work, &tree, &mut rng, &what);
            }
        }
        // Written by the session, the hand reads as the working file does.
        let copy = scratch(&td, &format!("copy-{hands}.theta"));
        let copy = copy.to_str().unwrap();
        save(&id, &json!({"path": copy})).unwrap();
        same(
            &job("load", &merged(&view, json!({"path": copy, "iterations": 2000, "threads": 1}))),
            &job("load", &merged(&view, json!({"path": work, "iterations": 2000, "threads": 1}))),
            "saved",
        );
        assert!(close(&id));
    }
    // Some runs are refused (the file way refuses them too), most are not.
    assert!(runs == 48 && refused > 0 && refused < runs / 2, "{runs} runs, {refused} refused");
}

#[test]
fn random_runs_equal_the_working_file_0() {
    random_runs_equal_the_working_file(0);
}

#[test]
fn random_runs_equal_the_working_file_1() {
    random_runs_equal_the_working_file(1);
}

#[test]
fn random_runs_equal_the_working_file_2() {
    random_runs_equal_the_working_file(2);
}

#[test]
fn random_runs_equal_the_working_file_3() {
    random_runs_equal_the_working_file(3);
}

/// A GPU device asked of the Monte Carlo engine where it cannot run (here a given `rng_state`, which repeats a CPU run, on
/// every machine; a build without the kernel and a machine without a device go the same way, theta-api tests/preflop_mc_gpu.rs
/// and theta-preflop's `mc_gpu::path_tests`): `gpu` and `both` give the CPU's hand to the bit and the answer says why,
/// `gpu_only` is refused with the same words by a session and by the file way. Preflop and river hands alike. A session
/// keeps nothing of the device: a look at its hand is the look at the file.
#[test]
fn a_gpu_device_falls_back_or_is_refused_by_the_session_and_the_file_alike() {
    let td = theta_runtime::tempdir::TempDir::new("live-mc");
    let _guard = serial();
    let preflop = json!({"stacks": [1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                         "threads": 1, "iterations": 2000, "rng_state": [3, 1, 4, 1]});
    let river = merged(&preflop, json!({"postflop": {"type": "basic"}, "abstraction": "perfect",
                                        "subtree": {"board": "As9c7h4d2s", "start": "R250, C, X, X, X, X",
                                                    "ranges": ["KsAh, QQ, 8s7s:0.5, 65s", "AdQd, 99, 77, Ts8s"]}}));
    let view = json!({"detail": ["evs"], "full": true});
    for (name, hand) in [("preflop", preflop), ("river", river)] {
        let file = |device: &str| {
            let path = scratch(&td, &format!("{name}-{device}.hrcz")).to_str().unwrap().to_string();
            let out = job("nash", &merged(&hand, json!({"device": device, "full": true, "save": path})));
            (path, out)
        };
        let (_, cpu) = file("cpu");
        let mut cpu = cpu.unwrap();
        assert_eq!(cpu["result"]["run"], json!({"device": "cpu"}));
        for device in ["gpu", "both"] {
            let (path, out) = file(device);
            let mut out = out.unwrap();
            let run = out["result"]["run"].take();
            assert_eq!(run["device"], "cpu", "{name} {device}: {run}");
            assert!(run["device_note"].as_str().is_some_and(|n| n.contains("CPU")), "{name} {device}: {run}");
            for o in [&mut out, &mut cpu] {
                o["result"].as_object_mut().unwrap().remove("run");
                o["result"].as_object_mut().unwrap().remove("save");
            }
            same(&Ok(out), &Ok(cpu.clone()), &format!("{name} {device}"));
            let id = create(&merged(&hand, json!({"device": device}))).unwrap();
            let state = wait(&id).unwrap();
            assert_eq!(state["state"], "idle", "{name} {device}: {state}");
            same(&live_view(&id, &view), &job("load", &merged(&view, json!({"path": path}))), &format!("{name} {device}: view"));
            close(&id);
        }
        let refused = file("gpu_only").1.unwrap_err();
        assert!(refused.starts_with(theta_runtime::device::DEVICE_REFUSED), "{name}: {refused}");
        let id = create(&merged(&hand, json!({"device": "gpu_only"}))).unwrap();
        let state = wait(&id).unwrap();
        assert_eq!((&state["state"], &state["error"]), (&json!("failed"), &json!(refused)), "{name}: {state}");
        close(&id);
    }
}

#[test]
fn looks_during_a_run_change_nothing() {
    let td = theta_runtime::tempdir::TempDir::new("live-mc");
    let _guard = serial();
    let hand = json!({"stacks": [2000, 1500, 900], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                      "threads": 1, "iterations": 0, "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"]},
                      "postflop": {"type": "basic"}, "abstraction": "classes"});
    let work = scratch(&td, "looks.hrcz");
    let work = work.to_str().unwrap().to_string();
    job("nash", &merged(&hand, json!({"save": work}))).unwrap();
    let id = create(&json!({"path": work, "autosave_seconds": 0})).unwrap();
    wait(&id).unwrap();
    let args = json!({"iterations": 400000, "threads": 1, "rng_state": [3, 1, 4, 1], "detail": ["evs", "locks"]});
    // Another thread looks at the hand (and writes it to another file) while it is sampled.
    let done = Arc::new(AtomicBool::new(false));
    let looker = {
        let (id, done) = (id.clone(), done.clone());
        let copy = scratch(&td, "looks-copy.hrcz");
        std::thread::spawn(move || {
            let mut looks = 0;
            while !done.load(Ordering::Relaxed) {
                let answer = result(&id, Some(&json!({"detail": ["evs", "reach", "locks"]}))).unwrap();
                if answer["state"] == "running" {
                    looks += 1;
                    if looks % 5 == 0 {
                        save(&id, &json!({"path": copy.to_str().unwrap()})).unwrap();
                    }
                }
            }
            looks
        })
    };
    let live = live_run(&id, &args);
    done.store(true, Ordering::Relaxed);
    let looks = looker.join().unwrap();
    assert!(looks > 2, "{looks} looks during the run");
    same(&live, &job("load", &merged(&args, json!({"path": work, "save": work}))), "run with looks");
    let view = json!({"detail": ["evs", "reach", "locks"], "full": true});
    same(&live_view(&id, &view), &job("load", &merged(&view, json!({"path": work}))), "view after");
    assert!(close(&id));
}

/// Who saves in the middle of rare spots that learn together gets a file of whole ones: each decision is as it was, or as the whole pass leaves it.
#[test]
fn a_save_in_the_middle_of_rare_spots_waits_for_whole_ones() {
    let td = theta_runtime::tempdir::TempDir::new("live-mc");
    let _guard = serial();
    let hand = json!({"stacks": [4550, 1000, 1250, 367, 740], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "seed": 1,
                      "equity": {"model": "icm", "payouts": [250, 250, 250]}, "threads": 1, "iterations": 20_000, "tree": {"type": "push_fold"}});
    let (work, copy) = (scratch(&td, "work.theta"), scratch(&td, "copy.theta"));
    let solved = job("nash", &merged(&hand, json!({"save": work}))).unwrap();
    let id = create(&json!({"path": work, "autosave_seconds": 0})).unwrap();
    wait(&id).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let saver = {
        let (id, done) = (id.clone(), done.clone());
        std::thread::spawn(move || {
            let mut copies = Vec::new();
            while !done.load(Ordering::Relaxed) {
                if status(&id).unwrap()["state"] == "running" {
                    save(&id, &json!({"path": copy})).unwrap();
                    copies.push(job("load", &json!({"path": copy})).unwrap()["result"].clone());
                }
            }
            copies
        })
    };
    // Who waits for a save is told that it waits.
    let watcher = {
        let (id, done) = (id.clone(), done.clone());
        std::thread::spawn(move || {
            let mut waited = false;
            while !done.load(Ordering::Relaxed) {
                waited |= status(&id).unwrap()["save_waits"] == true;
                std::thread::sleep(Duration::from_millis(1));
            }
            waited
        })
    };
    let passed = live_run(&id, &json!({"iterations": 0, "rare_spots": "all", "threads": 1, "seed": 1})).unwrap();
    done.store(true, Ordering::Relaxed);
    assert!(watcher.join().unwrap());
    assert_eq!(status(&id).unwrap()["save_waits"], false);
    let copies = saver.join().unwrap();
    let visits = |answer: &Value| -> Vec<u64> { answer["nodes"].as_array().unwrap().iter().filter_map(|n| n["visits"].as_u64()).collect() };
    let (before, after) = (visits(&solved["result"]), visits(&passed["result"]));
    let in_the_pass = copies.iter().filter(|copy| copy["rare_pass"]["left"].as_u64().is_some_and(|left| left > 0)).count();
    assert!(in_the_pass > 0, "{} copies, none from the middle of the pass", copies.len());
    for copy in &copies {
        let now = visits(copy);
        assert!(now.iter().zip(before.iter().zip(&after)).all(|(now, (before, after))| now == before || now == after));
        assert_eq!(copy["stale"].is_string(), now != before, "the players' EVs are from before");
    }
    assert!(close(&id));
}

#[test]
fn working_file_and_limits() {
    let td = theta_runtime::tempdir::TempDir::new("live-mc");
    let _guard = serial();
    let hand = json!({"stacks": [1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                      "threads": 1, "iterations": 2000});
    let work = scratch(&td, "autosave.hrcz");
    let id = create(&merged(&hand, json!({"work": work.to_str().unwrap(), "autosave_seconds": 1}))).unwrap();
    let state = wait(&id).unwrap();
    assert_eq!((&state["engine"], &state["dirty"]), (&json!("monte_carlo"), &json!(false)), "{state}");
    // Built from `nash` arguments, the hand is in its working file at once.
    let written = std::fs::read(&work).unwrap();
    live_run(&id, &json!({"iterations": 3000, "threads": 1})).unwrap();
    assert_eq!(status(&id).unwrap()["dirty"], true);
    // The autosave runs about a second after the change; poll for it (slow Windows runners took over 1.6 s).
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut state = status(&id).unwrap();
    while state["dirty"] != false && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        state = status(&id).unwrap();
    }
    assert_eq!(state["dirty"], false, "{state}");
    // By content, not by the file's time: two writes within one step of the clock have the same one.
    assert_ne!(std::fs::read(&work).unwrap(), written);
    let view = json!({"detail": ["evs"]});
    same(&live_view(&id, &view), &job("load", &merged(&view, json!({"path": work.to_str().unwrap()}))), "autosaved");

    // Changes that are not written: closed by its owner the session leaves the file alone ...
    live_run(&id, &json!({"iterations": 1000, "threads": 1})).unwrap();
    let before = std::fs::read(&work).unwrap();
    assert!(close(&id));
    // windows: nothing may happen: a slow machine only makes the check weaker
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(std::fs::read(&work).unwrap(), before);

    // ... dropped for the limits it writes them.
    let id = create(&json!({"path": work.to_str().unwrap(), "work": work.to_str().unwrap(), "autosave_seconds": 0})).unwrap();
    wait(&id).unwrap();
    live_run(&id, &json!({"iterations": 1000, "threads": 1})).unwrap();
    let shown = live_view(&id, &view).unwrap();
    let limits = super::super::limits();
    super::super::set_limits(super::super::Limits { idle: Duration::from_millis(30), ..limits });
    // Polled, not a fixed sleep: no check here depends on the machine's speed (at most 10 s).
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    // windows: past the idle limit of 30 ms, then polled
    std::thread::sleep(Duration::from_millis(50));
    while status(&id).is_some() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(status(&id).is_none());
    super::super::set_limits(limits);
    // The write happens on the expiry's own thread: wait for it (a slow CI runner, macos-15-intel, needed more than
    // the 300 ms this test slept, 2026-12-18), at most 10 s.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::fs::read(&work).unwrap() == before && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_ne!(std::fs::read(&work).unwrap(), before);
    assert_eq!(job("load", &merged(&view, json!({"path": work.to_str().unwrap()}))).as_ref().map(sessions), Ok(sessions(&shown)));

    // Refusals.
    assert!(create(&json!({"path": work.to_str().unwrap(), "iterations": 5})).unwrap_err().contains("path, work and autosave_seconds"));
    let id = create(&json!({"path": work.to_str().unwrap()})).unwrap();
    wait(&id).unwrap();
    assert!(matches!(run(&id, &json!({"path": "x"}), false), Err(Error::Rejected(_))));
    assert!(matches!(run(&id, &json!({"save": "x"}), false), Err(Error::Rejected(_))));
    assert!(matches!(result(&id, Some(&json!({"iterations": 5}))), Err(Error::Rejected(_))));
    assert!(matches!(save(&id, &json!({})), Err(Error::Rejected(_))), "no working file");
    assert!(matches!(super::super::apply(&id, &json!([])), Err(Error::Rejected(_))));
    // A reader holds the hand: no runs meanwhile.
    let held = super::live_hand(&format!("live:{id}")).unwrap().unwrap();
    let reading = held.read().unwrap();
    assert_eq!(status(&id).unwrap()["readers"], 1);
    assert!(matches!(run(&id, &json!({"iterations": 5}), false), Err(Error::Rejected(_))));
    drop(reading);
    assert_eq!(status(&id).unwrap()["readers"], 0);
    assert!(run(&id, &json!({"iterations": 5, "threads": 1}), true).is_ok());
    assert!(close(&id));
}

/// A run that samples and then fails (here: a branch on a decision the tree does not have) leaves
/// nothing behind: the hand shows what it showed before, is not counted as changed, and its
/// working file is the same, also when the file was written during the run.
#[test]
fn a_failed_run_leaves_the_hand_as_it_was() {
    let td = theta_runtime::tempdir::TempDir::new("live-mc");
    let _guard = serial();
    let hand = json!({"stacks": [1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                      "threads": 1, "iterations": 2000});
    let work = scratch(&td, "failed-run.hrcz");
    let id = create(&merged(&hand, json!({"work": work.to_str().unwrap(), "autosave_seconds": 0}))).unwrap();
    wait(&id).unwrap();
    let view = json!({"detail": ["evs"]});
    let before = live_view(&id, &view).unwrap();
    let file_before = std::fs::read(&work).unwrap();
    let failed = live_run(&id, &json!({"iterations": 5000, "threads": 1, "solve_branch": {"node": "[R99999]", "iterations": 100}}));
    assert!(failed.is_err(), "{failed:?}");
    assert_eq!(live_view(&id, &view).unwrap(), before, "the hand after the failed run");
    assert_eq!(status(&id).unwrap()["dirty"], false);
    assert_eq!(std::fs::read(&work).unwrap(), file_before, "the working file");
    // A plain run afterwards works as before.
    live_run(&id, &json!({"iterations": 1000, "threads": 1})).unwrap();
    assert_eq!(status(&id).unwrap()["dirty"], true);
    assert!(close(&id));
}

/// A session's hand is the file `nash` writes for it. Where that file cannot be written and another hand lies at the path (the app uses
/// one working file again and again), the session ends with the reason; it never opens the other hand. Solved in the call or only built.
#[test]
fn a_session_never_opens_an_older_hand() {
    use theta_runtime::files::full;
    let _serial = serial();
    let dir = theta_runtime::tempdir::TempDir::new("live-old-hand");
    let work = scratch(&dir, "work.hrcz");
    let hand = |stack: u64, iterations: u64| json!({"stacks": [stack, stack], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": iterations});
    crate::call("nash", &merged(&hand(300, 0), json!({"save": work.to_string_lossy()}))).unwrap();
    let old = std::fs::read(&work).unwrap();
    for iterations in [0, 500] {
        full::set(&work, true);
        let id = create(&merged(&hand(1000, iterations), json!({"work": work.to_string_lossy(), "autosave_seconds": 0}))).unwrap();
        let ended = wait(&id).unwrap();
        full::set(&work, false);
        assert_eq!(ended["state"], "failed", "{iterations} deals: {ended}");
        assert!(ended["error"].to_string().contains("No space"), "{ended}");
        assert!(close(&id));
        assert_eq!(std::fs::read(&work).unwrap(), old, "the older hand is as it was");
    }
}

/// A hand's id is the solve's from its first save on: `save` and `save_viewer` of one call, and a session saved again and after more deals, whose hand
/// was never opened from a `.theta`, are files of one solve; another solve of the same hand has another.
#[test]
fn a_hand_saved_again_keeps_its_id() {
    let _serial = serial();
    let dir = theta_runtime::tempdir::TempDir::new("live-one-id");
    let at = |n: &str| scratch(&dir, n).to_string_lossy().into_owned();
    let id_of = |n: &str| {
        let id = theta_save::native::Index::read(&mut std::fs::File::open(at(n)).unwrap()).unwrap().meta["id"].clone();
        assert!(id.as_str().is_some_and(|x| x.len() == 32), "{n}: {id}");
        id
    };
    let hand = json!({"stacks": [1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 500});
    crate::call("nash", &merged(&hand, json!({"save": at("whole.theta"), "save_viewer": at("small.theta")}))).unwrap();
    assert_eq!(id_of("whole.theta"), id_of("small.theta"));
    // (An `.hrcz` keeps no id.)
    let id = create(&merged(&hand, json!({"work": at("work.hrcz"), "autosave_seconds": 0}))).unwrap();
    wait(&id).unwrap();
    save(&id, &json!({"path": at("first.theta")})).unwrap();
    save(&id, &json!({"path": at("again.theta")})).unwrap();
    live_run(&id, &json!({"iterations": 500, "threads": 1})).unwrap();
    save(&id, &json!({"path": at("on.theta")})).unwrap();
    assert!(close(&id));
    assert_eq!([id_of("again.theta"), id_of("on.theta")], [id_of("first.theta"), id_of("first.theta")]);
    assert_ne!(id_of("first.theta"), id_of("whole.theta"));
}

/// The status after a run (`last`) says what the run's answer says: the indicator, the warnings, what was ignored of a range, a stop.
#[test]
fn the_status_says_how_a_run_went() {
    let _guard = serial();
    let hand = json!({"stacks": [1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 1000, "seed": 3});
    let id = create(&hand).unwrap();
    wait(&id);
    let args = json!({"iterations": 3000, "threads": 1, "target_ci": 1e9, "ci_interval": 1000, "steps": [{"lock": {"node": "[]", "action": 1, "range": "AA, AA"}}]});
    let answer = run(&id, &args, true).unwrap().unwrap();
    let last = status(&id).unwrap()["last"].take();
    assert!(answer["result"]["ci"].is_number() && answer["result"]["range_warnings"][0]["warning"].is_string(), "{}", answer["result"]);
    for name in ["ci", "range_warnings"] {
        assert_eq!(last[name], answer["result"][name], "{name}");
    }
    assert_eq!((&last["error"], &last["cancelled"], &last["warnings"]), (&Value::Null, &json!(false), &json!([])));
    assert!(close(&id));
    // What this hand has nothing of.
    let ran = Ran::deserialize(&json!({"cancelled": true, "ci": null, "warnings": ["w"], "ev": [1]})).unwrap();
    assert!(ran.cancelled && ran.ci.is_none() && ran.warnings == [json!("w")] && ran.range_warnings.is_empty());
}
