//! The files behind `nash` with `postflop: realization | leafnet` never change an answer: a run that finds the round
//! files of an earlier one gives exactly its answer, which is the answer without files; different settings have
//! different files; and the solve cache knows which leaf net answered. (Until 2026-12-21 a round whose file existed was
//! not sampled: its flop values came from ranges that play every action equally often.)

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};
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

fn solve_in(mode: Compat, args: &Value) -> Value {
    // The mode belongs to the process: one solve at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(mode);
    theta_api::call("nash", args).unwrap().json
}

fn solve(args: &Value) -> Value {
    solve_in(Compat::Fixed, args)
}

/// The answer without the report of the rounds (times, and where the solves came from).
fn answer(v: &Value) -> String {
    let mut v = v.clone();
    assert!(v["nodes"].as_array().is_some_and(|n| !n.is_empty()) && v["ev"].is_array());
    v.as_object_mut().unwrap().remove("realization").expect("a realization report");
    v.to_string()
}

fn files(dir: &TempDir) -> usize {
    std::fs::read_dir(dir.path()).map_or(0, |d| d.count())
}

const NODELOCK: &str = r#"[{"node": 0, "action": 0, "range": "72o,83o,94o"}]"#;

/// Runs without files, with new files and with the files of the run before: one answer.
fn same_three_times(postflop: Value, extra: Value) -> (TempDir, [Value; 3]) {
    let dir = TempDir::new("realize-cache");
    let with = |d: &str| {
        let mut p = postflop.clone();
        p["cache_dir"] = json!(d);
        solve(&spot(p, extra.clone()))
    };
    let path = dir.path().to_str().unwrap().to_string();
    let runs = [with(""), with(&path), with(&path)];
    assert!(answer(&runs[0]) == answer(&runs[1]), "with files the first run gives another answer than without");
    assert!(answer(&runs[1]) == answer(&runs[2]), "the second run gives another answer than the first");
    (dir, runs)
}

fn realization() -> Value {
    json!({"type": "realization", "flops": 1, "max_spots": 1, "max_iterations": 2,
           "bets": {"flop": [], "turn": [], "river": [], "raise": [], "allin": true, "cap": 1}})
}

#[test]
fn a_repeated_leafnet_solve_gives_the_same_answer_and_keeps_no_files() {
    let locks: Value = serde_json::from_str(NODELOCK).unwrap();
    let mut answers = Vec::new();
    for extra in [json!({}), json!({"locks": locks})] {
        let (dir, runs) = same_three_times(json!({"type": "leafnet"}), extra);
        assert_eq!(files(&dir), 0, "the leaf net solves no flop");
        assert_eq!(runs[2]["realization"]["rounds"][0]["cached"], false);
        answers.push(answer(&runs[0]));
    }
    assert!(answers[0] != answers[1], "the nodelock changes the answer");
}

#[test]
fn a_repeated_realization_solve_gives_the_same_answer_and_solves_no_flop_again() {
    let (dir, runs) = same_three_times(realization(), json!({}));
    assert_eq!(files(&dir), 2, "one file per round");
    let solves = |r: &Value| -> Vec<u64> { r["realization"]["rounds"].as_array().unwrap().iter().map(|x| x["postflop_solves"].as_u64().unwrap()).collect() };
    assert_eq!((solves(&runs[1]), solves(&runs[2])), (vec![1, 1], vec![0, 0]));
    assert_eq!(runs[2]["realization"]["rounds"][1]["cached"], true);
    // Without nodelocks_in_rounds the nodelocks go on after the rounds: a nodelocked solve reads the same files, and
    // answers as without files (with it: tests/nodelocks_in_rounds.rs).
    let locked = |cache_dir: &str| {
        let mut p = realization();
        p["cache_dir"] = json!(cache_dir);
        p["nodelocks_in_rounds"] = json!(false);
        solve(&spot(p, json!({"locks": serde_json::from_str::<Value>(NODELOCK).unwrap()})))
    };
    let (without, with) = (locked(""), locked(dir.path().to_str().unwrap()));
    assert_eq!((solves(&without), solves(&with)), (vec![1, 1], vec![0, 0]));
    assert!(answer(&without) == answer(&with), "with files the nodelocked run gives another answer than without");
    assert!(answer(&with) != answer(&runs[0]), "the nodelock changes the answer");
}

/// Every setting that can change a round's flop solves has its own files (no flop is solved here: no end is frequent
/// enough).
#[test]
fn hands_and_settings_that_differ_never_share_a_file() {
    let dir = TempDir::new("realize-key");
    let key = |mode: Compat, post: Value, extra: Value| -> String {
        let mut p = json!({"type": "realization", "rounds": 1, "min_frequency": 2.0, "cache_dir": dir.path().to_str().unwrap()});
        for (k, v) in post.as_object().unwrap() {
            p[k] = v.clone();
        }
        let mut e = json!({"iterations": 100});
        for (k, v) in extra.as_object().unwrap() {
            e[k] = v.clone();
        }
        solve_in(mode, &spot(p, e))["realization"]["cache"].as_str().unwrap().to_string()
    };
    let mut seen = std::collections::BTreeMap::new();
    // One runout in both, so that the mode is the only difference.
    let one = || json!({"runouts": 1});
    seen.insert(key(Compat::Hrc, json!({}), one()), "HRC mode".to_string());
    for (post, extra) in [
        (json!({}), json!({})),
        (json!({}), json!({"skip_sb": true})),
        (json!({}), json!({"straddle": "single"})),
        (json!({}), json!({"moving_button": true})),
        (json!({}), json!({"ante": 0.5, "ante_type": "regular"})),
        (json!({}), json!({"ante_type": "bb_ante_first"})),
        (json!({}), json!({"ante_type": "regular"})),
        (json!({}), json!({"small_blind": 0.4})),
        (json!({}), json!({"stacks": [20, 20, 21]})),
        (json!({}), json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}})),
        (json!({}), json!({"seed": 8})),
        (json!({}), json!({"iterations": 101})),
        (json!({}), json!({"threads": 2})),
        (json!({}), json!({"runouts": 1})),
        (json!({}), json!({"max_active": 2})),
        (json!({"flops": 3}), json!({})),
        (json!({"max_spots": 3}), json!({})),
        (json!({"target_pct": 1}), json!({})),
        (json!({"tournament": true}), json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}})),
    ] {
        let name = format!("{post} {extra}");
        if let Some(other) = seen.insert(key(Compat::Fixed, post, extra), name.clone()) {
            panic!("{name} and {other} share their files");
        }
    }
}

