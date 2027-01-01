//! `small_blind` and `big_blind`: fields of every spot, at its top; what a chip is worth, in every file; no part of a chip-EV answer.

use serde_json::{json, Value};
use theta_api::cache::canonical;
use theta_runtime::compat::{set, Compat};
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Result<Value, String> {
    std::env::set_var("THETA_CACHE", "off");
    theta_api::call(op, args).map(|o| o.json)
}

fn with(a: &Value, more: Value) -> Value {
    let mut a = a.clone();
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

fn two() -> Value {
    json!({"board": "Ks7d2c4h9s", "pot": 20, "stack": 100, "chip_unit": 1, "oop_range": "QQ+,A5s", "ip_range": "QQ+,AKs", "bets": {"river": {"bet": "50", "raise": "60"}}, "max_iterations": 20, "accuracy": 0, "threads": 1})
}

fn three() -> Value {
    let players = json!([{"name": "SB", "stack": 100, "range": "KK,QQ"}, {"name": "BB", "stack": 80, "range": "AA,KJ"}, {"name": "CO", "stack": 90, "range": "TT,22"}]);
    json!({"board": "Kc Qd 7h 4s 2c", "pot": 20, "players": players, "bets": {"bet": [50], "allin": true}, "iterations": 20, "threads": 1, "device": "cpu"})
}

/// Whether this is the program of the test `name` alone. If not, runs the test in one, with what `more` adds: the rules (HRC's or Theta's own) and the cache are the
/// whole program's, and the other tests of this file run beside it.
fn alone(name: &str, more: impl FnOnce(&mut std::process::Command)) -> bool {
    const NAME: &str = "THETA_TEST_BLINDS_ALONE";
    if std::env::var_os(NAME).is_some_and(|n| n == name) {
        return true;
    }
    let mut c = std::process::Command::new(std::env::current_exe().unwrap());
    more(c.args(["--exact", name, "--nocapture"]).env(NAME, name));
    let out = c.output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&out.stderr));
    false
}

/// The words of a file, for any number of players, and its summary.
fn meta(file: &str) -> (Value, Value) {
    let b = std::fs::read(file).unwrap();
    let mut words = Value::Null;
    theta_runtime::stored::mangled::meta(&b, |m| words = m.clone());
    (words, theta_runtime::stored::read_summary(&mut std::io::Cursor::new(b)).unwrap())
}

const SOLVES: [(&str, &str); 2] = [("postflop_solve", "postflop_load"), ("postflop_solve_multiway", "postflop_load_multiway")];

/// Under chip EV, on the same tree: the same answer and the same fingerprint, whatever the blinds; the list the game is built from, the summary and the opened spot have them.
#[test]
fn every_file_says_what_a_chip_is_worth() {
    let d = TempDir::new("blinds");
    for ((solve, load), base) in SOLVES.into_iter().zip([two(), three()]) {
        let mut first = None;
        // (Without the smallest bet, which is one big blind, and with the parts of a chip named, which are a part of the big blind: with them other
        // blinds are another tree.)
        let mut base = with(&base, json!({"ante": 0, "caps": {"min_bet": "none"}}));
        if solve == "postflop_solve_multiway" {
            base["parts_of_a_chip"] = json!(10_000);
        }
        for (k, (typed, small, big)) in [
            (json!({}), 0.5, 1.0),
            (json!({"small_blind": 1, "big_blind": 3}), 1.0, 3.0),
            (json!({"small_blind": 2500, "big_blind": 5000}), 2500.0, 5000.0),
            (json!({"big_blind": 5}), 2.5, 5.0),
            // (Parts of a chip that the hand is not counted in.)
            (json!({"small_blind": 1.0 / 3.0, "big_blind": 2.0 / 3.0}), 1.0 / 3.0, 2.0 / 3.0),
        ]
        .into_iter()
        .enumerate()
        {
            let file = d.join(format!("{solve}-{k}.theta")).to_string_lossy().into_owned();
            let solved = call(solve, &with(&with(&base, typed.clone()), json!({"save": file}))).unwrap();
            assert!(solved.get("warnings").is_none_or(|w| w.as_array().is_none_or(Vec::is_empty)), "{}", solved["warnings"]);
            let (words, summary) = meta(&file);
            let inputs = &words["settings"]["inputs"];
            let given = typed.get("big_blind").is_some();
            assert_eq!((&inputs["small_blind"], &inputs["big_blind"], &inputs["blinds_given"], &summary["big_blind"]), (&json!(small), &json!(big), &json!(given), &if given { json!(big) } else { Value::Null }), "{solve}");
            assert!(inputs["payoffs"].is_null());
            let opened = call(load, &json!({"file": file, "device": "cpu"})).unwrap();
            // (What the program filled in is no word of the call.)
            let named = if given { (json!(small), json!(big)) } else { (Value::Null, Value::Null) };
            assert_eq!((&opened["spot"]["small_blind"], &opened["spot"]["big_blind"]), (&named.0, &named.1), "{solve}");
            let answer = json!([words["fingerprint"], solved["game_value"], solved["exploitability"], solved["root"], solved["players"], solved["nodes"]]);
            assert_eq!(first.get_or_insert(answer.clone()), &answer, "{solve}: blinds of {small}/{big}");
        }
    }
}

