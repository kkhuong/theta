//! `rare_spots` of `nash` and `load`: deals aimed at decisions marked "not solved yet" (`theta_study::rarespots`). What it
//! must not do is change the rest of the hand, and no answer would show that by itself: every other decision is compared with the same
//! solve without it, as the JSON prints it. The mode is the fixed one, and process-wide.

use serde_json::{json, Value};
use std::sync::Arc;
use theta_api::control::{call_with, Control};
use theta_preflop::mc::aimed::{AIMED_DEALS, SOLVED_VISITS};
use theta_runtime::tempdir::TempDir;

mod rare_hand;
use rare_hand::{decisions, with};

/// The satellite, its whole answer.
fn hand(more: Value) -> Value {
    rare_hand::hand(with(json!({"full": true, "detail": ["reach"]}), more))
}

fn call(op: &str, args: Value) -> Result<Value, String> {
    theta_api::call(op, &args).map(|a| a.json)
}

fn at<'a>(answer: &'a Value, path: &str) -> &'a Value {
    decisions(answer)
        .find(|d| d["path"] == path)
        .unwrap_or_else(|| panic!("no {path}"))
}

/// What the answer says of a run that refused nothing.
fn done(learned: u64, finished: u64, left: u64) -> Value {
    json!({"deals_each": AIMED_DEALS, "learned": learned, "finished": finished, "refused": [], "left": left})
}

/// Whether decision `path` is `top` or below it (`[R1242.5, C987.5]`).
fn from(top: &str, path: &str) -> bool {
    let open = |p: &str| p.trim_end_matches(']').to_string();
    path == top || path.starts_with(&format!("{},", open(top)))
}

/// The rare spot furthest down a line with an unsolved one above it, and that one.
fn two_in_a_row(answer: &Value) -> (String, String) {
    let unsolved: Vec<&str> = decisions(answer)
        .filter(|d| d["mark"] == "not_solved_yet")
        .map(|d| d["path"].as_str().unwrap())
        .collect();
    let above = |p: &str| unsolved.iter().filter(|t| **t != p && from(t, p)).count();
    let low = unsolved
        .iter()
        .find(|p| above(p) == 1)
        .expect("a rare spot below another");
    let top = unsolved.iter().find(|t| *t != low && from(t, low)).unwrap();
    (top.to_string(), low.to_string())
}

#[test]
fn an_opened_spot_is_solved_from_the_top_down_and_nothing_else_moves() {
    let dir = TempDir::new("rare-spots");
    let file = dir.file("hand.theta");
    let plain = call("nash", hand(json!({"save": file}))).unwrap();
    let (top, low) = two_in_a_row(&plain);
    let solved = call("nash", hand(json!({"rare_spots": {"node": low}}))).unwrap();
    let learned = solved["rare_spots"]["learned"].as_u64().unwrap();
    assert!(learned >= 2, "{learned}");
    assert_eq!(solved["rare_spots"], done(learned, 2, 0));
    for path in [&top, &low] {
        let d = at(&solved, path);
        assert_eq!(d["mark"], "rare_line", "{path}");
        assert!(
            d["visits"].as_u64().unwrap() >= SOLVED_VISITS,
            "{path}: {}",
            d["visits"]
        );
        assert!(at(&plain, path)["visits"].as_u64().unwrap() < SOLVED_VISITS);
        // (A gain that is next to nothing is not shown, nor its words.)
        assert!(
            d["gain"].is_null() || d["gain"].as_f64().unwrap() > 0.0,
            "{path}: {}",
            d["gain"]
        );
        assert_eq!(d["gain"].is_null(), d["gain_text"].is_null(), "{path}");
    }
    let mut same = 0;
    for d in decisions(&solved) {
        let path = d["path"].as_str().unwrap();
        if !from(&top, path) {
            assert_eq!(
                but_quality(d),
                but_quality(at(&plain, path)),
                "{path} moved"
            );
            same += 1;
        }
    }
    assert!(same > 100, "{same}");
    assert_eq!(
        solved["players"], plain["players"],
        "the players' EVs are from the deals of the whole hand"
    );
    assert!(
        solved["stale"]
            .as_str()
            .is_some_and(|s| s.contains("rare spots")),
        "{}",
        solved["stale"]
    );
    assert!(plain["stale"].is_null() && plain["rare_spots"].is_null());

    // The same from the file (it goes on with other cards, so only what was done is the same), and there is nothing left to do then.
    let again = dir.file("again.theta");
    let loaded = call(
        "load",
        json!({"path": file, "threads": 1, "rare_spots": {"node": low}, "save": again}),
    )
    .unwrap();
    assert_eq!(loaded["rare_spots"], solved["rare_spots"]);
    let nothing = call("load", json!({"path": again, "rare_spots": {"node": low}})).unwrap();
    assert_eq!(nothing["rare_spots"], done(0, 0, 0));
    assert_eq!(at(&nothing, &low)["mark"], "rare_line");
}