/// Run by [`the_solve_cache_knows_the_leaf_net`] in a process of its own: a process reads its nets once.
#[test]
#[ignore = "a helper: the_solve_cache_knows_the_leaf_net runs it with its own environment"]
fn child_solves_through_the_solve_cache() {
    let Ok(out) = std::env::var("THETA_TEST_OUT") else { return };
    let post = std::env::var("THETA_TEST_POSTFLOP").map_or(json!({"type": "leafnet"}), |p| serde_json::from_str(&p).unwrap());
    let mut args = spot(post, json!({}));
    args.as_object_mut().unwrap().remove("cache");
    std::fs::write(out, solve(&args).to_string()).unwrap();
}

#[test]
fn the_solve_cache_knows_the_leaf_net() {
    use theta_preflop::realize::leafnet::LeafNet;
    let dir = TempDir::new("leafnet-identity");
    let shipped = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../theta-preflop/data/leafnet.tdat")).unwrap();
    let mut net = LeafNet::from_bytes(&shipped).unwrap();
    for p in net.nets.iter_mut().flat_map(|n| n.params.iter_mut()) {
        p.iter_mut().for_each(|w| *w *= 1.2);
    }
    let other = dir.path().join("other.tdat");
    std::fs::write(&other, net.to_bytes()).unwrap();
    let run = |net: Option<&std::path::Path>| -> Value {
        let out = dir.path().join("out.json");
        let mut c = std::process::Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "child_solves_through_the_solve_cache", "--ignored"])
            .env("THETA_TEST_OUT", &out)
            .env("THETA_CACHE", "on")
            .env("THETA_CACHE_DIR", dir.path().join("cache"))
            .env_remove("THETA_LEAFNET");
        if let Some(n) = net {
            c.env("THETA_LEAFNET", n);
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap()
    };
    let (first, again) = (run(None), run(None));
    assert_eq!((first["cached"] == true, again["cached"] == true), (false, true), "the same net: answered from the cache");
    let switched = run(Some(&other));
    assert_ne!(switched["cached"], true, "another net: solved, not the old net's answer");
    assert_ne!(first["ev"], switched["ev"]);
}

/// The same for the three-player net (`three_way`, named by THETA_LEAFNET3), with the flops valued by the leaf net and
/// by exact solves: until 2026-12-22 the solve cache's key held no three-player net, and a `three_way` solve under
/// `realization` no net at all, so a switched net was answered with the old net's solve.
#[test]
fn the_solve_cache_knows_the_three_player_net() {
    use theta_preflop::realize::leafnet::{LeafNet, Mlp};
    use theta_preflop::realize::leafnet3::INPUTS3;
    let dir = TempDir::new("leafnet3-identity");
    let net = |seed: u64, zero: bool| {
        let mut m = Mlp::new(&[INPUTS3, 8, 8, 1], seed);
        if zero {
            m.params.iter_mut().flatten().for_each(|x| *x = 0.0);
        }
        LeafNet { mean: vec![0.0; INPUTS3], std: vec![1.0; INPUTS3], nets: vec![m], meta: json!({}) }.to_bytes()
    };
    let (zero, other) = (dir.path().join("zero.tdat"), dir.path().join("other.tdat"));
    std::fs::write(&zero, net(1, true)).unwrap();
    std::fs::write(&other, net(7, false)).unwrap();
    let realization = json!({"type": "realization", "three_way": true, "max_spots": 0, "cache_dir": ""});
    for (k, post) in [json!({"type": "leafnet", "three_way": true}), realization].into_iter().enumerate() {
        let run = |net: &std::path::Path| -> Value {
            let out = dir.path().join("out.json");
            let o = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "child_solves_through_the_solve_cache", "--ignored"])
                .env("THETA_TEST_OUT", &out)
                .env("THETA_TEST_POSTFLOP", post.to_string())
                .env("THETA_CACHE", "on")
                .env("THETA_CACHE_DIR", dir.path().join(format!("cache{k}")))
                .env_remove("THETA_LEAFNET")
                .env("THETA_LEAFNET3", net)
                .output()
                .unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap()
        };
        let (first, again) = (run(&zero), run(&zero));
        let three = first["realization"]["rounds"][0]["ends"].as_array().unwrap().iter().filter(|e| e["source"] == "leafnet3").count();
        assert!(three > 0, "{post}: the hand has three-way ends valued by the net");
        assert_eq!((first["cached"] == true, again["cached"] == true), (false, true), "{post}: the same net: answered from the cache");
        let switched = run(&other);
        assert_ne!(switched["cached"], true, "{post}: another three-player net: solved, not the old net's answer");
        assert_ne!(first["ev"], switched["ev"], "{post}");
    }
}
