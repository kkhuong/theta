//! PioSOLVER nodelock parity of the postflop operations (postflop_lock, postflop_locks, postflop_incentives): a Pio
//! script's lock_line / lock_up_to / unlock_all give the same nodelocked decisions as the operation's all_runouts /
//! earlier "streets" / unlock_all on the same spot, and a nodelocked re-solve keeps what it promises (earlier play
//! fixed or re-solved, the nodelocked rows played exactly, undo puts the spot back).

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// A small turn spot (a river card under every line, so "every runout" means 48 cards). Rainbow turn: no suit
/// symmetry, the tree is built in full.
fn turn(handle: &str) -> Value {
    let s = json!({
        "board": "Ks9d5c2h", "pot": 20, "ante": 0, "stack": 40,
        "oop_range": "AA-99,AK,KQ,QJs,JTs,T9s", "ip_range": "QQ-77,AK,KQ,KJs,QJs,JTs,98s",
        "bets": {"turn": {"bet": "50", "raise": "100"}, "river": {"bet": "50", "raise": "100"}},
        "threads": 2, "accuracy": 1.0, "max_iterations": 150, "handle": handle,
    });
    call("postflop_solve", s)
}

fn upi(handle: &str, cmd: &str) {
    let u = call("upi", json!({"handle": handle, "commands": [cmd]}));
    let reply = u["replies"][0]["reply"].as_str().unwrap_or_default().to_string();
    assert!(reply.contains("ok!"), "{cmd}: {reply}");
}

fn in_tree(handle: &str) -> Vec<String> {
    let l = call("postflop_locks", json!({"handle": handle}));
    let mut v: Vec<String> = serde_json::from_value(l["in_tree"].clone()).expect("in_tree on theta's kernel");
    v.sort();
    v
}

