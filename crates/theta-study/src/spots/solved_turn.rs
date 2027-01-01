//! The turn spot the tests of one decision solve (`from_here`, `other_sizes`).

use super::*;

/// Its handle. `more`: what the call has beside the spot, or other than it.
pub(super) fn solved_turn(handle: Option<&str>, accuracy: f64, max_iterations: u64, more: Value) -> String {
    let mut v = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 250, "oop_range": "22+,A2s+,KTs+,QTs+,JTs,T9s,98s,AJo+,KQo", "ip_range": "55+,A8s+,K9s+,Q9s+,J9s+,T8s+,97s+,ATo+,KJo+",
        "cap": 2, "bets": {"turn": {"bet": "66", "raise": "60"}, "river": {"bet": "66", "raise": "60"}}, "bunching": "none", "device": "cpu", "threads": 2, "accuracy": accuracy, "max_iterations": max_iterations, "settle": false});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    register(handle.map(String::from), build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0)
}