/// A decision without how good it is: that has the gain of the whole hand in it, which is measured again once its rare spots are solved.
fn but_quality(decision: &Value) -> Value {
    let mut decision = decision.clone();
    assert!(decision
        .as_object_mut()
        .unwrap()
        .remove("quality")
        .is_some());
    decision
}

/// The pass: every marked decision, none of the others, and the file keeps that it ran until everything is forgotten.
#[test]
fn the_pass_solves_every_rare_spot_and_the_file_says_so() {
    let dir = TempDir::new("rare-pass");
    let [file, small, more, anew] =
        ["hand.theta", "small.theta", "more.theta", "anew.theta"].map(|n| dir.file(n));
    let plain = call("nash", hand(json!({}))).unwrap();
    let passed = call("nash", hand(json!({"rare_spots": "all", "save": file}))).unwrap();
    let was = decisions(&plain)
        .filter(|d| d["mark"] == "not_solved_yet")
        .count();
    let (finished, refused) = (
        passed["rare_spots"]["finished"].as_u64().unwrap(),
        passed["rare_spots"]["refused"].as_array().unwrap(),
    );
    assert_eq!(
        (
            finished as usize + refused.len(),
            &passed["rare_spots"]["left"]
        ),
        (was, &json!(0))
    );
    let pass = json!({"seed": 1, "deals_each": AIMED_DEALS, "under_visits": SOLVED_VISITS, "finished": finished, "refused": refused.len(), "left": 0});
    assert_eq!(passed["rare_pass"], pass);
    assert!(plain["rare_pass"].is_null(), "off unless it is asked for");
    let mut common = 0;
    for d in decisions(&passed) {
        let path = d["path"].as_str().unwrap();
        match d["mark"].as_str() {
            None => {
                assert_eq!(
                    but_quality(d),
                    but_quality(at(&plain, path)),
                    "{path} moved"
                );
                common += 1;
            }
            Some("rare_line") => {}
            mark => assert!(
                refused.iter().any(|r| r["path"] == path),
                "{path}: {mark:?}"
            ),
        }
    }
    assert!(common > 50 && was > 50, "{common} common, {was} rare");
    let moved = &plain["quality"]["moved"];
    assert!(
        !moved.is_null() && passed["quality"]["moved"] == *moved,
        "no common decision changed"
    );
    assert_eq!(passed["players"], plain["players"]);

    call(
        "convert",
        json!({"input": file, "output": small, "precision": "strategy16"}),
    )
    .unwrap();
    let on = |args: Value, save: &str| {
        let mut all = json!({"path": file, "threads": 1, "save": save});
        all.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        call("load", all).unwrap()["rare_pass"].clone()
    };
    for (name, args) in [
        ("loaded", json!({"path": file})),
        (
            "lazy",
            json!({"path": file, "lazy": true, "nodes": {"open": [], "depth": 0}}),
        ),
        ("16 bits", json!({"path": small})),
    ] {
        assert_eq!(call("load", args).unwrap()["rare_pass"], pass, "{name}");
    }
    assert_eq!(
        on(json!({"iterations": 1000}), &more),
        pass,
        "more deals leave what it solved"
    );
    assert_eq!(
        call(
            "load",
            json!({"path": file, "threads": 1, "rare_spots": "all"})
        )
        .unwrap()["rare_pass"],
        pass,
        "a second pass with nothing to do leaves what the first did"
    );
    assert_eq!(
        on(json!({"iterations": 1000, "reset": "all"}), &anew),
        Value::Null,
        "nothing of it is left"
    );
    assert!(call("load", json!({"path": anew})).unwrap()["rare_pass"].is_null());
}

/// Three players on aces: no deal fits, however many are drawn.
#[test]
fn ranges_that_collide_are_refused_with_the_seats() {
    let jam = "[R1242.5]";
    let (call1, call2) = ("[R1242.5, C987.5]", "[R1242.5, C987.5, C1237.5]");
    let aces = |node: &str, action: &str| json!({"node": node, "action": action, "range": "AA"});
    let answer = call("nash", hand(json!({"locks": [aces("[]", "R1242.5"), aces(jam, "C987.5"), aces(call1, "C1237.5")], "rare_spots": {"node": call2}}))).unwrap();
    let done = &answer["rare_spots"];
    let refused = done["refused"].as_array().unwrap();
    assert_eq!((refused.len(), &done["left"]), (1, &json!(0)), "{done}");
    assert_eq!(refused[0]["path"], call2);
    let why = refused[0]["why"].as_str().unwrap();
    assert!(
        why.contains("AA 100%") && why.contains("fit together"),
        "{why}"
    );
    assert_eq!(at(&answer, call2)["mark"], "not_solved_yet");
}

