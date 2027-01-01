//! Turn cards through the API (refactor phase 4: they were theta-api unit tests; the feature is theta-study's
//! `turn_cards` now, the operations stay theta-api's).

use serde_json::json;

#[test]
fn operation_groups_a_solved_flop() {
    let r = theta_api::call(
        "postflop_solve",
        &json!({"board": "9h8h4c", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,99,88,44,AhKh,QhJh,T7s,65s", "ip_range": "AA,QQ,TT,AK,JTs,76s",
                "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}},
                "accuracy": 5, "max_iterations": 30}),
    )
    .unwrap();
    let h = r.json["handle"].as_str().unwrap().to_string();
    let v = theta_api::call("postflop_turn_cards", &json!({"handle": h, "line": "check, check"})).unwrap().json;
    assert_eq!(v["player"], "OOP");
    let cards = v["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 49);
    assert!(cards.iter().all(|c| c.get("actions").is_some()), "every turn card is read (isomorphic twins too)");
    let g = |name: &str| v["groups"].as_array().unwrap().iter().find(|x| x["group"] == name).cloned().unwrap();
    assert_eq!(g("flush")["cards"], 11);
    assert_eq!(g("overcard")["cards"], 20);
    assert_eq!(g("straight")["cards"], 24);
    for grp in v["groups"].as_array().unwrap() {
        let t: f64 = grp["actions"].as_array().unwrap().iter().map(|a| a["frequency"].as_f64().unwrap()).sum();
        assert!((t - 1.0).abs() < 1e-3, "{grp}");
    }
    // The reply to a turn bet: IP acts.
    let v2 = theta_api::call("postflop_turn_cards", &json!({"handle": h, "line": "check, check", "after": "bet 75"})).unwrap().json;
    assert_eq!(v2["player"], "IP");
    assert!(theta_api::call("postflop_turn_cards", &json!({"handle": h, "line": "check"})).is_err(), "not where the turn is dealt");
    theta_api::call("postflop_close", &json!({"handle": h})).unwrap();
}

/// A river card comes as often as the two ranges leave it, counted hand against hand: with aces in both ranges an ace comes less often than either
/// range's combos after it say.
#[test]
fn a_river_card_comes_as_often_as_both_ranges_leave_it() {
    let solve = json!({"board": "Ks7d2c4h", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KQs,76s", "ip_range": "AA,QJs",
        "bets": {"turn": {"bet": "", "raise": ""}, "river": {"bet": "75", "raise": ""}}, "accuracy": 1, "max_iterations": 50, "handle": "rivers", "seats": {"oop": "BB", "ip": "BTN"}, "small_blind": 0.5, "big_blind": 1, "bunching": "none"});
    theta_api::call("postflop_solve", &solve).unwrap();
    let rivers = |line: &str| theta_api::call("postflop_river_cards", &json!({"handle": "rivers", "line": line}));
    let answer = rivers("check, check").unwrap().json;
    assert_eq!([&answer["player"], &answer["seat"]], ["OOP", "BB"]);
    let suited = |high: char, low: char| ["c", "d", "h", "s"].map(|s| [format!("{high}{s}"), format!("{low}{s}")]).to_vec();
    let aces: Vec<[String; 2]> = [("c", "d"), ("c", "h"), ("c", "s"), ("d", "h"), ("d", "s"), ("h", "s")].map(|(a, b)| [format!("A{a}"), format!("A{b}")]).to_vec();
    let oop = [aces.clone(), suited('K', 'Q'), suited('7', '6')].concat();
    let ip = [aces, suited('Q', 'J')].concat();
    let free = |hand: &[String; 2], taken: &[String]| !hand.iter().any(|c| taken.contains(c));
    let counts = |river: &str| {
        let mut board: Vec<String> = ["Ks", "7d", "2c", "4h"].map(String::from).to_vec();
        board.push(river.into());
        let left = |range: &[[String; 2]]| range.iter().filter(|h| free(h, &board)).cloned().collect::<Vec<_>>();
        let (oop, ip) = (left(&oop), left(&ip));
        let together = oop.iter().map(|a| ip.iter().filter(|b| free(b, a)).count()).sum::<usize>();
        (together as f64, (oop.len() * ip.len()) as f64)
    };
    let cards = answer["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 48);
    let weight = |card: &str| cards.iter().find(|c| c["card"] == card).unwrap()["ev_weight"].as_f64().unwrap();
    let blank = "9h";
    for card in cards {
        let card = card["card"].as_str().unwrap();
        let (got, want) = (weight(card) / weight(blank), counts(card).0 / counts(blank).0);
        assert!((got - want).abs() < 1e-3, "{card}: {got}, by hand {want}");
    }
    let (together, apart) = (counts("As").0 / counts(blank).0, counts("As").1 / counts(blank).1);
    assert!((together - apart).abs() > 0.01, "the two ways differ: {together} {apart}");
    assert!(rivers("").unwrap_err().contains("where the river is dealt"));
    assert!(theta_api::call("postflop_turn_cards", &json!({"handle": "rivers", "line": "check, check"})).unwrap_err().contains("not the next card"));
    theta_api::call("postflop_close", &json!({"handle": "rivers"})).unwrap();
}