/// The list wins over what was typed and over the program's own blinds; a file without them is refused by the field's name.
#[test]
fn a_file_opens_in_the_blinds_of_its_list() {
    let d = TempDir::new("blinds-of-a-file");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    for ((solve, load), base) in SOLVES.into_iter().zip([two(), three()]) {
        call(solve, &with(&base, json!({"small_blind": 1, "big_blind": 3, "ante": 0, "save": at("a.theta")}))).unwrap();
        let changed = |f: &dyn Fn(&mut Value)| {
            std::fs::write(at("b.theta"), theta_runtime::stored::mangled::meta(&std::fs::read(at("a.theta")).unwrap(), |m| f(&mut m["settings"]))).unwrap();
            call(load, &json!({"file": at("b.theta"), "device": "cpu"}))
        };
        for f in [&(|s: &mut Value| (s["inputs"]["small_blind"], s["inputs"]["big_blind"]) = (json!(2), json!(5))) as &dyn Fn(&mut Value), &|s| {
            (s["inputs"]["small_blind"], s["inputs"]["big_blind"]) = (json!(2), json!(5));
            ["small_blind", "big_blind"].iter().for_each(|k| s["spot"][*k] = Value::Null);
        }] {
            let o = changed(f).unwrap();
            assert_eq!((&o["spot"]["small_blind"], &o["spot"]["big_blind"]), (&json!(2.0), &json!(5.0)), "{solve}");
        }
        let e = changed(&|s| drop(s["inputs"].as_object_mut().unwrap().shift_remove("big_blind"))).unwrap_err();
        assert!(e.contains("big_blind"), "{e}");
        assert!(changed(&|s| s["inputs"]["big_blind"] = json!(0)).unwrap_err().contains("big blind above 0"));
    }
}

/// A cash game fills them; a call's own stay.
#[test]
fn a_cash_game_has_its_blinds() {
    let d = TempDir::new("cash-blinds");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    for ((solve, _), base) in SOLVES.into_iter().zip([two(), three()]) {
        for (more, blinds) in [(json!({"cash": "wa-1-3"}), [1.0, 3.0]), (json!({"cash": "wa-3-5-10"}), [3.0, 5.0]), (json!({"cash": "wa-1-3", "small_blind": 2, "big_blind": 4}), [2.0, 4.0])] {
            call(solve, &with(&with(&base, more), json!({"save": file}))).unwrap();
            let (words, summary) = meta(&file);
            assert_eq!((json!([words["settings"]["inputs"]["small_blind"], words["settings"]["inputs"]["big_blind"]]), &summary["big_blind"]), (json!(blinds), &json!(blinds[1])), "{solve}");
            assert_eq!((&words["settings"]["inputs"]["ante"], &summary["ante"]), (&json!(0.0), &json!(0.0)), "a cash game has no ante");
        }
    }
}

/// The payout models that play the next hands take them, and say so where nobody named them; the same table in larger chips is worth the same.
#[test]
fn the_next_hands_are_played_at_them() {
    if alone("the_next_hands_are_played_at_them", |_| ()) {
        for rules in [Compat::Fixed, Compat::Hrc] {
            set(rules);
            next_hands();
        }
    }
}

fn next_hands() {
    let fgs = json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1});
    let two = |x: f64, more: Value| {
        let bets = json!({"river": {"bet": "50"}});
        let spot = json!({"board": "Ks7d2c4h9s", "pot": 4.0 * x, "stack": 10.0 * x, "chip_unit": x, "oop_range": "QQ+,A5s", "ip_range": "QQ+,AKs", "bets": bets, "max_iterations": 20, "accuracy": 0, "threads": 1,
            "equity": fgs, "bunching": "none", "table": {"table_stacks": [20.0 * x, 10.0 * x, 14.0 * x], "seats": [2, 0]}});
        call("postflop_solve", &with(&spot, more)).unwrap()
    };
    let three = |x: f64, more: Value| {
        let players = json!([{"stack": 10.0 * x, "range": "KK,QQ", "seat": 1}, {"stack": 14.0 * x, "range": "AA,KJ", "seat": 2}, {"stack": 20.0 * x, "range": "TT,22", "seat": 0}]);
        let spot = json!({"board": "Kc Qd 7h 4s 2c", "pot": 4.0 * x, "round_to": x, "players": players, "table_stacks": [20.0 * x, 10.0 * x, 14.0 * x], "equity": fgs, "bunching": "none", "bets": {"bet": [50], "allin": true}, "iterations": 20, "threads": 1, "device": "cpu"});
        call("postflop_solve_multiway", &with(&spot, more)).unwrap()
    };
    let worth = |v: &Value| json!([v["game_value"], v["players"].as_array().map(|p| p.iter().map(|p| p["ev"].clone()).collect::<Vec<_>>())]);
    let says = |v: &Value| v["warnings"].to_string().contains("small_blind and big_blind are not given: the hands that follow are played at 0.5/1");
    for solve in [&two as &dyn Fn(f64, Value) -> Value, &three] {
        let left_out = solve(1.0, json!({"ante": 0}));
        let named = solve(1.0, json!({"small_blind": 0.5, "big_blind": 1, "ante": 0}));
        assert!(says(&left_out) && !says(&named), "{} {}", left_out["warnings"], named["warnings"]);
        assert_eq!(worth(&left_out), worth(&named));
        // The ante beside them.
        assert_ne!(worth(&solve(1.0, json!({"small_blind": 0.5, "big_blind": 1, "ante": 1, "ante_type": "regular"}))), worth(&named));
        assert_eq!(worth(&solve(100.0, json!({"small_blind": 50, "big_blind": 100, "ante": 0}))), worth(&named));
        assert_ne!(worth(&solve(1.0, json!({"small_blind": 1, "big_blind": 2, "ante": 0}))), worth(&named));
    }
}

