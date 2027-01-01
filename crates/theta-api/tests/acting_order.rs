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
        "board": "Kh7d2c5s9h", "pot": 5, "small_blind": 0.5, "big_blind": 1, "ante": 0, "players": players, "bets": {"bet": [75, "a"], "raise": ["a"]},
        "iterations": 2, "bunching": "none",
    })
}

fn postflop_solve_multiway(dealt_in: usize, names: &[&str]) -> Result<Value, String> {
    let mut spot = multiway(names);
    spot["seats"] = json!({"in_pot": names, "players": dealt_in});
    call("postflop_solve_multiway", &spot).map(|answer| answer.json)
}

/// `postflop_solve` says itself who is out of position, and is refused where the seats say otherwise. `postflop_solve_multiway` takes its players in any order.
#[test]
fn the_seats_say_who_acts_first() {
    for (dealt_in, [first, last]) in CASES {
        postflop_solve(dealt_in, [first, last]).unwrap();
        let error =
            postflop_solve(dealt_in, [last, first]).expect_err("players in the wrong order");
        assert!(
            error.contains(&format!("{first} acts before {last} after the flop")),
            "{dealt_in} dealt in: {error}"
        );
        let listed = [[first, last], [last, first]]
            .map(|names| postflop_solve_multiway(dealt_in, &names).unwrap());
        assert_eq!(
            listed[0]["players"], listed[1]["players"],
            "{dealt_in} dealt in"
        );
        assert_eq!(
            [
                &listed[0]["players"][0]["name"],
                &listed[0]["players"][1]["name"]
            ],
            [first, last]
        );
    }
}

/// Every order of the same players is the same solve: their ranges, stacks, bounties, chips put in and nodelocks go with them.
#[test]
fn players_given_by_seat_are_taken_in_any_order() {
    let person = |name: &str, stack: u32, range: &str| json!({"name": name, "stack": stack, "range": range, "invested": stack / 10});
    let players = [
        person("SB", 30, "QQ,AJs"),
        person("BB", 20, "TT,KQs"),
        person("CO", 50, "AA,AJs,JJ"),
    ];
    let bounties = [3, 1, 2];
    // (By name, and by place at a table of five.)
    for at_places in [false, true] {
        let solve = |order: [usize; 3]| {
            let mut spot = multiway(&[]);
            spot["pot"] = json!(10);
            spot["players"] = json!(order.map(|player| players[player].clone()));
            let mut bounty = json!(order.map(|player| bounties[player]));
            if at_places {
                for (listed, player) in order.into_iter().enumerate() {
                    spot["players"][listed]["seat"] = json!([3, 4, 1][player]);
                }
                spot["table_stacks"] = json!([40, 50, 40, 30, 20]);
                bounty = json!([1, 2, 1, 3, 1]);
            }
            spot["equity"] = json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": bounty}});
            spot["locks"] = json!([{"line": "", "player": order.iter().position(|&player| player == 0), "strategy": {"x": "QQ:0.25,AJs"}}]);
            let mut answer = call("postflop_solve_multiway", &spot)
                .unwrap_or_else(|e| panic!("{order:?}, places {at_places}: {e}"))
                .json;
            ["players", "tree", "locks"].map(|part| answer[part].take())
        };
        let as_they_act = solve([0, 1, 2]);
        for order in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            assert_eq!(solve(order), as_they_act, "{order:?}, places {at_places}");
        }
    }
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
    // With a third player in the pot no two were dealt in, whatever the third is called; and where nobody folded, no more than are in the pot.
    let error = call("postflop_solve_multiway", &multiway(&["BB", "SB", "Ann"])).unwrap_err();
    assert!(
        error.contains("SB acts before BB") && !error.contains("seats.players: 2"),
        "{error}"
    );
    let error = two_players(
        json!({"bunching": "nobody folded", "seats": {"oop": "SB", "ip": "BB", "players": 8}}),
    )
    .unwrap_err();
    assert!(error.contains("8 were dealt in"), "{error}");
}

