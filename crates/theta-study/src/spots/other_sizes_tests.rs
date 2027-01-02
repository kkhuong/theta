use super::*;
use crate::spots::solved_turn::solved_turn;

fn spot(handle: &str, more: Value) -> String {
    solved_turn(Some(handle), 0.1, 3000, more)
}

fn tried(args: Value) -> Result<Value, String> {
    run(&args).map(|o| o.json).map_err(String::from)
}

fn action<'a>(menu: &'a Value, token: &str) -> &'a Value {
    menu["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["token"] == token)
        .unwrap_or_else(|| panic!("no {token} in {menu}"))
}

/// At the first decision the ranges are the real ones, so the answer is that of the whole spot solved with the size in it: chips, and payouts, whose ends after the
/// new size are paid anew.
#[test]
fn at_the_first_decision_it_is_the_whole_spot_with_the_size() {
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [250, 600], "other_stacks": [90, 260]}});
    for (name, more) in [("chips", json!({})), ("icm", icm)] {
        let h = spot(&format!("sizes-{name}"), more.clone());
        let before = results_json(&get(&h).unwrap().lock().unwrap());
        let v = tried(json!({"handle": h, "line": "", "sizes": [30]})).unwrap();
        assert_eq!(
            results_json(&get(&h).unwrap().lock().unwrap()),
            before,
            "{name}: the spot itself was changed"
        );
        // OOP's first bet alone has the size in the full spot too: a rule for OOP, whose only bet on this street that is no raise it is.
        let mut full = more;
        full["bets"] = json!({"oop": {"turn": {"bet": "66,30", "raise": "60"}, "river": {"bet": "66", "raise": "60"}}, "ip": {"turn": {"bet": "66", "raise": "60"}, "river": {"bet": "66", "raise": "60"}}});
        let f = spot(&format!("sizes-full-{name}"), full);
        let node = read_node(&mut get(&f).unwrap().lock().unwrap(), "r:0", vec![], false)
            .unwrap()
            .json;
        let pot = v["pot_value"].as_f64().unwrap();
        for p in ["oop", "ip"] {
            let (one, two) = (
                v["with_sizes"]["ev"][p].as_f64().unwrap(),
                node["players"][p]["ev"].as_f64().unwrap(),
            );
            assert!(
                (one - two).abs() < 0.003 * pot,
                "{name} {p}: {one}, {two} in the whole spot"
            );
        }
        for token in ["c", "b66", "b30"] {
            let (one, two) = (action(&v["with_sizes"], token), action(&node, token));
            assert_eq!(one["label"], two["label"], "{name}");
            assert!(
                (one["ev"].as_f64().unwrap() - two["ev"].as_f64().unwrap()).abs() < 0.03 * pot,
                "{name} {token}: {one}, {two}"
            );
            assert_eq!(one["new"], token == "b30", "{name}");
        }
        assert!(
            v["worth_pct"].as_f64().unwrap() > -0.2,
            "{name}: a choice more is no loss here: {}",
            v["worth_pct"]
        );
        for h in [&h, &f] {
            spots().remove(h);
        }
    }
}

