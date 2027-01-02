//! What became of a frequency that a nodelock set: asked, nodelocked and now, said by the decision's own answer, so by the nodelock and every
//! later read alike. And why a fit "exploit" is stuck where it is.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args)
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

const LINE: &str = "check, bet 50";
const RANGE: &str = "AA-22,AK-A2,KQ-K9,QJ-QT,JT,T9s,98s,87s,86s,76s,65s";

/// A river where OOP bets part of his hands and checks the others: what he checks changes with what follows.
fn solve(handle: &str) {
    call(
        "postflop_solve",
        json!({"board": "AhKh7h3d2s", "pot": 10, "ante": 0, "stack": 40, "handle": handle, "oop_range": RANGE,
               "ip_range": "AA-77,AK-A8,KQ-KT,QJs,JTs,T9s,98s", "bets": {"river": {"bet": "50", "raise": "60"}},
               "threads": 1, "accuracy": 0.1, "max_iterations": 1000}),
    );
}

fn node(handle: &str) -> Value {
    call("postflop_node", json!({"handle": handle, "line": LINE}))
}

#[test]
fn another_range_arrives_and_the_answer_says_so() {
    let fold = json!({"action": "fold", "frequency": 0.9});
    for how in [
        json!({"frequency": fold, "fit": "ev"}),
        json!({"frequency": fold, "fit": "scale"}),
        json!({"frequency": fold, "fit": "exploit"}),
        json!({"frequencies": [0.9, 0.1, 0.0]}),
    ] {
        solve("ss-1");
        let mut args =
            json!({"handle": "ss-1", "line": LINE, "accuracy": 0.1, "max_iterations": 1000});
        args.as_object_mut()
            .unwrap()
            .extend(how.as_object().unwrap().clone());
        let locked = theta_api::call("postflop_lock", &args).unwrap();
        let (said, read) = (&locked.json["node"], node("ss-1"));
        let share = &read["set_shares"][0];
        assert!(
            f(&share["asked"]) == 0.9 && (f(&share["nodelocked"]) - 0.9).abs() < 0.006,
            "{how}: {share}"
        );
        // What is said now is what the page shows beside it.
        assert_eq!(share["now"], read["actions"][0]["frequency"], "{how}");
        assert!(
            (f(&share["now"]) - 0.9).abs() > 0.02,
            "{how}: no other range arrives: {share}"
        );
        let note = read["set_shares_note"].as_str().unwrap();
        assert!(
            note.starts_with("You asked for Fold 90.0 %"),
            "{how}: {note}"
        );
        assert!(
            note.contains("another range gets here now: Fold "),
            "{how}: {note}"
        );
        assert_eq!(
            said["set_shares_note"], read["set_shares_note"],
            "{how}: one sentence"
        );
        assert_eq!(
            locked.text.matches(note).count(),
            1,
            "{how}: {}",
            locked.text
        );
    }
    call("postflop_close", json!({"handle": "ss-1"}));
}

/// The words are of the nodelock that is on: they go with it, and come back with it.
#[test]
fn the_shares_go_with_their_nodelock() {
    solve("ss-2");
    let lock = |args: Value| {
        let mut all = json!({"handle": "ss-2", "line": LINE, "max_iterations": 0});
        all.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        call("postflop_lock", all)
    };
    let set = || node("ss-2")["set_shares"].clone();
    assert!(set().is_null(), "nothing nodelocked");
    lock(json!({"frequency": {"action": "fold", "frequency": 0.7}}));
    assert_eq!(f(&set()[0]["asked"]), 0.7);
    // No solve followed: the same range, nothing to say.
    assert!(node("ss-2")["set_shares_note"].is_null());
    lock(json!({"frequency": {"action": "call", "frequency": 0.2}}));
    assert!(
        set()[0]["action"].as_str().unwrap().starts_with("Call") && f(&set()[0]["asked"]) == 0.2
    );
    // Hands written down, painted or not, ask for no share of the range.
    lock(json!({"painted": {"action": "call", "hands": {"AK": 0.5}}}));
    assert!(set().is_null());
    lock(json!({"undo": true}));
    lock(json!({"strategy": {"all": [0.5, 0.5, 0]}}));
    assert!(set().is_null());
    lock(json!({"undo": true}));
    assert_eq!(f(&set()[0]["asked"]), 0.2);
    lock(json!({"undo": true}));
    assert_eq!(f(&set()[0]["asked"]), 0.7);
    lock(json!({"unlock": true}));
    assert!(set().is_null());
    lock(json!({"undo": true}));
    assert_eq!(f(&set()[0]["asked"]), 0.7);
    lock(json!({"unlock_all": true}));
    assert!(set().is_null());
    call("postflop_close", json!({"handle": "ss-2"}));
}

/// A bonus on an action is part of the game being solved: a fit "exploit" puts its prices beside it and leaves it there. (It took it off without a word.)
#[test]
fn a_fit_leaves_the_bonus_of_the_user() {
    solve("ss-5");
    let bets = || {
        let node = call("postflop_node", json!({"handle": "ss-5", "line": "check"}));
        f(&node["actions"][1]["frequency"])
    };
    let listed = || call("postflop_locks", json!({"handle": "ss-5"}))["incentives"].clone();
    let without = bets();
    call(
        "postflop_incentives",
        json!({"handle": "ss-5", "line": "check", "incentives": [0, 2]}),
    );
    let again = |op: &str, more: Value| {
        let mut all = json!({"handle": "ss-5", "accuracy": 0.1, "max_iterations": 1000});
        all.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        call(op, all)
    };
    again("postflop_resolve", json!({}));
    let (bonus, with) = (listed(), bets());
    assert!(
        with > without + 0.1,
        "the bonus does nothing: {without} {with}"
    );
    let half = json!({"action": "check", "frequency": 0.5});
    let fitted = again(
        "postflop_lock",
        json!({"line": "check", "frequency": half, "fit": "exploit"}),
    );
    assert_eq!(fitted["fit"]["met"], true, "{}", fitted["fit"]);
    assert_eq!(listed(), bonus);
    // Without the nodelock the decision goes back to the game with the bonus.
    again("postflop_lock", json!({"line": "check", "unlock": true}));
    assert_eq!(listed(), bonus);
    assert!(
        (bets() - with).abs() < 0.05,
        "{with} before, {} after",
        bets()
    );
    call("postflop_close", json!({"handle": "ss-5"}));
}

