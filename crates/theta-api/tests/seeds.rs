//! Whatever draws random numbers and goes on from a file goes on with the numbers it would have drawn without being closed (docs/reference/saves.md, "Random
//! numbers"). And no source of them is unknown to that list.

use serde_json::{json, Value};
use theta_api::live;
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call_uncached(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn with(mut a: Value, more: Value) -> Value {
    for (k, v) in more.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn many_ways(players: usize, board: &str) -> Value {
    let all = [("SB", 100, "KK,QQ,65s,AK"), ("BB", 100, "QQ,AK,KQ,JTs"), ("CO", 60, "AA,T9s,77,AQ"), ("BTN", 100, "77,KJs,22,A5s")];
    let players: Vec<Value> = all[..players].iter().map(|(name, stack, range)| json!({"name": name, "stack": stack, "range": range})).collect();
    json!({"board": board, "pot": 40, "ante": 0, "players": players, "bets": {"bet": [50, "a"], "raise": []}, "algorithm": "mccfr", "compress": false,
        "isomorphism": false, "mccfr_samples": 150, "check_every": 5, "threads": 1})
}

/// N iterations, saved, opened, M more: N + M, every number of the file and where the generator stands. Twice over.
#[test]
fn mccfr_goes_on_with_its_own_numbers() {
    let dir = TempDir::new("seeds-mccfr");
    for (players, board) in [(3, "Kc Qd 7h 4s 2c"), (4, "Kc Qd 7h 4s 2c"), (3, "Kc Qd 7h 4s")] {
        let at = |n: &str| dir.join(format!("{players}-{}-{n}.theta", board.len()));
        let solve = |more: Value| call("postflop_solve_multiway", &with(many_ways(players, board), more));
        let straight = solve(json!({"iterations": 30, "save": at("straight")}));
        solve(json!({"iterations": 10, "save": at("a")}));
        let go_on = |from: &str, iterations: u32, to: &str| call("postflop_load_multiway", &json!({"file": at(from), "iterations": iterations, "save": at(to), "threads": 1}));
        go_on("a", 5, "b");
        let on = go_on("b", 15, "c");
        assert_eq!(straight["players"], on["players"], "{players} players on {board}");
        let numbers = |n: &str| {
            let mut index = theta_postflop::multiway::save::Index::read_file(at(n).to_str().unwrap()).unwrap();
            let method = std::mem::take(&mut index.meta["method"]);
            assert!(method["random_state"].is_string());
            method
        };
        assert_eq!(numbers("straight"), numbers("c"));
        // A solve that draws nothing has no state.
        assert_ne!(numbers("a"), numbers("b"));
    }
}

/// Three players of 10 big blinds who are all-in with every hand: the EVs depend on the cards alone.
fn cards_alone() -> Value {
    let all = "22+, A2s+, K2s+, Q2s+, J2s+, T2s+, 92s+, 82s+, 72s+, 62s+, 52s+, 42s+, 32s, A2o+, K2o+, Q2o+, J2o+, T2o+, 92o+, 82o+, 72o+, 62o+, 52o+, 42o+, 32o";
    let lock = |node: &str| json!({"node": node, "action": 1, "range": all});
    json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1, "iterations": 3000, "seed": 7,
        "locks": [lock(""), lock("[R1000]"), lock("[R1000, C950]")]})
}

fn session(args: &Value) -> String {
    let id = live::create(args).unwrap();
    assert_eq!(live::wait(&id).unwrap()["state"], "idle");
    id
}

/// Every call on a Monte Carlo hand starts a generator from the hand's seed and what the hand has learnt, in an open session too: what a file is compared
/// with is the next call of the session it was saved in. Runs over the tree and below one decision, a third call after the second.
#[test]
fn a_monte_carlo_hand_goes_on_with_its_own_seed() {
    // (Showdowns over several boards draw them from a generator of their own.)
    for boards in [1, 8] {
        goes_on_with_its_own_seed(boards);
    }
}

