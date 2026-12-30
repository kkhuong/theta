//! Tests: the list of a call with three or more players ([`super::inputs`]) against lists written out by hand, and what a call or a list is refused for.
//! From faults planted in `filled_in.rs`, `inputs.rs` and `typed.rs` that no test noticed (2026-12-28).

use super::filled_in::tests::{call, typed};
use super::inputs::{paid_otherwise, pot_worth, Inputs};
use super::*;

fn list(v: &Value) -> Value {
    json!(Inputs::of_call(v).unwrap_or_else(|e| panic!("{v}: {e}")))
}

/// Both lists by their fields, so that a difference is named.
fn same(what: &str, ours: &Value, by_hand: &Value) {
    let (a, b) = (ours.as_object().unwrap(), by_hand.as_object().unwrap());
    assert_eq!(a.keys().collect::<std::collections::BTreeSet<_>>(), b.keys().collect(), "{what}");
    for (k, v) in b {
        // (The rules are the process's, and another test of this crate sets them while this one runs: either, by name.)
        if k == "rules" {
            assert!(a[k] == "hrc" || a[k] == "fixed", "{what}: {}", a[k]);
        } else {
            assert_eq!(&a[k], v, "{what}: {k}");
        }
    }
    // And a file gives it back, through its text.
    let back = Inputs::parse(&serde_json::from_str(&ours.to_string()).unwrap()).unwrap();
    assert_eq!(&json!(back), ours, "{what}: from a file");
}

/// Everything a call may leave out, as it is filled in: a default that changes, or a field that is new, is written here by hand.
#[test]
fn a_call_that_says_nothing_more_is_filled_in_as_written_here() {
    let v = json!({"board": "Kh9h5d2d3c", "pot": 12, "ante": 0, "players": [{"stack": 20, "range": "QdQc"}, {"stack": 35, "range": "JdJc"}, {"stack": 60, "range": "TdTc:0.5"}]});
    let none = json!({"bet": [], "raise": [], "allin": false});
    let everywhere = json!([none, none, none]);
    same("nothing more", &list(&v), &json!({
        "version": 1, "poker_game": "holdem", "betting": "no_limit", "rules": null,
        "small_blind": 0.5, "big_blind": 1.0, "blinds_given": false, "ante": 0.0, "ante_type": null,
        "tree": {"board": "Kh9h5d2d3c", "pot": 12.0, "stacks": [20.0, 35.0, 60.0], "bets": [everywhere, everywhere, everywhere], "bets_and_raises_per_street": 4, "allin_threshold": 0.0,
            "chip_unit": 1.0, "caps": {"max_bet": null, "max_bet_total": null, "max_raises": null, "bet_increment": null, "min_bet": null}, "sits_out": [false, false, false], "parts_of_a_chip": 100},
        "hands": [[[1.0, "QdQc"]], [[1.0, "JdJc"]], [[0.5, "TdTc"]]], "rake": null, "payoffs": null, "bunching": null,
    }));
}

