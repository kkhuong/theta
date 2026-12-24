//! Spots in which no hands can be dealt are refused before solving, with a sentence that says so: 2-way and 3-way,
//! with and without the folded players' cards (bunching), solved or loaded, with nodelocks, in 16 bits or f32.
//! Before 2026-12-24 a 3-way solve whose folded players held every card a player needed ended in "the solve broke down:
//! a player's best-response gain (1 of 3) is NaN".

use serde_json::{json, Value};

fn refused(op: &str, args: &Value) -> String {
    match theta_api::call(op, args) {
        Err(e) => {
            for bad in ["NaN", "inf", "broke down", "panicked"] {
                assert!(!e.contains(bad), "{bad} in: {e}");
            }
            e
        }
        Ok(o) => panic!("{op} answered {} for {args}", o.json["players"]),
    }
}

fn three(board: &str, ranges: [&str; 3], bunching: Option<Value>) -> Value {
    let mut v = json!({
        "board": board, "pot": 30, "max_iterations": 20, "iterations": 20, "threads": 2,
        "players": [
            {"name": "SB", "stack": 60, "range": ranges[0]},
            {"name": "BB", "stack": 60, "range": ranges[1]},
            {"name": "BTN", "stack": 60, "range": ranges[2]},
        ],
        "bets": {"bet": [50], "raise": [], "allin": false},
    });
    if let Some(b) = bunching {
        v["bunching"] = b;
    }
    v
}

fn aces() -> Value {
    json!({"folded": [{"seat": "CO", "range": "AA"}, {"seat": "HJ", "range": "AA"}]})
}

/// The folded players always hold all four aces: a player who needs one is never dealt in.
#[test]
fn three_way_the_folded_players_hold_the_cards() {
    for board in ["Kh7d2c5s9h", "Kh7d2c5s"] {
        for ranges in [
            ["AK,A5s", "KQ,88", "QQ,JJ"],
            ["KQ,88", "AA", "QQ,JJ"],
            ["KQ", "88", "AQ"],
        ] {
            for extra in [
                json!({}),
                json!({"compress": false}),
                json!({"device": "auto"}),
                json!({"low_memory": true}),
                json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}}),
            ] {
                let mut a = three(board, ranges, Some(aces()));
                for (k, v) in extra.as_object().unwrap() {
                    a[k] = v.clone();
                }
                let e = refused("postflop_solve_multiway", &a);
                assert!(
                    e.contains("no three hands can be dealt together on this board"),
                    "{board} {ranges:?} {extra}: {e}"
                );
                let who = ["SB", "BB", "BTN"][ranges.iter().position(|r| r.contains('A')).unwrap()];
                assert!(
                    e.contains(who) && e.contains("folded players"),
                    "{who}: {e}"
                );
            }
        }
    }
}

/// Each player alone can be dealt in, all three never: two players share the kings the folded player leaves.
#[test]
fn three_way_together_never() {
    let kings = json!({"folded": [{"seat": "CO", "range": "KK"}]});
    // Five of the nine cards: the board has one king, the folded player two, one is left.
    let e = refused(
        "postflop_solve_multiway",
        &three("Kh7d2c5s9h", ["AK", "KQ", "88"], Some(kings)),
    );
    assert!(
        e.contains("no three hands can be dealt together on this board"),
        "{e}"
    );
}

/// Six players on queens and better with an ace and a king on the board: twelve cards needed, ten left. The search used
/// to stop after 100,000 tries and let the spot through.
#[test]
fn too_few_cards_for_everybody() {
    let top = "QQ+,AQ+,KQ";
    let mut a = three("AhKd2c5s9h", [top; 3], None);
    a["bunching"] = json!({"folded": [{"seat": "CO", "range": top}, {"seat": "HJ", "range": top}, {"seat": "LJ", "range": top}]});
    let e = refused("postflop_solve_multiway", &a);
    assert!(
        e.contains("no three hands can be dealt together on this board"),
        "{e}"
    );
}

