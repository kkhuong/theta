//! A call with three and more players says what it means or is refused by name: until 2026-12-27 an unknown name, a rake without a fraction, a seat of 1.9
//! or a cap of -1 was dropped or bent, and another game solved without a word.

use serde_json::{json, Value};
use theta_postflop::multiway::save::Index;

/// A river of three players at a table of four, under ICM.
fn spot() -> Value {
    json!({"board": "Kh9h5d2d8s", "pot": 12, "ante": 0, "bets": {"bet": [50, "a"], "raise": []}, "cap": 1, "bunching": "none", "players": [
        {"name": "a", "stack": 20, "range": "QQ+,AKs", "seat": 2, "invested": 4}, {"name": "b", "stack": 35, "range": "JJ,TT,AQs", "seat": 3, "invested": 4},
        {"name": "c", "stack": 60, "range": "99,88,KQs", "seat": 0, "invested": 4}],
        "table_stacks": [60, 40, 20, 35], "equity": {"model": "icm", "payouts": [50, 30, 20]}, "iterations": 20, "device": "cpu", "threads": 1})
}

/// `spot` with `value` at `path` ("players.0.seat"; null takes the name out).
fn with(spot: &Value, changes: &[(&str, Value)]) -> Value {
    let mut v = spot.clone();
    for (path, value) in changes {
        let (at, name) = path.rsplit_once('.').map_or(("", *path), |(a, n)| (a, n));
        let at = v.pointer_mut(&at.split('.').filter(|p| !p.is_empty()).map(|p| format!("/{p}")).collect::<String>()).unwrap();
        if value.is_null() {
            at.as_object_mut().unwrap().remove(name);
        } else {
            at[name] = value.clone();
        }
    }
    v
}

fn solve(v: &Value) -> Result<Value, String> {
    theta_api::call("postflop_solve_multiway", v).map(|o| o.json)
}

fn refused(changes: &[(&str, Value)], words: &[&str]) {
    match solve(&with(&spot(), changes)) {
        Ok(_) => panic!("{changes:?}: solved"),
        Err(e) => assert!(words.iter().all(|w| e.contains(w)), "{changes:?}: {e}"),
    }
}

#[test]
fn names_nobody_knows_are_refused_by_name_at_every_depth() {
    solve(&spot()).unwrap();
    let chip = ("equity", json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 1, "cpa": 2}}));
    let ko = json!({"model": "icm", "payouts": [50, 30], "bounty": {"type": "knockout", "amount": 5, "facto": 1}});
    let next = json!({"model": "fgs", "payouts": [50, 30], "next_level": {"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": 0, "antes": 1}});
    for (path, value, name) in [
        ("rakes", json!({"fraction": 0.05}), "rakes"),
        ("mode", json!("fast"), "mode"),
        ("equity.other_stack", json!([40]), "other_stack"),
        ("equity.rake", json!({"fraction": 0.05, "cap": 1}), "rake"),
        ("equity", chip.1, "cpa"),
        ("equity", ko, "facto"),
        ("equity", next, "antes"),
        ("caps", json!({"max_bets": 5}), "max_bets"),
        ("rake", json!({"fraction": 0.05, "caps": 1}), "caps"),
        ("players.1.invest", json!(4), "invest"),
        ("locks", json!([{"line": "", "player": "a", "strategy": {"x": "QQ"}, "until": 5}]), "until"),
    ] {
        refused(&[(path, value)], &["unknown field", &format!("`{name}`")]);
    }
    refused(&[("players.0.range", json!({"gtow": {}, "weight": 1}))], &["range"]);
    // (Names in `bets` may be players': the refusal lists them.)
    refused(&[("bets.alin", json!(true))], &["bets: unknown key \"alin\"", "a, b, c, flop"]);
    refused(&[("bets", json!({"river": {"bet": [50], "rais": [50]}}))], &["bets.river: unknown kind \"rais\""]);
    refused(&[("bets", json!({"a": {"rivr": {"bet": [50]}}}))], &["unknown key \"rivr\""]);
    refused(&[("players.0.bets", json!({"river": {"bet": [50]}}))], &["players[0].bets", "bets"]);
}

