//! A hand the solver never updated at a decision has no strategy there. Until 2026-12-31 it was shown as every action equally often,
//! which reads like a real mix: 83 of 169 hands in the average rare spot of `docs/design/finish_rare_spots_2026-12-29.md`. HRC mode still
//! shows that, as HRC does (the goldens hold it to that); here the mode is the fixed one, and process-wide.

use serde_json::{json, Value};
use theta_preflop::hands::{class_name, class_weight, NUM_CLASSES};
use theta_preflop::mc::aimed::SOLVED_VISITS;
use theta_runtime::tempdir::TempDir;

mod rare_hand;
use rare_hand::{decisions, hand};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args)
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .json
}

fn close(a: &Value, b: f64) -> bool {
    a.as_f64().is_some_and(|a| (a - b).abs() < 1e-6)
}

#[test]
fn a_hand_that_learnt_nothing_has_no_strategy_and_no_part_in_the_averages() {
    let dir = TempDir::new("unsolved");
    let file = dir.file("hand.theta");
    let answer = call(
        "nash",
        hand(json!({"full": true, "detail": ["reach"], "save": file})),
    );
    // What the store itself has: per hand two regrets, their weight, two sums, behind the count of updates.
    let raw = call("load", json!({"path": file, "raw": true}));
    let stored: Vec<&Value> = decisions(&raw).collect();
    let (mut parts, mut whole, mut none) = (0, 0, 0);
    for (d, raw) in decisions(&answer).zip(stored) {
        let values = raw["data"]["values"].as_array().unwrap();
        // (Equal sums: none, or a hand that only ever played as every hand does before it learnt anything.)
        let has_played = |h: usize| values[1 + 5 * h + 3] != values[1 + 5 * h + 4];
        let missing: Vec<usize> = (0..NUM_CLASSES).filter(|&h| !has_played(h)).collect();
        let (reach, path) = (d["reach"].as_array().unwrap(), &d["path"]);
        for a in d["actions"].as_array().unwrap() {
            let strategy = a["strategy"].as_array().unwrap();
            assert!(
                (0..NUM_CLASSES).all(|h| strategy[h].is_null() == missing.contains(&h)),
                "{path}: null where nothing that was learnt was ever played"
            );
            let solved = || (0..NUM_CLASSES).filter(|h| !missing.contains(h));
            let combos: f64 = solved().map(|h| class_weight(h) as f64).sum();
            let mean = solved()
                .map(|h| strategy[h].as_f64().unwrap() * class_weight(h) as f64)
                .sum::<f64>()
                / combos;
            assert!(
                if combos > 0.0 {
                    close(&a["frequency"], mean)
                } else {
                    a["frequency"].is_null()
                },
                "{path}: {} for {mean}",
                a["frequency"]
            );
            let taken: f64 = solved()
                .map(|h| {
                    strategy[h].as_f64().unwrap()
                        * class_weight(h) as f64
                        * reach[h].as_f64().unwrap()
                })
                .sum();
            assert!(
                close(&a["combos"], taken),
                "{path}: {} for {taken} combos",
                a["combos"]
            );
        }
        let of_range = |hands: &mut dyn Iterator<Item = usize>| {
            hands
                .map(|h| reach[h].as_f64().unwrap() * class_weight(h) as f64)
                .sum::<f64>()
        };
        match missing.len() {
            0 => {
                assert!(d.get("unsolved").is_none(), "{path}");
                none += 1;
            }
            n => {
                let share =
                    of_range(&mut missing.iter().copied()) / of_range(&mut (0..NUM_CLASSES));
                assert!(
                    close(&d["unsolved"]["share"], share),
                    "{path}: {} for {share}",
                    d["unsolved"]
                );
                let said =
                    theta_preflop::range::parse_range(d["unsolved"]["hands"].as_str().unwrap())
                        .unwrap();
                assert_eq!(
                    (0..NUM_CLASSES)
                        .filter(|&h| said[h] > 0.0)
                        .collect::<Vec<_>>(),
                    missing,
                    "{path}"
                );
                *(if n == NUM_CLASSES {
                    &mut whole
                } else {
                    &mut parts
                }) += 1;
            }
        }
    }
    assert!(
        parts > 20 && whole > 0 && none > 5,
        "the hand has decisions of every kind: {parts} in part, {whole} not at all, {none} solved"
    );
}