fn goes_on_with_its_own_seed(boards: u32) {
    let dir = TempDir::new("seeds-mc");
    let at = |n: &str| dir.join(format!("{n}.theta"));
    let open = session(&with(cards_alone(), json!({"runouts": boards})));
    live::save(&open, &json!({"path": at("1")})).unwrap();
    let run = |more: Value| live::run(&open, &with(json!({"threads": 1, "iterations": 2000}), more), true).unwrap().unwrap()["result"]["ev"].clone();
    let load = |n: &str, more: Value| call("load", &with(json!({"path": at(n), "threads": 1, "iterations": 2000}), more))["ev"].clone();
    let first = call("load", &json!({"path": at("1")}))["ev"].clone();
    let second = run(json!({}));
    assert_eq!(second, load("1", json!({"save": at("2")})), "the second call");
    let third = run(json!({}));
    assert_eq!(third, load("2", json!({"save": at("3")})), "the third call");
    assert!(first != second && second != third, "the same hands were dealt again");
    // Named, a seed wins; the hand keeps its own. In a session opened from the file, and in the setup.
    assert_eq!(second, load("1", json!({"seed": 7})));
    let other = load("1", json!({"seed": 8, "save": at("other")}));
    assert_ne!(other, second);
    assert_eq!(call("hand_config", &json!({"path": at("other")}))["nash"]["seed"], 7);
    let again = session(&json!({"path": at("1")}));
    assert_eq!(second, live::run(&again, &json!({"threads": 1, "iterations": 2000}), true).unwrap().unwrap()["result"]["ev"]);
    // The updates are the file's, also where the decisions' own counts, in single precision, are short of them (above 16.7 million).
    {
        use theta_hrc::HrcSave;
        use theta_preflop::mc::{ClassBuckets, Rng, Sampling};
        let mut save = theta_save::Save::read_file(at("1")).unwrap();
        let updates = save.settings["method"]["updates"].as_u64().unwrap() + 3;
        save.settings["method"]["updates"] = json!(updates);
        let solver = save.solver(Box::new(ClassBuckets), Sampling::default(), Rng::new([1, 2, 3, 4])).unwrap();
        assert_eq!((solver.seed, solver.updates_for_a_file()), (7, updates));
    }
    // Below one decision, then over the tree.
    let branch = json!({"iterations": 0, "solve_branch": {"node": "[R1000]", "iterations": 500}});
    run(branch.clone());
    load("3", with(branch, json!({"save": at("4")})));
    assert_eq!(run(json!({})), load("4", json!({})), "after a branch");
}

/// A hand that learns: the same deals from the file, whose numbers are HRC's single precision, so that the answers are the same but for its rounding.
#[test]
fn a_hand_that_learns_is_dealt_the_same_hands() {
    let dir = TempDir::new("seeds-learns");
    let mut hand = with(cards_alone(), json!({"full": true, "runouts": 8, "stacks": [1000, 700, 1200], "iterations": 20_000}));
    hand.as_object_mut().unwrap().remove("locks");
    let open = session(&hand);
    live::save(&open, &json!({"path": dir.join("a.theta")})).unwrap();
    let more = json!({"threads": 1, "iterations": 20_000, "full": true});
    let on = live::run(&open, &more, true).unwrap().unwrap()["result"].clone();
    let far = |seed: Value| {
        let file = call("load", &with(with(more.clone(), json!({"path": dir.join("a.theta")})), seed));
        fn most(a: &Value, b: &Value) -> f64 {
            match (a, b) {
                (Value::Array(x), Value::Array(y)) => x.iter().zip(y).map(|(p, q)| most(p, q)).fold(0.0, f64::max),
                (Value::Object(x), Value::Object(_)) => x.iter().map(|(k, p)| most(p, &b[k])).fold(0.0, f64::max),
                _ => a.as_f64().zip(b.as_f64()).map_or(0.0, |(p, q)| (p - q).abs()),
            }
        }
        (most(&on["nodes"], &file["nodes"]), most(&on["ev"], &file["ev"]))
    };
    let (same, other) = (far(json!({})), far(json!({"seed": 8})));
    assert!(same.0.max(same.1) < 1e-3 && other.1 > 0.05, "{same:?} {other:?}");
}