/// No guessing (the owner, 2026-12-26): wherever an ante changes the answer, a call that does not say it, or who posts it, is refused, by every way in; what is
/// said in full is answered, and an ante of 0 needs no kind.
#[test]
fn nothing_about_an_ante_is_guessed() {
    let without = |a: &Value, k: &str| {
        let mut a = a.clone();
        let (at, k) = k.rsplit_once('/').unwrap();
        a.pointer_mut(at).unwrap().as_object_mut().unwrap().shift_remove(k).unwrap();
        a
    };
    let level = json!({"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": 2});
    let fgs = json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "next_level": level});
    let say = json!({"small_blind": 0.5, "big_blind": 1, "ante": 1, "ante_type": "bb_blind_first", "equity": fgs.clone(), "bunching": "none"});
    let two_fgs = with(&two(), with(&say, json!({"pot": 4, "stack": 10, "table": {"table_stacks": [20, 10, 14], "seats": [2, 0]}})));
    let mut three_fgs = with(&three(), with(&say, json!({"pot": 4, "table_stacks": [20, 10, 14]})));
    for (i, (seat, stack)) in [(1, 10), (2, 14), (0, 20)].into_iter().enumerate() {
        (three_fgs["players"][i]["seat"], three_fgs["players"][i]["stack"]) = (json!(seat), json!(stack));
    }
    let nash = json!({"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_blind_first", "equity": fgs, "iterations": 5});
    let inside = |k: &str, a: &Value| json!({k: a});
    let mut small = with(&nash, json!({"engine": "monte_carlo", "iterations": 200, "threads": 1, "abstraction": "classes", "postflop": {"type": "off"}}));
    small.as_object_mut().unwrap().shift_remove("equity");
    let report = json!({"spot": without(&two_fgs, "/board"), "flops": ["Ks7d2c"]});
    // The call, where its hand is, and whether it has a raised level.
    let ways: Vec<(&str, Value, &str, bool)> = vec![
        ("postflop_solve", two_fgs.clone(), "", true),
        ("postflop_solve_multiway", three_fgs, "", true),
        ("postflop_report", report, "/spot", true),
        ("nash", nash.clone(), "", true),
        ("nash", small, "", false),
        ("hand_config", inside("nash", &nash), "/nash", true),
        ("tree_preview", inside("nash", &nash), "/nash", true),
        ("preflop_memory", inside("nash", &nash), "/nash", true),
        ("bubble_factors", without(&nash, "/iterations"), "", true),
    ];
    for (op, full, at, raised) in &ways {
        let said = |a: &Value, what: &str| {
            let e = call(op, a).map(|_| "answered".to_string()).unwrap_or_else(|e| e);
            assert!(e.contains(what), "{op}: {e} (wanted: {what})");
        };
        let mut none = full.clone();
        none.pointer_mut(at).unwrap()["ante"] = Value::Null;
        said(&none, "ante_type without ante");
        said(&without(full, &format!("{at}/ante")), "ante_type without ante");
        said(&without(&without(full, &format!("{at}/ante")), &format!("{at}/ante_type")), "say the ante");
        let e = call(op, &without(full, &format!("{at}/ante_type"))).unwrap_err();
        assert!(e.contains("an ante without ante_type") && ["regular", "bb_blind_first", "bb_ante_first"].iter().all(|k| e.contains(k)), "{op}: {e}");
        // Without an ante now nobody needs to be named, except for the raised level's.
        let mut now = without(full, &format!("{at}/ante_type"));
        now.pointer_mut(at).unwrap()["ante"] = json!(0);
        if *raised {
            said(&now, "an ante at the raised level without ante_type");
            said(&without(full, &format!("{at}/equity/next_level/ante")), "next_level.ante is not given");
            now.pointer_mut(&format!("{at}/equity/next_level")).unwrap()["ante"] = json!(0);
        }
        if *op != "postflop_report" {
            call(op, &now).unwrap_or_else(|e| panic!("{op}: {e}"));
            call(op, full).unwrap_or_else(|e| panic!("{op}: {e}"));
        }
    }
    // The continuation model plays the next hands too.
    let more = json!({"equity": {"model": "continuation", "payouts": [50, 30, 20], "steps": 12}});
    assert!(call("nash", &without(&without(&with(&nash, more.clone()), "/ante"), "/ante_type")).unwrap_err().contains("say the ante"));
    assert!(call("postflop_solve", &without(&without(&with(&two_fgs, more), "/ante"), "/ante_type")).unwrap_err().contains("say the ante"));
    // Chip EV after the flop: an ante left out stays "not given"; one without who paid it is refused, the file would have to guess.
    for (op, a) in [("postflop_solve", two()), ("postflop_solve_multiway", three())] {
        call(op, &a).unwrap();
        assert!(call(op, &with(&a, json!({"ante": 1}))).unwrap_err().contains("an ante without ante_type"), "{op}");
    }
    // Play vs theta.
    let play = |a: Value| call("play_new", &with(&json!({"time_ms": 100, "stateless": true, "seed": 1}), a)).map(|_| "answered".to_string()).unwrap_or_else(|e| e);
    let levels = |l: Value| json!({"tournament": {"starting_stack": 1000, "level_hands": 5, "levels": [l]}});
    for (a, what) in [
        (json!({"stack_bb": 20}), "ante is not given"),
        (json!({"stack_bb": 20, "ante": "custom"}), "ante_bb is not given"),
        (json!({"stack_bb": 20, "ante": "custom", "ante_bb": 0.5}), "ante_bb without ante_type"),
        (levels(json!({"sb": 10, "bb": 20})), "missing field `ante`"),
        (levels(json!({"sb": 10, "bb": 20, "ante": 5})), "an ante without ante_type"),
        (json!({"tournament": {"starting_stack": 1000, "level_hands": 5, "csv": "10,20"}}), "the ante is not given"),
        (json!({"tournament": {"starting_stack": 1000, "level_hands": 5, "csv": "10,20,5"}}), "an ante without ante_type"),
    ] {
        let e = play(a.clone());
        assert!(e.contains(what), "{a}: {e}");
    }
}

