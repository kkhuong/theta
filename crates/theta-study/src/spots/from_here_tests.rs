use super::*;
use crate::spots::solved_turn::solved_turn;
use crate::spots::{cfr_parked, exploit};

/// A turn spot that was to be solved to 0.1 % and ended after `iterations`, its handle.
fn turn(iterations: u64, more: Value) -> String {
    solved_turn(None, 0.1, iterations, more)
}

fn run(operation: fn(&Value) -> Result<Output, Error>, args: Value) -> Result<Value, String> {
    operation(&args).map(|o| o.json).map_err(String::from)
}

fn largest(of: &Value) -> f64 {
    of["worst_gain"]["gain_pct"].as_f64().unwrap()
}

/// What each player can win at most against the whole hand, and what the pot is worth.
fn can_win(h: &str) -> ([f64; 2], f64) {
    let spot = get(h).unwrap();
    let mut spot = spot.lock().unwrap();
    (spot_results(&mut spot).unwrap().mes, spot.scale)
}

const RIVER: &str = "check, check, 7c";

/// In every kind of game and storage: the decision gets exact, nobody can win more against the whole hand, the results of the spot are those of its
/// strategies, and a file brings it all back with a word of it.
#[test]
fn solved_on_it_is_exact_there_and_no_worse_elsewhere() {
    let d = theta_runtime::tempdir::TempDir::new("from-here");
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [250, 600], "other_stacks": [90, 260]}});
    for (name, more, within) in [
        ("chips", json!({}), 0.1),
        ("ICM", icm.clone(), 0.1),
        ("rake", json!({"rake": {"fraction": 0.05, "cap": 12}}), 0.1),
        ("16 bits", json!({"storage": "16bit"}), 0.1),
        ("low memory", json!({"low_memory": true}), 0.1),
        ("compact", json!({"storage": "compact"}), 1.5),
    ] {
        let h = turn(12, more);
        let was = can_win(&h);
        let v = run(solve_on, json!({"handle": h, "line": RIVER})).unwrap();
        assert_eq!(v["ending"], "put_in", "{name}: {v}");
        assert!(
            largest(&v["before"]) > 1.0 && largest(&v["after"]) < 2.5 * within,
            "{name}: {} -> {}",
            v["before"],
            v["after"]
        );
        let now = can_win(&h);
        assert!(
            (0..2).all(|p| now.0[p] <= was.0[p] + 2e-5 * was.1),
            "{name}: {was:?} -> {now:?}"
        );
        let shown = |v: &Value| ["oop", "ip"].map(|p| v["best_response"][p].as_f64().unwrap());
        assert_eq!(
            (shown(&v["whole_before"]), shown(&v["whole_after"])),
            (was.0, now.0),
            "{name}"
        );
        assert_eq!(
            results_json(&get(&h).unwrap().lock().unwrap())["best_response"],
            v["whole_after"]["best_response"],
            "{name}"
        );
        let here = run(accuracy_at, json!({"handle": h, "line": RIVER})).unwrap()["here"].clone();
        assert_eq!(here, v["after"], "{name}");

        let file = d.join("x.theta").to_string_lossy().into_owned();
        cfr_parked::save(&json!({"handle": h, "save": file})).unwrap();
        let back = cfr_parked::load(&json!({"file": file})).unwrap().json;
        let again = run(
            accuracy_at,
            json!({"handle": back["handle"], "line": RIVER}),
        )
        .unwrap()["here"]
            .clone();
        assert!(
            (largest(&again) - largest(&here)).abs() < 1e-3,
            "{name}: {again} in the file, {here}"
        );
        assert_eq!(
            back["file_info"]["changes"][0]["to"], "solved on from one decision",
            "{name}: {}",
            back["file_info"]
        );

        // The whole hand is solved on from it as ever.
        exploit::resolve_op(&json!({"handle": h, "accuracy": 1.5, "max_iterations": 2000}))
            .unwrap();
        assert!(
            get(&h).unwrap().lock().unwrap().exploitability_pct() < 1.5,
            "{name}"
        );
        for h in [h.as_str(), back["handle"].as_str().unwrap()] {
            spots().remove(h);
        }
    }
}