#[test]
fn numbers_and_words_are_never_bent() {
    for (path, value, words) in [
        ("rake", json!({"cap": 3}), &["missing field `fraction`"][..]),
        ("equity", json!({"model": "chip_ev", "rake": {"fraction": 0.05}}), &["equity", "missing field `cap`"]),
        ("equity", json!({"model": "chip_ev", "rake": {"cap": 3}}), &["equity", "missing field `fraction`"]),
        ("rake", json!({"fraction": 0.05, "type": "ful"}), &["ful"]),
        ("players.0.seat", json!(1.9), &["1.9"]),
        ("players.0.seat", json!(-1), &["-1"]),
        ("cap", json!(1.7), &["1.7"]),
        ("cap", json!(-1), &["-1"]),
        ("caps", json!({"max_raises_per_street": 1.5}), &["1.5"]),
        ("caps", json!({"max_raises_per_street": -1}), &["-1"]),
        ("caps", json!({"max_bet": -5}), &["-5"]),
        ("equity", json!({"model": "satellite", "seats": 2.6, "seat_value": 10}), &["2.6"]),
        ("equity", json!({"model": "satellite", "seats": 2, "seat_value": 10, "extra": [-1]}), &["extra"]),
        ("equity", json!({"model": "fgs", "payouts": [50, 30], "depth_3way": 1.7}), &["1.7"]),
        ("equity", json!({"model": "fgs", "payouts": [50, 30], "depth": 1.5}), &["1.5"]),
        ("equity", json!({"model": "fgs", "payouts": [50, 30], "next_level": {"at_depth": 1.7, "big_blind": 2, "small_blind": 1, "ante": 0}}), &["1.7"]),
        ("equity", json!({"model": "mtt_icm", "payouts": [50, 30], "other_stacks": [50], "other_bounty": -1}), &["equity.other_bounty must be at least 0"]),
        ("equity", json!({"model": "fgs", "payouts": [50, 30], "next_level": {"at_depth": 1, "big_blind": 4, "small_blind": 5, "ante": 0}}), &["next_level: small_blind (5) is larger than big_blind (4)"]),
        ("equity.bounty", json!({"type": "knockout", "amount": -30}), &["equity.bounty.amount must be at least 0"]),
        ("equity.bounty", json!({"type": "progressive", "bounties": [1, 1, -1, 1]}), &["equity.bounty.bounties.2 must be at least 0"]),
        ("players.0.sit_out", json!("yes"), &["yes"]),
        ("players.0.name", json!(7), &["7"]),
        ("bets.allin", json!("yes"), &["write \"a\" among the sizes"]),
        ("iterations", json!(10.5), &["10.5"]),
        ("iterations", json!(-1), &["-1"]),
        ("check_every", json!(2.5), &["2.5"]),
        ("threads", json!(-3), &["-3"]),
        ("isomorphism", json!("no"), &["no"]),
        ("low_memory", json!("yes"), &["yes"]),
        ("hand_evs", json!(1), &["1"]),
        ("round_to", json!(0), &["round_to"]),
        ("round_to", json!(-1), &["round_to"]),
        ("others", json!([25]), &["table_stacks", "others", "not both"]),
        ("table_stacks", json!([60, 40, 25, 35]), &["a has 20", "25 in table_stacks"]),
        ("table_stacks", Value::Null, &["seat", "table_stacks"]),
        ("players.2.invested", Value::Null, &["invested", "not for others"]),
        ("locks", json!([{"line": 3, "player": "a", "strategy": {"x": "QQ"}}]), &["3"]),
        ("locks", json!([{"line": "", "player": "a", "strategy": {"x": "QQ"}, "until_iteration": 1.5}]), &["1.5"]),
    ] {
        refused(&[(path, value)], words);
    }
    refused(&[("rake", json!({"fraction": 0.05, "cap": 3})), ("equity", json!({"model": "chip_ev", "rake": {"fraction": 0.1, "cap": 3}}))], &["different rakes"]);
}