/// The folded players hold all four aces but for a weight too small to count: a deal exists by the cards, none to weigh a
/// solve with.
#[test]
fn almost_never_is_refused() {
    let nearly = "AA,72o:0.00000000000001";
    let folded = json!({"folded": [{"seat": "CO", "range": nearly}, {"seat": "HJ", "range": nearly}]});
    let e = refused("postflop_solve_multiway", &three("Kh7d2c5s9h", ["AK", "88", "QQ"], Some(folded.clone())));
    assert!(e.contains("almost always hold a card SB needs"), "{e}");
    let mut a = two("Kh7d2c5s9h", "AK", "88");
    a["bunching"] = folded;
    let e = refused("postflop_solve", &a);
    assert!(e.contains("almost always hold a card OOP needs"), "{e}");
}

/// Folded players who cannot all hold a hand of their ranges: said so, not blamed on a player in the pot.
#[test]
fn the_folded_ranges_alone() {
    for counting in [json!("auto"), json!({"groups": 1})] {
        let mut a = two("Kh7d2c5s9h", "88", "QQ");
        a["bunching"] = json!({"folded": [{"seat": "CO", "range": "AA"}, {"seat": "HJ", "range": "AA"}, {"seat": "LJ", "range": "AA"}],
                               "counting": counting});
        let e = refused("postflop_solve", &a);
        assert!(e.contains("cannot all be dealt"), "{counting}: {e}");
        assert!(!e.contains("OOP") && !e.contains("IP"), "{counting}: {e}");
    }
}

/// The same in a 2-way pot: the cheap bunching model weighs each hand alone and gave EVs for a pot that cannot come.
#[test]
fn two_way_together_never() {
    for method in ["marginal", "separable", "exact"] {
        for board in ["Kh7d2c5s9h", "Kh7d2c5s"] {
            let mut a = two(board, "AK", "KQ");
            a["bunching"] = json!({"folded": [{"seat": "CO", "range": "KK"}], "method": method});
            let e = refused("postflop_solve", &a);
            assert!(
                e.contains("no pair of live hands can be dealt on this board"),
                "{method} {board}: {e}"
            );
            assert!(e.contains("folded players"), "{e}");
        }
    }
}

/// Without bunching: the ranges and the board alone leave nothing.
#[test]
fn three_way_the_ranges_alone() {
    let e = refused(
        "postflop_solve_multiway",
        &three("Kh7d2c5s9h", ["KK", "KK", "88"], None),
    );
    assert!(
        e.contains("no three hands can be dealt together on this board"),
        "{e}"
    );
    assert!(
        !e.contains("folded"),
        "nobody's folded cards are in this solve: {e}"
    );
    // Both blinds need the last king and the button plays every hand: more deals to rule out than the search took
    // before it gave up and called the spot dealable (a million).
    let any = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32";
    let king = "K2s+,K2o+,AK";
    for ranges in [[king, any, king], [any, king, king], [king, king, any]] {
        let e = refused(
            "postflop_solve_multiway",
            &three("KsKhKd7c2c", ranges, None),
        );
        assert!(
            e.contains("no three hands can be dealt together on this board"),
            "{ranges:?}: {e}"
        );
        let (a, b) = match ranges.iter().position(|r| *r == any).unwrap() {
            0 => ("BB", "BTN"),
            1 => ("SB", "BTN"),
            _ => ("SB", "BB"),
        };
        assert!(
            e.contains(&format!(
                "every hand of {a} shares a card with every hand of {b}"
            )),
            "{ranges:?}: {e}"
        );
    }
}

/// One range is empty on the board by itself: the player is named.
#[test]
fn a_range_the_board_empties() {
    for (i, who) in ["SB", "BB", "BTN"].iter().enumerate() {
        let mut ranges = ["AQ,88", "KQ,TT", "QQ,JJ"];
        ranges[i] = "77";
        for bunching in [None, Some(aces())] {
            let e = refused(
                "postflop_solve_multiway",
                &three("7h7d7c5s9h", ranges, bunching),
            );
            assert!(
                e.contains(&format!("{who}'s range has no hands left on this board")),
                "{who}: {e}"
            );
        }
        let mut est = three("7h7d7c5s9h", ranges, None);
        est["estimate_only"] = json!(true);
        assert!(refused("postflop_solve_multiway", &est).contains(who));
    }
    for (oop, ip, who) in [("77", "AQ,88", "OOP"), ("AQ,88", "77", "IP")] {
        let spot = two("7h7d7c5s9h", oop, ip);
        for (op, a) in [
            ("postflop_solve", spot.clone()),
            ("postflop_auto_sizing", json!({"spot": spot})),
        ] {
            let e = refused(op, &a);
            assert!(
                e.contains(&format!("{who}'s range has no hands left on this board")),
                "{op}: {e}"
            );
        }
    }
}

