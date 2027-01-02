//! The same bet sizes, typed the same, are the same game for two players and for more (theta-study `spots/bets.rs`): `postflop_solve` for BB and BTN
//! beside `postflop_solve_multiway` with a third player, CO, who is all-in already or folds first, offer the same bets at the same decisions.

use serde_json::{json, Value};

fn call(operation: &str, args: &Value) -> Value {
    theta_api::call(operation, args)
        .unwrap_or_else(|e| panic!("{operation} {args}: {e}"))
        .json
}

/// A bet or raise: its total on the street, and whether it is all-in.
type Wager = (f64, bool);

/// A decision of either tree: the line to it in that tree's own words, and what may be bet.
struct Decision {
    may_check: bool,
    wagers: Vec<Wager>,
}

/// Two players' tree, built and not solved.
struct TwoPlayers {
    handle: String,
}

impl TwoPlayers {
    fn at(&self, line: &[String]) -> Option<(Decision, Vec<String>)> {
        let path = [&["r:0".to_string()], line].concat().join(":");
        let node = call(
            "postflop_node",
            &json!({"handle": self.handle, "line": path}),
        );
        let actions = node["actions"].as_array()?;
        let wagers = actions
            .iter()
            .filter(|a| a["street_to"].is_number() && a["action"] != "call")
            .map(|a| (a["street_to"].as_f64().unwrap(), a["allin"] == true))
            .collect();
        let names = actions
            .iter()
            .filter(|a| a["action"] != "call" && a["action"] != "check" && a["action"] != "fold")
            .map(|a| a["token"].as_str().unwrap().to_string())
            .collect();
        Some((
            Decision {
                may_check: actions.iter().any(|a| a["action"] == "check"),
                wagers,
            },
            names,
        ))
    }
}

/// The third player beside the two.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Third {
    AllIn,
    Folds,
}

