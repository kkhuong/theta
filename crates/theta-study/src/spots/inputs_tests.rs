//! Tests: the list of a call with two players ([`super::resolved`]) against lists written out by hand, its blinds and its table. From faults planted in
//! `blinds.rs`, `icm.rs` and `resolved.rs` that no test noticed (2026-12-28).

use super::blinds::{as_a_question, Blinds};
use super::icm::{Payoffs, TableArgs};
use super::resolved::{hand_of, Folds, Inputs, Table};
use crate::equity::AnteKind;
use serde_json::{json, Value};
use theta_preflop::grain::Grain;
use theta_preflop::nash::EquityModel;

fn call(more: Value) -> Value {
    let mut v = json!({"board": "Kh9h5d2d3c", "pot": 100, "stack": 200, "ante": 0, "oop_range": "QdQc", "ip_range": "JdJc:0.5", "bunching": "none"});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn list(more: Value) -> Inputs {
    Inputs::of_call(&call(more.clone())).unwrap_or_else(|e| panic!("{more}: {e}"))
}

fn rules() -> &'static str {
    if theta_preflop::compat::mode().is_hrc() { "hrc" } else { "fixed" }
}

/// Both lists by their fields, so that a difference is named; and a file gives it back, through its text.
fn same(what: &str, ours: &Inputs, by_hand: &Value) {
    let v = json!(ours);
    let (a, b) = (v.as_object().unwrap(), by_hand.as_object().unwrap());
    assert_eq!(a.keys().collect::<std::collections::BTreeSet<_>>(), b.keys().collect(), "{what}");
    for (k, x) in b {
        assert_eq!(&a[k], x, "{what}: {k}");
    }
    assert_eq!(&Inputs::parse(&serde_json::from_str(&v.to_string()).unwrap()).unwrap(), ours, "{what}: from a file");
}

/// Everything a call may leave out, as it is filled in: a default that changes, or a field that is new, is written here by hand.
#[test]
fn a_call_that_says_nothing_more_is_filled_in_as_written_here() {
    let none = json!({"bet": [], "raise": [], "reraise": [], "donk": null, "allin": false});
    let river = json!({"bet": [33.0, 75.0], "raise": [60.0], "reraise": [], "donk": null, "allin": false}); // (The streets of the board on.)
    same("nothing more", &list(json!({})), &json!({
        "version": 1, "poker_game": "holdem", "betting": "no_limit", "rules": rules(), "small_blind": 0.5, "big_blind": 1.0, "blinds_given": false, "ante": 0.0, "ante_type": null,
        "tree": {"board": "Kh9h5d2d3c", "pot": 100.0, "stacks": [200.0, 200.0], "bets": [[none, none, river], [none, none, river]], "bets_and_raises_per_street": 4, "allin_threshold": 0.0, "allin_commit": [0.0, 0.0, 0.0],
            "chip_unit": 1.0, "caps": {"max_bet": null, "max_bet_total": null, "max_raises": null, "bet_increment": null, "min_bet": null}, "runout_rules": []},
        "hands": [[[1.0, "QdQc"]], [[0.5, "JdJc"]]], "rake": null, "payoffs": null, "bunching": null,
    }));
}

/// The blinds in parts of a chip: one of no part is a part where it is only words, and refused where the next hands are played with it. And who posts an
/// ante is given back where it says something.
#[test]
fn blinds_are_counted_and_given_back() {
    let blinds = Blinds::filled(Some(0.5), Some(1.0)).unwrap();
    for (chips, next_hands, units) in [(0.0, false, Some(0)), (0.0, true, Some(0)), (0.001, false, Some(1)), (0.001, true, None), (1.5, false, Some(150)), (1.5, true, Some(150))] {
        assert_eq!(blinds.units(chips, Grain::ONE, next_hands).ok(), units, "{chips}, next hands {next_hands}");
    }
    let given_back = |ante: f64, kind: AnteKind, raised: f64| {
        let mut spot = json!({"small_blind": 7, "big_blind": 8, "ante": 9, "ante_type": "nobody", "equity": {"next_level": {"ante": raised}}});
        blinds.with_ante(Some(ante), Some(kind)).unwrap().put_back(&mut spot);
        assert_eq!((&spot["small_blind"], &spot["big_blind"], &spot["ante"]), (&json!(0.5), &json!(1.0), &json!(ante)));
        spot["ante_type"].clone()
    };
    for (ante, kind, raised, says) in [
        (0.0, AnteKind::Regular, 0.0, Value::Null), (1.0, AnteKind::Regular, 0.0, json!("regular")), (0.0, AnteKind::Regular, 2.0, json!("regular")),
        (0.0, AnteKind::BbAnteFirst, 0.0, json!("bb_ante_first")), (1.0, AnteKind::BbBlindFirst, 2.0, json!("bb_blind_first")),
    ] {
        assert_eq!(given_back(ante, kind, raised), says, "an ante of {ante}, {kind:?}, raised to {raised}");
    }
}

/// Blinds nobody named are part of the solve cache's question where the next hands are played with them, and nowhere else.
#[test]
fn blinds_filled_in_are_asked_where_they_are_played() {
    let asked = |model: &str, more: Value| {
        let mut v = call(json!({"equity": {"model": model}}));
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        as_a_question(v.as_object_mut().unwrap());
        v["blinds_filled_in"].clone()
    };
    for (model, filled_in) in [("chip_ev", Value::Null), ("icm", Value::Null), ("fgs", json!([0.5, 1.0])), ("continuation", json!([0.5, 1.0]))] {
        assert_eq!(asked(model, json!({})), filled_in, "{model}");
        assert_eq!(asked(model, json!({"small_blind": 1, "big_blind": 2})), Value::Null, "{model}, named");
    }
}