/// A decision reached less than 0.1 % of the time has one of two marks, by its visits; every other one has none.
#[test]
fn a_rare_decision_is_not_solved_yet_or_a_rare_line() {
    let plain = call("nash", hand(json!({})));
    let rare = decisions(&plain)
        .find(|d| d["mark"] == "not_solved_yet")
        .expect("a rare decision");
    let answer = call(
        "nash",
        hand(json!({"solve_branch": {"node": rare["path"], "iterations": 2 * SOLVED_VISITS}})),
    );
    let mut seen = std::collections::BTreeMap::new();
    for d in decisions(&answer) {
        let mark = match (
            d["reached"].as_f64().unwrap() < 0.001,
            d["visits"].as_u64().unwrap() < SOLVED_VISITS,
        ) {
            (false, _) => None,
            (true, true) => Some("not_solved_yet"),
            (true, false) => Some("rare_line"),
        };
        assert_eq!(
            d["mark"].as_str(),
            mark,
            "{}: {} visits",
            d["path"],
            d["visits"]
        );
        *seen.entry(mark).or_insert(0) += 1;
    }
    assert!(seen.len() == 3, "{seen:?}");
}

/// Every way to look at the file says what the solve said: loaded, read decision by decision, in 16 bits, as a viewer save.
#[test]
fn every_file_keeps_which_hands_and_how_many_visits() {
    let dir = TempDir::new("unsolved-files");
    let [file, small, viewer] = ["hand.theta", "small.theta", "view.hrcv"].map(|n| dir.file(n));
    let solved = call("nash", hand(json!({"save": file, "save_viewer": viewer})));
    call(
        "convert",
        json!({"input": file, "output": small, "precision": "strategy16"}),
    );
    let paths: Vec<&str> = decisions(&solved)
        .map(|d| d["path"].as_str().unwrap())
        .collect();
    // (A viewer save has never said how often a line is reached, so it has no marks.)
    let views = [
        ("loaded", json!({"path": file})),
        (
            "lazy",
            json!({"path": file, "lazy": true, "nodes": {"open": paths, "depth": 0}}),
        ),
        ("16 bits", json!({"path": small})),
        (
            "16 bits, lazy",
            json!({"path": small, "lazy": true, "nodes": {"open": paths, "depth": 0}}),
        ),
        ("viewer save", json!({"path": viewer})),
    ];
    for (name, args) in views {
        let shown = call("load", args);
        let mut seen = 0;
        for d in decisions(&shown) {
            let was = decisions(&solved).find(|w| w["path"] == d["path"]).unwrap();
            assert_eq!(
                (&d["visits"], &d["unsolved"]["hands"]),
                (&was["visits"], &was["unsolved"]["hands"]),
                "{name}: {}",
                d["path"]
            );
            if name != "viewer save" {
                assert_eq!(d["mark"], was["mark"], "{name}: {}", d["path"]);
            }
            if let Some(share) = was["unsolved"]["share"].as_f64() {
                let is = d["unsolved"]["share"].as_f64().unwrap();
                assert!(
                    (is - share).abs() < 1e-3,
                    "{name}: {}: {is} for {share}",
                    d["path"]
                );
                seen += 1;
            }
        }
        assert!(seen > 20, "{name}: {seen}");
    }
}