/// A hand kept open is dealt in parts, a call in one go: one seed is one answer, to the bit, with the extra boards of its showdowns and play after the flop.
/// (Its decisions are compared with the call's file: an open hand keeps them in single precision between two runs, as a file does.)
#[test]
fn an_open_hand_is_dealt_as_the_same_call_in_one_go() {
    let dir = TempDir::new("seeds-open");
    for (players, more) in [(3, json!({})), (2, json!({"tree": {"type": "general"}, "postflop": {"type": "basic"}}))] {
        let mut hand = with(cards_alone(), json!({"stacks": vec![1500; players], "iterations": 200_000}));
        hand.as_object_mut().unwrap().remove("locks");
        let hand = with(hand, more);
        let file = dir.join(format!("{players}.theta"));
        let (once, open) = (call("nash", &with(hand.clone(), json!({"save": file}))), session(&hand));
        let full = json!({"full": true});
        let shown = live::result(&open, Some(&full)).unwrap()["result"].clone();
        assert_eq!(once["ev"], shown["ev"], "{players} players");
        let saved = call("load", &with(full, json!({"path": file})));
        assert!(saved["nodes"].is_array());
        assert_eq!(theta_runtime::recordings::first_difference(&saved["nodes"], &shown["nodes"], ""), None, "{players} players");
        live::close(&open);
    }
}

/// Stopped in the middle, saved, opened, run on: the deals the open hand goes on with.
#[test]
fn a_stopped_hand_goes_on_from_its_file() {
    let dir = TempDir::new("seeds-stopped");
    let file = dir.join("stopped.theta");
    let (open, asked) = (session(&cards_alone()), 50_000_000);
    live::run(&open, &json!({"threads": 1, "iterations": asked}), false).unwrap();
    while live::status(&open).unwrap()["progress"].is_null() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(live::cancel(&open));
    let stopped = live::wait(&open).unwrap()["last"].clone();
    assert!(stopped["cancelled"] == json!(true) && (1..asked).contains(&stopped["deals"].as_u64().unwrap()), "{stopped}");
    live::save(&open, &json!({"path": file})).unwrap();
    let more = json!({"threads": 1, "iterations": 100_000});
    let on = live::run(&open, &more, true).unwrap().unwrap()["result"]["ev"].clone();
    assert_eq!(on, call("load", &with(more, json!({"path": file})))["ev"]);
    live::close(&open);
}

/// The files of the program that draw random numbers, by the row of the list in docs/reference/saves.md they belong to. A new one fails here until somebody
/// decides what a file has to keep of it.
#[test]
fn every_source_of_random_numbers_is_on_the_list() {
    let list = include_str!("seeds_sources.txt");
    let doc = include_str!("../../../docs/reference/saves.md");
    let known: std::collections::BTreeMap<&str, &str> = list.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split_once(" | ").expect("file | row")).collect();
    for row in known.values() {
        assert!(doc.contains(&format!("| {row} |")), "saves.md has no row {row:?}");
    }
    // The shapes generators have here: theirs of the preflop engine, the shared SplitMix64, a xorshift step, the constants of splitmix and its like, the system's.
    const SHAPES: [&str; 11] = ["Rng::new(", "Rng::for_worker(", "SplitMix64::new(", "<< 13", "9e3779b9", "2545f491", "bf58476d", "5deece66d", "RandomState", "getrandom", "thread_rng"];
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| ["rs", "metal", "wgsl", "cu", "cl"].iter().any(|x| e == *x)) {
                out.push(p);
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![];
    for c in std::fs::read_dir(crates).unwrap() {
        let src = c.unwrap().path().join("src");
        if src.is_dir() {
            walk(&src, &mut files);
        }
    }
    let mut found = std::collections::BTreeSet::new();
    for f in &files {
        let name = f.strip_prefix(crates).unwrap().to_str().unwrap().replace('\\', "/");
        if name.contains("test") || name.contains("/reference/") {
            continue;
        }
        let text = std::fs::read_to_string(f).unwrap();
        // (Tests at the end of a file draw what they like; so do comments.)
        let own = text.split("#[cfg(test)]\nmod ").next().unwrap();
        let code = own.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        let plain = code.replace('_', "").to_lowercase();
        if SHAPES.iter().any(|s| code.contains(s) || plain.contains(s)) {
            found.insert(name);
        }
    }
    let new: Vec<&String> = found.iter().filter(|f| !known.contains_key(f.as_str())).collect();
    assert!(new.is_empty(), "random numbers that are not on the list (tests/seeds_sources.txt and docs/reference/saves.md, \"Random numbers\"): {new:#?}");
    let gone: Vec<&&str> = known.keys().filter(|k| !found.contains(**k)).collect();
    assert!(gone.is_empty(), "on the list, but nothing is drawn there: {gone:#?}");
}
