//! Three and four players given by seat are one spot in whatever order a call lists them: one answer, with the solve cache and without it, and what there is
//! to say of a player is said of the one the call meant.

use serde_json::{json, Value};
use theta_api::call;
use theta_runtime::tempdir::TempDir;

const SOLVE: &str = "postflop_solve_multiway";

/// A river of `players`, with `more` over it.
fn river(players: Value, more: Value) -> Value {
    let mut spot = json!({
        "board": "Kh7d2c5s9h", "pot": 9, "small_blind": 0.5, "big_blind": 1, "ante": 1, "ante_type": "bb_ante_first", "players": players,
        "bets": {"bet": [75, "a"], "raise": []}, "cap": 2, "iterations": 4, "check_every": 4, "threads": 1, "device": "cpu", "hand_evs": true,
    });
    let more = more.as_object().unwrap().clone();
    spot.as_object_mut().unwrap().extend(more);
    spot
}

fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![vec![]];
    }
    let with = |fewer: Vec<usize>| {
        (0..n).map(move |at| {
            let mut order = fewer.clone();
            order.insert(at, n - 1);
            order
        })
    };
    orders(n - 1).into_iter().flat_map(with).collect()
}

fn listed(spot: &Value, order: &[usize]) -> Value {
    let mut out = spot.clone();
    out["players"] = order.iter().map(|&p| spot["players"][p].clone()).collect();
    out
}

/// What is the spot's and not the call's or the clock's: a player without a name is called by the number the call gives.
fn answer(out: &Value) -> Value {
    let mut folds = out["bunching"].clone();
    if let Some(folds) = folds.as_object_mut() {
        folds.remove("build_seconds");
    }
    let all = json!([out["players"], out["nodes"], folds, out["iterations"]]);
    let without_numbers = (0..4).fold(all.to_string(), |text, n| {
        text.replace(&format!("\"P{n}\""), "null")
    });
    serde_json::from_str(&without_numbers).unwrap()
}

fn warned(out: &Value, code: &str) -> Option<String> {
    let warnings = out["warnings"].as_array()?;
    let of_code = warnings.iter().find(|w| w["code"] == code)?;
    Some(of_code["message"].as_str()?.to_string())
}

/// Spots whose players say where they sit, each listed as they act after the flop.
fn spots() -> Vec<(&'static str, Value)> {
    let player = |range: &str, stack: f64, more: Value| {
        let mut p = json!({"range": range, "stack": stack});
        p.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        p
    };
    let at = |seat: usize, range: &str, stack: f64| player(range, stack, json!({"seat": seat}));
    let named = |name: &str, range: &str| player(range, 20.0, json!({"name": name}));
    let five = json!([30, 20, 40, 20, 25]);
    let icm = json!({"model": "icm", "payouts": [50, 30, 20]});
    let mut bounties = icm.clone();
    bounties["bounty"] = json!({"type": "progressive", "bounties": [10, 20, 15, 5]});
    let mut sits_out = named("CO", "JJ,KQs");
    sits_out["sit_out"] = json!(true);
    vec![
        (
            "places alone, the folds by the charts",
            river(
                json!([
                    at(3, "QQ,A5s", 20.0),
                    at(4, "JJ,KQs", 25.0),
                    at(1, "AA,TT", 20.0)
                ]),
                json!({"table_stacks": five}),
            ),
        ),
        (
            "four places, prizes",
            river(
                json!([
                    at(3, "QQ,A5s", 20.0),
                    at(4, "JJ,KQs", 25.0),
                    at(1, "AA,TT", 20.0),
                    at(2, "99,AKs", 40.0)
                ]),
                json!({"table_stacks": five, "equity": icm}),
            ),
        ),
        (
            "a dead small blind, said",
            river(
                json!([
                    at(3, "QQ,A5s", 20.0),
                    at(0, "JJ,KQs", 30.0),
                    at(2, "AA,TT", 40.0)
                ]),
                json!({"table_stacks": [30, 20, 40, 20], "seats": {"dead_sb": true}}),
            ),
        ),
        (
            "a dead small blind, by the button's name",
            river(
                json!([
                    player("QQ,A5s", 20.0, json!({"seat": 4, "name": "BB"})),
                    player("JJ,KQs", 20.0, json!({"seat": 1, "name": "HJ"})),
                    player("AA,TT", 20.0, json!({"seat": 3, "name": "BTN"}))
                ]),
                json!({"table_stacks": [30, 20, 40, 20, 20]}),
            ),
        ),
        (
            "names, a lock, own sizes, who sits out",
            river(
                json!([
                    named("SB", "QQ,A5s"),
                    named("BB", "77,T9s"),
                    sits_out,
                    named("BTN", "AA,TT")
                ]),
                json!({"bunching": "none", "seats": {"players": 6}, "locks": [{"line": "x", "player": "BB", "strategy": {"x": "77,T9s"}}],
                    "bets": {"bet": [75, "a"], "raise": [], "BTN": {"bet": [33]}}}),
            ),
        ),
        (
            "names, others at the table, bounties",
            river(
                json!([
                    named("SB", "QQ,A5s"),
                    named("BB", "JJ,KQs"),
                    named("BTN", "AA,TT")
                ]),
                json!({"bunching": "none", "others": [35], "equity": bounties}),
            ),
        ),
    ]
}