/// The same spot with a third player; `lines`: the decisions that are asked for.
fn three_players(spot: &Value, third: Third, lines: &[String]) -> Vec<Decision> {
    let seat = |name: &str, stack: f64, range: &Value, sit_out: bool| json!({"name": name, "stack": stack, "range": range, "sit_out": sit_out});
    let stack = spot["stack"].as_f64().unwrap();
    let (bb, btn) = (
        seat("BB", stack, &spot["oop_range"], false),
        seat("BTN", stack, &spot["ip_range"], false),
    );
    // (Who folds first acts first; the all-in player sits between the two and is never asked.)
    let (players, first) = match third {
        Third::AllIn => (json!([bb, seat("Ann", 0.0, &json!("AA"), false), btn]), None),
        Third::Folds => (
            json!([seat("Ann", 1.0, &json!("AA"), true), bb, btn]),
            Some("f"),
        ),
    };
    let lines: Vec<String> = lines
        .iter()
        .map(|line| {
            first
                .into_iter()
                .chain((!line.is_empty()).then_some(line.as_str()))
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect();
    let mut args = spot.clone();
    for two_only in [
        "stack",
        "oop_range",
        "ip_range",
        "max_iterations",
        "handle",
        "seats",
    ] {
        args.as_object_mut().unwrap().shift_remove(two_only);
    }
    args.as_object_mut().unwrap().extend(json!({"players": players, "iterations": 1, "lines": lines, "cache": false, "device": "cpu"}).as_object().unwrap().clone());
    let answer = call("postflop_solve_multiway", &args);
    let decision = |node: &Value| {
        let (names, table) = (
            node["actions"].as_array().unwrap(),
            node["table"]["actions"].as_array().unwrap(),
        );
        let wagers = names
            .iter()
            .zip(table)
            .filter(|(name, _)| name.as_str().unwrap().starts_with('b'))
            .map(|(_, a)| (a["to"].as_f64().unwrap(), a["all_in"] == true))
            .collect();
        Decision {
            may_check: names.contains(&json!("x")),
            wagers,
        }
    };
    answer["lines"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"))
        .iter()
        .map(decision)
        .collect()
}

/// A total as a line of three and more players has it.
fn chips(total: f64) -> String {
    format!("{total:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

/// Every decision of the turn, and the first of the river after each line that ends with a call: [two players' line, more players' line].
fn walk(two: &TwoPlayers) -> Vec<([String; 2], Decision)> {
    let mut found = vec![];
    let mut open = vec![(Vec::<String>::new(), Vec::<String>::new())];
    while let Some((ours, theirs)) = open.pop() {
        let Some((decision, bets)) = two.at(&ours) else {
            continue;
        };
        let on_the_river = ours.iter().any(|t| t == "2c");
        let checked = ours.last().is_some_and(|t| t == "c" && ours.len() == 1);
        if !on_the_river {
            let then = |ours_next: &[&str], theirs_next: &[&str]| {
                let join = |line: &[String], next: &[&str]| {
                    line.iter()
                        .cloned()
                        .chain(next.iter().map(|s| s.to_string()))
                        .collect::<Vec<_>>()
                };
                (join(&ours, ours_next), join(&theirs, theirs_next))
            };
            open.push(match (decision.may_check, checked) {
                (true, false) => then(&["c"], &["x"]),
                (true, true) => then(&["c", "2c"], &["x", "/2c"]),
                _ => then(&["c", "2c"], &["c", "/2c"]),
            });
            for (name, (total, _)) in bets.iter().zip(&decision.wagers) {
                open.push(then(&[name], &[&format!("b{}", chips(*total))]));
            }
        }
        found.push(([ours.join(":"), theirs.join("-")], decision));
    }
    found
}

#[test]
fn the_same_text_is_the_same_game() {
    let menus = [
        ("the defaults", json!({})),
        (
            "for every street",
            json!({"bets": {"bet": "33,75,a", "raise": "60"}}),
        ),
        (
            "an all-in typed among the raises",
            json!({"bets": {"bet": "33", "raise": "60,a"}}),
        ),
        (
            "by raise level",
            json!({"bets": {"bet": "50", "raise": "33,55 | a"}}),
        ),
        (
            "as typed, with donk bets and a raise below the smallest",
            json!({"bets": {"turn": {"bet": "75,33", "raise": "10"}, "river": {"bet": "50", "donk": "20,a"}}}),
        ),
        (
            "sizes alone",
            json!({"bets": {"turn": 40, "river": ["75", "a"]}}),
        ),
        (
            "one player's own",
            json!({"bets": {"bet": "50", "raise": "", "BTN": {"bet": "25,125", "raise": "a"}, "BB": {"river": {"donk": 30}}}}),
        ),
        ("none", json!({"bets": {"bet": "", "raise": ""}})),
        (
            "all-in by what is left and by what is put in",
            json!({"bets": {"bet": "33,75,150", "raise": "60"}, "allin_threshold": 0.3, "allin_commit": {"turn": 0.6}}),
        ),
        (
            "a live game's limits",
            json!({"bets": {"bet": "33,150", "raise": "60"}, "caps": {"max_bet": 20, "max_raises_per_street": 1, "bet_increment": 0.5}}),
        ),
    ];
    // Pot and stack; in blinds with the smallest bet that goes with them, and in chips without.
    let money = [
        json!({"pot": 7.5, "stack": 22.5, "small_blind": 0.5, "big_blind": 1}),
        json!({"pot": 10, "stack": 100}),
        json!({"pot": 300, "stack": 450}),
    ];
    let (mut decisions, mut bad) = (0, vec![]);
    for (name, menu) in &menus {
        for money in &money {
            let mut spot = json!({"board": "KcQd7h4s", "ante": 0, "oop_range": "KK,65s", "ip_range": "JJ", "seats": {"oop": "BB", "ip": "BTN", "depth_bb": 50}, "bunching": "none", "max_iterations": 1, "handle": "one_bet_menu"});
            for more in [menu, money] {
                spot.as_object_mut()
                    .unwrap()
                    .extend(more.as_object().unwrap().clone());
            }
            call("postflop_solve", &spot);
            let two = walk(&TwoPlayers {
                handle: "one_bet_menu".into(),
            });
            let lines: Vec<String> = two.iter().map(|(line, _)| line[1].clone()).collect();
            for third in [Third::AllIn, Third::Folds] {
                let three = three_players(&spot, third, &lines);
                for ((line, two), three) in two.iter().zip(three) {
                    decisions += 1;
                    let same = two.wagers.len() == three.wagers.len()
                        && two
                            .wagers
                            .iter()
                            .zip(&three.wagers)
                            .all(|(a, b)| (a.0 - b.0).abs() < 1e-6 && a.1 == b.1);
                    if !same || two.may_check != three.may_check {
                        bad.push(format!(
                            "{name}, {money}, {third:?}, {line:?}: two players {:?}, three {:?}",
                            two.wagers, three.wagers
                        ));
                    }
                }
            }
        }
    }
    println!("{decisions} decisions");
    assert!(
        bad.is_empty(),
        "{} of {decisions} differ:\n{}",
        bad.len(),
        bad.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// What says nothing is refused in the same words.
#[test]
fn refusals_are_the_same() {
    let two = json!({"board": "KcQd7h4s", "pot": 10, "stack": 100, "ante": 0, "oop_range": "KK", "ip_range": "QQ", "seats": {"oop": "BB", "ip": "BTN", "depth_bb": 50}, "bunching": "none"});
    let three = json!({"board": "KcQd7h4s", "pot": 12, "ante": 0, "players": [{"name": "BB", "stack": 100, "range": "KK"}, {"name": "BTN", "stack": 100, "range": "QQ"}]});
    let why = |operation: &str, spot: &Value, bets: &Value| {
        let mut args = spot.clone();
        args["bets"] = bets.clone();
        theta_api::call(operation, &args)
            .err()
            .unwrap_or_else(|| panic!("{operation} takes {bets}"))
            .to_string()
    };
    for (bets, says) in [
        (json!({"turn": {"bet": "big"}}), "\"big\" is not a size"),
        (
            json!({"bet": "33", "allin": true}),
            "write \"a\" among the sizes",
        ),
        (
            json!({"river": {"raise": "50", "allin": true}}),
            "write \"a\" among the sizes",
        ),
        (
            json!({"oop": {"river": "33"}}),
            "BB acts first after the flop, BTN last",
        ),
        (
            json!({"CO": {"river": "33"}}),
            "unknown key \"CO\" (BB, BTN, flop",
        ),
        (
            json!({"BTN": {"river": {"donk": "33"}}}),
            "BTN, who acts last",
        ),
    ] {
        let told = [
            why("postflop_solve", &two, &bets),
            why("postflop_solve_multiway", &three, &bets),
        ];
        assert!(
            told[0].contains(says) && told[0] == told[1],
            "{bets}: {told:?}"
        );
    }
    let mut moved = three.clone();
    moved["players"][1]["bets"] = json!({"river": "33"});
    let told = theta_api::call("postflop_solve_multiway", &moved)
        .unwrap_err()
        .to_string();
    assert!(
        told.contains("players[1].bets: one player's sizes stand in bets under the player's name"),
        "{told}"
    );
}

/// `runout_bets` names the players as `bets` does: by the seats where the call gives them, and there it says which two when `oop` or `ip` is written.
#[test]
fn sizes_by_runout_take_the_same_names() {
    let solve = |seats: bool, first: &str| {
        let mut args = json!({"board": "Ks7d2c4h", "pot": 100, "stack": 200, "ante": 0, "bunching": "none", "oop_range": "QQ+", "ip_range": "QQ+", "threads": 1,
            "bets": {"bet": "50", "raise": ""}, "max_iterations": 10, "accuracy": 0, "runout_bets": [{"street": "river", first: {"bet": "25,125"}}]});
        if seats {
            args["seats"] = json!({"oop": "BB", "ip": "BTN"});
        }
        theta_api::call("postflop_solve", &args).map(|o| o.json["game_value"].clone())
    };
    assert_eq!(solve(true, "BB").unwrap(), solve(false, "oop").unwrap());
    assert_eq!(solve(true, "BTN").unwrap(), solve(false, "ip").unwrap());
    let told = solve(true, "ip").unwrap_err();
    assert!(
        told.contains("runout_bets[0]: \"ip\": the seats are given here, so name the player: BB acts first after the flop, BTN last"),
        "{told}"
    );
}

/// A name is one player's: with two of one name nobody could say whose sizes `bets` means.
#[test]
fn two_players_of_one_name_are_refused() {
    let seat = |name: &str, range: &str| json!({"name": name, "stack": 50, "range": range});
    let args = json!({"board": "Kh7d2c5s9h", "pot": 20, "ante": 0, "bunching": "none", "iterations": 1, "bets": {"bet": "50", "raise": "", "A": {"bet": "25"}},
        "players": [seat("A", "KK"), seat("A", "QQ"), seat("C", "JJ")]});
    let told = theta_api::call("postflop_solve_multiway", &args)
        .unwrap_err()
        .to_string();
    assert!(
        told.contains("two of them are called \"A\": give each a name of its own"),
        "{told}"
    );
}
