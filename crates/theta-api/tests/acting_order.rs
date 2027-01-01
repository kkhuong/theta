//! Who acts first after the flop, wherever a player's seat comes in: the button last and the blinds first, and heads-up (two dealt in) the big
//! blind first, as the button posts the small blind. Until 2027-01-01 a call that listed its players in another order than their seats act in
//! was solved as listed, without a word.

use serde_json::{json, Value};
use theta_api::call;
use theta_preflop::betting::postflop_place;
use theta_preflop::positions::Position;

/// Players dealt in, the two in the pot as they act after the flop.
const CASES: [(usize, [&str; 2]); 3] = [(2, ["BB", "BTN"]), (8, ["BB", "BTN"]), (8, ["SB", "BB"])];

fn postflop_solve(dealt_in: usize, [oop, ip]: [&str; 2]) -> Result<Value, String> {
    let spot = json!({
        "board": "Kh7d2c5s9h", "pot": 5, "stack": 20, "small_blind": 0.5, "big_blind": 1, "oop_range": "QQ,AJs", "ip_range": "AA,KQs",
        "bets": {"river": {"bet": "75", "raise": "a"}}, "max_iterations": 2, "bunching": "none",
        "seats": {"oop": oop, "ip": ip, "players": dealt_in},
    });
    call("postflop_solve", &spot).map(|answer| answer.json)
}

/// The players by the names of their seats.
fn postflop_solve_multiway(dealt_in: usize, names: &[&str]) -> Result<Value, String> {
    let players: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "stack": 20, "range": "QQ,AJs,KQs,TT"}))
        .collect();
    let spot = json!({
        "board": "Kh7d2c5s9h", "pot": 5, "small_blind": 0.5, "big_blind": 1, "players": players, "bets": {"bet": [75], "raise": [], "allin": true},
        "iterations": 2, "bunching": "none", "seats": {"in_pot": names, "players": dealt_in},
    });
    call("postflop_solve_multiway", &spot).map(|answer| answer.json)
}

#[test]
fn a_call_lists_its_players_in_the_order_they_act() {
    for (dealt_in, [first, last]) in CASES {
        let says_why = |answer: Result<Value, String>| {
            let error = answer.expect_err("players in the wrong order");
            assert!(
                error.contains(&format!("{first} acts before {last} after the flop")),
                "{dealt_in} dealt in: {error}"
            );
        };
        postflop_solve(dealt_in, [first, last]).unwrap();
        says_why(postflop_solve(dealt_in, [last, first]));
        postflop_solve_multiway(dealt_in, &[first, last]).unwrap();
        says_why(postflop_solve_multiway(dealt_in, &[last, first]));
    }
    postflop_solve_multiway(8, &["SB", "BB", "CO", "BTN"]).unwrap();
    assert!(postflop_solve_multiway(8, &["SB", "BB", "BTN", "CO"]).is_err());
}

/// Names that are no seats say nothing of the order.
#[test]
fn players_named_otherwise_act_as_listed() {
    postflop_solve_multiway(8, &["BB", "BTN"]).unwrap();
    let mut spot = json!({
        "board": "Kh7d2c5s9h", "pot": 5, "iterations": 2, "bunching": "none", "bets": {"bet": [75], "raise": [], "allin": true},
        "players": [{"name": "Ann", "stack": 20, "range": "QQ"}, {"name": "BB", "stack": 20, "range": "AA"}],
    });
    call("postflop_solve_multiway", &spot).unwrap();
    // Two seats and nobody says how many were dealt in: a fuller table than heads-up.
    spot["players"][0]["name"] = json!("BTN");
    assert!(call("postflop_solve_multiway", &spot).is_err());
}

/// The order by the seats' names is the one by their places at the table, which spots from a hand before the flop, My Hands and the hand
/// histories go by.
#[test]
fn names_and_places_give_one_order() {
    for dealt_in in 2..=9 {
        let mut by_place: Vec<usize> = (0..dealt_in).collect();
        by_place.sort_by_key(|&seat| postflop_place(dealt_in, false, seat));
        let mut by_name = by_place.clone();
        by_name.sort_by_key(|&seat| {
            Position::at(seat, dealt_in, false)
                .unwrap()
                .after_flop(Some(dealt_in))
        });
        assert_eq!(by_name, by_place, "{dealt_in} dealt in");
    }
    let button = Position::BTN.after_flop(Some(2));
    assert_eq!(
        button,
        Position::SB.after_flop(Some(2)),
        "heads-up they are one seat"
    );
}

/// Heads-up nobody folded, so the blinds of an all-in player's pot are the two players' own, whatever the button is called.
#[test]
fn a_heads_up_table_has_no_third_blind() {
    let values = |button: &str| {
        let spot = json!({
            "board": "Kh7d2c5s9h", "pot": 6, "small_blind": 0.5, "big_blind": 1, "iterations": 2, "bunching": "none",
            "bets": {"bet": [75], "raise": [], "allin": true}, "seats": {"in_pot": [button, "BB"], "players": 2},
            "players": [{"name": "BB", "stack": 0, "range": "QQ", "invested": 3}, {"name": button, "stack": 10, "range": "AA,TT", "invested": 3}],
        });
        let answer = call("postflop_solve_multiway", &spot).unwrap().json;
        assert!(
            answer["warnings"].is_null(),
            "every chip of the pot is somebody's: {}",
            answer["warnings"]
        );
        answer["players"].clone()
    };
    let evs = |button: &str| [0, 1].map(|player| values(button)[player]["ev"].clone());
    assert_eq!(evs("BTN"), evs("SB"));
}
