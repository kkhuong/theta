//! The resource manager's memory budget for open postflop spots (refactor phase 4): over
//! `THETA_OPEN_SOLVES_MB`, the spot used longest ago goes to a `.theta` file and comes back on use with the
//! same numbers. Its own process (the budget is read once): nextest runs each test file's tests apart, and
//! this file has one test.

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};

fn solve(handle: &str, pot: u32) -> Value {
    theta_api::call(
        "postflop_solve",
        &json!({"board": "Ks7s2h5h", "pot": pot, "stack": 200, "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
                "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}}, "max_iterations": 40, "accuracy": 0, "handle": handle, "threads": 2}),
    )
    .unwrap()
    .json
}

fn node(handle: &str, line: &str) -> Value {
    theta_api::call("postflop_node", &json!({"handle": handle, "line": line, "hands": true})).unwrap().json
}

fn registry(name: &str) -> theta_runtime::registry::Stats {
    theta_runtime::registry::report().into_iter().find(|s| s.name == name).expect("registered")
}

#[test]
fn idle_spots_spill_and_come_back_the_same() {
    std::env::set_var("THETA_OPEN_SOLVES_MB", "1");
    std::env::set_var("THETA_CACHE", "off");
    std::env::set_var("THETA_TUNE", "off");
    let cache = TempDir::new("spill");
    std::env::set_var("THETA_CACHE_DIR", &*cache);
    solve("a", 100);
    let before = [node("a", ""), node("a", "check"), node("a", "bet 50")];
    // A second spot over the budget: "a" is idle, so it goes to disk.
    solve("b", 120);
    let s = registry("postflop.spots");
    assert!(s.spilled >= 1, "{s:?}");
    assert_eq!(s.entries, 2);
    // Reading "a" brings it back (and "b" goes out in its place).
    let after = [node("a", ""), node("a", "check"), node("a", "bet 50")];
    assert_eq!(before, after, "the same numbers after a spill and a reload");
    // It keeps solving from where it was: a lock and a resolve work on the reloaded tree.
    let r = theta_api::call("postflop_resolve", &json!({"handle": "a", "max_iterations": 5, "accuracy": 0}));
    assert!(r.is_ok(), "{r:?}");
    let open = theta_api::call("postflop_close", &json!({"handle": ""})).unwrap().json;
    assert_eq!(open["open"], json!(["a", "b"]));
    theta_api::call("postflop_close", &json!({"handle": "all"})).unwrap();
    assert_eq!(registry("postflop.spots").entries, 0);
}