/// Two players: `rake` and `equity.rake` that differ (until 2026-12-27 `rake` won); the same said twice is one, and a cash game's gives way to either.
#[test]
fn two_players_say_one_rake() {
    let two = |more: Value| {
        let mut v = json!({"board": "Kh9h5d2d8s", "pot": 12, "stack": 20, "ante": 0, "oop_range": "QQ+", "ip_range": "JJ,TT", "max_iterations": 5, "estimate_only": true, "rake": {"fraction": 0.05, "cap": 3}});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call("postflop_solve", &v)
    };
    let rake = |fraction: f64, cap: f64| json!({"model": "chip_ev", "rake": {"fraction": fraction, "cap": cap}});
    two(json!({"equity": rake(0.05, 3.0)})).unwrap();
    for other in [rake(0.1, 3.0), rake(0.05, 2.0)] {
        assert!(two(json!({"equity": other})).unwrap_err().contains("different rakes"));
    }
    assert!(two(json!({"rake": {"fraction": 0.05}, "equity": rake(0.05, 3.0)})).unwrap_err().contains("different rakes"));
    two(json!({"rake": null, "cash": "wa-1-3", "equity": rake(0.02, 1.0)})).unwrap();
}

/// Players with a `seat` are taken in any order: the one they act in is worked out from their places.
#[test]
fn players_with_a_seat_are_taken_in_any_order() {
    let seated = |seats: [usize; 3]| {
        let stacks = [60, 40, 20, 35];
        let mut v = spot();
        for (i, s) in seats.into_iter().enumerate() {
            (v["players"][i]["name"], v["players"][i]["seat"], v["players"][i]["stack"]) = (json!(["a", "b", "c", "d"][s]), json!(s), json!(stacks[s]));
        }
        let answer = solve(&v).unwrap_or_else(|e| panic!("{seats:?}: {e}"));
        answer["players"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect::<String>()
    };
    // (Seat 2 is the small blind, or the button after a dead small blind where it is listed last.)
    for (seats, as_they_act) in [([2, 3, 0], "cda"), ([2, 0, 1], "cab"), ([3, 0, 1], "dab"), ([3, 0, 2], "dac"), ([3, 1, 0], "dab"), ([0, 1, 3], "dab"), ([3, 2, 0], "cda")] {
        assert_eq!(seated(seats), as_they_act, "{seats:?}");
    }
    refused(&[("players.0.seat", json!(4))], &["no seat 4 in table_stacks"]);
}

/// Who pays the ante is in the file's list, and the next hands of FGS are played by it.
#[test]
fn who_pays_the_ante_reaches_the_next_hands() {
    let worth = |kind: &str| {
        let v = with(&spot(), &[("small_blind", json!(1)), ("big_blind", json!(2)), ("ante", json!(2)), ("ante_type", json!(kind)), ("equity", json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}))]);
        let list = theta_api::postflop::multiway::inputs::of_call(&v).unwrap();
        (json!(list)["ante_type"].clone(), theta_api::postflop::multiway::inputs::worth_of_the_pot(&list).unwrap())
    };
    let [all, after, before] = ["regular", "bb_blind_first", "bb_ante_first"].map(worth);
    assert_eq!([&all.0, &after.0, &before.0], ["every_player", "big_blind_blind_first", "big_blind_ante_first"]);
    assert!(all.1 != after.1 && all.1 != before.1, "{:?} {:?}", all.1, after.1);
}

/// Who put what into the pot, not said: equal shares, and the answer says so.
#[test]
fn a_pot_nobody_said_the_shares_of_came_from_everybody_equally() {
    let bare = with(&spot(), &[("players.0.invested", Value::Null), ("players.1.invested", Value::Null), ("players.2.invested", Value::Null), ("equity.bounty", json!({"type": "knockout", "amount": 5}))]);
    let (said, bare) = (solve(&with(&spot(), &[("equity.bounty", json!({"type": "knockout", "amount": 5}))])).unwrap(), solve(&bare).unwrap());
    assert_eq!(said["players"], bare["players"]);
    assert!(said["warnings"].is_null(), "{}", said["warnings"]);
    assert_eq!(bare["warnings"][0]["code"], "invested_not_given", "{}", bare["warnings"]);
    // Chips are worth the same whoever put them in.
    let chips = with(&spot(), &[("equity", Value::Null), ("players.0.invested", Value::Null)]);
    assert!(solve(&chips).unwrap()["warnings"].is_null());
}