/// Every field of the list another than what is filled in, in as few calls as that takes.
#[test]
fn a_call_that_says_everything_is_written_down_as_it_was_said() {
    let bets = json!({"flop": {"bet": [33], "raise": [51]}, "turn": {"bet": [66, 120], "raise": [52]}, "river": {"bet": [75], "raise": [53], "allin": true}});
    let menus = json!([{"bet": [33.0], "raise": [51.0], "allin": false}, {"bet": [66.0, 120.0], "raise": [52.0], "allin": false}, {"bet": [75.0], "raise": [53.0], "allin": true}]);
    let own = json!({"bet": [40.0], "raise": [], "allin": false});
    let v = json!({"board": "Kh9h5d2d", "pot": 30.5, "small_blind": 1.5, "big_blind": 3, "ante": 2, "ante_type": "bb_blind_first", "bets": bets, "cap": 2, "allin_threshold": 0.3, "round_to": 0.25, "moving_button": true,
        "caps": {"max_bet": 38, "max_bet_total": 45, "max_raises_per_street": 1, "bet_increment": 0.5, "min_bet": 2.5},
        "players": [{"name": "a", "stack": 20, "range": "QdQc", "seat": 2, "invested": 10}, {"name": "b", "stack": 35, "range": "JdJc", "seat": 3, "invested": 9.5, "sit_out": true}, {"name": "c", "stack": 60, "range": "TdTc", "seat": 0, "invested": 8, "bets": {"bet": [40]}}],
        "table_stacks": [60, 41, 20, 35], "parts_of_a_chip": 100,
        "equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 2, "depth_3way": 1, "bounty": {"type": "knockout", "amount": 7}, "next_level": {"at_depth": 1, "big_blind": 6, "small_blind": 2, "ante": 4}},
        "bunching": {"folded": [{"seat": "HJ", "range": "AA:0.5"}], "method": "marginal", "counting": {"groups": 1}}});
    let by_hand = json!({
        "version": 1, "poker_game": "holdem", "betting": "no_limit", "rules": null,
        "small_blind": 1.5, "big_blind": 3.0, "blinds_given": true, "ante": 2.0, "ante_type": "big_blind_blind_first",
        "tree": {"board": "Kh9h5d2d", "pot": 30.5, "stacks": [20.0, 35.0, 60.0], "bets": [menus, menus, [own, own, own]], "bets_and_raises_per_street": 2, "allin_threshold": 0.3,
            "chip_unit": 0.25, "caps": {"max_bet": 38.0, "max_bet_total": 45.0, "max_raises": 1, "bet_increment": 0.5, "min_bet": 2.5}, "sits_out": [false, true, false], "parts_of_a_chip": 100},
        "hands": [[[1.0, "QdQc"]], [[1.0, "JdJc"]], [[1.0, "TdTc"]]], "rake": null,
        "payoffs": {"behind": [60.0, 41.0, 20.0, 35.0], "stacks": [68.0, 41.0, 30.0, 44.5], "seats": [2, 3, 0], "moving_button": true, "parts_of_a_chip": 100,
            "model": {"name": "fgs", "payouts": [50.0, 30.0, 20.0], "bounty": {"type": "knockout", "amount": 7.0}, "depth": 2, "depth_3way": 1, "next_level": {"at_depth": 1, "big_blind": 6.0, "small_blind": 2.0, "ante": 4.0}}},
        "bunching": {"folded": [[[0.5, "AdAc AhAc AhAd AsAc AsAd AsAh"]]], "method": "marginal", "counted": {"groups_of": 1, "deals": null}},
    });
    same("the next hands", &list(&v), &by_hand);

    let with = |more: Value, changed: &[(&str, Value)]| {
        let (mut v, mut by_hand) = (v.clone(), by_hand.clone());
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        changed.iter().for_each(|(at, x)| *by_hand.pointer_mut(at).unwrap() = x.clone());
        let ours = list(&v);
        // (A third of a chip: in hundredths by HRC's rules, in millionths by the fixed ones.)
        if more.to_string().contains("3.33") {
            let parts = &ours["tree"]["parts_of_a_chip"];
            assert!(*parts == 100 || *parts == 1_000_000, "{parts}");
            by_hand["tree"]["parts_of_a_chip"] = parts.clone();
        }
        same(&more.to_string(), &ours, &by_hand);
    };
    let bounties = json!({"type": "progressive", "bounties": [1, 2, 3, 4], "factor": 0.25});
    with(json!({"equity": {"model": "mtt_icm", "payouts": [50, 30], "other_stacks": [70, 80.5], "bounty": bounties, "other_bounty": 5, "method": "de"}}), &[("/payoffs/model", json!({"name": "mtt_icm", "payouts": [50.0, 30.0],
        "other_stacks": [70.0, 80.5], "bounty": {"type": "progressive", "bounties": [1.0, 2.0, 3.0, 4.0], "factor": 0.25}, "other_bounty": 5.0, "method": "de", "method_chosen": "by_hand"}))]);
    with(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100, "extra": [40]}}), &[("/payoffs/model", json!({"name": "icm", "payouts": [100.0, 100.0, 40.0], "bounty": null}))]);
    // Chips: nothing of the table counts. A cap that no count of the chips holds (a third) stays as it was typed.
    let third = 10.0 / 3.0;
    for (key, rake) in [("rake", json!({"fraction": 0.05, "cap": third})), ("equity", json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": third}}))] {
        let mut more = json!({"equity": null, "rake": null});
        more[key] = rake;
        with(more, &[("/payoffs", Value::Null), ("/rake", json!({"fraction": 0.05, "cap": third, "on_folds": true}))]);
    }
}

