//! Who acts first after the flop, wherever a player's seat comes in: the button last and the blinds first, and heads-up (two dealt in) the big
//! blind first, as the button posts the small blind. A wrong order, or seats the table does not have, would be another game without a word.

mod alone;

use serde_json::{json, Value};
use theta_api::call;
use theta_preflop::betting::postflop_place;
use theta_preflop::positions::{check_places, Position, Table};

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

/// The players by the names of their seats, and nothing else of who sat where.
fn multiway(names: &[&str]) -> Value {
    let players: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "stack": 20, "range": "QQ,AJs,KQs,TT"}))
        .collect();
    json!({
        "board": "Kh7d2c5s9h", "pot": 5, "small_blind": 0.5, "big_blind": 1, "ante": 0, "players": players, "bets": {"bet": [75], "raise": [], "allin": true},
        "iterations": 2, "bunching": "none",
    })
}

fn postflop_solve_multiway(dealt_in: usize, names: &[&str]) -> Result<Value, String> {
    let mut spot = multiway(names);
    spot["seats"] = json!({"in_pot": names, "players": dealt_in});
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

/// A call before `seats` say how many were dealt in, both players with the same range.
fn two_players(more: Value) -> Result<Value, String> {
    let mut spot = json!({
        "board": "Kh7d2c5s9h", "pot": 5, "stack": 20, "small_blind": 0.5, "big_blind": 1, "oop_range": "QQ,AJs", "ip_range": "AA,KQs",
        "bets": {"river": {"bet": "75", "raise": "a"}}, "max_iterations": 2, "ante": 0,
    });
    spot.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    call("postflop_solve", &spot).map(|answer| answer.json)
}

/// Two were dealt in where nobody folded, and where the next hands are played by the two in the pot alone: in the call, and in the file of its solve.
#[test]
fn two_dealt_in_is_known_without_their_number() {
    let folder = theta_runtime::tempdir::TempDir::new("acting-order");
    let payouts = json!({"model": "fgs", "payouts": [60, 40], "depth": 1});
    let heads_up = [
        json!({"bunching": "nobody folded"}),
        json!({"equity": payouts, "table": {"stacks": [20, 20], "other_stacks": []}}),
        json!({"equity": payouts, "table": {"table_stacks": [20, 20], "seats": [1, 0]}}),
        json!({"equity": payouts}),
    ];
    for (i, more) in heads_up.into_iter().enumerate() {
        for button in ["SB", "BTN"] {
            let path = folder.path().join(format!("{i}-{button}.theta"));
            let mut spot = more.clone();
            spot["seats"] = json!({"oop": "BB", "ip": button});
            spot["save"] = json!(path);
            two_players(spot.clone()).unwrap_or_else(|e| panic!("{spot}: {e}"));
            call("postflop_load", &json!({"file": path}))
                .unwrap_or_else(|e| panic!("{spot}, its file: {e}"));
            spot["seats"] = json!({"oop": button, "ip": "BB"});
            assert!(two_players(spot).unwrap_err().contains("BB acts before"));
        }
    }
    // Others at the table: the small blind acts first again.
    assert!(two_players(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"other_stacks": [20]}, "seats": {"oop": "BB", "ip": "SB"}})).is_err());
}

/// Of BB and SB with nobody saying how many were dealt in, both tables are named: neither order is the wrong one.
#[test]
fn the_blinds_alone_are_asked_how_many_were_dealt_in() {
    let both = "SB acts before BB at a table of three or more. Heads-up BB acts first: say that two were dealt in (seats.players: 2)";
    let error =
        two_players(json!({"bunching": "none", "seats": {"oop": "BB", "ip": "SB"}})).unwrap_err();
    assert!(error.contains(both), "{error}");
    let mut spot = multiway(&["BB", "SB"]);
    let error = call("postflop_solve_multiway", &spot).unwrap_err();
    assert!(error.contains(both), "{error}");
    spot["bunching"] = json!("nobody folded");
    call("postflop_solve_multiway", &spot).unwrap();
}

