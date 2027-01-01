use super::*;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn read(
    bets: Value,
    players: &[&str],
    first_street: usize,
) -> Result<Vec<[StreetSizes; 3]>, String> {
    menus(Some(&bets), &names(players), first_street).map_err(String::from)
}

const RIVER: usize = 2;

fn river(bets: Value) -> StreetSizes {
    read(json!({"river": bets}), &["oop", "ip"], RIVER).unwrap()[0][RIVER].clone()
}

#[test]
fn a_list_is_text_a_number_or_an_array() {
    let menu = |bet: &[f64], raise: &[f64], allin: bool| StreetSizes {
        bet: bet.to_vec(),
        raise: raise.to_vec(),
        allin,
        ..Default::default()
    };
    for bet in [
        json!("33,75"),
        json!("33% 75"),
        json!([33, 75]),
        json!(["33", 75]),
    ] {
        assert_eq!(
            river(json!({"bet": bet, "raise": "60"})),
            menu(&[33.0, 75.0], &[60.0], false)
        );
        assert_eq!(
            river(bet),
            menu(&[33.0, 75.0], &[60.0], false),
            "a street given as sizes alone: its bets"
        );
    }
    // In the order typed; blank and null are no sizes.
    assert_eq!(
        river(json!({"bet": "75,33", "raise": ""})),
        menu(&[75.0, 33.0], &[], false)
    );
    assert_eq!(
        river(json!({"bet": "", "raise": null})),
        StreetSizes::default()
    );
    // An all-in in any list is one everywhere on the street.
    for with_a in [
        json!({"bet": "33,a", "raise": "60"}),
        json!({"bet": "33", "raise": "60,jam"}),
        json!({"bet": [33, "All-in"], "raise": 60}),
    ] {
        assert_eq!(river(with_a), menu(&[33.0], &[60.0], true));
    }
}

#[test]
fn raises_by_level() {
    let raises = |raise: Value| {
        let menu = river(json!({"bet": "50", "raise": raise}));
        (menu.raise, menu.reraise, menu.allin)
    };
    for by_level in [
        json!("33,55 | a"),
        json!([[33, 55], ["a"]]),
        json!([[33, 55], "a"]),
    ] {
        assert_eq!(raises(by_level), (vec![33.0, 55.0], vec![vec![]], true));
    }
    assert_eq!(
        raises(json!("60 | | 25")),
        (vec![60.0], vec![vec![], vec![25.0]], false),
        "no sized raise at the second level"
    );
    assert_eq!(
        raises(json!([33, 55, "a"])),
        (vec![33.0, 55.0], vec![], true),
        "a plain list is for every level"
    );
    let too_many = json!({"river": {"raise": vec!["60"; 17].join("|")}});
    assert!(read(too_many, &["oop", "ip"], RIVER)
        .unwrap_err()
        .contains("at most 16 raise levels"));
}

#[test]
fn the_more_exact_place_wins_for_each_kind() {
    let bets = json!({"bet": "20", "donk": "10", "turn": {"bet": "40", "raise": "a"}, "BB": {"raise": "50", "turn": {"bet": "70"}}});
    let all = read(bets, &["BB", "BTN"], 0).unwrap();
    let defaults = crate::defaults::now();
    let default_raise = SizeList::read(&json!(defaults.raise), "").unwrap().percents;
    let [bb, btn] = &all[..] else { panic!() };
    assert_eq!(
        [&bb[0].bet, &bb[1].bet, &btn[0].bet, &btn[1].bet],
        [&[20.0], &[70.0], &[20.0], &[40.0]]
    );
    assert_eq!(
        [&bb[0].raise, &bb[1].raise, &btn[0].raise],
        [&vec![50.0], &vec![50.0], &default_raise],
        "the player's every street before everybody's turn"
    );
    assert_eq!(
        (&btn[1].raise, btn[1].allin, bb[1].allin),
        (&vec![], true, false)
    );
    assert_eq!(
        (&bb[2].donk, &btn[2].donk),
        (&Some(vec![10.0]), &None),
        "nobody is left to act behind the last player"
    );
    // Nothing given: the defaults, on the streets that are played.
    let river_only = menus(None, &names(&["BB", "BTN"]), RIVER).unwrap();
    assert_eq!(
        (&river_only[1][1], &river_only[1][RIVER].raise),
        (&StreetSizes::default(), &default_raise)
    );
}