/// The rules a file's prizes were worked out by are known where there are prizes.
#[test]
fn only_prizes_have_rules() {
    let of = |more: Value| Inputs::of_call(&call(more)).unwrap();
    assert_eq!(of(json!({})).rules_of_payoffs(), None);
    let icm = of(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}}));
    assert_eq!(icm.rules_of_payoffs(), Some(icm.rules()));
}

/// What a call may say at the very edge, and what it is refused for just past it.
#[test]
fn a_call_is_refused_past_the_edge_and_not_before() {
    let icm = |players: Value| json!({"players": players, "equity": {"model": "icm", "payouts": [50, 30, 20]}});
    let put_in = |by: [f64; 3]| icm(json!([{"stack": 20, "range": "QQ", "invested": by[0]}, {"stack": 35, "range": "JJ", "invested": by[1]}, {"stack": 60, "range": "TT", "invested": by[2]}]));
    let rake = |fraction: f64, cap: f64| json!({"rake": {"fraction": fraction, "cap": cap}});
    for fine in [json!({}), put_in([12.0, 0.0, 0.0]), put_in([4.0, 4.0, 4.0]), rake(0.05, 0.0), rake(0.0, 1.0), rake(1.0, 1.0),
        // (Dead money: less than the pot. And typed amounts that come to a little more than it: a hundredth of the pot.)
        put_in([4.0, 4.0, 1.0]), put_in([4.04, 4.04, 4.03])] {
        list(&call(fine));
    }
    for (bad, why) in [
        (json!({"pot": -1}), "negative"), (json!({"pot": 0}), "pot"), (put_in([-1.0, 4.0, 4.0]), "can't be negative"), (rake(0.05, -1.0), "cap of at least 0"), (rake(1.5, 1.0), "between 0 and 1"),
        (put_in([4.0, 4.0, 5.0]), "put in 13 and the pot is 12"), (json!({"equity": {"model": "continuation", "payouts": [50, 30, 20]}}), "unknown equity model continuation"),
    ] {
        // (As it is solved: a pot of nothing is refused when the game is built.)
        let e = Inputs::of_call(&call(bad.clone())).and_then(|l| l.game(Algorithm::Dcfr, 1 << 30, None).map(drop)).expect_err(&bad.to_string());
        assert!(e.contains(why), "{bad}: {e}");
    }
}

/// A file's list is held to the same, whoever wrote it: a rake that cannot be, a table that is not the pot's or is counted otherwise.
#[test]
fn a_list_that_cannot_be_is_not_built() {
    let chips = list(&call(json!({"rake": {"fraction": 0.05, "cap": 3}})));
    let icm = list(&call(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "others": [7]})));
    let build = |list: &Value, at: &str, x: Value| {
        let mut v = list.clone();
        *v.pointer_mut(at).unwrap() = x;
        Inputs::parse(&v)?.game(Algorithm::Dcfr, 1 << 30, None).map(drop)
    };
    build(&chips, "/rake/cap", json!(0)).unwrap();
    build(&icm, "/payoffs/seats", json!([0, 1, 2])).unwrap();
    for (list, at, x, why) in [
        (&chips, "/rake/fraction", json!(1.5), "rake needs"), (&chips, "/rake/fraction", json!(-0.1), "rake needs"), (&chips, "/rake/cap", json!(-1), "rake needs"),
        (&icm, "/payoffs/seats", json!([0, 1]), "other players or stacks than the pot"), (&icm, "/payoffs/parts_of_a_chip", json!(10_000), "other players or stacks than the pot"),
        (&icm, "/payoffs/seats", json!([0, 1, 3]), "other players or stacks than the pot"), (&icm, "/payoffs/seats", json!([0, 1, 1]), "a table that cannot be"),
    ] {
        let e = build(list, at, x.clone()).expect_err(&format!("{at}: {x}"));
        assert!(e.contains(why), "{at}: {x}: {e}");
    }
}

/// The chips in play that an answer names: everybody's stacks at the start, and of the pot what nobody at the table put in.
#[test]
fn dead_money_is_among_the_chips_in_play() {
    let total = |invested: [f64; 3]| {
        let players: Vec<Value> = [(20, "QQ"), (35, "JJ"), (60, "TT")].iter().zip(invested).map(|((stack, range), x)| json!({"stack": stack, "range": range, "invested": x})).collect();
        parse_with(&typed(json!({"players": players, "equity": {"model": "icm", "payouts": [50, 30, 20]}})), &Default::default()).unwrap().tournament["total_chips"].clone()
    };
    for invested in [[4.0, 4.0, 4.0], [3.0, 2.0, 1.5], [0.0; 3]] {
        assert_eq!(total(invested), json!(127.0), "{invested:?}");
    }
}