/// The list of a file has the amounts that were typed, thirds too, and opens as the game that was solved.
#[test]
fn a_typed_third_is_in_the_file_as_typed() {
    let dir = theta_runtime::tempdir::TempDir::new("theta-thirds");
    let path = dir.path().join("a.theta");
    let third = 100.0 / 3.0;
    for (more, rake) in [(json!(null), json!({"fraction": 0.05, "cap": 1.0 / 3.0})), (json!({"model": "icm", "payouts": [50, 30, 20]}), Value::Null)] {
        let v = with(&spot(), &[("equity", more), ("table_stacks", Value::Null), ("pot", json!(third)), ("save", json!(path)), ("caps", json!({"max_bet": third})), ("rake", rake.clone()),
            ("players", json!([json!({"name": "a", "stack": third, "range": "QQ+,AKs"}), json!({"name": "b", "stack": 35, "range": "JJ,TT,AQs"}), json!({"name": "c", "stack": 60, "range": "99,88,KQs"})]))]);
        let solved = solve(&v).unwrap();
        let list = Index::read_file(path.to_str().unwrap()).unwrap().meta["settings"]["inputs"].clone();
        assert_eq!([&list["tree"]["pot"], &list["tree"]["stacks"][0], &list["tree"]["caps"]["max_bet"], &list["rake"]["cap"]], [&json!(third), &json!(third), &json!(third), &rake["cap"]], "{list}");
        let opened = theta_api::call("postflop_load_multiway", &json!({"file": path})).unwrap().json;
        assert_eq!(opened["players"][0]["ev"], solved["players"][0]["ev"]);
    }
}

/// A list where an object belongs is no object, whoever is asked: serde reads it by the order of the fields. (But a street's sizes alone are its bets.)
#[test]
fn a_list_is_no_object() {
    for (path, value) in [
        ("bets", json!([33, 75])), ("players", json!([["a", 20, "QQ+"], ["b", 20, "JJ"]])), ("rake", json!([0.05, 3])), ("caps", json!([5])),
        ("equity", json!(["icm", [50, 30, 20]])), ("equity.bounty", json!(["knockout", 5])), ("locks", json!([["", "a", {"x": "QQ"}]])),
    ] {
        let e = solve(&with(&spot(), &[(path, value.clone())])).unwrap_err();
        assert!(e.contains("an object with names is needed"), "{path} {value}: {e}");
    }
    let two = json!({"board": "Kh9h5d2d8s", "pot": 12, "stack": 20, "ante": 0, "oop_range": "QQ+", "ip_range": "JJ,TT", "max_iterations": 2, "estimate_only": true});
    theta_api::call("postflop_solve", &two).unwrap();
    for (name, value) in [("rake", json!([0.05, 3])), ("caps", json!([5])), ("table", json!([[20, 20]])), ("equity", json!(["icm", [50, 30, 20]]))] {
        let e = theta_api::call("postflop_solve", &with(&two, &[(name, value)])).map(|_| ()).unwrap_err();
        assert!(e.contains("an object with names is needed"), "{name}: {e}");
    }
}

