//! The flops that a preflop solve values by itself have the smallest bet of every other: one big blind (theta-study `spots::min_bet`). The hand's file says it,
//! a file from before says that there is none, and no round's file of one is read for the other. The program's own rules, not HRC's, but where said.

use serde_json::{json, Value};
use theta_preflop::compat::{self, Compat};
use theta_runtime::tempdir::TempDir;

/// The mode belongs to the process: one test at a time.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A limped pot of two is under 3 big blinds: 33 % of it is under one.
fn hand(caps: Value) -> Value {
    let mut a = json!({"stacks": [1500, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "iterations": 4000, "seed": 7, "threads": 1,
        "tree": {"type": "general", "allow_sb_complete": true}, "cache": false, "postflop": {"type": "realization", "flops": 1, "rounds": 1, "max_spots": 1,
        "max_iterations": 20, "bets": {"flop": [33], "turn": [], "river": [], "allin": false, "cap": 1}, "cache_dir": ""}});
    if !caps.is_null() {
        a["postflop"]["caps"] = caps;
    }
    a
}

fn call(op: &str, a: &Value) -> Result<Value, String> {
    theta_api::call(op, a).map(|o| o.json)
}

/// The smallest bet that a hand's file holds, big blinds, and the arguments it gives back.
fn kept(dir: &TempDir, name: &str, a: &Value) -> (Value, Value, Value) {
    let path = dir.path().join(name);
    let mut a = a.clone();
    a["save"] = json!(path);
    let solved = call("nash", &a).unwrap();
    let opened = call("load", &json!({"path": path})).unwrap();
    let again = call("hand_config", &json!({"path": path})).unwrap();
    let min_bet = opened["settings"]["engine"]["flopvalues"]["settings"]["min_bet"].clone();
    (min_bet, again["nash"]["postflop"].clone(), solved["ev"].clone())
}

#[test]
fn the_flops_of_a_hand_have_the_smallest_bet_and_its_file_says_which() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = TempDir::new("realize-min-bet");
    compat::set(Compat::Fixed);
    let mut evs = vec![];
    for (caps, big_blinds, said) in [
        (Value::Null, json!(1.0), json!(100.0)),
        (json!({"min_bet": 250}), json!(2.5), json!(250.0)),
        (json!({"min_bet": "none"}), Value::Null, json!("none")),
    ] {
        let (min_bet, postflop, ev) = kept(&dir, "hand.theta", &hand(caps.clone()));
        assert_eq!((&min_bet, &postflop["caps"]["min_bet"]), (&big_blinds, &said), "{caps}");
        // Solved again from the file's own arguments: the same hand.
        let mut again = hand(Value::Null);
        again["postflop"] = postflop;
        again["postflop"]["cache_dir"] = json!("");
        assert_eq!(kept(&dir, "hand.theta", &again), (min_bet, again_of(&again), ev.clone()), "{caps}");
        evs.push(ev);
    }
    assert!(evs[0] != evs[1] && evs[1] != evs[2] && evs[0] != evs[2], "each is another game: {evs:?}");
    // (HRC's form gives no flop values back as arguments; it says them.)
    assert_eq!(kept(&dir, "hand.hrcz", &hand(Value::Null)).0, json!(1.0));
    let refused = call("nash", &hand(json!({"min_bet": 50}))).unwrap_err();
    assert!(refused.contains("less than the big blind, 100"), "{refused}");
    // HRC's rules, and the leaf net's hands, have none.
    let mut net = hand(Value::Null);
    net["postflop"] = json!({"type": "leafnet", "rounds": 1, "cache_dir": ""});
    assert_eq!(kept(&dir, "net.theta", &net).0, Value::Null);
    compat::set(Compat::Hrc);
    let hrc = [Value::Null, json!({"min_bet": "none"})].map(|caps| kept(&dir, "hrc.theta", &hand(caps)));
    compat::set(Compat::Fixed);
    assert_eq!(hrc[0].0, Value::Null);
    assert_eq!(hrc[0], hrc[1]);
}

/// What `hand_config` gives back of arguments it gave.
fn again_of(a: &Value) -> Value {
    let mut p = a["postflop"].clone();
    p.as_object_mut().unwrap().remove("cache_dir");
    p
}

#[test]
fn a_rounds_file_is_not_read_for_the_other_smallest_bet() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(Compat::Fixed);
    let dir = TempDir::new("realize-min-bet-rounds");
    let solves = |caps: Value| {
        let mut a = hand(caps);
        a["postflop"]["cache_dir"] = json!(dir.path());
        call("nash", &a).unwrap()["realization"]["rounds"][0]["postflop_solves"].as_u64().unwrap()
    };
    let none = || json!({"min_bet": "none"});
    assert_eq!([solves(none()), solves(Value::Null), solves(none()), solves(Value::Null)], [1, 1, 0, 0]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}