/// No ante is an answer: 0 needs no payer, a saved hand or spot with it opens as a call and is solved again as it is, and a cash game says it by itself.
#[test]
fn no_ante_is_an_answer() {
    let d = TempDir::new("no-ante");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let hand = json!({"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 200, "threads": 1, "abstraction": "classes", "save": at("hand.theta")});
    call("nash", &hand).unwrap();
    let setup = call("hand_config", &json!({"path": at("hand.theta")})).unwrap();
    let mut again = setup["nash"].clone();
    assert_eq!(again["ante"], 0.0, "{setup}");
    again["iterations"] = json!(200);
    call("nash", &again).unwrap_or_else(|e| panic!("{e}: {again}"));
    let fgs = json!({"pot": 4, "stack": 10, "ante": 0, "small_blind": 0.5, "big_blind": 1, "bunching": "none", "equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1}, "table": {"table_stacks": [20, 10, 14], "seats": [2, 0]}});
    let first = call("postflop_solve", &with(&with(&two(), fgs), json!({"save": at("spot.theta")}))).unwrap();
    let opened = call("postflop_load", &json!({"file": at("spot.theta"), "device": "cpu"})).unwrap();
    let mut spot = opened["spot"].clone();
    assert_eq!((spot["ante"].as_f64(), spot.get("ante_type")), (Some(0.0), None));
    for (k, v) in [("max_iterations", json!(20)), ("accuracy", json!(0)), ("threads", json!(1))] {
        spot[k] = v;
    }
    assert_eq!(call("postflop_solve", &spot).unwrap()["game_value"], first["game_value"]);
    // A cash game's preset, before the flop and after it.
    let mut cash = json!({"stacks": [300, 300, 300], "tree": {"type": "simple"}});
    theta_study::cash::require("wa-1-3").unwrap().apply(&mut cash, false).unwrap();
    assert_eq!((&cash["ante"], cash.get("ante_type")), (&json!(0), None));
    call("hand_config", &json!({"nash": cash})).unwrap();
    for (op, a) in [("postflop_solve", two()), ("postflop_solve_multiway", three())] {
        let v = call(op, &with(&a, json!({"cash": "wa-1-3"}))).unwrap();
        assert!(!v["warnings"].to_string().contains("ante"), "{op}: {}", v["warnings"]);
    }
}

/// One name each: the places they had until 2026-12-26 are refused, and so are blinds that cannot be.
#[test]
fn one_name_each() {
    for (op, a, says) in [
        ("postflop_solve", with(&two(), json!({"table": {"big_blind": 1}, "equity": {"model": "icm", "payouts": [1, 0]}})), "big_blind"),
        ("postflop_solve", with(&two(), json!({"seats": {"oop": "BB", "ip": "BTN", "big_blind": 1}})), "big_blind"),
        ("postflop_solve_multiway", with(&three(), json!({"blinds": {"big_blind": 1}})), "beside pot"),
        ("postflop_solve", with(&two(), json!({"table": {"ante": 1}, "equity": {"model": "icm", "payouts": [1, 0]}})), "ante"),
        ("postflop_solve", with(&two(), json!({"ante": -1})), "ante must be at least 0, not -1"),
        ("postflop_solve_multiway", with(&three(), json!({"ante": -1})), "ante must be at least 0, not -1"),
        ("postflop_solve", with(&two(), json!({"ante_type": "bb_blind_first"})), "without ante"),
        ("postflop_solve_multiway", with(&three(), json!({"ante": 1, "ante_type": "half"})), "ante_type"),
        ("postflop_solve", with(&two(), json!({"small_blind": 1})), "give both"),
        ("postflop_solve_multiway", with(&three(), json!({"small_blind": 1})), "give both"),
        ("postflop_solve", with(&two(), json!({"big_blind": 0})), "big_blind must be above 0, not 0"),
        ("postflop_solve", with(&two(), json!({"small_blind": 3, "big_blind": 1})), "from 0 to the big one"),
        ("postflop_solve_multiway", with(&three(), json!({"small_blind": 3, "big_blind": 1})), "from 0 to the big one"),
        ("postflop_solve_multiway", with(&three(), json!({"small_blind": -1, "big_blind": 2})), "small_blind must be at least 0, not -1"),
    ] {
        let e = call(op, &a).unwrap_err();
        assert!(e.contains(says), "{op}: {e}");
    }
}

/// The cache: blinds and an ante that the call names are another question than the same ones left out, as the kept file and the warnings are.
#[test]
fn a_named_blind_is_another_question() {
    let fgs = json!({"equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1}});
    let default = json!({"small_blind": 0.5, "big_blind": 1});
    for (op, a) in [("postflop_solve", two()), ("postflop_solve_multiway", three())] {
        let key = |more: Value| canonical(op, &with(&a, more));
        assert!(key(json!({})).get("big_blind").is_none(), "the key of every spot solved before is another");
        for base in [json!({}), fgs.clone()] {
            let of = |more: Value| key(with(&base, more));
            let all = [of(json!({})), of(default.clone()), of(json!({"big_blind": 3})), of(json!({"ante": 0})), of(json!({"ante": 1, "ante_type": "regular"})), of(json!({"ante": 1, "ante_type": "bb_blind_first"}))];
            assert!((0..all.len()).all(|i| !all[..i].contains(&all[i])), "{op}");
            assert_eq!(of(json!({"big_blind": 3})), of(json!({"small_blind": 1.5, "big_blind": 3})));
            assert_eq!(of(json!({"ante": 1, "ante_type": "regular"})), of(json!({"ante": 1.0, "ante_type": "regular"})));
        }
        // (Until 2026-12-26 a tenth of the pot: those answers are not found again.)
        assert_eq!(key(fgs.clone())["blinds_filled_in"], json!([0.5, 1]));
    }
    let report = |more: Value| canonical("postflop_report", &json!({"spot": with(&two(), more)}));
    assert_ne!(report(default), report(json!({})));
}

/// With the cache on, in a program of its own (the cache's folder is the whole program's): solved without blinds, then with the same ones named and saved. One without an ante is not kept.
#[test]
fn a_cached_answer_has_the_callers_words() {
    const FOLDER: &str = "THETA_TEST_BLINDS_CACHE";
    let folder = TempDir::new("blinds-cache");
    if !alone("a_cached_answer_has_the_callers_words", |c| {
        c.env(FOLDER, folder.path()).env("THETA_CACHE_DIR", folder.join("cache")).env_remove("THETA_CACHE");
    }) {
        return;
    }
    let d = std::path::PathBuf::from(std::env::var_os(FOLDER).unwrap());
    let mut cached = 0;
    for (op, a) in [("postflop_solve", two()), ("postflop_solve_multiway", three())] {
        let named = json!({"small_blind": 0.5, "big_blind": 1, "ante": 0});
        for _ in 0..2 {
            let out = theta_api::call(op, &a).unwrap().json;
            assert!(out["cached"].is_null() && out["not_cached"].as_str().is_some_and(|w| w.contains("ante")), "{op}: {}", out["not_cached"]);
        }
        let plain = json!({"ante": 0});
        for (k, (more, given)) in [(plain.clone(), false), (named.clone(), true), (plain, false), (named, true)].into_iter().enumerate() {
            let file = d.join(format!("{op}-{k}.theta")).to_string_lossy().into_owned();
            let out = theta_api::call(op, &with(&with(&a, more), json!({"save": file}))).unwrap().json;
            cached += usize::from(out["cached"].is_object() || out["cached"] == true);
            let (words, _) = meta(&file);
            let inputs = &words["settings"]["inputs"];
            assert_eq!((&inputs["blinds_given"], &inputs["ante"]), (&json!(given), &json!(0.0)), "{op}, call {k}");
        }
    }
    assert!(cached >= 2, "the cache answered {cached} times: this test asks nothing of it");
    // An answer in the cache is none for a call that leaves something about its ante out.
    let level = |a: f64| json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "next_level": {"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": a}});
    let table = json!({"pot": 4, "stack": 10, "bunching": "none", "table": {"table_stacks": [20, 10, 14], "seats": [2, 0]}});
    let mut seated = with(&three(), json!({"pot": 4, "bunching": "none", "table_stacks": [20, 10, 14]}));
    for (i, (seat, stack)) in [(1, 10), (2, 14), (0, 20)].into_iter().enumerate() {
        (seated["players"][i]["seat"], seated["players"][i]["stack"]) = (json!(seat), json!(stack));
    }
    let hand = json!({"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "iterations": 5});
    for (op, a) in [("nash", hand), ("postflop_solve", with(&two(), table)), ("postflop_solve_multiway", seated)] {
        for full in [json!({"ante": 1, "ante_type": "regular"}), json!({"ante": 0, "ante_type": "regular", "equity": level(2.0)}), json!({"ante": 0, "equity": level(0.0)})] {
            let full = with(&a, full);
            theta_api::call(op, &full).unwrap_or_else(|e| panic!("{op}: {e}"));
            let again = theta_api::call(op, &full).unwrap().json;
            assert!(again["cached"].is_object() || again["cached"] == true, "{op}: this test needs the answer in the cache");
            for k in ["/ante_type", "/ante", "/equity/next_level/ante"] {
                let (at, name) = k.rsplit_once('/').unwrap();
                let mut less = full.clone();
                let Some(_) = less.pointer_mut(at).and_then(|o| o.as_object_mut()).and_then(|o| o.shift_remove(name)) else { continue };
                assert!(theta_api::call(op, &less).is_err(), "{op} without {k}: answered from the cache, {full}");
            }
        }
    }
}

/// The ante beside them, under chip EV and ICM: the same answer and the same fingerprint, whatever it is; the list, the summary and the opened spot have it,
/// and nobody can leave it out. A file's list wins over what was typed, and a list without it is refused.
#[test]
fn every_file_says_the_ante() {
    let d = TempDir::new("ante");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let icm2 = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [100, 150], "other_stacks": [80]}});
    let icm3 = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "others": [80]});
    for (((solve, load), base), icm) in SOLVES.into_iter().zip([two(), three()]).zip([icm2, icm3]) {
        for (model, base) in [("chip EV", base.clone()), ("ICM", with(&base, icm))] {
            let mut first = None;
            for (typed, ante, kind) in [
                (json!({"ante": 0}), json!(0.0), Value::Null),
                (json!({"ante": 0.125, "ante_type": "regular"}), json!(0.125), json!("every_player")),
                (json!({"ante": 1, "ante_type": "bb_blind_first"}), json!(1.0), json!("big_blind_blind_first")),
                (json!({"ante": 1.0 / 3.0, "ante_type": "bb_ante_first"}), json!(1.0 / 3.0), json!("big_blind_ante_first")),
            ] {
                let solved = call(solve, &with(&with(&base, typed.clone()), json!({"save": at("a.theta")}))).unwrap();
                assert!(!solved["warnings"].to_string().contains("ante"), "{}", solved["warnings"]);
                let (words, summary) = meta(&at("a.theta"));
                let inputs = &words["settings"]["inputs"];
                assert_eq!((&inputs["ante"], &inputs["ante_type"], &summary["ante"]), (&ante, &kind, &ante), "{solve}, {model}");
                if model == "ICM" {
                    assert_eq!(words["tournament"]["ante"], ante);
                }
                let opened = call(load, &json!({"file": at("a.theta"), "device": "cpu"})).unwrap()["spot"].clone();
                assert_eq!((opened["ante"].as_f64(), &opened["ante_type"]), (ante.as_f64(), &typed["ante_type"]), "{solve}, {model}");
                let answer = json!([words["fingerprint"], solved["game_value"], solved["exploitability"], solved["root"], solved["players"], solved["nodes"]]);
                assert_eq!(first.get_or_insert(answer.clone()), &answer, "{solve}, {model}: an ante of {ante}");
            }
            let changed = |f: &dyn Fn(&mut Value)| {
                std::fs::write(at("b.theta"), theta_runtime::stored::mangled::meta(&std::fs::read(at("a.theta")).unwrap(), |m| f(&mut m["settings"]["inputs"]))).unwrap();
                call(load, &json!({"file": at("b.theta"), "device": "cpu"}))
            };
            let other = changed(&|i| (i["ante"], i["ante_type"]) = (json!(2.5), json!("every_player"))).unwrap();
            assert_eq!((&other["spot"]["ante"], &other["spot"]["ante_type"]), (&json!(2.5), &json!("regular")));
            for k in ["ante", "ante_type"] {
                let e = changed(&|i| drop(i.as_object_mut().unwrap().shift_remove(k))).unwrap_err();
                assert!(e.contains(&format!("`{k}`")), "{e}");
                assert!(changed(&|i| i[k] = Value::Null).unwrap_err().contains(if k == "ante" { "ante is null" } else { "ante_type" }));
            }
            // Under every payoff, also where no answer goes by it.
            let blank = changed(&|i| (i["ante"], i["ante_type"]) = (Value::Null, Value::Null)).unwrap_err();
            assert!(blank.contains("ante is null") && blank.contains("0 for none"), "{blank}");
            assert!(changed(&|i| i["ante_type"] = json!("regular")).unwrap_err().contains("no way to post an ante"));
            assert!(changed(&|i| (i["ante"], i["ante_type"]) = (json!(1), Value::Null)).unwrap_err().contains("ante_type"));
        }
    }
}

/// A tournament's table, its blinds left out: solved without the players who folded, and so again from the file, whatever the page adds. (Until 2026-12-26
/// the opened spot named the blinds the program had filled in, and a new solve of it took the charts of a table 100 big blinds deep.)
#[test]
fn a_filled_in_blind_is_no_word_of_the_call() {
    if !alone("a_filled_in_blind_is_no_word_of_the_call", |_| ()) {
        return;
    }
    set(Compat::Fixed); // (HRC's rules have no bunching by themselves.)
    let d = TempDir::new("filled-in");
    let icm = json!({"model": "icm", "payouts": [50, 30, 20]});
    let two = with(&two(), json!({"pot": 600, "stack": 2000, "equity": icm, "table": {"table_stacks": [1500, 2000, 1800, 2200, 1200, 2000], "seats": [5, 3]}}));
    let mut three = with(&three(), json!({"pot": 600, "equity": icm, "table_stacks": [1500, 2000, 1800, 2200, 1200, 2000]}));
    for (i, (seat, stack)) in [(4, 1200), (5, 2000), (3, 2200)].into_iter().enumerate() {
        (three["players"][i]["seat"], three["players"][i]["stack"]) = (json!(seat), json!(stack));
    }
    let folded = |v: &Value| [&v["bunching"]["folded"], &v["run"]["bunching"]["folded"]].into_iter().filter_map(Value::as_array).map(Vec::len).sum::<usize>();
    let worth = |v: &Value| json!([v["game_value"], v["players"].as_array().map(|p| p.iter().map(|p| p["ev"].clone()).collect::<Vec<_>>())]);
    for ((solve, load), base) in SOLVES.into_iter().zip([two, three]) {
        let file = d.join(format!("{solve}.theta")).to_string_lossy().into_owned();
        let base = with(&base, json!({"ante": 0}));
        let first = call(solve, &with(&base, json!({"save": file}))).unwrap();
        assert_eq!(folded(&first), 0, "{solve}");
        let (words, _) = meta(&file);
        assert!(words["tournament"]["average_stack_bb"].is_null() && words["settings"]["inputs"]["blinds_given"] == false, "{}", words["tournament"]);
        let opened = call(load, &json!({"file": file, "device": "cpu"})).unwrap()["spot"].clone();
        assert!(opened.get("big_blind").is_none());
        for more in [json!({}), json!({"small_blind": 0.5, "big_blind": 1})] {
            let again = call(solve, &with(&opened, more)).unwrap();
            assert_eq!((folded(&again), worth(&again)), (0, worth(&first)), "{solve}");
        }
        // Named, they turn it on, and the file says so.
        let named = call(solve, &with(&base, json!({"small_blind": 50, "big_blind": 100, "save": file}))).unwrap();
        assert!(folded(&named) > 0, "{solve}: {}", named["run"]);
        let (words, _) = meta(&file);
        assert_eq!(words["tournament"]["average_stack_bb"].as_f64().unwrap(), words["tournament"]["average_stack_chips"].as_f64().unwrap() / 100.0);
        let again = call(solve, &call(load, &json!({"file": file, "device": "cpu"})).unwrap()["spot"]).unwrap();
        assert_eq!((folded(&again), worth(&again)), (folded(&named), worth(&named)), "{solve}");
    }
}

/// Plain ICM never uses them: thirds are no rounding to speak of. FGS does: a blind that no part of a chip holds is another game.
#[test]
fn blinds_of_parts_of_a_chip() {
    let table = json!({"table_stacks": [120, 100, 150], "seats": [2, 0]});
    let thirds = json!({"small_blind": 1.0 / 3.0, "big_blind": 2.0 / 3.0});
    let icm = with(&two(), json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": table, "bunching": "none"}));
    let mut three = with(&three(), json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table_stacks": [90, 100, 80]}));
    for i in 0..3 {
        three["players"][i]["seat"] = json!((i + 1) % 3);
    }
    for (op, a) in [("postflop_solve", &icm), ("postflop_solve_multiway", &three)] {
        let v = call(op, &with(a, thirds.clone())).unwrap();
        assert!(!v["warnings"].to_string().contains("was played as"), "{op}: {}", v["warnings"]);
        let fgs = with(a, json!({"equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1}, "small_blind": 1e-9, "big_blind": 1, "ante": 0}));
        assert!(call(op, &fgs).unwrap_err().contains("less than"), "{op}");
    }
}

/// A file whose answer goes by the ante says it: FGS, the continuation model and every hand before the flop refuse a list without it, by the field's name, and an
/// ante, now or at the raised level, that nobody is said to post. (Until 2026-12-27 null was played as 0.) An ante of 0 needs no one to post it.
#[test]
fn a_list_that_plays_the_next_hands_says_its_ante() {
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("list-ante");
    let (file, other) = (d.join("x.theta").to_string_lossy().into_owned(), d.join("y.theta").to_string_lossy().into_owned());
    let fgs = json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "next_level": {"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": 0}});
    let next = json!({"small_blind": 0.5, "big_blind": 1, "ante": 0, "equity": fgs, "bunching": "none"});
    let table = json!({"table": {"table_stacks": [130, 100, 140], "seats": [1, 2]}});
    let seats = |mut a: Value| {
        a["table_stacks"] = json!([20, 20, 20]);
        a["players"].as_array_mut().unwrap().iter_mut().enumerate().for_each(|(i, p)| (p["stack"], p["seat"]) = (json!(20), json!((i + 1) % 3)));
        a
    };
    let hand = |equity: Value| json!({"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 100, "threads": 1, "equity": equity});
    let mut cases = vec![("nash", "load", "path", hand(json!({"model": "chip_ev"}))), ("nash", "load", "path", hand(fgs.clone()))];
    cases.push(("postflop_solve", "postflop_load", "file", with(&with(&two(), next.clone()), table)));
    cases.push(("postflop_solve_multiway", "postflop_load_multiway", "file", seats(with(&three(), next))));
    for (solve, open, key, mut args) in cases {
        args["save"] = json!(file);
        let model = args["equity"]["model"].clone();
        theta_api::call(solve, &args).unwrap_or_else(|e| panic!("{solve}, {model}: {e}"));
        let changed = |change: &dyn Fn(&mut Value, &mut Value)| {
            let bytes = theta_runtime::stored::mangled::meta(&std::fs::read(&file).unwrap(), |m| {
                let list = &mut m["settings"]["inputs"];
                let mut payoffs = list["payoffs"].take();
                change(if solve == "nash" { &mut list["table"] } else { list }, &mut payoffs);
                m["settings"]["inputs"]["payoffs"] = payoffs;
            });
            std::fs::write(&other, bytes).unwrap();
            theta_api::call(open, &json!({key: other})).map(|_| ())
        };
        changed(&|t, _| assert_eq!((&t["ante"], &t["ante_type"]), (&json!(0.0), &Value::Null), "{solve}, {model}")).unwrap();
        let no_ante = changed(&|t, _| t["ante"] = Value::Null).unwrap_err();
        assert!(no_ante.contains("ante") && no_ante.contains("0 for none"), "{solve}, {model}: {no_ante}");
        let nobody = changed(&|t, _| t["ante"] = json!(1)).unwrap_err();
        assert!(nobody.contains("ante_type"), "{solve}, {model}: {nobody}");
        if model == "fgs" {
            // (After the flop the model is a part of the table the ends are valued at.)
            fn level(p: &mut Value) -> &mut Value {
                let model = if p["model"].is_object() { &mut p["model"] } else { p };
                &mut model["next_level"]["ante"]
            }
            let raised = changed(&|_, p| *level(p) = json!(1)).unwrap_err();
            assert!(raised.contains("ante_type"), "{solve}: {raised}");
            // The continuation model's list the same (its values take minutes: the list alone is read here).
            if solve != "nash" {
                let on = changed(&|t, p| {
                    t["ante"] = Value::Null;
                    let table = p.as_object_mut().unwrap();
                    table["model"] = json!({"name": "continuation", "payouts": [50, 30, 20], "players": 3, "steps": 1, "max_active": 2});
                });
                assert!(on.unwrap_err().contains("0 for none"), "{solve}");
            }
        }
    }
}

/// A hand's arguments, taken from its file, say who posts an ante only where somebody did: with the ante raised there, the call is refused until it is said.
#[test]
fn a_hands_arguments_name_no_payer_of_nothing() {
    if !alone("a_hands_arguments_name_no_payer_of_nothing", |_| ()) {
        return;
    }
    set(Compat::Fixed);
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("no-payer");
    for format in ["theta", "hrcz"] {
        let file = d.join(format!("x.{format}")).to_string_lossy().into_owned();
        let hand = json!({"stacks": [10, 8, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 100, "threads": 1,
            "equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1}, "save": file});
        theta_api::call("nash", &hand).unwrap();
        let args = theta_api::call("hand_config", &json!({"path": file})).unwrap().json["nash"].clone();
        assert!(args["ante"] == 0.0 && args.get("ante_type").is_none(), "{format}: {args}");
        let raised = with(&args, json!({"equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "next_level": {"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": 1}}}));
        for call in [with(&args, json!({"ante": 1})), raised] {
            assert!(theta_api::call("nash", &call).unwrap_err().contains("ante_type"), "{format}: {call}");
        }
        if format == "theta" {
            let (words, _) = meta(&file);
            assert_eq!((&words["game"]["table"]["ante_type"], &words["tournament"]["ante_type"]), (&Value::Null, &Value::Null));
        }
    }
}

/// What each put into the pot is typed or divided by a page, and rounded: 6.67 three times in a pot of 20, a third of it to four places beside a stack of five.
#[test]
fn chips_put_in_may_be_rounded_by_hand() {
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("put-in");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    let icm = json!({"model": "icm", "payouts": [50, 30, 20]});
    let pot = |stack: f64, put_in: f64| {
        let mut a = with(&three(), json!({"equity": icm, "big_blind": 1, "small_blind": 0.5, "ante": 0, "save": file}));
        a["players"].as_array_mut().unwrap().iter_mut().for_each(|p| p["invested"] = json!(put_in));
        a["players"][0]["stack"] = json!(stack);
        a
    };
    for (stack, put_in) in [(22.125, 6.67), (22.33333, 6.6667)] {
        theta_api::call("postflop_solve_multiway", &pot(stack, put_in)).unwrap_or_else(|e| panic!("{put_in}: {e}"));
        theta_api::call("postflop_load_multiway", &json!({"file": file})).unwrap();
    }
    assert!(theta_api::call("postflop_solve_multiway", &pot(22.125, 7.0)).unwrap_err().contains("put in 21"));
}

/// Every file says the ante of its hand, 0 for none: what writes one asks for it before it solves, and a spot in memory is told on saving. What is said is
/// never changed; an answer without it stays out of the solve cache, and says so.
#[test]
fn no_file_without_an_ante() {
    let d = TempDir::new("a-file-says-its-ante");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    for (op, a) in [("postflop_solve", two()), ("postflop_solve_multiway", three())] {
        // (Work for hours: refused before any of it.)
        let long = with(&a, json!({"save": at("x.theta"), "max_iterations": 100_000_000, "iterations": 100_000_000}));
        let long = if op == "postflop_solve" { let mut l = long; l.as_object_mut().unwrap().shift_remove("iterations"); l } else { let mut l = long; l.as_object_mut().unwrap().shift_remove("max_iterations"); l };
        let started = std::time::Instant::now();
        let e = call(op, &long).unwrap_err();
        assert!(e.contains("a file says the ante of its hand") && started.elapsed().as_secs() < 20, "{op}: {e}");
        assert!(!d.join("x.theta").exists());
        // A cash game says it by itself, and a call that saves nothing may leave it out.
        call(op, &with(&a, json!({"cash": "wa-1-3", "save": at("cash.theta")}))).unwrap();
        assert!(call(op, &a).unwrap()["not_cached"].is_null(), "{op}: the cache is off here");
    }
    let solved = call("postflop_solve", &with(&two(), json!({"handle": "unsaid"}))).unwrap();
    let save = |more: Value| call("postflop_save", &with(&json!({"handle": "unsaid", "save": at("later.theta")}), more));
    assert!(save(json!({})).unwrap_err().contains("ante"));
    assert!(save(json!({"ante": 1})).unwrap_err().contains("ante_type"));
    let e = call("postflop_ladder", &json!({"handle": "unsaid", "line": "bet 50", "steps": [5]})).unwrap_err();
    assert!(e.contains("ante is not given"), "{e}");
    // A save that fails says nothing for the next one: no folder to write in (a file stands there), a precision there is none of.
    std::fs::write(d.join("a-file"), "x").unwrap();
    for wrong in [json!({"save": at("a-file/x.theta")}), json!({"precision": "f8"})] {
        assert!(save(with(&json!({"ante": 10, "ante_type": "regular"}), wrong.clone())).is_err(), "{wrong}");
        assert!(save(json!({})).unwrap_err().contains("ante is not given"), "{wrong}");
    }
    save(json!({"ante": 1, "ante_type": "bb_blind_first"})).unwrap();
    // Said now: again without it, the same again, another is refused.
    save(json!({})).unwrap();
    save(json!({"ante": 1, "ante_type": "bb_blind_first"})).unwrap();
    for other in [json!({"ante": 0}), json!({"ante": 2, "ante_type": "bb_blind_first"}), json!({"ante": 1, "ante_type": "regular"})] {
        assert!(save(other).unwrap_err().contains("does not change it"));
    }
    let opened = call("postflop_load", &json!({"file": at("later.theta"), "device": "cpu"})).unwrap();
    assert_eq!((&opened["spot"]["ante"], &opened["spot"]["ante_type"]), (&json!(1.0), &json!("bb_blind_first")));
    assert_eq!(opened["game_value"], solved["game_value"]);
}

/// A Fast spot that a save told its ante, solved on ("Exact") by a call that does not say it: what was typed has it too, in the spot's next file.
#[test]
fn exact_keeps_the_ante_a_save_told() {
    let d = TempDir::new("exact-keeps-the-ante");
    let mut a = with(&two(), json!({"handle": "told"}));
    ["max_iterations", "accuracy"].iter().for_each(|k| drop(a.as_object_mut().unwrap().shift_remove(*k)));
    call("postflop_solve", &with(&a, json!({"mode": "fast"}))).unwrap();
    let file = |n: &str| d.join(n).to_string_lossy().into_owned();
    call("postflop_save", &json!({"handle": "told", "save": file("fast.theta"), "ante": 1, "ante_type": "bb_blind_first"})).unwrap();
    let exact = call("postflop_solve", &a).unwrap();
    assert!(exact["run"]["continued_from"].is_u64(), "{}", exact["run"]);
    call("postflop_save", &json!({"handle": "told", "save": file("exact.theta")})).unwrap();
    let spot = &meta(&file("exact.theta")).0["settings"]["spot"];
    assert_eq!((&spot["ante"], &spot["ante_type"]), (&json!(1.0), &json!("bb_blind_first")), "{spot}");
    call("postflop_close", &json!({"handle": "told"})).unwrap();
}