/// What `bunching` says and nobody reads is refused by name; a file that kept such a name opens as it was solved.
#[test]
fn unknown_names_of_the_folded_players_are_refused() {
    let two = json!({"board": "Kh9h5d2d8s", "pot": 12, "stack": 20, "ante": 0, "oop_range": "QQ+", "ip_range": "JJ,TT", "max_iterations": 2, "device": "cpu"});
    let three = with(&spot(), &[("equity", Value::Null)]);
    let good = json!({"folded": [{"seat": "HJ", "range": "22+,A2s+"}], "method": "marginal", "counting": "auto"});
    let dir = theta_runtime::tempdir::TempDir::new("bunching-names");
    let at = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
    for (op, v, load) in [("postflop_solve", &two, "postflop_load"), ("postflop_solve_multiway", &three, "postflop_load_multiway")] {
        let ask = |b: Value| theta_api::call(op, &with(v, &[("bunching", b), ("save", json!(at("a.theta")))])).map(|_| ());
        for (b, words) in [
            (json!({"folded": [{"seat": "HJ", "range": "22+", "weigth": 0.5}]}), "bunching.folded[0]: unknown field `weigth`"),
            (json!({"folded": [{"seat": "HJ", "range": "22+"}], "methd": "exact"}), "bunching: unknown field `methd`"),
            (json!({"folded": [{"seat": 3, "range": "22+"}]}), "seat"),
            (json!({"from_preflop": {"file": "x.theta", "nod": 1}}), "bunching.from_preflop: unknown field `nod`"),
            (json!({"method": "none", "reson": "x"}), "bunching: unknown field `reson`"),
        ] {
            let e = ask(b.clone()).unwrap_err();
            assert!(e.contains(words), "{op} {b}: {e}");
        }
        ask(good.clone()).unwrap();
        // A file with one is refused too.
        for (put, words) in [("/settings/spot/bunching", "bunching: unknown field `zzz`"), ("/settings/spot/bunching/folded/0", "bunching.folded[0]: unknown field `zzz`")] {
            let bad = theta_runtime::stored::mangled::meta(&std::fs::read(at("a.theta")).unwrap(), |m| m.pointer_mut(put).unwrap()["zzz"] = json!(0.5));
            std::fs::write(at("bad.theta"), bad).unwrap();
            let e = theta_api::call(load, &json!({"file": at("bad.theta")})).unwrap_err();
            assert!(e.contains(words), "{op}: {e}");
        }
    }
}

/// A file, or a call, with folded players and a board that is no flop is refused, as is a file of rules nobody knows (until 2026-12-27 the first ended in a
/// panic, and the second opened under chip EV).
#[test]
fn a_short_board_is_refused() {
    let dir = theta_runtime::tempdir::TempDir::new("short-board");
    let at = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
    let folds = json!({"folded": [{"seat": "HJ", "range": "22+,A2s+"}], "method": "marginal"});
    let two = json!({"board": "Kh9h5d2d8s", "pot": 12, "stack": 20, "ante": 0, "oop_range": "QQ+", "ip_range": "JJ,TT", "bets": {"river": {"bet": "50", "raise": ""}}, "max_iterations": 2, "device": "cpu", "bunching": folds, "save": at("two.theta")});
    let three = with(&spot(), &[("equity", Value::Null), ("bunching", folds), ("save", json!(at("three.theta")))]);
    for (op, v, load, file) in [("postflop_solve", &two, "postflop_load", "two.theta"), ("postflop_solve_multiway", &three, "postflop_load_multiway", "three.theta")] {
        theta_api::call(op, v).unwrap();
        let whole = std::fs::read(at(file)).unwrap();
        let opened = |field: &str, value: &str| {
            std::fs::write(at("changed.theta"), theta_runtime::stored::mangled::meta(&whole, |m| *m["settings"]["inputs"].pointer_mut(field).unwrap() = json!(value))).unwrap();
            theta_api::call(load, &json!({"file": at("changed.theta")})).map(|_| ())
        };
        opened("/tree/board", "Kh9h5d2d8s").unwrap();
        for board in ["", "Kh", "Kh9h", "Kh9h5d2d8s3c"] {
            assert!(opened("/tree/board", board).unwrap_err().contains("3 to 5"), "{op}: {board}");
            let mut call = v.clone();
            call["board"] = json!(board);
            theta_api::call(op, &call).map(|_| ()).unwrap_err();
        }
        assert!(opened("/tree/board", "K\u{e9}h").unwrap_err().contains("Write the board like Kh7d2c."), "{op}");
    }
}