/// Nothing here depends on how many players there are.
#[test]
fn eight_players_by_their_seats() {
    let seats = ["SB", "BB", "U8", "U7", "LJ", "HJ", "CO", "BTN"];
    let mut bets = json!({"flop": {"bet": "33", "raise": "60 | a", "donk": "25"}});
    for (i, seat) in seats.iter().enumerate().skip(1) {
        bets[seat] = json!({"river": {"bet": 10 * i}});
    }
    let all = read(bets, &seats, 0).unwrap();
    assert_eq!(all.len(), 8);
    for (i, menu) in all.iter().enumerate() {
        assert_eq!(
            (
                &menu[0].bet,
                menu[0].raises().collect::<Vec<_>>(),
                menu[0].allin
            ),
            (&vec![33.0], vec![60.0], true)
        );
        assert_eq!(menu[0].donk.is_some(), i < 7);
        assert!(i == 0 || menu[RIVER].bet == [10.0 * i as f64]);
    }
    assert_eq!(
        all[0][RIVER], all[0][1],
        "who has no sizes of his own has everybody's"
    );
}

#[test]
fn what_says_nothing_is_refused_by_name() {
    let refused = |bets: Value, players: &[&str], says: &str| {
        let why = read(bets.clone(), players, 0).unwrap_err();
        assert!(why.contains(says), "{bets}: {why}");
    };
    let (unseated, seated, three) = (
        &["oop", "ip"][..],
        &["BB", "BTN"][..],
        &["SB", "BB", "BTN"][..],
    );
    refused(
        json!({"preflop": {}}),
        unseated,
        "unknown key \"preflop\" (oop, ip, flop, turn, river, bet, raise, donk)",
    );
    refused(json!({"BB": {}}), unseated, "unknown key \"BB\"");
    refused(
        json!({"ip": {"flop": "33"}}),
        seated,
        "name the player: BB acts first after the flop, BTN last",
    );
    refused(json!({"CO": {"flop": "33"}}), three, "(SB, BB, BTN, flop");
    refused(
        json!({"flop": {"check": "33"}}),
        three,
        "unknown kind \"check\" (bet, raise, donk)",
    );
    refused(json!({"flop": {"bet": "x"}}), three, "\"x\" is not a size");
    refused(
        json!({"flop": {"raise": "33 | -5"}}),
        three,
        "\"-5\" is not a size",
    );
    refused(
        json!({"BTN": {"flop": {"donk": "33"}}}),
        three,
        "BTN, who acts last",
    );
    refused(
        json!({"flop": "33"}),
        &["flop", "BB"],
        "cannot be called \"flop\"",
    );
    for bets in [
        json!({"bet": [50], "allin": true}),
        json!({"river": {"allin": false}}),
        json!({"BB": {"turn": {"allin": true}}}),
    ] {
        refused(bets, three, "write \"a\" among the sizes instead");
    }
}

#[test]
fn every_street_written_out_is_the_same_menu() {
    let bets = json!({"bet": "20", "donk": "10", "turn": "40", "ip": {"raise": "50", "turn": {"bet": "70"}}});
    let players = names(&["oop", "ip"]);
    let mut out = bets.clone();
    by_street(&mut out, &players, &STREETS);
    assert!(
        KINDS
            .iter()
            .all(|kind| out.get(kind).is_none() && out["ip"].get(kind).is_none()),
        "{out}"
    );
    assert_eq!(
        menus(Some(&out), &players, 0).unwrap(),
        menus(Some(&bets), &players, 0).unwrap()
    );
    let plain = json!({"flop": {"bet": "33"}, "ip": {"flop": "75"}});
    let mut same = plain.clone();
    by_street(&mut same, &players, &STREETS);
    assert_eq!(same, plain);
}