/// The seats said twice, by names and by places in `table_stacks`, are one table.
#[test]
fn names_and_places_of_one_call_agree() {
    let solve = |players: [(&str, usize); 3]| {
        let names = players.map(|player| player.0);
        let mut spot = multiway(&names);
        for (player, (_, seat)) in players.into_iter().enumerate() {
            spot["players"][player]["seat"] = json!(seat);
        }
        spot["table_stacks"] = json!([20, 20, 20, 20, 20, 20]);
        call("postflop_solve_multiway", &spot).map(|answer| answer.json)
    };
    solve([("SB", 4), ("BB", 5), ("BTN", 3)]).unwrap();
    solve([("Ann", 4), ("BB", 5), ("bu", 3)]).unwrap();
    // (Nobody in the small blind: the button is right before the big blind, and acts last.)
    solve([("BB", 5), ("LJ", 1), ("BTN", 4)]).unwrap();
    for players in [
        [("SB", 4), ("BB", 5), ("CO", 3)],
        [("BTN", 4), ("BB", 5), ("CO", 3)],
        [("BB", 5), ("CO", 2), ("SB", 4)],
    ] {
        let error = solve(players).expect_err("other seats than their names'");
        assert!(error.contains("is in seat"), "{players:?}: {error}");
    }
    let two = |oop: &str, ip: &str| {
        two_players(
            json!({"bunching": "none", "equity": {"model": "icm", "payouts": [50, 30, 20]}, "seats": {"oop": oop, "ip": ip},
            "table": {"table_stacks": [20, 20, 20, 20, 20, 20], "seats": [5, 3]}}),
        )
    };
    two("BB", "BTN").unwrap();
    assert!(two("BB", "CO")
        .unwrap_err()
        .contains("a player called CO is in seat 3, which is the BTN"));
}

/// The cache's question has no seats in it, which change no answer: a call refused for them finds none either.
#[test]
fn the_cache_answers_no_call_that_is_refused() {
    let folder = theta_runtime::tempdir::TempDir::new("acting-order-cache");
    if !alone::alone("the_cache_answers_no_call_that_is_refused", |program| {
        program
            .env("THETA_CACHE_DIR", folder.path())
            .env_remove("THETA_CACHE");
    }) {
        return;
    }
    let two = |oop: &str, ip: &str| {
        two_players(json!({"bunching": "none", "seats": {"oop": oop, "ip": ip, "players": 8}}))
    };
    two("BB", "BTN").unwrap();
    assert!(
        !two("BB", "CO").unwrap()["cached"].is_null(),
        "this test needs the answer in the cache"
    );
    assert!(two("BTN", "BB").unwrap_err().contains("BB acts before BTN"));
    postflop_solve_multiway(2, &["BB", "SB"]).unwrap();
    assert!(!postflop_solve_multiway(2, &["BB", "SB"]).unwrap()["cached"].is_null());
    assert!(call("postflop_solve_multiway", &multiway(&["BB", "SB"])).is_err());
}

/// A file whose words have the players in another order is refused as the call is.
#[test]
fn a_file_in_the_wrong_order_is_refused() {
    let folder = theta_runtime::tempdir::TempDir::new("acting-order-file");
    let path = folder.path().join("a.theta");
    let mut spot = multiway(&["BB", "BTN"]);
    spot["save"] = json!(path);
    call("postflop_solve_multiway", &spot).unwrap();
    let load = || call("postflop_load_multiway", &json!({"file": path})).map(|answer| answer.json);
    load().unwrap();
    let swapped = theta_runtime::stored::mangled::meta(&std::fs::read(&path).unwrap(), |meta| {
        let players = meta.pointer_mut("/settings/spot/players").unwrap();
        (players[0]["name"], players[1]["name"]) = (json!("BTN"), json!("BB"));
    });
    std::fs::write(&path, swapped).unwrap();
    assert!(load().unwrap_err().contains("BB acts before BTN"));
}

