//! How finely a new hand is counted (`theta_preflop::grain::SMALLEST_OF_BIG_BLIND`), and that a file keeps the grain its hand was solved in, whatever a
//! new hand of today gets: each file here is written in one of the three grains (`parts_of_a_chip`), so that two of them are always of another choice.

use serde_json::{json, Value};
use theta_preflop::grain::Grain;
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    std::env::set_var("THETA_COMPAT", "fixed");
    let mut args = args.clone();
    if ["nash", "postflop_solve", "postflop_solve_multiway"].contains(&op) {
        args["cache"] = json!(false);
    }
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op} {args}: {e}")).json
}

fn with(mut a: Value, b: Value) -> Value {
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

/// The grain of a new hand with a big blind of 1 whose amounts hundredths hold.
fn new_hand() -> Grain {
    Grain::for_hand(&[1.0, 0.5, 40.0], Some(1.0))
}

/// Six equal stacks of 10 big blinds, two seats: a pot of 60 that several share. In big blinds it is the hand in chips, to the bit, by both engines.
#[test]
fn a_satellite_in_big_blinds_is_the_one_in_chips() {
    for engine in [json!({"engine": "enumerated", "iterations": 30}), json!({"engine": "monte_carlo", "iterations": 4000, "threads": 1, "seed": 5, "max_active": 6})] {
        let hand = |one: f64| {
            let args = json!({"stacks": [10.0 * one, 7.5 * one, 10.0 * one, 10.0 * one, 10.0 * one, 10.0 * one], "big_blind": one, "small_blind": 0.5 * one, "ante": 0.1 * one, "ante_type": "regular",
                "equity": {"model": "satellite", "seats": 2, "seat_value": 100}, "tree": {"type": "push_fold"}});
            call("nash", &with(args, engine.clone()))
        };
        let (blinds, chips) = (hand(1.0), hand(100.0));
        assert_eq!((&blinds["ev"], &blinds["start_equity"]), (&chips["ev"], &chips["start_equity"]), "{engine}");
    }
}

/// A 3-bet of 2.3 times 2.25 is 5.175: 5.18 in hundredths.
fn hand(parts: i64) -> Value {
    json!({"stacks": [40, 40, 40], "big_blind": 1, "small_blind": 0.5, "ante": 0.1, "ante_type": "regular", "parts_of_a_chip": parts,
        "engine": "monte_carlo", "iterations": 3000, "threads": 1, "seed": 3, "max_active": 2,
        "tree": {"type": "general", "sizes_open_bu": "2.25bb", "sizes_3bet_bb_vs_other": "2.3x", "sizes_3bet_sb_vs_other": "2.3x"}})
}

fn three_bet(answer: &Value) -> String {
    let text = answer["nodes"].to_string();
    let found: Vec<&str> = ["R5.175", "R5.18"].into_iter().filter(|r| text.contains(&format!("\"{r}\""))).collect();
    assert_eq!(found.len(), 1, "{found:?} in {}", &text[..text.len().min(600)]);
    found[0].into()
}

#[test]
fn a_preflop_file_keeps_its_grain() {
    let dir = TempDir::new("finer-unit");
    for grain in Grain::ALL {
        let bet = if grain == Grain::ONE { "R5.18" } else { "R5.175" };
        for ext in ["theta", "hrcz"] {
            let path = dir.join(format!("{}.{ext}", grain.per_chip())).to_string_lossy().into_owned();
            let solved = call("nash", &with(hand(grain.per_chip()), json!({"save": path})));
            let nodes = json!({"nodes": {"open": ["[]"], "depth": 3}});
            // Opened and shown, by its first bytes too; and solved on, which it is saved with again.
            let opened = call("load", &with(json!({"path": path}), nodes.clone()));
            assert_eq!(three_bet(&opened), bet, "{path}");
            assert_eq!(three_bet(&call("load", &with(json!({"path": path, "lazy": true}), nodes.clone()))), bet);
            let on = dir.join(format!("{}-on.{ext}", grain.per_chip())).to_string_lossy().into_owned();
            assert_eq!(three_bet(&call("load", &with(json!({"path": path, "iterations": 500, "threads": 1, "save": on}), nodes.clone()))), bet);
            // Its settings solve the same hand again; they name the grain where a new hand gets another.
            for file in [&path, &on] {
                let again = call("hand_config", &json!({"path": file}))["nash"].clone();
                let named = (grain != new_hand()).then_some(grain.per_chip());
                assert_eq!(again["parts_of_a_chip"].as_i64(), named, "{file}");
                let run = json!({"iterations": 3000, "threads": 1, "seed": 3});
                assert_eq!(call("nash", &with(again, run))["ev"], solved["ev"], "{file}");
            }
        }
    }
}

/// The exact engine's own files.
#[test]
fn an_exact_file_keeps_its_grain() {
    let dir = TempDir::new("finer-unit-exact");
    for grain in Grain::ALL {
        let path = dir.join(format!("{}.theta", grain.per_chip())).to_string_lossy().into_owned();
        let args = json!({"stacks": [10, 7, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "parts_of_a_chip": grain.per_chip(), "iterations": 20,
            "equity": {"model": "satellite", "seats": 1, "seat_value": 100}, "tree": {"type": "push_fold"}});
        let solved = call("nash", &with(args, json!({"save": path})));
        assert_eq!(call("load", &json!({"path": path}))["ev"], solved["ev"]);
        let again = call("hand_config", &json!({"path": path}))["nash"].clone();
        assert_eq!(again["parts_of_a_chip"].as_i64(), (grain != new_hand()).then_some(grain.per_chip()));
        assert_eq!(call("nash", &with(again, json!({"iterations": 20})))["ev"], solved["ev"]);
    }
}

/// Equal hands on the board's straight: a pot of 10 split by three.
#[test]
fn a_multiway_file_keeps_its_grain() {
    let dir = TempDir::new("finer-unit-multiway");
    let player = |range: &str| json!({"stack": 5, "invested": 10.0 / 4.0, "range": range});
    let spot = json!({"board": "Tc Jd Qh Ks As", "pot": 7.5, "players": [player("22,33"), player("44,55"), player("66,77")], "small_blind": 0.5, "big_blind": 1, "ante": 0,
        "equity": {"model": "satellite", "seats": 1, "seat_value": 100}, "bets": {"bet": [33], "raise": [], "allin": true}, "iterations": 20, "device": "cpu", "threads": 1});
    let evs = |v: &Value| v["players"].as_array().unwrap().iter().map(|p| p["ev"].clone()).collect::<Vec<_>>();
    for grain in Grain::ALL {
        let path = dir.join(format!("{}.theta", grain.per_chip())).to_string_lossy().into_owned();
        let solved = call("postflop_solve_multiway", &with(spot.clone(), json!({"parts_of_a_chip": grain.per_chip(), "save": path})));
        let opened = call("postflop_load_multiway", &json!({"file": path}));
        assert_eq!(evs(&opened), evs(&solved));
        let again = &opened["spot"];
        assert_eq!(again["parts_of_a_chip"].as_i64(), (grain != new_hand()).then_some(grain.per_chip()), "{again}");
        assert_eq!(evs(&call("postflop_solve_multiway", &with(again.clone(), json!({"iterations": 20, "device": "cpu", "threads": 1})))), evs(&solved));
    }
}

/// Two players and a tournament's table.
#[test]
fn a_two_way_file_keeps_its_grain() {
    let dir = TempDir::new("finer-unit-two-way");
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 2.01, "stack": 10, "small_blind": 0.5, "big_blind": 1, "ante": 0, "oop_range": "AA,QQ,T8s", "ip_range": "KK,AK,JTs", "bets": {"river": {"bet": "75"}},
        "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [10, 10], "other_stacks": [1]}, "max_iterations": 20, "accuracy": 0.01, "threads": 1});
    let fold = |answer: &Value| call("postflop_node", &json!({"handle": answer["handle"], "line": ""}))["icm_units"]["fold_value"].clone();
    let mut seen = vec![];
    for grain in Grain::ALL {
        let args = with(spot.clone(), json!({"parts_of_a_chip": grain.per_chip()}));
        let solved = call("postflop_solve", &args);
        seen.push(fold(&solved));
        let path = dir.join(format!("{}.theta", grain.per_chip())).to_string_lossy().into_owned();
        call("postflop_save", &json!({"handle": solved["handle"], "save": path}));
        let opened = call("postflop_load", &json!({"file": path}));
        assert_eq!(fold(&opened), fold(&solved), "{path}");
        let again = &opened["spot"];
        assert_eq!(again["parts_of_a_chip"].as_i64(), (grain != new_hand()).then_some(grain.per_chip()), "{path}");
        assert_eq!(fold(&call("postflop_solve", again)), fold(&solved), "{path}");
    }
    assert_ne!(seen[0], seen[1], "half of 2.01 is no whole hundredth: the test tells the grains apart");
}

/// Hand histories of a hand in big blinds have two decimals, as sites write them, and every pot adds up.
#[test]
fn histories_stay_in_hundredths() {
    let dir = TempDir::new("finer-unit-histories");
    let path = dir.join("hand.theta").to_string_lossy().into_owned();
    let mut args = hand(100);
    args.as_object_mut().unwrap().remove("parts_of_a_chip");
    call("nash", &with(args, json!({"save": path})));
    let out = call("hand_histories", &json!({"path": path, "hands": 400, "batch_size": 400, "rng_state": [1, 2, 3, 4], "first_hand": 1, "tournament": 1, "date": "2026/01/02 03:04:05 UTC"}));
    let text = out["text"].as_str().unwrap();
    assert!(text.contains(" to 5.18"), "the 3-bet of 5.175");
    let mut hands = 0;
    for hand in text.split("\n\n").filter(|h| h.contains("Total pot")) {
        // "BU collected 4.5 from pot", "Total pot 4.5 | Rake 0".
        let amounts = |words: &str| hand.lines().filter_map(|l| l.split_once(words)?.1.split(' ').next()?.parse().ok()).map(|x| Grain::ONE.units(x)).sum::<i64>();
        for number in hand.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(|w| w.split_once('.')) {
            assert!(number.1.len() <= 2, "{number:?} in\n{hand}");
        }
        assert_eq!(amounts(" collected "), amounts("Total pot "), "{hand}");
        hands += 1;
    }
    assert!(hands > 300, "{hands}");
}
