//! FGS depths 0 to 20, as HRC's depth rules give them: 0 values the end states by ICM, deep
//! depths take long and can be stopped (the next hands are valued on other threads, which the
//! cancel reaches too).

use theta_api::control::{call_with, Control};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

// Nothing here is skipped: the three-way table FGS needs is built into the program (`3wh.tdat`), and looking for HRC's
// file `3wh.dat` skipped every test in each checkout without a copy of it.

fn nash(stacks: &[i64], equity: Value) -> Result<Value, String> {
    // Few iterations: the depth is in the values of the hand's ends, before the first one.
    let args = json!({"stacks": stacks, "big_blind": 100, "small_blind": 5, "ante": 00, "ante": 0, "iterations": 3, "equity": equity});
    theta_api::call("nash", &args).map(|o| o.json)
}

#[test]
fn depths_from_0_to_20() {
    let stacks = [1500, 1200, 490];
    let payouts = json!([50, 30, 20]);
    // Depth 0: nothing is simulated, the end states are valued by ICM.
    let fgs0 = nash(&stacks, json!({"model": "fgs", "payouts": payouts, "depth": 0})).unwrap();
    let icm = nash(&stacks, json!({"model": "icm", "payouts": payouts})).unwrap();
    assert_eq!(fgs0["ev"], icm["ev"]);
    assert_eq!(fgs0["start_equity"], icm["start_equity"]);
    // Beyond HRC's old wizard limit of 6, and the depth rules' maximum.
    for depth in [7, 20] {
        let deep = nash(&[1500, 1200], json!({"model": "fgs", "payouts": payouts, "depth": depth})).unwrap();
        assert!(deep["ev"].as_array().unwrap().iter().all(|v| v.as_f64().unwrap() > 0.0), "{deep}");
    }
    let refused = nash(&stacks, json!({"model": "fgs", "payouts": payouts, "depth": 21})).unwrap_err();
    assert!(refused.contains("between 0 and 20"), "{refused}");
    // Depth rules may give 0 too.
    let ruled = nash(&stacks, json!({"model": "fgs", "payouts": payouts, "depth_rules": "2,10,0"})).unwrap();
    assert_eq!(ruled["ev"], icm["ev"]);
}

/// Without a depth, FGS looks ahead as HRC's rules say for the players at the table: 2 to 4 players 3 hands, 5 to 7
/// players 2, more players 1. A depth or rules of your own replace that.
#[test]
fn the_depth_is_automatic_unless_given() {
    let all = [1500, 1200, 490, 900, 1100, 700, 1300, 800];
    // The solve's EVs (bubble factors would not do: under FGS they are plain ICM's, whatever the depth).
    let ev = |players: usize, depth: Value| {
        let mut equity = json!({"model": "fgs", "payouts": [50, 30, 20]});
        for (k, v) in depth.as_object().unwrap() {
            equity[k] = v.clone();
        }
        nash(&all[..players], equity).unwrap()["ev"].clone()
    };
    for (players, auto) in [(3, 3), (4, 3), (5, 2), (8, 1)] {
        let given = ev(players, json!({"depth": auto}));
        assert_eq!(ev(players, json!({})), given, "{players} players");
        assert_eq!(ev(players, json!({"depth_rules": "auto"})), given, "{players} players");
        assert_ne!(ev(players, json!({"depth": auto - 1})), given, "{players} players: the depth makes no difference");
    }
    // Every table size, by the number a hand's settings (HRC's) name.
    let named: Vec<u64> = (2..=10)
        .map(|players| {
            let hand = json!({"stacks": vec![1000; players], "big_blind": 100, "small_blind": 5, "ante": 00, "ante": 0, "equity": {"model": "fgs", "payouts": [50, 30, 20]}});
            call("hand_config", json!({"nash": hand}))["settings"]["eqmodel"]["depth"].as_u64().unwrap()
        })
        .collect();
    assert_eq!(named, [3, 3, 3, 2, 2, 2, 1, 1, 1]);
    // Rules of your own.
    assert_eq!(ev(4, json!({"depth_rules": "2,10,2"})), ev(4, json!({"depth": 2})));
}

/// A deep simulation with many players runs for minutes; a cancel ends it within moments,
/// also while the next hands are being valued on other threads.
#[test]
fn a_deep_simulation_can_be_stopped() {
    let control = Control::default();
    let cancel = control.cancel.clone();
    let args = json!({
        "stacks": [1500, 1200, 490, 2000, 800, 1000, 1700], "big_blind": 100, "small_blind": 5, "ante": 00, "ante": 0, "iterations": 30,
        "equity": {"model": "fgs", "payouts": [40, 25, 15, 10], "depth": 20, "depth_3way": 20},
    });
    let job = std::thread::spawn(move || call_with("nash", &args, control).map(|o| o.json));
    // windows: a slow machine is only earlier in a simulation of minutes; the stop works at any point
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!job.is_finished(), "the simulation was expected to take longer");
    let asked = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    let out = job.join().unwrap();
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(60), "stopping took {took:?}");
    let error = out.unwrap_err();
    assert!(error.contains("stopped"), "{error}");
}