/// A name that is a seat only at a table of a known size is taken where it is listed, and the answer says so.
#[test]
fn a_name_that_needs_the_size_of_the_table_is_told() {
    let codes = |spot: &Value| {
        let answer = call("postflop_solve_multiway", spot).unwrap().json;
        let warnings = answer["warnings"].as_array().cloned().unwrap_or_default();
        warnings
            .iter()
            .any(|warning| warning["code"] == "seats_not_known")
    };
    let mut spot = multiway(&["UTG", "BB"]);
    assert!(codes(&spot));
    (spot["players"][0]["name"], spot["players"][1]["name"]) = (json!("BB"), json!("UTG"));
    spot["seats"] = json!({"players": 6});
    assert!(!codes(&spot) && !codes(&multiway(&["Ann", "BB"])));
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
    // (Right after a dead small blind, which nobody said.)
    let error = solve([("BB", 5), ("HJ", 2), ("CO", 3)]).unwrap_err();
    assert!(error.contains("dead_sb"), "{error}");
    for players in [
        [("SB", 4), ("BB", 5), ("CO", 3)],
        [("SB", 4), ("BB", 5), ("LJ", 2)],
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
    // Every operation of a spot, and what only asks whether an answer is there.
    let cache = theta_api::cache::Cache::from_env().unwrap();
    let report = |oop: &str, ip: &str| {
        json!({"flops": ["Kh7d2c"], "spot": {"pot": 5, "stack": 20, "oop_range": "QQ", "ip_range": "AA", "ante": 0, "bunching": "none", "max_iterations": 2,
        "bets": {"flop": {"bet": "75"}, "turn": {"bet": "75"}, "river": {"bet": "75"}}, "seats": {"oop": oop, "ip": ip, "players": 8}}})
    };
    call("postflop_report", &report("BB", "BTN")).unwrap();
    assert!(
        cache.has("postflop_report", &report("BB", "CO")),
        "this test needs the report in the cache"
    );
    assert!(
        !cache.has("postflop_report", &report("BTN", "BB"))
            && call("postflop_report", &report("BTN", "BB")).is_err()
    );
    postflop_solve_multiway(2, &["BB", "SB"]).unwrap();
    assert!(!postflop_solve_multiway(2, &["BB", "SB"]).unwrap()["cached"].is_null());
    assert!(call("postflop_solve_multiway", &multiway(&["BB", "SB"])).is_err());
    // And players by seat are one question in any order.
    postflop_solve_multiway(8, &["BB", "BTN"]).unwrap();
    assert!(!postflop_solve_multiway(8, &["BTN", "BB"]).unwrap()["cached"].is_null());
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
    let error = load().unwrap_err();
    assert!(
        error.contains("BB acts before BTN") && !error.contains("cannot read"),
        "{error}"
    );
}

/// A file made of a file (the app's "Save..." and "Solve further" of 3 and 4 players) says who sat where as the first one does, and opens.
#[test]
fn a_file_of_a_file_still_says_who_sat_where() {
    let folder = theta_runtime::tempdir::TempDir::new("acting-order-again");
    let mut dead_small_blind = multiway(&["BB", "HJ", "CO"]);
    for (player, seat) in [5, 2, 3].into_iter().enumerate() {
        dead_small_blind["players"][player]["seat"] = json!(seat);
    }
    dead_small_blind["table_stacks"] = json!([20, 20, 20, 20, 20, 20]);
    dead_small_blind["seats"] = json!({"in_pot": ["BB", "HJ", "CO"], "dead_sb": true});
    dead_small_blind["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
    let mut two_said = multiway(&["BB", "SB"]);
    two_said["seats"] = json!({"in_pot": ["BB", "SB"], "players": 2});
    let mut nobody_folded = multiway(&["BB", "SB"]);
    nobody_folded["bunching"] = json!("nobody folded");
    for (i, mut spot) in [dead_small_blind, two_said, nobody_folded]
        .into_iter()
        .enumerate()
    {
        let file = |n: usize| folder.path().join(format!("{i}-{n}.theta"));
        spot["save"] = json!(file(0));
        call("postflop_solve_multiway", &spot).unwrap_or_else(|e| panic!("{spot}: {e}"));
        for (n, more) in [(0, json!({})), (1, json!({"iterations": 2}))] {
            let mut again = json!({"file": file(n), "save": file(n + 1)});
            again
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            call("postflop_load_multiway", &again).unwrap_or_else(|e| panic!("{i}, file {n}: {e}"));
        }
        call("postflop_load_multiway", &json!({"file": file(2)}))
            .unwrap_or_else(|e| panic!("{i}, the last file: {e}"));
    }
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
        "board": "Kh7d2c5s9h", "pot": 5, "iterations": 2, "bunching": "none", "bets": {"bet": [75, "a"], "raise": ["a"]},
        "players": [{"name": "Ann", "stack": 20, "range": "QQ"}, {"name": "BB", "stack": 20, "range": "AA"}],
    });
    call("postflop_solve_multiway", &spot).unwrap();
    // Two seats and nobody says how many were dealt in: a fuller table than heads-up.
    for button in ["BTN", "bu"] {
        spot["players"][0]["name"] = json!(button);
        let answer = call("postflop_solve_multiway", &spot).unwrap().json;
        assert_eq!(answer["players"][0]["name"], "BB", "{button}");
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
    assert_eq!(
        named(["UTG", "BB", "HJ"], json!(6)).unwrap()["players"][0]["name"],
        "BB"
    );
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
        table.check_order(&by_name, dealt_in).unwrap();
        check_places(&by_place, dealt_in).unwrap();
        for i in 1..dealt_in {
            let (mut names, mut places) = (by_name.clone(), by_place.clone());
            names.swap(i - 1, i);
            places.swap(i - 1, i);
            assert!(
                table.check_order(&names, dealt_in).is_err(),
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
            "bets": {"bet": [75, "a"], "raise": ["a"]}, "seats": {"in_pot": [button, "BB"], "players": 2},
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