/// A raise size facing a bet on a dealt river, and what is said.
#[test]
fn raises_and_what_is_said() {
    let h = spot("sizes-river", json!({"accuracy": 1}));
    let v = tried(json!({"handle": h, "line": "check, check, 7c, bet 66", "sizes": [150, 30]}))
        .unwrap();
    assert_eq!(v["player"], "IP");
    let new: Vec<&str> = v["with_sizes"]["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["new"] == true)
        .map(|a| a["action"].as_str().unwrap())
        .collect();
    assert_eq!(new, ["raise", "raise"], "{v}");
    assert!(v["in_tree"]["actions"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["new"] == false));
    assert_eq!(v["notes"], json!([ranges_note()]));
    assert_eq!(v["read_as"], json!(["150% of the pot is all-in here."]));
    for menu in ["in_tree", "with_sizes"] {
        let all: f64 = v[menu]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["frequency"].as_f64().unwrap())
            .sum();
        assert!((all - 1.0).abs() < 1e-5, "{menu}: {all}");
        assert!(v[menu]["largest_gain_pct"].as_f64().unwrap() <= 0.1);
        assert_eq!(v[menu]["ran_out"], false);
    }
    lock(&json!({"handle": h, "line": "check, check, 7c, bet 66", "partial": true, "strategy": {"AA": [0, 1, 0]}, "max_iterations": 10})).unwrap();
    assert_eq!(
        tried(json!({"handle": h, "line": "check, check, 7c", "sizes": [150]})).unwrap()["notes"],
        json!([ranges_note(), HELD])
    );
    let refused = |line: &str, sizes: Value| {
        tried(json!({"handle": h, "line": line, "sizes": sizes})).unwrap_err()
    };
    let locked = refused("check, check, 7c, bet 66", json!([150]));
    assert!(
        locked.contains("nodelocked")
            && locked.contains("take the nodelock or the bonus off first"),
        "{locked}"
    );
    assert!(refused("check, check, 7c, check", json!([66])).contains("has them already"));
    assert!(refused("check", json!([])).contains("sizes"));
    assert!(refused("check, check", json!([50])).contains("a card comes here"));
    spots().remove(&h);
}

/// An answer says how well it is solved, and where that is not well it compares no sizes.
#[test]
fn a_poor_solve_gives_no_verdict() {
    let h = spot("sizes-poor", json!({"accuracy": 1}));
    let ask = |most: u32| {
        run(
            &json!({"handle": h, "line": "check, check, 7c", "sizes": [30], "max_iterations": most}),
        )
    };
    let poor = ask(3).unwrap();
    assert_eq!(
        (&poor.json["verdict"], &poor.json["with_sizes"]["ran_out"]),
        (&json!("not_solved_enough"), &json!(true)),
        "{}",
        poor.text
    );
    assert_eq!(
        poor.json["to_do"],
        "The two solves need more iterations than they had."
    );
    for says in [
        "no verdict",
        "its 3 iterations ran out",
        "The solved hand, whose ranges come here",
    ] {
        assert!(poor.text.contains(says), "{says}: {}", poor.text);
    }
    let good = ask(3000).unwrap();
    assert_ne!(good.json["verdict"], "not_solved_enough", "{}", good.text);
    assert!(
        good.json["here"]["exploitability_pct"].is_number()
            && good.json["whole"]["exploitability_pct"].is_number()
    );
    assert!(ask(0).err().unwrap().to_string().contains("at least 1"));
    spots().remove(&h);
}

/// The app names a decision by its path, people by its actions: the answer is the same, and off the first decision it says that the ranges do not know the size
/// and calls nothing better or worse that they can be off by.
#[test]
fn a_decision_named_by_its_path_has_the_same_warning() {
    let h = spot("sizes-path", json!({"accuracy": 0.5}));
    let ask = |line: &str| {
        tried(json!({"handle": h, "line": line, "sizes": [125], "accuracy": 0.05})).unwrap()
    };
    let (path, words) = (ask("r:0:c:c:7c"), ask("check, check, 7c"));
    assert_eq!(path["notes"], json!([ranges_note()]));
    assert_eq!(
        (&path["notes"], &path["verdict"], &path["worth"]),
        (&words["notes"], &words["verdict"], &words["worth"])
    );
    assert!(
        path["worth_pct"].as_f64().unwrap().abs() < RANGES_OFF_PCT
            && path["verdict"] == "too_close_to_tell",
        "{path}"
    );
    for first in ["r:0", ""] {
        let v = ask(first);
        assert_eq!(v["notes"], json!([]), "{first:?}");
        assert_ne!(v["verdict"], "too_close_to_tell", "{first:?}");
    }
    spots().remove(&h);
}