mod cfr_inside;

fn call(op: &str, args: Value) -> Value {
    cfr_inside::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// A file as theta wrote it before 2026-12-24: its FGS depth, 1, left out of the arguments it keeps, and with `rules`
/// a `depth_rules`, which postflop solves did not follow then. (`.theta`: the compressed directory at the end.)
fn made_old(path: &str, rules: bool) {
    let edit = |settings: &mut Value| {
        let args = if settings["spot"].is_object() { &mut settings["spot"] } else { settings };
        let equity = args["equity"].as_object_mut().unwrap();
        assert_eq!(equity.remove("depth"), Some(json!(1)));
        if rules {
            equity.insert("depth_rules".into(), json!("auto"));
        }
    };
    if path.ends_with(".cfr") {
        let sidecar = format!("{path}.theta.json");
        let mut settings: Value = serde_json::from_slice(&std::fs::read(&sidecar).unwrap()).unwrap();
        edit(&mut settings);
        return std::fs::write(sidecar, settings.to_string()).unwrap();
    }
    let mut bytes = std::fs::read(path).unwrap();
    let at = u64::from_le_bytes(bytes[16..24].try_into().unwrap()) as usize;
    let dir = zstd::stream::decode_all(&bytes[at..]).unwrap();
    let end = 4 + u32::from_le_bytes(dir[..4].try_into().unwrap()) as usize;
    let mut meta: Value = serde_json::from_slice(&dir[4..end]).unwrap();
    edit(&mut meta["settings"]);
    let meta = serde_json::to_vec(&meta).unwrap();
    let dir = [&(meta.len() as u32).to_le_bytes()[..], &meta, &dir[end..]].concat();
    let dir = zstd::bulk::compress(&dir, 3).unwrap();
    bytes.truncate(at);
    bytes.extend(&dir);
    bytes[24..32].copy_from_slice(&(dir.len() as u64).to_le_bytes());
    theta_runtime::stored::header::seal(&mut bytes);
    std::fs::write(path, bytes).unwrap();
}

/// A postflop file opens with the FGS depth it was solved with: a new one names it (whatever the default becomes), an
/// older one without a depth was solved at depth 1.
#[test]
fn postflop_files_keep_the_depth_they_were_solved_with() {
    let dir = theta_runtime::tempdir::TempDir::new("fgs-depth-files");
    let ev = |handle: &str| call("postflop_node", json!({"handle": handle, "line": ""}))["players"]["oop"]["ev"].as_f64().unwrap();
    let solve = |equity: Value| {
        call("postflop_solve", json!({
            "board": "Ks8d4c2h7s", "pot": 200, "stack": 400, "oop_range": "AA,KQs,76s", "ip_range": "KK,AKo,65s", "bets": {"river": {"bet": "50,a"}},
            "max_iterations": 30, "accuracy": 0, "handle": "fgs-solved", "equity": equity,
            "table": {"table_stacks": [900, 300, 400], "seats": [2, 0]}, "big_blind": 100, "small_blind": 50, "ante": 0,
        }));
        ev("fgs-solved")
    };
    let check = |file: &str, depth: usize, want: f64| {
        let back = call("postflop_load", json!({"file": file, "handle": "fgs-back"}));
        assert!((ev("fgs-back") - want).abs() < 1e-3, "{file}: EV {} for {want}", ev("fgs-back"));
        assert_eq!(back["spot"]["equity"]["depth"], depth, "{file}: {}", back["spot"]["equity"]);
    };
    let one = solve(json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}));
    // (A .theta file names what it was built from, whatever its call left out.)
    let file = dir.file("old.cfr");
    call("postflop_save", json!({"handle": "fgs-solved", "save": file}));
    made_old(&file, true);
    check(&file, 1, one);
    let auto = solve(json!({"model": "fgs", "payouts": [50, 30, 20]}));
    assert!((one - auto).abs() > 1e-2, "the depth makes no difference here: {one} {auto}");
    for ext in ["theta", "cfr"] {
        let file = dir.file(&format!("new.{ext}"));
        call("postflop_save", json!({"handle": "fgs-solved", "save": file}));
        check(&file, 3, auto);
    }
}

fn three_way(equity: Value) -> Value {
    json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "bets": {"bet": [50], "allin": true}, "cap": 2, "iterations": 20, "device": "cpu", "threads": 2,
        "players": [{"stack": 100, "range": "KK,AK,JTs", "seat": 0}, {"stack": 80, "range": "AA,KQ,98s", "seat": 1},
                    {"stack": 60, "range": "QQ,AQ,76s", "seat": 2}],
        "table_stacks": [100, 80, 60, 90], "big_blind": 10, "small_blind": 5, "ante": 0, "equity": equity,
    })
}

