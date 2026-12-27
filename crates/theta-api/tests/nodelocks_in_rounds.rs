//! `postflop.nodelocks_in_rounds` (default on): with it the preflop nodelocks are in force in the rounds that compute the flop
//! values, so those values change (results/nodelock_flops_2026-12-22); without it the rounds ignore the nodelocks. The
//! round files' key names the nodelocks exactly when the rounds had them.

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};
use theta_hrc::HrcSave;
use theta_runtime::tempdir::TempDir;

fn spot(postflop: Value, extra: Value) -> Value {
    let mut a = json!({
        "stacks": [20, 20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_blind_first",
        "engine": "monte_carlo", "iterations": 20000, "seed": 7, "threads": 1,
        "tree": {"type": "general"}, "equity": {"model": "chip_ev"}, "postflop": postflop, "cache": false,
    });
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn solve(args: &Value) -> Value {
    // The mode belongs to the process: one solve at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(Compat::Fixed);
    theta_api::call("nash", args).unwrap().json
}

/// The BTN (first to act, three-handed) folds only 32o: it opens nearly every hand.
fn btn_opens_wide() -> Value {
    json!([{"node": 0, "action": 0, "range": "32o"}])
}

/// Every round's flop values: per end, its path and each player's postflop share of the pot.
fn flop_values(v: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for round in v["realization"]["rounds"].as_array().expect("rounds") {
        for end in round["ends"].as_array().expect("ends") {
            out.push((end["path"].to_string(), end["postflop"].to_string()));
        }
    }
    assert!(out.iter().any(|(_, p)| p != "[]" && p != "null"), "some end has flop values: {out:?}");
    out
}

/// The answer without the report of the rounds (times, and where the values came from).
fn answer(v: &Value) -> String {
    let mut v = v.clone();
    assert!(v["nodes"].as_array().is_some_and(|n| !n.is_empty()) && v["ev"].is_array());
    v.as_object_mut().unwrap().remove("realization").expect("a realization report");
    v.to_string()
}

#[test]
fn the_setting_values_the_flops_with_the_nodelock_and_is_repeatable() {
    let leafnet = |on: bool| json!({"type": "leafnet", "cache_dir": "", "nodelocks_in_rounds": on});
    let locked = |on: bool| solve(&spot(leafnet(on), json!({"locks": btn_opens_wide()})));
    let open = |on: bool| solve(&spot(leafnet(on), json!({})));
    let (off, on, on_again) = (locked(false), locked(true), locked(true));
    let unlocked = open(false);
    // The default (the owner's decision of 2026-12-22): on.
    let default = solve(&spot(json!({"type": "leafnet", "cache_dir": ""}), json!({"locks": btn_opens_wide()})));
    assert_eq!(answer(&default), answer(&on), "the default is on");
    // Named only when the rounds had nodelocks (outputs without them unchanged).
    assert_eq!(off["realization"]["nodelocks_in_rounds"], Value::Null);
    assert_eq!(on["realization"]["nodelocks_in_rounds"], true);
    // Off (today): the rounds are those of the game without the nodelock.
    assert_eq!(flop_values(&off), flop_values(&unlocked), "off: the flop values ignore the nodelock");
    // On: the flops are valued with the nodelocked ranges.
    assert_ne!(flop_values(&on), flop_values(&off), "on: the nodelock changes the flop values");
    assert_ne!(answer(&on), answer(&off));
    // The same seed: the same answer, bit for bit.
    assert_eq!((answer(&on), flop_values(&on)), (answer(&on_again), flop_values(&on_again)), "on: one seed, one answer");
    // Without a nodelock the setting changes nothing.
    let plain = open(true);
    assert_eq!(plain["realization"]["nodelocks_in_rounds"], Value::Null);
    assert_eq!((answer(&plain), flop_values(&plain)), (answer(&unlocked), flop_values(&unlocked)), "no nodelock: a no-op");
}

fn realization(on: bool, dir: &str) -> Value {
    json!({"type": "realization", "flops": 1, "max_spots": 1, "max_iterations": 2, "cache_dir": dir, "nodelocks_in_rounds": on,
           "bets": {"flop": [], "turn": [], "river": [], "raise": [], "allin": true, "cap": 1}})
}

fn solves(v: &Value) -> Vec<u64> {
    v["realization"]["rounds"].as_array().unwrap().iter().map(|x| x["postflop_solves"].as_u64().unwrap()).collect()
}

/// The round files' key: with the setting on and a nodelock, every part of the nodelock is in it; off, or without a
/// nodelock, none is (the rounds are the same, and share their files).
#[test]
fn the_round_files_know_the_nodelocks_in_force() {
    let dir = TempDir::new("nodelocks-key");
    let path = dir.path().to_str().unwrap().to_string();
    let key = |on: bool, extra: Value| -> String {
        let mut p = realization(on, &path);
        p["min_frequency"] = json!(2.0); // no end is solved: only the key is wanted
        let mut e = json!({"iterations": 100});
        for (k, v) in extra.as_object().unwrap() {
            e[k] = v.clone();
        }
        solve(&spot(p, e))["realization"]["cache"].as_str().unwrap().to_string()
    };
    let lock = |range: &str| json!([{"node": 0, "action": 0, "range": range}]);
    let plain = key(false, json!({}));
    assert_eq!(key(false, json!({"locks": lock("32o")})), plain, "off: a nodelock does not change the rounds");
    assert_eq!(key(false, json!({"locks": lock("32o"), "lock_after": 50, "lock_reset": "all"})), plain);
    assert_eq!(key(true, json!({})), plain, "on without a nodelock: the same rounds");
    assert_eq!(key(true, json!({"lock_after": 50, "lock_reset": "all"})), plain, "lock_after and reset alone do nothing");
    let mut seen = std::collections::BTreeMap::new();
    seen.insert(plain, "no nodelock".to_string());
    for extra in [
        json!({"locks": lock("32o")}),
        json!({"locks": lock("42o")}),
        json!({"locks": [{"node": 0, "action": 1, "range": "32o"}]}),
        json!({"locks": [{"node": 1, "action": 0, "range": "32o"}]}),
        json!({"locks": lock("32o"), "lock_after": 50}),
        json!({"locks": lock("32o"), "lock_reset": "sums"}),
        json!({"locks": lock("32o"), "lock_reset": "all"}),
        json!({"frequency_locks": [{"node": 0, "targets": [0.5, -1, -1]}]}),
        json!({"frequency_locks": [{"node": 0, "targets": [0.4, -1, -1]}]}),
        json!({"frequency_locks": [{"node": 0, "targets": [0.5, -1, -1], "edge": [0, 0.1, 0]}]}),
    ] {
        let name = extra.to_string();
        if let Some(other) = seen.insert(key(true, extra), name.clone()) {
            panic!("{name} and {other} share their round files");
        }
    }
}

/// With the setting on, a repeat run reads the files of the first and answers as without files; a run with the
/// setting off does not read them (its rounds are another game's).
#[test]
fn nodelocked_round_files_are_read_back_only_by_the_same_nodelock() {
    let dir = TempDir::new("nodelocks-files");
    let path = dir.path().to_str().unwrap().to_string();
    let run = |on: bool, d: &str| solve(&spot(realization(on, d), json!({"locks": btn_opens_wide()})));
    let (without, first, again) = (run(true, ""), run(true, &path), run(true, &path));
    assert_eq!((solves(&first), solves(&again)), (vec![1, 1], vec![0, 0]));
    assert_eq!(again["realization"]["rounds"][1]["cached"], true);
    let strip = answer;
    assert!(strip(&without) == strip(&first) && strip(&first) == strip(&again), "the files change the answer");
    let off = run(false, &path);
    assert_eq!(solves(&off), vec![1, 1], "off: the nodelocked rounds' files are not read");
    assert!(strip(&off) != strip(&first));
}

/// A save names nodelocked flop values (`engine.flopvalues.nodelocks_in_rounds`); a file without nodelocks in its
/// rounds is written as before, without the field.
#[test]
fn a_save_says_its_flop_values_were_nodelocked() {
    let dir = TempDir::new("nodelocks-in-rounds-save");
    let saved = |on: bool, locks: Value, name: &str| {
        let path = dir.path().join(name).to_str().unwrap().to_string();
        let leafnet = json!({"type": "leafnet", "cache_dir": "", "nodelocks_in_rounds": on});
        let mut extra = json!({"save": path, "iterations": 2000});
        if !locks.is_null() {
            extra["locks"] = locks;
        }
        solve(&spot(leafnet, extra));
        theta_save::Save::read_file(&path).unwrap().settings["engine"]["flopvalues"].clone()
    };
    assert_eq!(saved(true, btn_opens_wide(), "on.hrcz")["nodelocks_in_rounds"], true);
    for (on, locks, name) in [(false, btn_opens_wide(), "off.hrcz"), (true, Value::Null, "plain.hrcz")] {
        let model = saved(on, locks, name);
        assert_eq!(model["type"], "leafnet", "{name}");
        assert!(model.get("nodelocks_in_rounds").is_none(), "{name}: {model}");
    }
}

/// The seats' EVs and the deal count are those of the final game only: not the deals before the nodelocks, and not the
/// realization rounds (played at other flop values), with the nodelocks in the rounds or not. A small blind nodelocked
/// to fold every hand gets exactly 9.5 big blinds (as audit_preflop_icm's check without rounds).
#[test]
fn the_evs_count_only_the_final_game_with_or_without_nodelocks_in_rounds() {
    for on in [true, false] {
        for lock_after in [0, 5000] {
            let args = json!({
                "stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo",
                "iterations": 20000, "lock_after": lock_after, "seed": 3, "threads": 1, "cache": false,
                "equity": {"model": "chip_ev"},
                "postflop": {"type": "leafnet", "cache_dir": "", "nodelocks_in_rounds": on},
                "locks": [{"node": 0, "action": 0, "range": "100.0%"}],
            });
            let v = solve(&args);
            let rounds = v["realization"]["rounds"].as_array().map_or(0, |r| r.len());
            assert!(rounds > 0, "nodelocks_in_rounds {on}, lock_after {lock_after}: no realization rounds ran: {}", v["realization"]);
            let ev: Vec<f64> = v["ev"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            assert!(
                (ev[0] - 9.5).abs() < 1e-9 && (ev[1] - 10.5).abs() < 1e-9,
                "nodelocks_in_rounds {on}, lock_after {lock_after}: ev {ev:?}, want [9.5, 10.5]"
            );
        }
    }
}