fn two(board: &str, oop: &str, ip: &str) -> Value {
    json!({"board": board, "pot": 30, "stack": 60, "oop_range": oop, "ip_range": ip, "threads": 2, "max_iterations": 20,
           "bets": {"turn": {"bet": "66"}, "river": {"bet": "75"}}})
}

/// 2-way without bunching: both players hold the last kings.
#[test]
fn two_way_the_ranges_alone() {
    for board in ["Kh7d2c5s9h", "Kh7d2c5s", "Kh7d2c"] {
        for extra in [
            json!({}),
            json!({"storage": "16bit"}),
            json!({"storage": "compact"}),
            json!({"bunching": "none"}),
            json!({"algorithm": "pio_cfr"}),
            json!({"device": "auto"}),
        ] {
            let mut a = two(board, "KK", "KK");
            a["bets"]["flop"] = json!({"bet": "50"});
            for (k, v) in extra.as_object().unwrap() {
                a[k] = v.clone();
            }
            let e = refused("postflop_solve", &a);
            assert!(
                e.contains("no pair of live hands can be dealt on this board"),
                "{board} {extra}: {e}"
            );
        }
    }
}

/// A spot with exactly one deal is no refusal (the check is by cards): 88 against 88, and three players on 88, 88, AsAh.
#[test]
fn one_deal_is_enough() {
    theta_api::call("postflop_solve", &two("Kh7d2c5s9h", "88", "88")).unwrap();
    theta_api::call(
        "postflop_solve_multiway",
        &three("Kh7d2c5s9h", ["88", "88", "AsAh"], None),
    )
    .unwrap();
}

/// A saved solve whose settings are changed to such a spot is refused too, not read with values that are not numbers.
#[test]
fn a_saved_spot_and_a_nodelock() {
    let mut a = three("Kh7d2c5s9h", ["AK,A5s", "KQ,88", "QQ,JJ"], Some(aces()));
    a["locks"] = json!([{"line": "", "player": "SB", "strategy": {"x": "AK,A5s"}}]);
    assert!(refused("postflop_solve_multiway", &a).contains("no three hands"));
    let dir = theta_runtime::tempdir::TempDir::new("no-deal");
    let file = dir.path().join("spot.theta");
    let file = file.to_str().unwrap();
    let mut good = three("Kh7d2c5s9h", ["AK,A5s", "KQ,88", "QQ,JJ"], None);
    good["save"] = json!(file);
    theta_api::call("postflop_solve_multiway", &good).unwrap();
    let mut a = three("Kh7d2c5s9h", ["AK,A5s", "KQ,88", "QQ,JJ"], Some(aces()));
    a["load"] = json!(file);
    assert!(refused("postflop_solve_multiway", &a).contains("no three hands"));
}

/// A flop report names the flop that cannot be dealt before it solves any.
#[test]
fn a_report_with_a_flop_that_cannot_be_dealt() {
    let mut a = two("", "KK", "KK");
    a.as_object_mut().unwrap().remove("board");
    let a = json!({"spot": a, "flops": ["Qh7d2c", "Kh7d2c"]});
    // The flop that cannot be dealt is the last: nothing is solved before it is found (a report took 49 s to get there).
    let watch = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = watch.clone();
    let control = theta_api::control::Control {
        cancel: Default::default(),
        progress: Some(std::sync::Arc::new(move |_: &Value| {
            seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        })),
    };
    let e = theta_api::control::call_with("postflop_report", &a, control)
        .map(|o| o.json.to_string())
        .unwrap_err();
    assert!(
        e.starts_with("Kh7d2c: no pair of live hands can be dealt on this board"),
        "{e}"
    );
    assert_eq!(
        watch.load(std::sync::atomic::Ordering::Relaxed),
        0,
        "a flop was solved first"
    );
}