/// What a size gains is held against what the pot is worth to the player who acts, as the quiz holds a loss: under payouts that is not what it is worth to the
/// other, nor their mean.
#[test]
fn a_size_is_held_against_what_the_pot_is_worth_to_him() {
    let h = spot(
        "sizes-swing",
        json!({"equity": {"model": "icm", "payouts": [70, 20, 10]}, "table": {"stacks": [250, 2600], "other_stacks": [90, 260]}}),
    );
    let mut seen = Vec::new();
    for (path, size) in [("r:0", 30), ("r:0:c:c:7c", 125), ("r:0:c:c:7c:b66", 150)] {
        let v = tried(json!({"handle": h, "line": path, "sizes": [size]})).unwrap();
        let node = read_node(&mut get(&h).unwrap().lock().unwrap(), path, vec![], false)
            .unwrap()
            .json;
        let of = |x: &Value, k: &str| x[k].as_f64().unwrap();
        let swing = of(&v, "pot_swing");
        assert!((swing - of(&node, "pot_swing")).abs() < 1e-12, "{path}");
        assert!(
            (of(&v, "worth_pct") - of(&v, "worth") / swing * 100.0).abs() < 1e-9,
            "{path}: {v}"
        );
        seen.push((swing / of(&v, "pot_value"), v));
    }
    assert!(
        seen.iter().all(|(share, _)| (share - 1.0).abs() > 0.1),
        "the spot tests nothing: {:?}",
        seen.iter().map(|s| s.0).collect::<Vec<_>>()
    );
    // 2.5 where the pot is worth 100 to the two on average: under 3 % of it, and over 3 % of what it is worth to a player it is worth 60 to.
    let (here, whole) = {
        let spot = get(&h).unwrap();
        let spot = spot.lock().unwrap();
        (exactness(&spot, "r:0:c:c:7c").unwrap(), Whole::of(&spot))
    };
    let menu = |largest_gain_pct: f64| Menu {
        ev: [0.0; 2].into(),
        actions: vec![],
        largest_gain_pct,
        iterations: 1,
        ran_out: false,
    };
    let (exact, open) = (menu(0.0), menu(1.0));
    let of = |worth: f64, to_him: f64, menu: &Menu, first: bool| {
        Verdict::of(worth, [to_him, 100.0], [menu, menu], &here, &whole, first).0
    };
    assert_eq!(of(2.5, 100.0, &exact, false), Verdict::TooCloseToTell);
    assert_eq!(of(2.5, 60.0, &exact, false), Verdict::Better);
    assert_eq!(of(-2.5, 60.0, &exact, false), Verdict::Worse);
    // What the solves are exact to is a share of what the pot is worth to both.
    assert_eq!(of(1.9, 60.0, &open, false), Verdict::TooCloseToTell);
    assert_eq!(of(1.9, 60.0, &open, true), Verdict::AboutTheSame);
    assert_eq!(of(1.9, 60.0, &exact, true), Verdict::Better);
    spots().remove(&h);
}

/// Sizes the rules do not allow are played as others, and the answer says which.
#[test]
fn sizes_that_became_others_are_named() {
    let h = spot(
        "sizes-read",
        json!({"accuracy": 1, "caps": {"min_bet": 10}}),
    );
    let read = |line: &str, sizes: Value| {
        tried(json!({"handle": h, "line": line, "sizes": sizes, "accuracy": 1})).unwrap()["read_as"]
            .clone()
    };
    assert_eq!(read("check, check, 7c", json!([1, 5])), json!(["1% and 5% of the pot are less than the smallest bet allowed here: 10% of the pot was tried."]));
    assert_eq!(
        read("check, check, 7c", json!([900])),
        json!(["900% of the pot is all-in here."])
    );
    assert_eq!(read("check, check, 7c", json!([33, 120])), json!([]));
    let raise = read("check, check, 7c, bet 66", json!([2, 120]));
    assert!(
        raise[0].as_str().is_some_and(
            |t| t.starts_with("2% of the pot is less than the smallest raise allowed here: ")
        ),
        "{raise}"
    );
    spots().remove(&h);
}

/// A hand that is not solved yet: no verdict, and what to do about it.
#[test]
fn a_loose_hand_gives_no_verdict_and_says_what_to_do() {
    let h = solved_turn(Some("sizes-loose"), 0.0, 12, json!({}));
    let v = tried(json!({"handle": h, "line": "r:0:c:c:7c", "sizes": [30]})).unwrap();
    assert_eq!(
        (&v["verdict"], &v["to_do"]),
        (
            &json!("not_solved_enough"),
            &json!("Solve the whole hand to 1% of the pot or better, then try the sizes again.")
        ),
        "{v}"
    );
    spots().remove(&h);
}