/// A nodelock that a UPI command took away leaves nothing behind: the same decision, later held as solved, asked for nothing.
#[test]
fn a_nodelock_taken_away_by_upi_leaves_no_share() {
    call(
        "postflop_solve",
        json!({"board": "AhKh7h3d2s", "pot": 10, "ante": 0, "stack": 40, "handle": "ss-4", "oop_range": RANGE, "algorithm": "original_pio",
               "ip_range": "AA-77,AK-A8,KQ-KT,QJs,JTs,T9s,98s", "bets": {"river": {"bet": "50", "raise": "60"}},
               "threads": 1, "accuracy": 1, "max_iterations": 200}),
    );
    let lock = |line: &str, more: Value| {
        let mut all = json!({"handle": "ss-4", "line": line, "max_iterations": 0});
        all.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        call("postflop_lock", all)
    };
    lock(
        "check",
        json!({"frequency": {"action": "check", "frequency": 0.7}}),
    );
    lock("", json!({}));
    let path = |line: &str| {
        let node = call("postflop_node", json!({"handle": "ss-4", "line": line}));
        (node["path"].as_str().unwrap().to_string(), node)
    };
    let (taken, node) = path("check");
    assert_eq!(f(&node["set_shares"][0]["asked"]), 0.7);
    call(
        "upi",
        json!({"handle": "ss-4", "commands": format!("unlock_node {taken}")}),
    );
    assert_eq!(path("check").1["locked"], false);
    // Nodelocked again, as earlier play of a later decision.
    lock(LINE, json!({"freeze_line": true}));
    let held = path("check").1;
    assert_eq!(held["locked"], true);
    assert!(held["set_shares"].is_null(), "{}", held["set_shares"]);
    call("postflop_close", json!({"handle": "ss-4"}));
}

/// The prices of a fit move no hand once the other player stops betting; a bet he is nodelocked to make, however rarely, he goes on making.
#[test]
fn a_fit_that_is_stuck_says_why() {
    let fit = |bet: Option<f64>, iterations: u64| {
        call(
            "postflop_solve",
            json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20, "handle": "ss-3", "oop_range": "KK,86s,77,A7,QJ,JT",
                   "ip_range": "AK,KQ,99,QJ,T9,86s", "bets": {"river": {"bet": "50", "raise": "a"}},
                   "threads": 1, "accuracy": 0.2, "max_iterations": 400}),
        );
        let all = |line: &str, mix: Vec<f64>| {
            call(
                "postflop_lock",
                json!({"handle": "ss-3", "line": line, "strategy": {"all": mix}, "accuracy": 0.2, "max_iterations": 400}),
            );
        };
        let actions = |line: &str| {
            let node = call("postflop_node", json!({"handle": "ss-3", "line": line}));
            node["actions"].as_array().unwrap().clone()
        };
        let root = actions("");
        let checks = root
            .iter()
            .map(|a| f64::from(u8::from(a["action"] == "check")));
        all("", checks.collect());
        let raise = actions(LINE)
            .into_iter()
            .find(|a| a["action"] == "raise")
            .unwrap();
        if let Some(bet) = bet {
            let mut mix = vec![0.0; actions("check").len()];
            (mix[0], mix[1]) = (1.0 - bet, bet);
            all("check", mix);
        }
        let asked = json!({"action": raise["token"], "frequency": f(&raise["frequency"]) + 0.1});
        call(
            "postflop_lock",
            json!({"handle": "ss-3", "line": LINE, "frequency": asked, "fit": "exploit", "max_iterations": iterations}),
        )
    };
    let stuck = fit(None, 1000);
    assert_eq!(stuck["fit"]["met"], false, "{}", stuck["fit"]);
    let why = stuck["fit"]["why"]
        .as_str()
        .unwrap_or_else(|| panic!("{}", stuck["fit"]));
    assert!(why.contains("stopped making the bet"), "{why}");
    let warnings = stuck["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap().contains("nodelock that bet")),
        "{warnings:?}"
    );
    // The same with the bet held: the number is met.
    assert_eq!(fit(Some(0.3), 1000)["fit"]["met"], true);
    // Held at 0.1 % and given too few iterations: it missed, and not for that reason.
    let short = fit(Some(0.001), 50);
    assert!(
        short["fit"]["met"] == false && short["fit"]["why"].is_null(),
        "{}",
        short["fit"]
    );
    call("postflop_close", json!({"handle": "ss-3"}));
}

/// Nobody bet before the first decision of a spot: the fit "exploit" works there as anywhere.
#[test]
fn the_first_decision_takes_a_fit_too() {
    solve("ss-first");
    let locked = call(
        "postflop_lock",
        json!({"handle": "ss-first", "line": "", "frequency": {"action": "check", "frequency": 0.5}, "fit": "exploit",
               "accuracy": 0.1, "max_iterations": 1000}),
    );
    let share = &locked["node"]["set_shares"][0];
    assert!(
        f(&share["asked"]) == 0.5 && (f(&share["nodelocked"]) - 0.5).abs() < 0.006,
        "{share}"
    );
}