/// An exact decision of a loose hand: the answers say that the hands that come there are the loose hand's, and stop saying it once the hand is solved.
#[test]
fn an_exact_decision_of_a_loose_hand_says_whose_hands_come() {
    let h = turn(12, json!({}));
    let at = || run(accuracy_at, json!({"handle": h, "line": RIVER})).unwrap();
    assert!(
        at()["ranges_text"].is_null(),
        "a loose decision says so itself: {}",
        at()
    );
    let on = solve_on(&json!({"handle": h, "line": RIVER})).unwrap();
    let says = on.json["ranges_text"]
        .as_str()
        .unwrap_or_else(|| panic!("{}", on.text))
        .to_string();
    assert!(
        says.starts_with("The hands that get here are from a hand that is still off by ")
            && says.ends_with("Solve the whole hand further for EVs to trust."),
        "{says}"
    );
    assert!(on.text.contains(&says), "{}", on.text);
    assert_eq!(at()["ranges_text"], json!(says), "read again");
    assert_eq!(
        run(solve_on, json!({"handle": h, "line": RIVER, "accuracy": 2})).unwrap()["ranges_text"],
        json!(says),
        "exact already"
    );
    exploit::resolve_op(&json!({"handle": h, "accuracy": 0.5, "max_iterations": 3000})).unwrap();
    assert!(at()["ranges_text"].is_null(), "{}", at());
    spots().remove(&h);
}

/// With nodelocks, folded players' cards and ICM together, and a card that is read from its twin.
#[test]
fn nodelocks_folded_cards_and_payouts_together() {
    let h = turn(
        12,
        json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [250, 600], "other_stacks": [90, 260]},
        "bunching": {"folded": [{"seat": "HJ", "range": "QQ+,AKs,76s"}], "method": "marginal"}}),
    );
    lock(&json!({"handle": h, "line": "check, check, 7c, check", "partial": true, "strategy": {"AKs": [1, 0]}, "max_iterations": 15, "accuracy": 0.1})).unwrap();
    let was = can_win(&h);
    let v = run(solve_on, json!({"handle": h, "line": "check, check, 7c"})).unwrap();
    assert_eq!(v["ending"], "put_in", "{v}");
    let now = can_win(&h);
    assert!(
        (0..2).all(|p| now.0[p] <= was.0[p] + 2e-5 * was.1),
        "{was:?} -> {now:?}"
    );
    let locked = read_node(
        &mut get(&h).unwrap().lock().unwrap(),
        "r:0:c:c:7c:c",
        vec![],
        false,
    )
    .unwrap()
    .json;
    assert!(
        (locked["grid"]["AKs"]["strategy"][0].as_f64().unwrap() - 1.0).abs() < 1e-6,
        "{}",
        locked["grid"]["AKs"]
    );
    spots().remove(&h);
}

#[test]
fn what_is_not_solved_on_says_why() {
    let h = turn(400, json!({}));
    let on = |line: &str, more: Value| {
        let mut v = json!({"handle": h, "line": line});
        v.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        run(solve_on, v)
    };
    let v = on(RIVER, json!({"accuracy": 5})).unwrap();
    assert_eq!(
        (v["ending"].as_str(), v["iterations"].as_u64()),
        (Some("exact_already"), Some(0))
    );
    assert_eq!(v["before"], v["after"]);
    assert!(on("check, check", json!({}))
        .unwrap_err()
        .contains("a card comes here"));
    assert!(on(RIVER, json!({"accuracy": 0}))
        .unwrap_err()
        .contains("above 0"));
    assert!(on(RIVER, json!({"max_iterations": 0}))
        .unwrap_err()
        .contains("at least 1"));
    assert!(on("bet 66, fold", json!({}))
        .unwrap_err()
        .contains("the hand is over"));
    lock(&json!({"handle": h, "line": "", "strategy": {"all": [0.5, 0.5]}, "max_iterations": 0}))
        .unwrap();
    assert!(on(RIVER, json!({})).unwrap_err().contains("solve again"));
    exploit::trust(&json!({"handle": h, "hero": "ip", "trust": 0.7, "max_iterations": 20}))
        .unwrap();
    assert!(on(RIVER, json!({})).unwrap_err().contains("trusted read"));
    spots().remove(&h);
}