/// Each hand's strategy at a line: hand -> frequencies.
fn hands(handle: &str, line: &str) -> Vec<(String, Vec<f64>)> {
    let n = call("postflop_node", json!({"handle": handle, "line": line, "hands": true}));
    n["hands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["weight"].as_f64().unwrap_or(0.0) > 0.0)
        .map(|h| (h["hand"].as_str().unwrap().to_string(), h["strategy"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()))
        .collect()
}

fn max_change(a: &[(String, Vec<f64>)], b: &[(String, Vec<f64>)]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).flat_map(|((ha, x), (hb, y))| {
        assert_eq!(ha, hb);
        x.iter().zip(y).map(|(p, q)| (p - q).abs())
    }).fold(0.0, f64::max)
}

/// A pure strategy at `line`: every hand takes the action named ("bet", "check").
fn pure(handle: &str, line: &str, action: &str) -> Value {
    let n = call("postflop_node", json!({"handle": handle, "line": line}));
    let acts = n["actions"].as_array().unwrap();
    let k = acts.iter().position(|a| a["action"] == action).unwrap_or_else(|| panic!("no {action} at {line}"));
    json!({"all": (0..acts.len()).map(|i| if i == k { 1.0 } else { 0.0 }).collect::<Vec<f64>>()})
}

/// The index of an action at `line`.
fn index(handle: &str, line: &str, action: &str) -> usize {
    let n = call("postflop_node", json!({"handle": handle, "line": line}));
    n["actions"].as_array().unwrap().iter().position(|a| a["action"] == action).unwrap()
}

/// OOP's river decision after check-check on the turn (the river card named only picks the line).
const RIVER: &str = "r:0:c:c:As";

#[test]
fn lock_line_matches_pio_script() {
    turn("nlp-line-a");
    turn("nlp-line-b");
    upi("nlp-line-a", &format!("lock_line {RIVER}"));
    let l = call("postflop_lock", json!({"handle": "nlp-line-b", "line": RIVER, "all_runouts": true, "max_iterations": 0}));
    assert_eq!(l["paths"].as_array().unwrap().len(), 48, "{}", l["paths"]);
    let (a, b) = (in_tree("nlp-line-a"), in_tree("nlp-line-b"));
    assert_eq!(a.len(), 48);
    assert_eq!(a, b);
    // unlock_line = all_runouts + unlock.
    upi("nlp-line-a", &format!("unlock_line {RIVER}"));
    call("postflop_lock", json!({"handle": "nlp-line-b", "line": RIVER, "all_runouts": true, "unlock": true, "max_iterations": 0}));
    assert!(in_tree("nlp-line-a").is_empty());
    assert!(in_tree("nlp-line-b").is_empty());
    for h in ["nlp-line-a", "nlp-line-b"] {
        call("postflop_close", json!({"handle": h}));
    }
}

#[test]
fn lock_up_to_matches_earlier_streets() {
    turn("nlp-up-a");
    turn("nlp-up-b");
    upi("nlp-up-a", "lock_up_to turn");
    let l = call("postflop_lock", json!({"handle": "nlp-up-b", "line": RIVER, "earlier": "streets", "max_iterations": 0}));
    let a = in_tree("nlp-up-a");
    let mut b = in_tree("nlp-up-b");
    b.retain(|p| p != RIVER);
    assert!(a.len() >= 3, "{a:?}");
    assert_eq!(a, b);
    // Those are all "held" (earlier play kept as solved), the river decision is the one set on purpose.
    let mut held: Vec<String> = serde_json::from_value(l["held"].clone()).unwrap();
    held.sort();
    assert_eq!(held, a);
    // unlock_all clears both kinds, as Pio's.
    upi("nlp-up-a", "unlock_all");
    let u = call("postflop_lock", json!({"handle": "nlp-up-b", "unlock_all": true, "max_iterations": 0}));
    assert_eq!(u["locked"], json!([]));
    assert!(in_tree("nlp-up-a").is_empty());
    assert!(in_tree("nlp-up-b").is_empty());
    for h in ["nlp-up-a", "nlp-up-b"] {
        call("postflop_close", json!({"handle": h}));
    }
}

#[test]
fn earlier_play_fixed_or_re_solved() {
    // IP after OOP's check: always bets. Fixed earlier play: OOP's root strategy cannot move; the whole-hand re-solve
    // moves it.
    for (handle, earlier, moves) in [("nlp-e-line", "line", false), ("nlp-e-none", "none", true)] {
        turn(handle);
        let always_bet = pure(handle, "r:0:c", "bet");
        let bet = index(handle, "r:0:c", "bet");
        let root = hands(handle, "r:0");
        let l = call("postflop_lock", json!({"handle": handle, "line": "r:0:c", "strategy": always_bet, "earlier": earlier, "max_iterations": 100}));
        let after = hands(handle, "r:0");
        let d = max_change(&root, &after);
        if moves {
            assert!(d > 1e-3, "{earlier}: the root did not adjust ({d})");
            assert_eq!(l["held"], json!([]));
        } else {
            assert!(d < 1e-6, "{earlier}: the root moved by {d}");
            assert_eq!(l["held"], json!(["r:0"]));
        }
        // The nodelocked decision plays its rows exactly.
        for (h, s) in hands(handle, "r:0:c") {
            assert!((s[bet] - 1.0).abs() < 1e-6, "{h}: {s:?}");
        }
        call("postflop_close", json!({"handle": handle}));
    }
}

#[test]
fn this_players_earlier_play_only() {
    turn("nlp-player");
    // OOP's river decision: OOP's turn root is kept as solved, IP's check is not.
    let l = call("postflop_lock", json!({"handle": "nlp-player", "line": RIVER, "earlier": "player", "max_iterations": 0}));
    assert_eq!(l["held"], json!(["r:0"]));
    assert_eq!(l["frozen"], json!(["r:0"]));
    // freeze_line is earlier "line"; asking both differently is an error.
    assert!(theta_api::call("postflop_lock", &json!({"handle": "nlp-player", "line": RIVER, "freeze_line": true, "earlier": "player"})).is_err());
    call("postflop_close", json!({"handle": "nlp-player"}));
}

#[test]
fn show_locked_combos_and_partial() {
    turn("nlp-combos");
    let n = call("postflop_node", json!({"handle": "nlp-combos", "line": ""}));
    let k = n["actions"].as_array().unwrap().len();
    let mut row = vec![0.0; k];
    row[0] = 1.0;
    call("postflop_lock", json!({"handle": "nlp-combos", "line": "", "strategy": {"AA": row}, "partial": true, "max_iterations": 0}));
    let l = call("postflop_locks", json!({"handle": "nlp-combos", "combos": true}));
    let d = &l["details"][0];
    assert_eq!(d["kind"], "partial");
    // AA: 6 combos, none on the board Ks9d5c2h.
    assert_eq!(d["hands_locked"], 6);
    let ones = d["combos"].as_array().unwrap().iter().filter(|x| x.as_u64() == Some(1)).count();
    assert_eq!(ones, 6);
    // The whole node: every hand in the range.
    call("postflop_lock", json!({"handle": "nlp-combos", "line": "", "max_iterations": 0}));
    let l = call("postflop_locks", json!({"handle": "nlp-combos", "combos": true}));
    assert_eq!(l["details"][0]["kind"], "all");
    call("postflop_close", json!({"handle": "nlp-combos"}));
}

#[test]
fn undo_puts_the_nodelocks_back() {
    turn("nlp-undo");
    let bet = index("nlp-undo", "r:0:c", "bet");
    call("postflop_lock", json!({"handle": "nlp-undo", "line": "r:0:c", "strategy": pure("nlp-undo", "r:0:c", "bet"), "max_iterations": 0}));
    call("postflop_lock", json!({"handle": "nlp-undo", "line": "r:0:c", "strategy": pure("nlp-undo", "r:0:c", "check"), "earlier": "line", "max_iterations": 0}));
    assert_eq!(in_tree("nlp-undo"), vec!["r:0".to_string(), "r:0:c".into()]);
    // Undo the last edit: back to "always bet" at r:0:c, and the root unlocked again.
    let u = call("postflop_lock", json!({"handle": "nlp-undo", "undo": true, "max_iterations": 0}));
    assert_eq!(u["locked"], json!(["r:0:c"]));
    assert_eq!(u["held"], json!([]));
    for (h, s) in hands("nlp-undo", "r:0:c") {
        assert!((s[bet] - 1.0).abs() < 1e-6, "{h}: {s:?}");
    }
    // Undo the decision's last edit by line (Pio's undo_edit): unlocked, as solved before.
    call("postflop_lock", json!({"handle": "nlp-undo", "undo": true, "line": "r:0:c", "max_iterations": 0}));
    assert!(in_tree("nlp-undo").is_empty());
    assert!(theta_api::call("postflop_lock", &json!({"handle": "nlp-undo", "undo": true, "max_iterations": 0})).is_err());
    // undo_all after several edits.
    call("postflop_lock", json!({"handle": "nlp-undo", "line": "r:0:c", "earlier": "line", "max_iterations": 0}));
    call("postflop_lock", json!({"handle": "nlp-undo", "line": RIVER, "all_runouts": true, "max_iterations": 0}));
    assert_eq!(in_tree("nlp-undo").len(), 50);
    let u = call("postflop_lock", json!({"handle": "nlp-undo", "undo_all": true, "max_iterations": 0}));
    assert_eq!(u["locked"], json!([]));
    assert_eq!(u["edits"], 0);
    assert!(in_tree("nlp-undo").is_empty());
    call("postflop_close", json!({"handle": "nlp-undo"}));
}

#[test]
fn incentives_set_show_clear_undo() {
    turn("nlp-inc");
    let bet = index("nlp-inc", "r:0:c", "bet");
    let r = call("postflop_incentives", json!({"handle": "nlp-inc", "line": "r:0:c", "incentives": {"bet": 2.0}}));
    assert_eq!(r["incentives"][0]["path"], "r:0:c");
    assert_eq!(r["incentives"][0]["incentives"][bet], 2.0);
    let r = call("postflop_incentives", json!({"handle": "nlp-inc", "line": RIVER, "incentives": {"check": 0.5}, "all_runouts": true}));
    assert_eq!(r["incentives"].as_array().unwrap().len(), 49);
    // Undo takes back the last edit (the 48 river decisions).
    call("postflop_lock", json!({"handle": "nlp-inc", "undo": true, "max_iterations": 0}));
    assert_eq!(call("postflop_incentives", json!({"handle": "nlp-inc"}))["incentives"].as_array().unwrap().len(), 1);
    let r = call("postflop_incentives", json!({"handle": "nlp-inc", "clear": true}));
    assert_eq!(r["incentives"], json!([]));
    assert!(theta_api::call("postflop_incentives", &json!({"handle": "nlp-inc", "line": "r:0:c", "incentives": [1.0]})).is_err());
    call("postflop_close", json!({"handle": "nlp-inc"}));
}

/// One combo nodelocked (A♥K♥ at the root): that combo plays the set mix exactly, every other hand keeps solving,
/// and postflop_locks names the combo and its mix. A combo with a board card (A♠K♠ on K♠9♦5♣2♥) is refused.
#[test]
fn single_combo_nodelock() {
    turn("nlp-one");
    let is = |h: &str| h == "AhKh" || h == "KhAh";
    let before = hands("nlp-one", "");
    let (_, row) = before.iter().find(|(h, _)| is(h)).expect("AhKh in OOP's range");
    // The action A♥K♥ takes least, pure: a real change for that one combo.
    let k = (0..row.len()).min_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap();
    let mut pure = vec![0.0; row.len()];
    pure[k] = 1.0;
    let l = call("postflop_lock", json!({"handle": "nlp-one", "line": "", "strategy": {"AhKh": pure}, "partial": true, "max_iterations": 200}));
    assert_eq!(l["locked"].as_array().unwrap().len(), 1, "{}", l["locked"]);
    let after = hands("nlp-one", "");
    for (h, y) in &after {
        if is(h) {
            for (i, v) in y.iter().enumerate() {
                assert!((v - pure[i]).abs() < 1e-6, "{h} plays {y:?}, not {pure:?}");
            }
        }
    }
    // Every other hand kept solving: some moved.
    let others = |v: &[(String, Vec<f64>)]| v.iter().filter(|(h, _)| !is(h)).cloned().collect::<Vec<_>>();
    assert!(max_change(&others(&before), &others(&after)) > 1e-6, "no other hand moved");
    let d = call("postflop_locks", json!({"handle": "nlp-one"}));
    let d = &d["details"][0];
    assert_eq!(d["kind"], "partial");
    assert_eq!(d["hands_locked"], 1);
    let names: Vec<String> = serde_json::from_value(d["hands"].clone()).unwrap();
    assert!(names.len() == 1 && is(&names[0]), "{names:?}");
    let mix: Vec<f64> = serde_json::from_value(d["locked_mix"].clone()).unwrap();
    assert!(mix.iter().zip(&pure).all(|(a, b)| (a - b).abs() < 1e-6), "{mix:?}");
    // A♠K♠ holds the K♠ of the board: no such hand here.
    let e = theta_api::call("postflop_lock", &json!({"handle": "nlp-one", "line": "", "strategy": {"AsKs": pure}, "partial": true, "max_iterations": 0})).unwrap_err();
    assert!(e.to_string().contains("board"), "{e}");
    call("postflop_close", json!({"handle": "nlp-one"}));
}

/// After a nodelock change with no iteration (max_iterations 0: lock only, undo, unlock_all, incentives) every answer
/// that shows strategies says they are stale, until a solve iterates again. An undo cannot take a nodelock's rows
/// back out of the strategy sums, so the strategy shown would otherwise be the undone nodelock's, as if current.
#[test]
fn a_change_without_a_solve_is_marked_stale() {
    turn("nlp-stale");
    let fresh = call("postflop_node", json!({"handle": "nlp-stale", "line": "r:0:c"}));
    assert!(fresh.get("stale").is_none(), "{fresh}");
    call("postflop_lock", json!({"handle": "nlp-stale", "line": "r:0:c", "strategy": pure("nlp-stale", "r:0:c", "bet"), "max_iterations": 50, "accuracy": 0.0}));
    assert!(call("postflop_node", json!({"handle": "nlp-stale", "line": "r:0:c"})).get("stale").is_none(), "solved after the nodelock");
    let u = call("postflop_lock", json!({"handle": "nlp-stale", "undo": true, "max_iterations": 0}));
    assert!(u["after"]["stale"].is_string(), "{}", u["after"]);
    assert!(call("postflop_node", json!({"handle": "nlp-stale", "line": "r:0:c"}))["stale"].is_string());
    // A solve that iterates clears it.
    call("postflop_resolve", json!({"handle": "nlp-stale", "max_iterations": 20, "accuracy": 0.0}));
    assert!(call("postflop_node", json!({"handle": "nlp-stale", "line": "r:0:c"})).get("stale").is_none());
    call("postflop_incentives", json!({"handle": "nlp-stale", "line": "r:0:c", "incentives": {"bet": 1.0}}));
    assert!(call("postflop_node", json!({"handle": "nlp-stale", "line": "r:0:c"}))["stale"].is_string(), "incentives set without a solve");
    call("postflop_close", json!({"handle": "nlp-stale"}));
}

/// all_runouts with one combo: the river cards that block it are skipped (the combo is not in the hand there), and a
/// call that fails part way leaves no nodelock behind (every target or none).
#[test]
fn all_runouts_skips_combos_a_runout_blocks_and_fails_whole() {
    turn("nlp-runouts");
    let n = call("postflop_node", json!({"handle": "nlp-runouts", "line": RIVER}));
    let acts = n["actions"].as_array().unwrap().len();
    let mut mix = vec![0.0; acts];
    mix[0] = 1.0;
    // A♥ A♦: blocked on the A♥ and A♦ rivers only.
    let l = call("postflop_lock", json!({"handle": "nlp-runouts", "line": RIVER, "strategy": {"AhAd": mix}, "partial": true, "all_runouts": true, "max_iterations": 0}));
    assert_eq!(l["paths"].as_array().unwrap().len(), 48, "{}", l["paths"]);
    // Nodelocked on the 46 rivers where A♥A♦ is a hand.
    assert_eq!(in_tree("nlp-runouts").len(), 46, "{:?}", in_tree("nlp-runouts"));
    call("postflop_lock", json!({"handle": "nlp-runouts", "unlock_all": true, "max_iterations": 0}));
    assert!(in_tree("nlp-runouts").is_empty());
    // A hand with a card of the spot's own board fails on every runout: nothing is nodelocked.
    let e = theta_api::call("postflop_lock", &json!({"handle": "nlp-runouts", "line": RIVER, "strategy": {"KsQs": mix}, "partial": true, "all_runouts": true, "max_iterations": 0}));
    assert!(e.is_err());
    assert!(in_tree("nlp-runouts").is_empty(), "a failed call left nodelocks: {:?}", in_tree("nlp-runouts"));
    call("postflop_close", json!({"handle": "nlp-runouts"}));
}
