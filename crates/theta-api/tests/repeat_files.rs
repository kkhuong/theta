//! A call that names a file answers for what the file holds now: edited between two calls, the second is a new
//! question for the solve cache, and a spot saved before the edit still loads as the spot that was solved. One case
//! per argument that can name a file (`theta_study::inputs`; results/repeat_runs_2026-12-21). Spots are synthetic,
//! no ante modelled: the pot is dead money at the root.

use serde_json::{json, Value};
use theta_api::cache::Cache;
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn with(mut a: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn river() -> Value {
    json!({"board": "Kh7d2c5s9h", "pot": 100, "stack": 150, "threads": 1, "accuracy": 0, "max_iterations": 20,
        "oop_range": "AA,KK,AK,KQ,QJ,JT,T9,98,76", "ip_range": "QQ,JJ,TT,AQ,KJ,KT,QJ,JT,87",
        "bets": {"river": {"bet": "75", "raise": "a"}}})
}

fn multiway() -> Value {
    json!({"board": "KcQd7h4s2c", "pot": 30, "iterations": 20, "device": "cpu", "threads": 1, "bets": {"bet": [50], "raise": [], "allin": true},
        "players": [{"name": "BB", "stack": 40, "range": "KK,QQ,AK,65s"}, {"name": "CO", "stack": 40, "range": "AA,KK,AK,KQ"},
                    {"name": "BTN", "stack": 40, "range": "QQ,TT,AQ,KJ"}]})
}

/// A kk/1 tree made up here: UTG opens `open` % of each class (`premium` for aces and kings) and folds the rest.
fn tree(open: f64, premium: f64) -> String {
    let r: Vec<char> = "AKQJT98765432".chars().collect();
    let mut order = vec![];
    for i in 0..13 {
        for j in 0..13 {
            order.push(if i == j { format!("{0}{0}", r[i]) } else if i < j { format!("{}{}s", r[i], r[j]) } else { format!("{}{}o", r[j], r[i]) });
        }
    }
    let raise: Vec<f64> = order.iter().map(|n| if n.starts_with('A') || n.starts_with('K') { premium } else { open }).collect();
    let fold: Vec<f64> = raise.iter().map(|x| 100.0 - x).collect();
    json!({"meta": {"order": order, "format": "kk/1"},
           "nodes": {"UTG": {"line": "", "actor": "UTG", "actions": [{"code": "F"}, {"code": "R2"}], "f": [fold, raise]}}})
    .to_string()
}

/// The numbers of an answer: without times, the session's name and what the cache adds.
fn numbers(op: &str, v: &Value) -> String {
    match op {
        "postflop_solve" => json!([v["game_value"], v["best_response"], v["root"]["grid"], v["root"]["players"]]).to_string(),
        "postflop_solve_multiway" => json!([v["players"], v["root"]]).to_string(),
        "postflop_report" => json!(v["flops"].as_array().or(v["rows"].as_array()).unwrap().iter().map(|r| json!([r["oop"], r["ip"]])).collect::<Vec<_>>()).to_string(),
        _ => unreachable!(),
    }
}

/// Solves with the file's first content, then with its second, through one cache; `write(n)` writes content n.
fn edited(name: &str, op: &str, args: &Value, write: &dyn Fn(usize)) {
    let td = TempDir::new("repeat-files");
    let cache = Cache { dir: td.join("cache"), limit_bytes: 1 << 30, version: "t".into(), build: "t".into() };
    let ask = || {
        let v = cache.through(op, args, |a| theta_api::call_uncached(op, a)).unwrap_or_else(|e| panic!("{name}: {e}")).json;
        (v["cached"] == true && !v["cache"].is_null(), numbers(op, &v))
    };
    let fresh = || numbers(op, &call(op, &with(args.clone(), json!({"cache": false}))));
    write(0);
    let (hit, first) = ask();
    assert!(!hit && first == fresh(), "{name}: the first answer");
    assert_eq!(ask(), (true, first.clone()), "{name}: asked again, answered from the cache");
    write(1);
    let second = fresh();
    assert_ne!(first, second, "{name}: the two contents must give different answers for this test to mean anything");
    assert_eq!(ask(), (false, second), "{name}: the file changed, so this is a new question");
    write(0);
    assert_eq!(ask(), (true, first), "{name}: the first content again");
}

fn env() {
    std::env::set_var("THETA_CACHE", "off");
    std::env::set_var("THETA_TUNE", "off");
}

#[test]
fn an_edited_file_is_a_new_question() {
    env();
    let td = TempDir::new("repeat-files-in");
    let (rules, gtow, hand) = (td.file("rules.json"), td.file("tree.json"), td.file("hand.hrcz"));
    let write_rules = |n: usize| {
        let bet = ["33", "150"][n];
        std::fs::write(&rules, json!([{"street": "river", "oop": {"bet": bet}}]).to_string()).unwrap()
    };
    let write_tree = |n: usize| std::fs::write(&gtow, [tree(20.0, 100.0), tree(90.0, 10.0)][n].clone()).unwrap();
    let hands: Vec<Vec<u8>> = [1, 2]
        .iter()
        .map(|seed| {
            let f = td.file("solved.hrcz");
            call("nash", &json!({"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_blind_first", "engine": "monte_carlo",
                "iterations": 3000, "seed": seed, "threads": 1, "tree": {"type": "push_fold"}, "save": f}));
            std::fs::read(f).unwrap()
        })
        .collect();
    let write_hand = |n: usize| std::fs::write(&hand, &hands[n]).unwrap();

    // Runout rules name a card still to come: a turn spot, whose river menus the file sets.
    let turn = with(river(), json!({"board": "Kh7d2c5s", "max_iterations": 10, "bets": {"turn": {"bet": "50", "raise": ""}, "river": {"bet": "75", "raise": ""}}}));
    edited("runout_bets", "postflop_solve", &with(turn, json!({"runout_bets": {"file": rules}})), &write_rules);
    let range = json!({"gtow": {"file": gtow, "line": "R2", "actor": "UTG"}});
    edited("a GTO Wizard range", "postflop_solve", &with(river(), json!({"oop_range": range})), &write_tree);
    let folded = json!({"folded": [{"seat": "UTG", "range": {"gtow": {"file": gtow, "line": "F", "actor": "UTG"}}}], "method": "marginal"});
    edited("bunching.folded from a file", "postflop_solve", &with(river(), json!({"bunching": folded})), &write_tree);
    let from_gtow = json!({"from_gtow": {"file": gtow, "line": "F"}, "method": "marginal"});
    edited("bunching.from_gtow", "postflop_solve", &with(river(), json!({"bunching": from_gtow})), &write_tree);
    edited("multiway bunching.from_gtow", "postflop_solve_multiway", &with(multiway(), json!({"bunching": from_gtow})), &write_tree);
    // The first player folds: the line's first action.
    let from_preflop = json!({"from_preflop": {"file": hand, "node": 0, "action": 0}, "method": "marginal"});
    edited("bunching.from_preflop", "postflop_solve", &with(river(), json!({"bunching": from_preflop})), &write_hand);
    let mut spot = river();
    spot.as_object_mut().unwrap().remove("board");
    spot["bets"] = json!({"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}});
    spot["oop_range"] = range;
    spot["max_iterations"] = json!(5);
    spot["settle"] = json!(false);
    edited("a report's spot", "postflop_report", &json!({"spot": spot, "flops": ["Kh7d2c"]}), &write_tree);
}

/// The save holds the folded ranges themselves, not the name of the file they came from.
#[test]
fn a_saved_spot_does_not_follow_a_file_edited_later() {
    env();
    let td = TempDir::new("repeat-files-save");
    let gtow = td.file("tree.json");
    std::fs::write(&gtow, tree(20.0, 100.0)).unwrap();
    let bunching = json!({"from_gtow": {"file": gtow, "line": "F"}, "method": "marginal"});
    let (two, three) = (td.file("two.theta"), td.file("three.theta"));
    let solved = call("postflop_solve", &with(river(), json!({"bunching": bunching, "save": two})));
    let solved3 = call("postflop_solve_multiway", &with(multiway(), json!({"bunching": bunching, "save": three})));
    // Nor its path, which would tell others of this computer.
    let meta = theta_postflop::save::Index::read(&mut std::fs::File::open(&two).unwrap()).unwrap().meta;
    let meta3 = theta_postflop::multiway::save::Index::read_file(&three).unwrap().meta;
    for m in [&meta["settings"]["spot"], &meta3["settings"]["spot"]] {
        assert_eq!(m["bunching"]["read_from"], json!({"source": "from_gtow", "line": "F"}));
        assert!(!m.to_string().contains("tree.json"));
    }
    std::fs::write(&gtow, tree(90.0, 10.0)).unwrap();
    let loaded = call("postflop_load", &json!({"file": two}));
    assert_eq!(numbers("postflop_solve", &solved), numbers("postflop_solve", &loaded));
    let loaded3 = call("postflop_load_multiway", &json!({"file": three}));
    assert_eq!(solved3["players"], loaded3["players"]);
    std::fs::remove_file(&gtow).unwrap();
    call("postflop_load", &json!({"file": two}));
}

/// Going on from a saved 3-player game: the file is read each time.
#[test]
fn a_replaced_saved_game_is_not_answered_from_the_cache() {
    env();
    let td = TempDir::new("repeat-files-load");
    let file = td.file("game.theta");
    let save = |iterations: u64| call("postflop_solve_multiway", &with(multiway(), json!({"iterations": iterations, "save": file, "cache": false})));
    let cache = Cache { dir: td.join("cache"), limit_bytes: 1 << 30, version: "t".into(), build: "t".into() };
    let args = with(multiway(), json!({"iterations": 40, "load": file}));
    let ask = || cache.through("postflop_solve_multiway", &args, |a| theta_api::call_uncached("postflop_solve_multiway", a)).unwrap().json;
    save(20);
    assert_eq!(ask()["loaded"]["iteration"], 20);
    save(30);
    let second = ask();
    assert_eq!((second["loaded"]["iteration"].clone(), second["cached"] == true), (json!(30), false));
}