/// On a flop the answer says that solving on takes another decision, and solving on says the same.
#[test]
fn a_flop_is_measured_and_not_solved_on() {
    let h = solved_turn(
        None,
        0.0,
        1,
        json!({"board": "Kh9h5d", "oop_range": "AA,KK", "ip_range": "QQ,JJ"}),
    );
    let takes = |line: &str| {
        let args = json!({"handle": h, "line": line});
        (
            run(accuracy_at, args.clone()).unwrap()["can_solve_on"]
                .as_bool()
                .unwrap(),
            run(solve_on, args),
        )
    };
    let (flop, refused) = takes("");
    assert!(!flop && refused.unwrap_err().contains("a turn or a river"));
    let (turn, solved) = takes("check, check, 2d");
    assert!(turn && solved.is_ok(), "{solved:?}");
    spots().remove(&h);
}

/// A card the tree left out, as another suit plays the same: all three operations answer there as at the card that stands for it.
#[test]
fn a_card_that_is_read_from_its_twin() {
    for (more, line, twin) in [
        (json!({}), "check, check, 7s", "check, check, 7c"),
        (
            json!({"board": "Kh9h5d", "bets": {"flop": {"bet": "66"}, "turn": {"bet": "66"}, "river": {"bet": "66"}}, "oop_range": "KQs,99,AhQh", "ip_range": "AKs,55,JTs"}),
            "check, check, 2s",
            "check, check, 2c",
        ),
    ] {
        let h = solved_turn(None, 0.0, 12, more);
        let both = |operation: fn(&Value) -> Result<Output, Error>, more: Value| {
            [line, twin].map(|line| {
                let mut args = json!({"handle": h, "line": line});
                args.as_object_mut()
                    .unwrap()
                    .extend(more.as_object().unwrap().clone());
                run(operation, args).unwrap_or_else(|e| panic!("{line}: {e}"))
            })
        };
        let near = |[a, b]: [&Value; 2], what: &str| {
            assert!(
                (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-3,
                "{line}, {what}: {a} and {b}"
            )
        };
        let [a, b] = both(accuracy_at, json!({}));
        near(
            [
                &a["here"]["exploitability_pct"],
                &b["here"]["exploitability_pct"],
            ],
            "accuracy",
        );
        let [a, b] = both(
            crate::spots::other_sizes::run,
            json!({"sizes": [30], "accuracy": 0.5}),
        );
        near(
            [&a["with_sizes"]["ev"]["oop"], &b["with_sizes"]["ev"]["oop"]],
            "other sizes",
        );
        // (Solved for both at once: the second call finds it done, or can do no better.)
        let [a, b] = both(solve_on, json!({"accuracy": 0.5}));
        assert_eq!(a["ending"], "put_in");
        near(
            [
                &a["after"]["exploitability_pct"],
                &b["before"]["exploitability_pct"],
            ],
            "solved on",
        );
        spots().remove(&h);
    }
}

/// OOP never bets, so no two hands come there. That is said, and nothing is solved for ranges that are not there.
#[test]
fn a_decision_nobody_comes_to_is_leftovers() {
    let h = turn(
        12,
        json!({"bets": {"turn": {"bet": "10", "raise": "60"}, "river": {"bet": "66"}}}),
    );
    lock(&json!({"handle": h, "line": "", "strategy": {"all": [1, 0]}, "max_iterations": 12, "accuracy": 0})).unwrap();
    let args = json!({"handle": h, "line": "bet 10"});
    let v = accuracy_at(&args).unwrap();
    let here = &v.json["here"];
    assert_eq!(
        (
            &here["mark"],
            &here["gain"],
            &here["exploitability_pct"],
            &v.json["can_solve_on"]
        ),
        (
            &json!("not_solved_yet"),
            &Value::Null,
            &Value::Null,
            &json!(false)
        ),
        "{}",
        v.text
    );
    assert!(
        here["mark_text"]
            .as_str()
            .is_some_and(|t| t.starts_with("Nobody gets here") && v.text.contains(t)),
        "{}",
        v.text
    );
    for refused in [
        run(solve_on, args.clone()),
        run(
            crate::spots::other_sizes::run,
            json!({"handle": h, "line": "bet 10", "sizes": [50]}),
        ),
    ] {
        assert!(refused
            .unwrap_err()
            .contains("nobody gets to this decision"));
    }
    spots().remove(&h);
}

/// A stop leaves the hand as it was.
#[test]
fn stopped_it_is_as_it_was() {
    let h = turn(12, json!({}));
    let was = can_win(&h);
    let control = theta_runtime::control::Control::default();
    control.cancel.store(true, Ordering::Relaxed);
    let v = theta_runtime::control::under(control, || {
        run(solve_on, json!({"handle": h, "line": RIVER}))
    })
    .unwrap();
    assert_eq!(
        (&v["ending"], &v["cancelled"]),
        (&json!("cancelled"), &json!(true))
    );
    assert_eq!(
        (v["before"].clone(), can_win(&h)),
        (v["after"].clone(), was)
    );
    spots().remove(&h);
}

/// A decision counts as solved for its mark and for the word on its ranges alike, also between the limit of the whole hand and its own.
#[test]
fn a_decision_solved_roughly_says_whose_hands_come() {
    // (How far the turn is after so many iterations: the river decision at some 3.3%, then at some 1.6% of the pot.)
    for (iterations, solved) in [(20, false), (28, true)] {
        let h = turn(iterations, json!({}));
        let at = |line: &str| run(accuracy_at, json!({"handle": h, "line": line})).unwrap();
        let river = at(RIVER);
        let gain = largest(&river["here"]);
        assert!(
            gain > SOLVED_PCT && (gain <= ROUGH_GAIN_PCT) == solved,
            "{river}"
        );
        assert!(river["whole"]["exploitability_pct"].as_f64().unwrap() > SOLVED_PCT);
        assert_eq!(river["ranges_text"].is_string(), solved, "{river}");
        let first = at("");
        assert!(
            first["ranges_text"].is_null(),
            "its ranges are the spot's own: {first}"
        );
        spots().remove(&h);
    }
}

/// A bet nobody makes: the decision after it is marked, as not solved while it is not, then as a rare line.
#[test]
fn a_decision_hardly_anybody_comes_to_is_marked() {
    // OOP has nothing he wants to bet: IP's every hand is better and never folds to a small bet.
    let h = solved_turn(
        None,
        0.0,
        600,
        json!({"oop_range": "3c3s,4c4s,6c6s", "ip_range": "KsKc,9s9c,AdAs", "bets": {"turn": {"bet": "10", "raise": "60"}, "river": {"bet": "66", "raise": "60"}}}),
    );
    let at =
        |line: &str| run(accuracy_at, json!({"handle": h, "line": line})).unwrap()["here"].clone();
    assert_eq!(at("")["mark"], Value::Null);
    let here = at("bet 10");
    assert!(here["reached"].as_f64().unwrap() < 1e-3, "{here}");
    assert_eq!(here["reached_text"], "<0.1%");
    let solved = largest(&here) <= ROUGH_GAIN_PCT;
    assert_eq!(
        here["mark"],
        if solved {
            "rare_line"
        } else {
            "not_solved_yet"
        },
        "{here}"
    );
    assert!(
        here["mark_text"].as_str().unwrap().contains(if solved {
            "This spot is solved, but"
        } else {
            "the solver hardly worked on it"
        }),
        "{here}"
    );
    spots().remove(&h);
}

/// Everything of a decision and the spot that a solve can change, to the bit.
fn all_of(h: &str, line: &str) -> (Value, Value, [f64; 2]) {
    let here = run(accuracy_at, json!({"handle": h, "line": line})).unwrap();
    let spot = get(h).unwrap();
    let mut spot = spot.lock().unwrap();
    let (path, _) = resolve(&mut spot, line).unwrap();
    let node = read_node(&mut spot, &path, vec![], true).unwrap().json;
    drop(spot);
    (here, node, can_win(h).0)
}

/// Solved on from a bet that loose hands make, the whole hand would be less exact: it is left as it was, to the bit. And so it is where the decision itself got
/// no better (one iteration), also where hardly anybody comes, so that the whole hand does not show it.
#[test]
fn what_makes_the_hand_worse_is_taken_back() {
    let small =
        json!({"oop_range": "AhKh,AcKc,QQ,JTs,9d8d,55", "ip_range": "AsKs,AhQh,KQs,99,T8s,7h6h"});
    for (iterations, line, more) in [
        (12, "bet 66, call, 7h", json!({})),
        (
            300,
            "check, check, 7h",
            json!({"accuracy": 1e-6, "max_iterations": 1}),
        ),
        (
            300,
            "bet 66, call, 7h",
            json!({"accuracy": 1e-6, "max_iterations": 1}),
        ),
    ] {
        let h = turn(iterations, small.clone());
        let was = all_of(&h, line);
        let mut args = json!({"handle": h, "line": line});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let v = run(solve_on, args).unwrap();
        assert_eq!(
            v["ending"], "left_as_it_was",
            "{line}: {} -> {}",
            v["before"], v["after"]
        );
        assert!(v["iterations"].as_u64().unwrap() > 0 && v["ranges_text"].is_null());
        assert_eq!(
            (&v["before"], &v["whole_before"]),
            (&v["after"], &v["whole_after"]),
            "{line}"
        );
        assert_eq!(all_of(&h, line), was, "{line}");
        assert_eq!(
            results_json(&get(&h).unwrap().lock().unwrap())["best_response"],
            v["whole_before"]["best_response"],
            "{line}"
        );
        spots().remove(&h);
    }
}

/// The memory it asks for has the parts and the numbers to go back to: two parts after the first decision, one at it.
#[test]
fn the_memory_it_needs_has_the_way_back_in_it() {
    let h = turn(12, json!({}));
    let spot = get(&h).unwrap();
    for (path, copies) in [("r:0", 2), ("r:0:c:c:7c", 3)] {
        let (need, one) = spot
            .lock()
            .unwrap()
            .engine
            .with_game(|g| {
                (
                    bytes_to_solve_on(g, path).unwrap(),
                    g.cut_out_bytes(path, &[]).unwrap(),
                )
            })
            .unwrap();
        assert!(one > 0 && need == copies * one, "{path}: {need}, {one}");
    }
    spots().remove(&h);
}

/// It goes to what the spot was solved to, in memory and from a file, and says so; to what it had reached where its iterations were to run out; and to what the
/// call names, which stays the call's alone.
#[test]
fn it_goes_to_what_the_hand_was_solved_to() {
    let d = theta_runtime::tempdir::TempDir::new("from-here-target");
    let went = |v: &Value| {
        (
            v["accuracy"].as_f64().unwrap(),
            v["accuracy_from"].as_str().unwrap().to_string(),
            v["max_iterations"].as_u64().unwrap(),
        )
    };
    // (Neither is the default of a turn.)
    for accuracy in [0.03, 2.0] {
        let h = solved_turn(None, accuracy, 12, json!({}));
        let file = d.join(format!("{accuracy}.theta"));
        cfr_parked::save(&json!({"handle": h, "save": file})).unwrap();
        let of_file = cfr_parked::load(&json!({"file": file})).unwrap().json["handle"]
            .as_str()
            .unwrap()
            .to_string();
        for h in [h, of_file] {
            let at = run(accuracy_at, json!({"handle": h, "line": RIVER})).unwrap();
            let v = run(solve_on, json!({"handle": h, "line": RIVER})).unwrap();
            assert_eq!(went(&v), (accuracy, "the solve's own".into(), 1200), "{v}");
            assert_eq!(went(&at["solve_on"]), went(&v));
            assert_eq!(
                v["to_text"],
                format!("to {accuracy}% of the pot here, as this hand was solved")
            );
            assert_eq!(v["ending"], "put_in");
            // As exact as asked and hardly more: the parts stop there, and the guard leaves little here.
            let now = largest(&v["after"]);
            assert!(
                now < 1.2 * accuracy + 0.05 && now > 0.1 * accuracy,
                "{accuracy}: {now}"
            );
            spots().remove(&h);
        }
    }
    let h = solved_turn(None, 0.0, 200, json!({}));
    let asked = json!({"handle": h, "line": RIVER, "accuracy": 0.02, "max_iterations": 3000});
    assert_eq!(
        went(&run(solve_on, asked).unwrap()),
        (0.02, "the call's".into(), 3000)
    );
    let reached = results_json(&get(&h).unwrap().lock().unwrap());
    let v = run(solve_on, json!({"handle": h, "line": "check, check, 8c"})).unwrap();
    assert_eq!(v["accuracy_from"], "what the solve had reached");
    let near =
        v["accuracy"].as_f64().unwrap() / reached["worst_gain"]["gain_pct"].as_f64().unwrap();
    assert!((0.8..1.25).contains(&near), "{near}: {v}");
    spots().remove(&h);
}

/// At the first decision nobody can come with other hands, so it gets as exact as was asked.
#[test]
fn the_first_decision_gets_as_exact_as_asked() {
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [250, 600], "other_stacks": [90, 260]}});
    for (name, more) in [
        ("turn", json!({})),
        ("river", json!({"board": "Kh9h5d2d7c"})),
        ("another turn", json!({"board": "AhKdQs7c"})),
        ("ICM", icm),
    ] {
        let h = turn(12, more);
        let v = run(solve_on, json!({"handle": h, "line": ""})).unwrap();
        assert_eq!(
            (&v["ending"], &v["reached"], &v["guarded"]),
            (&json!("put_in"), &json!(true), &json!(false)),
            "{name}: {}",
            v["after"]
        );
        assert_eq!(v["said"], "Solved on from here.", "nothing is before it");
        spots().remove(&h);
    }
}