/// More players than were dealt in, and seats that the table does not have.
#[test]
fn a_table_that_cannot_be_is_refused() {
    let two = |oop: &str, ip: &str, table: Value| {
        let mut seats = json!({"oop": oop, "ip": ip});
        seats
            .as_object_mut()
            .unwrap()
            .extend(table.as_object().unwrap().clone());
        two_players(json!({"bunching": "none", "seats": seats}))
    };
    for (answer, why) in [
        (
            two("SB", "CO", json!({"players": 2})),
            "a table of 2 has no CO",
        ),
        (
            two("BB", "LJ", json!({"players": 5})),
            "a table of 5 has no LJ",
        ),
        (two("SB", "BTN", json!({"players": 2})), "one seat"),
        (
            two("BTN", "BTN", json!({"players": 6})),
            "two players in the BTN",
        ),
        (
            postflop_solve_multiway(6, &["BB", "BTN", "BTN"]),
            "two players in the BTN",
        ),
        (
            two("SB", "BTN", json!({"players": 6, "dead_sb": true})),
            "without a small blind has no SB",
        ),
        (
            two("BB", "BTN", json!({"players": 2, "dead_sb": true})),
            "the button posts the small blind",
        ),
        (
            postflop_solve_multiway(2, &["BB", "SB", "BTN"]),
            "3 players in the pot, and 2 were dealt in",
        ),
        (
            postflop_solve_multiway(3, &["BB", "CO", "BTN"]),
            "a table of 3 has no CO",
        ),
    ] {
        let error = answer.expect_err(why);
        assert!(error.contains(why), "{why}: {error}");
    }
    two("BB", "LJ", json!({"players": 5, "dead_sb": true})).unwrap();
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
    for button in ["BTN", "bu"] {
        spot["players"][0]["name"] = json!(button);
        assert!(call("postflop_solve_multiway", &spot).is_err(), "{button}");
    }
    // The seats among the names act in their order, and GTO Wizard's names are read where the table's size is said.
    let named = |names: [&str; 3], dealt_in: Value| {
        let players =
            names.map(|name| json!({"name": name, "stack": 20, "range": "QQ,AJs,KQs,TT"}));
        let mut spot = spot.clone();
        (spot["players"], spot["seats"]) = (json!(players), json!({"players": dealt_in}));
        call("postflop_solve_multiway", &spot).map(|answer| answer.json)
    };
    named(["Ann", "BB", "BTN"], Value::Null).unwrap();
    assert!(named(["Ann", "BTN", "BB"], Value::Null).is_err());
    named(["UTG", "BB", "HJ"], Value::Null).unwrap();
    assert!(named(["UTG", "BB", "HJ"], json!(6)).is_err());
    named(["BB", "UTG", "HJ"], json!(6)).unwrap();
}

/// The order by the seats' names is the one by their places at the table, which spots from a hand before the flop, My Hands and the hand
/// histories go by.
#[test]
fn names_and_places_give_one_order() {
    // (Nobody's small blind is dead heads-up, and nine players without one have no name for the first.)
    let tables = (2..=9)
        .map(|dealt_in| (dealt_in, false))
        .chain((3..=8).map(|dealt_in| (dealt_in, true)));
    for (dealt_in, dead_sb) in tables {
        let mut by_place: Vec<usize> = (0..dealt_in).collect();
        by_place.sort_by_key(|&seat| postflop_place(dealt_in, dead_sb, seat));
        let name = |&seat: &usize| Position::at(seat, dealt_in, dead_sb).unwrap();
        let table = Table {
            dealt_in: Some(dealt_in),
            dead_sb,
        };
        let by_name: Vec<Position> = by_place.iter().map(name).collect();
        table.check_order(&by_name).unwrap();
        check_places(&by_place, dealt_in).unwrap();
        for i in 1..dealt_in {
            let (mut names, mut places) = (by_name.clone(), by_place.clone());
            names.swap(i - 1, i);
            places.swap(i - 1, i);
            assert!(
                table.check_order(&names).is_err(),
                "{dealt_in} dealt in, dead small blind {dead_sb}: {names:?}"
            );
            // (Places alone do not say whether the small blind is dead: two orders are right.)
            let either = [false, true].map(|dead_sb| {
                places.windows(2).all(|two| {
                    postflop_place(dealt_in, dead_sb, two[0])
                        < postflop_place(dealt_in, dead_sb, two[1])
                })
            });
            assert_eq!(
                check_places(&places, dealt_in).is_ok(),
                either.contains(&true),
                "{places:?} of {dealt_in}"
            );
        }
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