/// The same for 3-way files, opened by themselves or gone on from with `load`.
#[test]
fn three_way_files_keep_the_depth_they_were_solved_with() {
    let dir = theta_runtime::tempdir::TempDir::new("fgs-depth-3way");
    let evs = |out: &Value| out["players"].as_array().unwrap().iter().map(|p| p["ev"].as_f64().unwrap()).collect::<Vec<_>>();
    let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
    let solve = |equity: Value, file: &str| {
        let mut args = three_way(equity);
        args["save"] = json!(file);
        evs(&call("postflop_solve_multiway", args))
    };
    let (old, new) = (dir.file("old.theta"), dir.file("new.theta"));
    let one = solve(json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}), &old);
    made_old(&old, true);
    let auto = solve(json!({"model": "fgs", "payouts": [50, 30, 20]}), &new);
    assert!(!near(&one, &auto), "the depth makes no difference here: {one:?} {auto:?}");
    for (file, depth, want) in [(&old, 1, &one), (&new, 3, &auto)] {
        let back = call("postflop_load_multiway", json!({"file": file}));
        assert!(near(&evs(&back), want), "{file}: {:?} for {want:?}", evs(&back));
        assert_eq!(back["spot"]["equity"]["depth"], depth, "{file}");
        let mut on = three_way(json!({"model": "fgs", "payouts": [50, 30, 20]}));
        on["load"] = json!(file);
        let on = evs(&call("postflop_solve_multiway", on));
        assert!(near(&on, want), "{file} with load: {on:?} for {want:?}");
    }
}

/// The 3-way solver reads `equity` itself: a depth it cannot use was cut to a whole number (-1 solved ICM) and rules that
/// are no text were passed over.
#[test]
fn three_way_refuses_what_is_no_depth() {
    let solve = |k: &str, v: Value| {
        let mut equity = json!({"model": "fgs", "payouts": [50, 30, 20]});
        equity[k] = v;
        theta_api::call("postflop_solve_multiway", &three_way(equity)).map(|_| ())
    };
    for (k, v) in [("depth", json!(-1)), ("depth", json!(1.5)), ("depth", json!(21)), ("depth_rules", json!(2)), ("depth_rules", json!("a,b,c"))] {
        assert!(solve(k, v.clone()).is_err(), "{k} {v}");
    }
    assert_eq!(solve("depth", Value::Null), Ok(()));
}

/// A report file's request can be run again: at the depth the report was made with.
#[test]
fn report_files_keep_the_depth_they_were_made_with() {
    let dir = theta_runtime::tempdir::TempDir::new("fgs-depth-report");
    let file = dir.file("report.theta");
    let request = |equity: Value| json!({"spot": {"pot": 200, "stack": 400, "equity": equity, "table": {"table_stacks": [400, 300, 400], "seats": [2, 0]}}, "flops": "quick"});
    let save = |equity: Value| {
        call("postflop_report_save", json!({"path": file, "flop": {"flops": []}, "request": request(equity), "overwrite": true}));
    };
    let depth = || call("postflop_report_load", json!({"path": file}))["request"]["spot"]["equity"]["depth"].clone();
    save(json!({"model": "fgs", "payouts": [50, 30, 20]}));
    assert_eq!(depth(), 3);
    save(json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 2}));
    assert_eq!(depth(), 2);
    // A file from before, its request as it was sent: a report without a depth was made at depth 1, also with rules.
    for (equity, want) in [
        (json!({"model": "fgs", "payouts": [50, 30, 20]}), 1),
        (json!({"model": "fgs", "payouts": [50, 30, 20], "depth_rules": "auto"}), 1),
        (json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 2, "depth_rules": "auto"}), 2),
    ] {
        let old = theta_save::report::Report { title: "old".into(), request: request(equity), flop: json!({"flops": []}), remarks: Default::default(), turn: Default::default(), river: Default::default() };
        old.write_file(std::path::Path::new(&file), 0, &Value::Null).unwrap();
        assert_eq!(depth(), want);
    }
}

/// Empty seats are no players: with them this heads-up table would be one of five, and the depth 2.
#[test]
fn seats_without_chips_do_not_count() {
    let solve = |equity: Value| {
        call("postflop_solve", json!({
            "board": "Ks8d4c2h7s", "pot": 200, "stack": 400, "oop_range": "AA,KQs,76s", "ip_range": "KK,AKo,65s",
            "bets": {"river": {"bet": "50,a"}}, "max_iterations": 5, "accuracy": 0, "equity": equity,
            "table": {"stacks": [400, 900], "other_stacks": [0, 0, 0]}, "big_blind": 100, "small_blind": 50, "ante": 0,
        }))["game_value"].clone()
    };
    let depth = |d: usize| solve(json!({"model": "fgs", "payouts": [60, 40], "depth": d}));
    assert_ne!(depth(2), depth(3), "the depth makes no difference here");
    assert_eq!(solve(json!({"model": "fgs", "payouts": [60, 40]})), depth(3));
}