/// A file opened for its strategies alone is measured; that it cannot be solved on is said before anybody asks for it.
#[test]
fn strategies_alone_are_measured_and_not_solved_on() {
    let d = theta_runtime::tempdir::TempDir::new("from-here-alone");
    let (h, file) = (
        turn(12, json!({})),
        d.join("x.theta").to_string_lossy().into_owned(),
    );
    cfr_parked::save(&json!({"handle": h, "save": file})).unwrap();
    let back = cfr_parked::load(&json!({"file": file, "contents": "strategy"}))
        .unwrap()
        .json;
    let args = json!({"handle": back["handle"], "line": RIVER});
    let v = run(accuracy_at, args.clone()).unwrap();
    assert!(
        v["here"]["exploitability_pct"].is_number() && v["can_solve_on"] == false,
        "{v}"
    );
    run(solve_on, args).unwrap_err();
    for h in [h.as_str(), back["handle"].as_str().unwrap()] {
        spots().remove(h);
    }
}

/// A bonus on an action is not in the gains, so no number of a decision would be right.
#[test]
fn a_spot_with_a_bonus_is_refused() {
    let h = turn(12, json!({}));
    crate::spots::incentives(&json!({"handle": h, "line": "check", "incentives": {"bet 66": 5}}))
        .unwrap();
    for operation in [accuracy_at, solve_on] {
        let e = run(operation, json!({"handle": h, "line": RIVER})).unwrap_err();
        assert!(e.contains("take the bonus off first"), "{e}");
    }
    crate::spots::incentives(&json!({"handle": h, "line": "check", "clear": true})).unwrap();
    exploit::resolve_op(&json!({"handle": h, "accuracy": 1, "max_iterations": 500})).unwrap();
    assert!(run(accuracy_at, json!({"handle": h, "line": RIVER})).is_ok());
    spots().remove(&h);
}