/// Bounties without `table_stacks` are by player: they go with theirs.
fn with_bounties(spot: &Value, mut call: Value, order: &[usize]) -> Value {
    if spot["table_stacks"].is_null() && !spot["equity"]["bounty"].is_null() {
        let of = &spot["equity"]["bounty"]["bounties"];
        let n = order.len();
        let all = order
            .iter()
            .copied()
            .chain(n..of.as_array().unwrap().len())
            .map(|p| of[p].clone());
        call["equity"]["bounty"]["bounties"] = all.collect();
    }
    call
}

#[test]
fn every_order_is_one_spot() {
    let dir = TempDir::new("any-order");
    std::env::set_var("THETA_CACHE_DIR", dir.path().join("cache"));
    std::env::set_var("THETA_CACHE", "on");
    for (what, spot) in spots() {
        let as_they_act = call(SOLVE, &spot)
            .unwrap_or_else(|e| panic!("{what}: {e}"))
            .json;
        assert!(
            warned(&as_they_act, "players_put_in_order").is_none(),
            "{what}"
        );
        for order in orders(spot["players"].as_array().unwrap().len()) {
            let one = with_bounties(&spot, listed(&spot, &order), &order);
            for cache in [true, false] {
                let mut one = one.clone();
                one["cache"] = json!(cache);
                let out = call(SOLVE, &one)
                    .unwrap_or_else(|e| panic!("{what}, {order:?}: {e}"))
                    .json;
                assert_eq!(
                    answer(&out),
                    answer(&as_they_act),
                    "{what}, {order:?}, cache {cache}"
                );
                // Whoever reads the answer by their own order is told that it has another.
                assert_eq!(
                    warned(&out, "players_put_in_order").is_some(),
                    !order.is_sorted(),
                    "{what}, {order:?}, cache {cache}: {}",
                    out["warnings"]
                );
            }
            // And its file is the same file.
            let file = dir.path().join("x.theta");
            let mut saved = one;
            (saved["save"], saved["overwrite"]) = (json!(file), json!(true));
            call(SOLVE, &saved).unwrap_or_else(|e| panic!("{what}, {order:?}, saved: {e}"));
            let opened = call("postflop_load_multiway", &json!({"file": file}))
                .unwrap_or_else(|e| panic!("{what}, {order:?}, opened: {e}"))
                .json;
            assert_eq!(
                answer(&opened)[0],
                answer(&as_they_act)[0],
                "{what}, {order:?}, opened"
            );
        }
    }
}