/// Three players with an ace each and one on aces would need five of them, and the decision before the last call is no rare one: nobody learns anything.
#[test]
fn where_every_spot_is_refused_the_evs_are_not_from_before() {
    let (raise, call1, call2) = (
        "[R1242.5]",
        "[R1242.5, C987.5]",
        "[R1242.5, C987.5, C1237.5]",
    );
    let last = "[R1242.5, C987.5, C1237.5, C354.5]";
    let ace =
        |node: &str, action: &str| json!({"node": node, "action": action, "range": "A2s+, A2o+"});
    let locks = json!([
        ace("[]", "R1242.5"),
        ace(raise, "C987.5"),
        ace(call1, "C1237.5"),
        {"node": call2, "action": "C354.5", "range": "AA"}
    ]);
    let answer = call(
        "nash",
        hand(json!({"locks": locks, "rare_spots": {"node": last}})),
    )
    .unwrap();
    let done = &answer["rare_spots"];
    assert_eq!(
        (&done["learned"], done["refused"].as_array().unwrap().len()),
        (&json!(0), 1),
        "{done}"
    );
    assert!(answer["stale"].is_null(), "{}", answer["stale"]);
}

#[test]
fn stopped_in_the_middle_it_leaves_all_as_it_was_and_says_so() {
    let plain = call("nash", hand(json!({}))).unwrap();
    let (_, low) = two_in_a_row(&plain);
    let control = Control::default();
    let cancel = control.cancel.clone();
    let seen: Arc<std::sync::Mutex<Vec<Value>>> = Arc::default();
    let log = seen.clone();
    let progress = move |p: &Value| {
        if p["phase"] == "rare_spots" {
            let mut log = log.lock().unwrap();
            log.push(p.clone());
            // The first word comes before the first deal, the second after a part of them.
            if log.len() == 2 {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
    };
    let control = Control {
        progress: Some(Arc::new(progress)),
        ..control
    };
    let answer = call_with("nash", &hand(json!({"rare_spots": {"node": low}})), control)
        .unwrap()
        .json;
    assert_eq!(answer["rare_spots"], done(0, 0, 2));
    assert_eq!(answer["cancelled"], true);
    let seen = seen.lock().unwrap();
    assert!(seen.len() == 2 && seen[0]["fraction"] == 0.0, "{seen:?}");
    assert_eq!(
        (&answer["nodes"], &answer["stale"]),
        (&plain["nodes"], &Value::Null),
        "half solved it would be worse than before"
    );
}

/// How long the pass would take, before anybody starts it.
#[test]
fn the_time_of_the_pass_is_said_and_nothing_is_changed() {
    let plain = call("nash", hand(json!({}))).unwrap();
    let asked = call("nash", hand(json!({"rare_spots": "time"}))).unwrap();
    let unsolved = decisions(&plain)
        .filter(|d| d["mark"] == "not_solved_yet")
        .count();
    let needs = &asked["rare_spots"];
    assert_eq!(needs["spots"], unsolved);
    assert!(
        needs["learn"].as_u64() >= needs["spots"].as_u64()
            && needs["seconds"].as_f64().unwrap() > 0.0,
        "{needs}"
    );
    assert_eq!(
        (&asked["nodes"], &asked["stale"], &asked["rare_pass"]),
        (&plain["nodes"], &Value::Null, &Value::Null)
    );
}

#[test]
fn what_it_cannot_do_is_refused_before_the_first_deal() {
    let exact = hand(
        json!({"engine": "enumerated", "stacks": [1000, 1000], "ante": 0, "equity": {"model": "chip_ev"}, "iterations": 10, "rare_spots": {"node": 0}}),
    );
    assert!(call("nash", exact).unwrap_err().contains("rare_spots"));
    assert!(call("nash", hand(json!({"rare_spots": {"node": "[C7]"}}))).is_err());
}

/// A common decision some of whose hands no deal has reached.
fn partly_solved(answer: &Value) -> String {
    let d = decisions(answer).find(|d| {
        d["mark"].is_null()
            && d["unsolved"]["share"]
                .as_f64()
                .is_some_and(|s| s > 0.02 && s < 0.9)
    });
    d.expect("a common decision solved in part")["path"]
        .as_str()
        .unwrap()
        .to_string()
}

/// "Lock as played" has nothing to lock for a hand that was never dealt there: it stays unsolved, in the file too, and is still learnt.
#[test]
fn a_lock_as_played_invents_nothing() {
    let dir = TempDir::new("lock-as-played");
    let [file, small] = ["hand.theta", "small.theta"].map(|n| dir.file(n));
    let plain = call("nash", hand(json!({}))).unwrap();
    let path = partly_solved(&plain);
    let steps: Vec<Value> = (0..2)
        .map(|a| json!({"lock": {"node": path, "action": a, "range": "current"}}))
        .collect();
    let locked = call(
        "nash",
        hand(json!({"steps": steps, "save": file, "detail": ["reach", "locks"]})),
    )
    .unwrap();
    call(
        "convert",
        json!({"input": file, "output": small, "precision": "strategy16"}),
    )
    .unwrap();
    let was = at(&plain, &path);
    let views = [
        locked.clone(),
        call("load", json!({"path": file, "full": true})).unwrap(),
        call(
            "load",
            json!({"path": file, "lazy": true, "nodes": {"open": [path], "depth": 0}}),
        )
        .unwrap(),
        call("load", json!({"path": small, "full": true})).unwrap(),
    ];
    for (i, view) in views.iter().enumerate() {
        let is = at(view, &path);
        assert_eq!(
            is["unsolved"]["hands"], was["unsolved"]["hands"],
            "view {i}"
        );
        for (a, b) in is["actions"]
            .as_array()
            .unwrap()
            .iter()
            .zip(was["actions"].as_array().unwrap())
        {
            let near = |x: &Value, y: &Value| {
                x.is_null() == y.is_null()
                    && (x.as_f64().unwrap_or(0.0) - y.as_f64().unwrap_or(0.0)).abs() < 1e-4
            };
            assert!(
                near(&a["frequency"], &b["frequency"]),
                "view {i}: {} for {}",
                a["frequency"],
                b["frequency"]
            );
            // (Decision by decision the answer has ranges, no strategies.)
            let hands = a["strategy"]
                .as_array()
                .into_iter()
                .flatten()
                .zip(b["strategy"].as_array().unwrap());
            assert!(hands.into_iter().all(|(x, y)| near(x, y)), "view {i}");
        }
    }
    assert!(at(&locked, &path)["actions"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["locked"] == true));
    let more = call(
        "load",
        json!({"path": file, "threads": 1, "iterations": 200_000, "full": true}),
    )
    .unwrap();
    let share = |d: &Value| d["unsolved"]["share"].as_f64().unwrap_or(0.0);
    assert!(
        share(at(&more, &path)) < share(was),
        "the open hands are learnt"
    );
}

/// Where the line before it is never played, nobody gets to a decision: nothing was solved there, in the exact engine either.
#[test]
fn a_decision_nobody_gets_to_is_not_solved() {
    let args = json!({"stacks": [1000, 1000], "small_blind": 50, "big_blind": 100, "ante": 0, "equity": {"model": "chip_ev"}, "iterations": 50, "full": true,
        "cache": false, "steps": [{"lock": {"node": "[]", "action": 1, "range": "AA:0"}}, {"iterate": {"iterations": 50}}]});
    let answer = call("nash", args).unwrap();
    let bb = decisions(&answer)
        .find(|d| d["path"].as_str().unwrap().starts_with("[R"))
        .unwrap();
    assert_eq!(
        (&bb["reached"], &bb["mark"]),
        (&json!(0.0), &json!("not_solved_yet")),
        "{bb}"
    );
    assert!(
        bb["study"]["note"]
            .as_str()
            .unwrap()
            .contains("Nobody gets here"),
        "{}",
        bb["study"]["note"]
    );
}

/// An ordinary decision with hands left out is dealt to when somebody asks for it, and only then.
#[test]
fn the_hands_left_out_of_a_common_decision_are_solved_when_asked_for() {
    let plain = call("nash", hand(json!({}))).unwrap();
    let path = partly_solved(&plain);
    let solved = call("nash", hand(json!({"rare_spots": {"node": path}}))).unwrap();
    assert!(solved["rare_spots"]["finished"].as_u64().unwrap() >= 1);
    let share = |a: &Value| at(a, &path)["unsolved"]["share"].as_f64().unwrap_or(0.0);
    assert!(
        share(&solved) < 0.1 * share(&plain),
        "{} of {}",
        share(&solved),
        share(&plain)
    );
    for d in decisions(&solved).filter(|d| !from(&path, d["path"].as_str().unwrap())) {
        assert_eq!(
            but_quality(d),
            but_quality(at(&plain, d["path"].as_str().unwrap()))
        );
    }
}