/// A hand that the others' ranges leave no deal for has no EV, in the players' lists as at a decision: 0 would read as a hand that breaks even.
#[test]
fn a_hand_that_cannot_be_dealt_has_no_ev() {
    let player = |name: &str, range: &str| json!({"name": name, "stack": 20, "range": range});
    let spot = json!({"board": "Qh9c5d2s7h", "pot": 9, "players": [player("a", "AsAh,KsKh"), player("b", "AdAc,KdKc"), player("c", "AsKs,AhKd,JJ")],
        "bets": {"bet": [50, "a"], "raise": ["a"]}, "iterations": 20, "device": "cpu", "threads": 1, "bunching": "none", "hand_evs": true, "detail_depth": 3, "cache": false});
    let answer = solve(&spot).unwrap();
    let of_c = &answer["players"][2]["hand_evs"];
    assert!(of_c.as_object().unwrap().iter().all(|(hand, ev)| ev.is_null() == (hand == "AsKs")), "{of_c}");
    let decision = answer["nodes"].as_array().unwrap().iter().find(|n| n["player"] == "c").unwrap();
    assert!(decision["hand_ev"]["AsKs"].is_null() && decision["hand_ev"]["AhKd"].is_number(), "{}", decision["hand_ev"]);
}

#[test]
fn a_line_that_is_not_there_is_refused_before_the_solve() {
    // Far more iterations than the test would wait for.
    let long = [("iterations", json!(50_000_000)), ("target_exploitability", json!(0)), ("cache", json!(false))];
    for (line, says) in [("x,x", "no action 'x,x'"), ("x-x-x-x", "past the end")] {
        let refused = solve(&with(&with(&spot(), &long), &[("lines", json!([line]))])).unwrap_err();
        assert!(refused.contains(says), "{refused}");
    }
    let third = solve(&with(&spot(), &[("lines", json!(["x-x"]))])).unwrap();
    assert_eq!(third["lines"][0]["player"], "c");
}

/// Rake belongs to cash games, prizes to tournaments: a call with both was solved without a word.
#[test]
fn a_tournament_with_prizes_has_no_rake() {
    let (rake, icm) = (json!({"fraction": 0.05, "cap": 3}), json!({"model": "icm", "payouts": [50, 30, 20]}));
    let two = json!({"board": "Kh9h5d2d8s", "pot": 12, "stack": 20, "ante": 0, "oop_range": "QQ+", "ip_range": "JJ,TT", "max_iterations": 2, "device": "cpu", "table": {"stacks": [20, 20], "other_stacks": [30]}});
    let mut spot = with(&two, &[("rake", rake.clone()), ("equity", icm.clone())]);
    let both = [("postflop_solve", spot.clone()), ("postflop_solve_multiway", with(&self::spot(), &[("rake", rake.clone()), ("equity", icm)])), ("postflop_report", {
        spot.as_object_mut().unwrap().remove("board");
        json!({"spot": spot, "flops": ["Kh9h5d"]})
    })];
    for (op, args) in both {
        let e = theta_api::call(op, &args).map(|o| o.json).unwrap_err();
        assert!(e.contains("Rake is for cash games; a tournament with prizes has none."), "{op}: {e}");
    }
    theta_api::call("postflop_solve", &with(&two, &[("rake", rake), ("table", Value::Null)])).unwrap();
}

/// A board is written with spaces or without, never with commas; its cards are counted by who reads it.
#[test]
fn a_board_has_one_way_to_be_written() {
    let at = |board: &str| {
        theta_api::call("postflop_solve", &json!({"board": board, "pot": 12, "stack": 12, "ante": 0, "oop_range": "QQ", "ip_range": "JJ", "estimate_only": true, "device": "cpu"})).map(|o| o.json)
    };
    assert!(at("Kh,7d,2c,5s").unwrap_err().contains("Write the board like Kh7d2c."));
    assert_eq!(at("Kh 7d 2c 5s").unwrap()["iterations"], at("Kh7d2c5s").unwrap()["iterations"]);
}