#[test]
fn exports_have_no_mix_for_it() {
    let dir = TempDir::new("unsolved-exports");
    let file = dir.file("hand.theta");
    let solved = call("nash", hand(json!({"save": file, "full": true})));
    let part = |d: &&Value| {
        d["unsolved"]["share"]
            .as_f64()
            .is_some_and(|s| s > 0.0 && s < 0.9)
    };
    let d = decisions(&solved)
        .filter(|d| d["path"] != "[]")
        .find(part)
        .expect("a decision solved in part");
    let strategy = d["actions"][1]["strategy"].as_array().unwrap();
    let missing: Vec<String> = (0..NUM_CLASSES)
        .filter(|&h| strategy[h].is_null())
        .map(class_name)
        .collect();
    let export = |format: &str| {
        let out = call(
            "load",
            json!({"path": file, "nodes": {"depth": 0}, "export": {"format": format, "node": d["path"], "action": 1}}),
        );
        out["export"]["content"].as_str().unwrap().to_string()
    };
    let csv = export("csv");
    for line in csv.lines().skip(1) {
        let (hand, rest) = line.split_once(',').unwrap();
        assert_eq!(
            rest.starts_with("n/a"),
            missing.iter().any(|m| m == hand),
            "{line}"
        );
    }
    let html = export("html");
    let said = html
        .split("Not solved (n/a below): ")
        .nth(1)
        .expect("the page names them")
        .split('<')
        .next()
        .unwrap();
    let mut named: Vec<&str> = said.split(' ').collect();
    named.reverse();
    assert_eq!(named, missing);
    let archive = call("json_export", json!({"path": file, "threshold": 0}));
    let nulls = archive["files"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(Value::as_str)
        .filter(|t| t.contains("null"))
        .count();
    assert!(
        nulls > 0,
        "a hand without a strategy has null in \"played\""
    );
    for text in archive["files"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(Value::as_str)
    {
        let v: Value = serde_json::from_str(text).unwrap();
        for (hand, h) in v["hands"].as_object().into_iter().flatten() {
            let (played, evs) = (
                h["played"].as_array().unwrap(),
                h["evs"].as_array().unwrap(),
            );
            assert_eq!(played[0].is_null(), evs[0].is_null(), "{hand}: {h}");
        }
    }
    let stats = call(
        "line_stats",
        json!({"path": file, "node": d["path"], "hands": 200}),
    );
    assert!(
        close(
            &stats["unsolved"]["share"],
            d["unsolved"]["share"].as_f64().unwrap()
        ),
        "{} for {}",
        stats["unsolved"],
        d["unsolved"]
    );
}

/// A nodelock on every hand is a strategy, however few deals came by.
#[test]
fn a_nodelocked_hand_is_not_unsolved() {
    let lock = json!([{"node": 0, "action": 1, "range": "AA"}, {"node": "R1242.5, C987.5, C1237.5", "action": 1, "range": "AA:0.5"}]);
    let answer = call(
        "nash",
        hand(json!({"iterations": 10, "locks": lock, "full": true})),
    );
    for path in ["[]", "[R1242.5, C987.5, C1237.5]"] {
        let d = decisions(&answer)
            .find(|d| d["path"] == path)
            .unwrap_or_else(|| {
                panic!(
                    "{path} of {:?}",
                    decisions(&answer)
                        .map(|d| &d["path"])
                        .take(9)
                        .collect::<Vec<_>>()
                )
            });
        assert!(
            d.get("unsolved").is_none() && d["actions"][1]["strategy"][0] == 0.0,
            "{path}"
        );
    }
}

/// After the flop of a whole hand a decision keeps no average per bucket: a bucket whose regrets are all 0 has learned nothing.
#[test]
fn after_the_flop_too() {
    let answer = call(
        "nash",
        json!({
            "stacks": [1500, 1500], "small_blind": 50, "big_blind": 100, "ante": 0, "engine": "monte_carlo", "abstraction": "classes",
            "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}, "postflop": {"type": "basic"},
            "iterations": 2000, "seed": 1, "threads": 1, "cache": false, "device": "cpu", "full": true,
        }),
    );
    let mut late = decisions(&answer)
        .filter(|d| d["street"].as_u64() > Some(0))
        .peekable();
    assert!(late.peek().is_some());
    let (mut never, mut some) = (0, 0);
    for d in late {
        let nulls = d["actions"][0]["strategy"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x.is_null())
            .count();
        assert_eq!(nulls > 0, d.get("unsolved").is_some(), "{}", d["path"]);
        if d["visits"] == 0 {
            assert!(
                nulls == NUM_CLASSES
                    && d["actions"][0]["frequency"].is_null()
                    && d["unsolved"]["share"] == 1.0,
                "{}",
                d["path"]
            );
            never += 1;
        } else if nulls < NUM_CLASSES {
            some += 1;
        }
    }
    assert!(
        never > 0 && some > 0,
        "{never} never reached, {some} solved in part"
    );
}
