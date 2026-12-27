//! `postflop_solve_multiway` with `table_stacks`: every player has a seat of its own. Until 2026-12-22 two players
//! given the same seat were accepted, and the payoffs merged them into one seat (one stack, one share of the pot).

use serde_json::{json, Value};

fn args(seats: [usize; 3]) -> Value {
    let player = |name: &str, range: &str, seat: usize| json!({"name": name, "stack": 40, "range": range, "seat": seat});
    json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
        "players": [player("A", "KK,QQ", seats[0]), player("B", "AA,AK", seats[1]), player("C", "TT,AQ", seats[2])],
        "table_stacks": [50, 50, 50, 50],
        "equity": {"model": "icm", "payouts": [50, 30, 20]},
        "bets": {"bet": [50], "raise": [], "allin": true},
        "iterations": 2, "threads": 1,
    })
}

#[test]
fn two_players_in_one_seat_are_refused() {
    let e = theta_api::call("postflop_solve_multiway", &args([0, 2, 0])).expect_err("refused");
    assert!(e.contains("seat 0 is given to two players"), "{e}");
    assert!(theta_api::call("postflop_solve_multiway", &args([3, 1, 0])).is_ok());
}