/// The order of a list says nothing of an empty small blind: the place before the big blind is the small blind's unless the call says otherwise, and a list that
/// only a dead small blind would give is told so.
#[test]
fn an_empty_small_blind_is_said_and_never_guessed() {
    let places = |seats: [usize; 3]| {
        let players: Value = seats
            .iter()
            .map(|seat| json!({"seat": seat, "stack": 20, "range": "QQ,JJ,A5s"}))
            .collect();
        let more = json!({"bunching": "none", "table_stacks": [20, 20, 20, 20]});
        call(SOLVE, &river(players, more)).unwrap().json
    };
    let first = |out: &Value| {
        out["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].clone())
            .collect::<Vec<_>>()
    };
    // Place 2 of 4 is the small blind and first, listed first or last.
    let (normal, after) = (places([2, 3, 0]), places([3, 0, 2]));
    assert_eq!(first(&normal), ["P0", "P1", "P2"]);
    assert_eq!(first(&after), ["P2", "P0", "P1"]);
    assert!(warned(&normal, "small_blind_taken_as_seated").is_none());
    let told = warned(&after, "small_blind_taken_as_seated").unwrap();
    assert!(told.contains("seats.dead_sb"), "{told}");
}

/// A player's fault is at the place where the call lists that player.
#[test]
fn an_error_names_the_player_as_the_call_lists_them() {
    let player =
        |name: &str, range: &str, stack: f64| json!({"name": name, "range": range, "stack": stack});
    let spot = |players: Value| river(players, json!({"bunching": "none"}));
    let bad_range = spot(json!([
        player("BTN", "QQ,zz", 20.0),
        player("BB", "JJ", 20.0),
        player("SB", "AA", 20.0)
    ]));
    for cache in [true, false] {
        let mut bad_range = bad_range.clone();
        bad_range["cache"] = json!(cache);
        let e = call(SOLVE, &bad_range).unwrap_err();
        let field = theta_runtime::fault::of(&e).and_then(|f| f.field);
        assert!(e.contains("players[0].range"), "{e}");
        assert_eq!(field.as_deref(), Some("players.0.range"), "{e}");
    }
    // What is said of a stack by the payoffs, which know the players by number.
    let mut too_short = spot(json!([
        player("BTN", "QQ", 0.0),
        player("BB", "JJ", 20.0),
        player("SB", "AA", 20.0)
    ]));
    too_short["equity"] = json!({"model": "icm", "payouts": [50, 30]});
    too_short["players"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip([0, 4, 5])
        .for_each(|(p, put_in)| p["invested"] = json!(put_in));
    let e = call(SOLVE, &too_short).unwrap_err();
    let field = theta_runtime::fault::of(&e).and_then(|f| f.field);
    assert!(
        field.as_deref().is_none_or(|f| !f.starts_with("players.2")),
        "{e}: {field:?}"
    );
}

/// How many were dealt in is said once.
#[test]
fn two_tables_in_one_call_are_refused() {
    let three = json!([
        {"seat": 4, "stack": 20, "range": "QQ"},
        {"seat": 5, "stack": 20, "range": "JJ"},
        {"seat": 3, "stack": 20, "range": "AA"}
    ]);
    let mut spot = river(
        three,
        json!({"bunching": "none", "table_stacks": [20, 20, 20, 20, 20, 20], "seats": {"players": 8}}),
    );
    let e = call(SOLVE, &spot).unwrap_err();
    assert!(
        e.contains("seats.players") && e.contains("8") && e.contains("6"),
        "{e}"
    );
    spot["seats"]["players"] = json!(6);
    call(SOLVE, &spot).unwrap();
    let two = json!({
        "board": "Kh7d2c5s9h", "pot": 5, "stack": 20, "small_blind": 0.5, "big_blind": 1, "ante": 0, "bunching": "none", "oop_range": "QQ", "ip_range": "AA",
        "bets": {"bet": "75", "raise": ""}, "max_iterations": 2, "equity": {"model": "icm", "payouts": [50, 30]},
        "table": {"table_stacks": [20, 20, 20, 20], "seats": [3, 1]}, "seats": {"oop": "BB", "ip": "BTN", "players": 6},
    });
    let e = call("postflop_solve", &two).unwrap_err();
    assert!(
        e.contains("players") && e.contains("6") && e.contains("4"),
        "{e}"
    );
}

/// Two players' places with who is in position: the place before the big blind in position is the button's, whoever is out of position.
#[test]
fn two_players_say_a_dead_small_blind_by_who_acts_last() {
    let solved = |seats: [usize; 2], more: Value| {
        let mut two = json!({
            "board": "Kh7d2c5s9h", "pot": 5, "stack": 20, "small_blind": 0.5, "big_blind": 1, "ante": 0, "bunching": "none", "oop_range": "QQ", "ip_range": "AA",
            "bets": {"bet": "75", "raise": ""}, "max_iterations": 2, "equity": {"model": "icm", "payouts": [50, 30]},
            "table": {"table_stacks": [20, 20, 20, 20, 20], "seats": seats},
        });
        let more = more.as_object().unwrap().clone();
        two.as_object_mut().unwrap().extend(more);
        call("postflop_solve", &two)
    };
    for out_of_position in [4, 0, 1, 2] {
        solved([out_of_position, 3], json!({}))
            .unwrap_or_else(|e| panic!("{out_of_position}: {e}"));
    }
    solved([4, 3], json!({"seats": {"oop": "BB", "ip": "BTN"}})).unwrap();
    solved([2, 3], json!({"seats": {"oop": "CO", "ip": "BTN"}})).unwrap();
    // Said not to be dead, that place acts first.
    let e = solved(
        [4, 3],
        json!({"seats": {"oop": "BB", "ip": "BTN", "dead_sb": false}}),
    )
    .unwrap_err();
    assert!(e.contains("seat 3"), "{e}");
}

/// The names of the players and `in_pot` are one pot: a player counted among the folded too would take cards from everybody twice.
#[test]
fn two_pots_in_one_call_are_refused() {
    let named = |names: [&str; 3], more: Value| {
        let players: Value = names
            .iter()
            .map(|n| json!({"name": n, "stack": 20, "range": "QQ,JJ,A5s"}))
            .collect();
        call(SOLVE, &river(players, more))
    };
    let blinds_and_button = ["SB", "BB", "BTN"];
    let others = json!(["SB", "BB", "CO"]);
    for more in [
        json!({"seats": {"in_pot": others, "players": 6}}),
        json!({"bunching": "none", "seats": {"in_pot": others, "players": 6}}),
        json!({"bunching": {"default": "8max", "in_pot": others, "depth_bb": 20, "players": 6}}),
    ] {
        let e = named(blinds_and_button, more.clone()).expect_err("two pots");
        assert!(e.contains("in_pot") && e.contains("BTN"), "{more}: {e}");
    }
    let e = named(
        blinds_and_button,
        json!({"bunching": "none", "seats": {"in_pot": ["SB", "BB"], "players": 6}}),
    )
    .unwrap_err();
    assert!(e.contains("in_pot"), "{e}");
    named(
        blinds_and_button,
        json!({"seats": {"in_pot": ["BTN", "SB", "BB"], "players": 6}}),
    )
    .unwrap();
    named(
        ["Ann", "BB", "BTN"],
        json!({"bunching": "none", "seats": {"in_pot": ["BTN", "SB", "BB"], "players": 6}}),
    )
    .unwrap();
    let two = json!({
        "board": "Kh7d2c5s9h", "pot": 5, "stack": 20, "small_blind": 0.5, "big_blind": 1, "ante": 0, "oop_range": "QQ", "ip_range": "AA",
        "bets": {"bet": "75", "raise": ""}, "max_iterations": 2, "seats": {"oop": "BB", "ip": "BTN", "in_pot": ["BB", "CO"], "players": 6},
    });
    let e = call("postflop_solve", &two).unwrap_err();
    assert!(e.contains("in_pot") && e.contains("BTN"), "{e}");
}

/// A seat that is known leaves no more room before and after it than the table has, whoever the others are.
#[test]
fn a_known_seat_has_its_place_among_players_nobody_knows() {
    let named = |names: [Option<&str>; 3], seats: Value| {
        let player = |name: &Option<&str>| {
            let mut p = json!({"stack": 20, "range": "QQ,JJ,A5s"});
            if let Some(name) = name {
                p["name"] = json!(name);
            }
            p
        };
        let players: Value = names.iter().map(player).collect();
        call(
            SOLVE,
            &river(players, json!({"bunching": "none", "seats": seats})),
        )
    };
    let (ann, bob) = (Some("Ann"), Some("Bob"));
    let six = json!({"players": 6});
    for (names, seats, why) in [
        ([Some("BTN"), ann, bob], six.clone(), "BTN acts last"),
        ([Some("BTN"), None, None], six.clone(), "BTN acts last"),
        ([ann, Some("BTN"), bob], json!({}), "BTN acts last"),
        ([ann, Some("SB"), bob], six.clone(), "SB acts first"),
        (
            [ann, bob, Some("BB")],
            six.clone(),
            "BB has 1 seats before it",
        ),
        (
            [ann, Some("BB"), bob],
            json!({"players": 6, "dead_sb": true}),
            "BB acts first",
        ),
    ] {
        let e = named(names, seats).expect_err(why);
        assert!(e.contains(why), "{names:?}: {e}");
    }
    for names in [
        [ann, bob, Some("BTN")],
        [Some("SB"), ann, bob],
        [ann, Some("BB"), bob],
        [ann, Some("HJ"), bob],
    ] {
        named(names, six.clone()).unwrap_or_else(|e| panic!("{names:?}: {e}"));
    }
}

/// Where the places alone say that nobody sat in the small blind the answer says so; and a heads-up game has a small blind, its button.
#[test]
fn how_the_small_blind_was_read_is_in_the_answer() {
    let solved = |stacks: usize, seats: [usize; 2], more: Value| {
        let mut two = json!({
            "board": "Kh7d2c5s9h", "pot": 5, "stack": 20, "small_blind": 0.5, "big_blind": 1, "ante": 0, "bunching": "none", "oop_range": "QQ", "ip_range": "AA",
            "bets": {"bet": "75", "raise": ""}, "max_iterations": 2, "equity": {"model": "icm", "payouts": [50, 30]},
            "table": {"table_stacks": vec![20; stacks], "seats": seats},
        });
        let more = more.as_object().unwrap().clone();
        two.as_object_mut().unwrap().extend(more);
        let out = call("postflop_solve", &two).unwrap_or_else(|e| panic!("{two}: {e}"));
        out.json["warnings"].to_string().contains("seats.dead_sb")
    };
    // (One question for the solve cache, whose answer has neither's words.)
    for cache in [true, false] {
        assert!(solved(5, [4, 3], json!({"cache": cache})));
        assert!(!solved(
            5,
            [4, 3],
            json!({"cache": cache, "seats": {"dead_sb": true}})
        ));
    }
    assert!(!solved(
        5,
        [4, 3],
        json!({"seats": {"oop": "BB", "ip": "BTN", "dead_sb": true}})
    ));
    assert!(!solved(5, [4, 2], json!({})));
    for more in [
        json!({}),
        json!({"seats": {"oop": "BB", "ip": "BTN", "players": 2}}),
    ] {
        assert!(!solved(2, [1, 0], more));
    }
    use theta_preflop::positions::{Position, Table};
    for said in [None, Some(true), Some(false)] {
        assert!(!Table::of_two_places(said, 2, 0).dead_sb);
        let names = [Some(Position::BB), Some(Position::BTN)];
        assert!(!Table::of_places(said, 2, &[1, 0], &names).dead_sb);
    }
}