/// FGS's depth by the number of players goes by everybody at the table.
#[test]
fn the_depth_of_the_next_hands_goes_by_everybody_at_the_table() {
    let blinds = Blinds::filled(Some(1.0), Some(2.0)).unwrap().with_ante(Some(0.0), None).unwrap();
    let equity = json!({"model": "fgs", "payouts": [50, 30], "depth_rules": "2,2,5;3,3,4;4,4,3;5,10,2"});
    for (n, by_rule) in [(2usize, 5), (3, 4), (4, 3), (5, 2)] {
        let table = TableArgs { table_stacks: Some(vec![200.0; n]), seats: Some([n - 1, 0]), ..Default::default() };
        let (seated, _) = Payoffs::seat(&equity, &table, blinds, 10.0, 200.0, None, None).unwrap();
        let EquityModel::Fgs { depth, .. } = seated.model else { panic!("fgs") };
        assert_eq!(depth, by_rule, "{n} players");
    }
    // An amount that no count of the chips holds is refused by its name.
    let table = TableArgs { stacks: Some([200.0; 2]), other_stacks: vec![1e-9], ..Default::default() };
    let e = Payoffs::seat(&json!({"model": "icm", "payouts": [50, 30]}), &table, blinds, 10.0, 200.0, None, None).err().unwrap();
    assert!(e.contains("other_stacks") && e.contains("is less than"), "{e}");
}

/// Who folds keeps what he has left, and the other has what he has left and the pot: by hand, for both.
#[test]
fn a_fold_is_worth_what_is_left() {
    let blinds = Blinds::filled(Some(1.0), Some(2.0)).unwrap().with_ante(Some(0.0), None).unwrap();
    let table = TableArgs { stacks: Some([200.0, 300.0]), other_stacks: vec![150.0], ..Default::default() };
    let p = Payoffs::new(&json!({"model": "icm", "payouts": [50, 30, 0]}), &table, blinds, 40.0, 200.0, None).unwrap();
    // ICM of three by its definition: first by the share of the chips, second by that of what is left.
    let icm = |s: [f64; 3], i: usize| {
        let all: f64 = s.iter().sum();
        50.0 * s[i] / all + 30.0 * (0..3).filter(|&j| j != i).map(|j| s[j] / all * s[i] / (all - s[j])).sum::<f64>()
    };
    for (player, end) in [(0, [170.0, 370.0, 150.0]), (1, [280.0, 260.0, 150.0])] {
        let ours = p.fold_value(player, [30.0, 40.0], 110.0).unwrap();
        assert!((ours - icm(end, player)).abs() < 1e-9, "player {player}: {ours} {}", icm(end, player));
    }
}

/// A file's table with one thing wrong; and folded players that would be taken for none.
#[test]
fn one_thing_wrong_is_enough() {
    let icm = list(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 200], "other_stacks": [70]}}));
    let refused = |at: &str, x: Value| {
        let mut v = json!(icm)["payoffs"].clone();
        *v.pointer_mut(at).unwrap() = x;
        hand_of(&serde_json::from_value::<Table>(v).unwrap(), icm.blinds().unwrap(), theta_preflop::compat::mode()).err()
    };
    assert_eq!(refused("/seats", json!([1, 0])), None);
    for (at, x) in [("/seats", json!([0, 0])), ("/seats", json!([0, 3])), ("/behind/2", json!(-1)), ("/stacks/2", json!(-1)), ("/behind", json!([200, 200]))] {
        assert!(refused(at, x.clone()).is_some_and(|e| e.contains("cannot be")), "{at} {x}");
    }
    let folds = json!({"folded": [[[1.0, "AcAd"]]], "method": "marginal", "counted": {"groups_of": 1, "deals": null}});
    let argument = |at: &str, x: Value| {
        let mut v = folds.clone();
        *v.pointer_mut(at).unwrap() = x;
        serde_json::from_value::<Folds>(v).unwrap().argument()
    };
    argument("/counted", json!({"groups_of": null, "deals": 1})).unwrap();
    for (at, x) in [("/folded", json!([])), ("/method", json!("none")), ("/counted", json!({"groups_of": null, "deals": 0})), ("/counted", json!({"groups_of": null, "deals": null})), ("/counted", json!({"groups_of": 1, "deals": 1}))] {
        assert!(argument(at, x.clone()).is_err(), "{at} {x}");
    }
}

/// A third of a chip has a list under prizes, whose table is counted in hundredths; the rules are asked where they change what is paid; and another game has
/// another fingerprint. (A call that leaves the method of bunching to the solve: `tests/list_of_a_call_fixed.rs`.)
#[test]
fn the_list_of_a_call_alone() {
    let third = 100.0 / 3.0;
    let icm = list(json!({"stack": third, "pot": 20, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [third, third], "other_stacks": [70]}}));
    assert_eq!(json!(icm)["tree"]["stacks"], json!([third, third]));
    let chips = list(json!({}));
    assert_eq!((icm.rules_of_payoffs(), chips.rules_of_payoffs()), (Some(rules()), None));
    let other = list(json!({"pot": 101}));
    let of = |l: &Inputs| l.fingerprint(&l.game(Default::default()).unwrap());
    assert!(of(&chips).len() == 64 && of(&chips) != of(&other) && of(&chips) == of(&chips), "{}", of(&chips));
}
