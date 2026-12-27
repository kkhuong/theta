//! Edited spots start from the last answer (theta-study `spots::head_start`, theta-postflop `warm::carry`;
//! results/warm_resolve_2026-12-22): a postflop_solve under the handle of a solved spot with other stacks or sizes
//! carries its regrets, reaches the same target and the cold solve's answer; a spot that is not near is refused.
//! No ante (pot 20 = dead money at the root).

use serde_json::{json, Value};

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn turn_spot(stack: f64, bets: &str, handle: &str) -> Value {
    json!({"board": "Kh7d2c5s", "pot": 20, "ante": 0, "stack": stack, "threads": 2, "accuracy": 0.2, "handle": handle,
           "oop_range": "AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs,T9s,98s,87s,76s,AKo-ATo,KQo-KJo",
           "ip_range": "QQ-22,AQs-A2s,KQs-K9s,QJs-Q9s,JTs,T9s,98s,87s,AQo-ATo,KQo",
           "bets": {"turn": {"bet": bets, "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}}, "cap": 2})
}

fn ev(r: &Value) -> f64 {
    r["game_value"]["oop"].as_f64().unwrap_or_else(|| panic!("no game value in {r}"))
}

#[test]
fn an_edited_spot_starts_from_the_one_it_replaces() {
    call("postflop_solve", &turn_spot(80.0, "66", "hs"));
    // The stack 10 % deeper and another size, under the same handle: carried.
    let warm = call("postflop_solve", &turn_spot(88.0, "50", "hs"));
    let hs = &warm["run"]["head_start"];
    assert_eq!(hs["from"], "hs", "{hs}");
    assert!(hs.get("refused").is_none(), "{hs}");
    assert_eq!(hs["clock"], 20);
    // The same spot cold under another handle: the same target, the same answer within it.
    let cold = call("postflop_solve", &turn_spot(88.0, "50", "hs_cold"));
    assert!(cold["run"].get("head_start").is_none());
    let (a, b) = (ev(&warm), ev(&cold));
    assert!((a - b).abs() <= 2.0 * 0.2 / 100.0 * 20.0, "head start {a} vs cold {b}");
    // Far deeper (stack-to-pot ratio 4 -> 12): refused, solved cold.
    let deep = call("postflop_solve", &turn_spot(240.0, "50", "hs"));
    assert!(deep["run"]["head_start"]["refused"].as_str().is_some_and(|w| w.contains("stack-to-pot")), "{}", deep["run"]["head_start"]);
}