/// Every number of `pot_worth` is looked at, for every player and both ends, and held to a millionth of what that pot is worth to that player; prizes in a
/// large unit or a small one (a thousandth of the pool is 1, or 0.0001) make no difference.
#[test]
fn an_end_paid_otherwise_is_found_wherever_it_is() {
    for unit in [1.0, 1e-4] {
        let p = parse_with(&typed(json!({"equity": {"model": "icm", "payouts": [50.0 * unit, 30.0 * unit, 20.0 * unit]}})), &Default::default()).unwrap();
        let now = json!(pot_worth(&p).unwrap());
        for end in ["won_by", "all_in_won_by"] {
            for (w, q) in (0..3).flat_map(|w| (0..3).map(move |q| (w, q))) {
                let of = |w: usize| now[end][w][q].as_f64().unwrap();
                let swing = (of(q) - of((q + 1) % 3)).abs();
                assert!(swing > 1e-3 * of(w), "{end} {w} {q}: a pot worth nothing shows nothing");
                let off = |by: f64| {
                    let mut said = now.clone();
                    said[end][w][q] = json!(of(w) + by * swing);
                    paid_otherwise(Some(&serde_json::from_value(said).unwrap()), &p).unwrap()
                };
                assert_eq!(off(0.9e-6), None, "{end} {w} {q}");
                for by in [1.1e-6, -1.1e-6] {
                    assert!(off(by).is_some_and(|e| e.contains(&format!("by player {} player {} has", w + 1, q + 1))), "{end} {w} {q} {by}");
                }
            }
        }
    }
}

/// What a pot is worth, by hand: 12 in it and 20, 35 and 60 behind. With no more put in the winner has 12 more; with everybody all-in he has what he can
/// win, the others share the rest, and who is out has the prize of his place (two at once: the larger stack the higher one).
#[test]
fn a_pot_is_worth_more_with_everybody_all_in() {
    let p = parse_with(&typed(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}})), &Default::default()).unwrap();
    // ICM of three by its definition.
    let icm = |s: [f64; 3]| {
        let all: f64 = s.iter().sum();
        [0, 1, 2].map(|i| {
            let first = s[i] / all;
            let second: f64 = (0..3).filter(|&j| j != i).map(|j| s[j] / all * s[i] / (all - s[j])).sum();
            50.0 * first + 30.0 * second + 20.0 * (1.0 - first - second)
        })
    };
    let two = |a: f64, b: f64| 30.0 + 20.0 * a / (a + b);
    let now = json!(pot_worth(&p).unwrap());
    for (end, by_hand) in [
        ("won_by", [icm([32.0, 35.0, 60.0]), icm([20.0, 47.0, 60.0]), icm([20.0, 35.0, 72.0])]),
        ("all_in_won_by", [icm([72.0, 15.0, 40.0]), [20.0, two(102.0, 25.0), two(25.0, 102.0)], [20.0, 30.0, 50.0]]),
    ] {
        for (w, q) in (0..3).flat_map(|w| (0..3).map(move |q| (w, q))) {
            let ours = now[end][w][q].as_f64().unwrap();
            assert!((ours - by_hand[w][q]).abs() < 1e-9, "{end}: won by {w}, player {q}: {ours}, by hand {}", by_hand[w][q]);
        }
    }
}

/// A player's stack and his place in `table_stacks` say the same number, but for a double's own error: the smallest amount that is counted is another.
#[test]
fn a_stack_is_the_one_in_the_table() {
    let of = |stack: f64| {
        let players = json!([{"stack": stack, "range": "QQ", "seat": 1}, {"stack": 35, "range": "JJ", "seat": 2}, {"stack": 60, "range": "TT", "seat": 0}]);
        Inputs::of_call(&call(json!({"players": players, "table_stacks": [60, 20, 35], "equity": {"model": "icm", "payouts": [50, 30, 20]}}))).map(drop)
    };
    of(20.0).unwrap();
    of(20.0 + 1e-9).unwrap();
    for stack in [19.99, 20.01, 20.5, 25.0] {
        assert!(of(stack).unwrap_err().contains("20 in table_stacks"), "{stack}");
    }
}
