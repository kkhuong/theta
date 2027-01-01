//! postflop_auto_sizing's figures against an ordinary postflop_solve of the same menu: each player's EV, EQ and EQR and
//! the split of actions at the first decisions, for the full menu and for the chosen sizes, on five kinds of flop, with
//! short stacks, and where a player has no hands left. Also its progress and a cancel. Synthetic chip EV spots: pot 10,
//! no ante beside it.

use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use theta_api::control::{call_with, Control};

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args)
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .json
}

const OOP: &str = "AA,77,AKs,KQs,QJs,JTs,T9s,87s,65s,A5s";
const IP: &str = "KK,99,AQs,KJs,QTs,J9s,98s,76s,A7s";

fn spot(board: &str, stack: f64) -> Value {
    json!({"board": board, "pot": 10, "ante": 0, "stack": stack, "oop_range": OOP, "ip_range": IP, "threads": 2, "accuracy": 0.8, "max_iterations": 400,
           "device": "cpu", "bets": {"turn": {"bet": "75", "raise": ""}, "river": {"bet": "", "raise": ""}}, "cap": 2})
}

/// Size names ("b33", "r55", "allin") as a `bets` menu. The all-in is a size over any stack (what the operation itself
/// asks for): "a" would add the all-in to every menu of the player's street.
fn menu(sizes: &[&str]) -> String {
    sizes
        .iter()
        .map(|s| if *s == "allin" { "100000" } else { &s[1..] })
        .collect::<Vec<_>>()
        .join(",")
}

/// `spot` with the flop's bet and raise menus per player [OOP, IP], as anyone would write them for postflop_solve.
fn with_menus(spot: &Value, bet: [&[&str]; 2], raise: [&[&str]; 2]) -> Value {
    let mut s = spot.clone();
    for (p, who) in ["oop", "ip"].iter().enumerate() {
        s["bets"][who] =
            json!({"flop": {"bet": menu(bet[p]), "raise": format!("{} | 100000", menu(raise[p]))}});
    }
    s["storage"] = json!("f32");
    s["chip_unit"] = json!(0.01);
    s
}

fn close(a: &Value, b: f64, tol: f64, what: &str) {
    let a = a
        .as_f64()
        .unwrap_or_else(|| panic!("{what}: no number, want {b}"));
    assert!((a - b).abs() <= tol, "{what}: {a}, want {b}");
}

/// The decisions of a compared solve against postflop_node on an ordinary solve of the same menu.
fn same_as_an_ordinary_solve(got: &Value, args: &Value, what: &str) {
    let solved = call("postflop_solve", args);
    let handle = solved["handle"].clone();
    let decisions = got["decisions"].as_array().unwrap();
    assert_eq!(
        decisions.len(),
        2,
        "{what}: the root and the decision after a check"
    );
    for (d, (line, player)) in decisions.iter().zip([("", "OOP"), ("check", "IP")]) {
        let what = format!("{what}, {player} to act");
        let n = call("postflop_node", &json!({"handle": handle, "line": line}));
        assert_eq!(
            (&d["path"], &d["player"]),
            (&n["path"], &json!(player)),
            "{what}"
        );
        for who in ["oop", "ip"] {
            let v = &n["players"][who]["values"];
            let ev = v["ev"].as_f64().unwrap();
            close(&d[who]["ev_bb"], ev, 0.002, &format!("{what}: {who} EV"));
            close(
                &d[who]["ev_pct_pot"],
                ev * 10.0,
                0.02,
                &format!("{what}: {who} EV % of the pot"),
            );
            close(
                &d[who]["eq"],
                v["eq"].as_f64().unwrap(),
                1e-4,
                &format!("{what}: {who} EQ"),
            );
            close(
                &d[who]["eqr"],
                v["eqr"].as_f64().unwrap(),
                3e-4,
                &format!("{what}: {who} EQR"),
            );
            // Not only the same reader: at the root the EV is the game's value, and EQR its share of EQ x pot.
            if line.is_empty() {
                close(
                    &d[who]["ev_bb"],
                    n["results"]["game_value"][who].as_f64().unwrap(),
                    0.002,
                    &format!("{what}: {who} EV, the game value"),
                );
            }
            let (e, q) = (
                d[who]["ev_bb"].as_f64().unwrap(),
                d[who]["eq"].as_f64().unwrap(),
            );
            close(
                &d[who]["eqr"],
                e / (q * 10.0),
                1e-3,
                &format!("{what}: {who} EQR = EV / (EQ x pot)"),
            );
        }
        // Chip EV with no rake: the two share the pot, in EV and in EQ.
        let sum = |k: &str| d["oop"][k].as_f64().unwrap() + d["ip"][k].as_f64().unwrap();
        close(
            &json!(sum("ev_bb")),
            10.0,
            0.003,
            &format!("{what}: EVs add up to the pot"),
        );
        close(
            &json!(sum("eq")),
            1.0,
            3e-4,
            &format!("{what}: EQs add up to 1"),
        );
        let (acts, want) = (
            d["actions"].as_array().unwrap(),
            n["actions"].as_array().unwrap(),
        );
        assert_eq!(acts.len(), want.len(), "{what}");
        for (a, w) in acts.iter().zip(want) {
            assert_eq!(a["action"], w["action"], "{what}");
            close(
                &a["frequency"],
                w["frequency"].as_f64().unwrap(),
                2e-3,
                &format!("{what}: {}", a["size"]),
            );
        }
        let total: f64 = acts.iter().map(|a| a["frequency"].as_f64().unwrap()).sum();
        close(&json!(total), 1.0, 3e-4, &format!("{what}: frequencies"));
    }
    call("postflop_close", &json!({"handle": handle}));
}

fn sizes_of<'a>(out: &'a Value, player: &str, kind: &str) -> Vec<&'a str> {
    out["chosen"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["player"] == player && c["kind"] == kind)
        .unwrap()["sizes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect()
}

/// A decision's actions by size name.
fn by_size(d: &Value) -> Map<String, Value> {
    d["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["size"].as_str().unwrap().to_string(),
                a["frequency"].clone(),
            )
        })
        .collect()
}

/// One flop: the full menu's and the chosen sizes' figures against ordinary solves, and the splits against the root's.
fn check(board: &str, stack: f64) -> Value {
    let base = spot(board, stack);
    let out = call(
        "postflop_auto_sizing",
        &json!({"spot": base, "bets": "33,75,a", "raises": "55,a", "max_bets": 1, "max_raises": 1, "rounds": 1}),
    );
    let rich: [&[&str]; 2] = [&["b33", "b75", "allin"]; 2];
    let raises: [&[&str]; 2] = [&["r55", "allin"]; 2];
    same_as_an_ordinary_solve(
        &out["rich"],
        &with_menus(&base, rich, raises),
        &format!("{board} full menu"),
    );
    // The stage's and the round's solve of the full menu say the same.
    assert_eq!(
        out["stages"][0]["rich"]["decisions"], out["rich"]["decisions"],
        "{board}"
    );
    assert_eq!(
        out["stages"][0]["rounds"][0]["solve"]["decisions"], out["rich"]["decisions"],
        "{board}"
    );
    let bet = [sizes_of(&out, "OOP", "bet"), sizes_of(&out, "IP", "bet")];
    let raise = [
        sizes_of(&out, "OOP", "raise"),
        sizes_of(&out, "IP", "raise"),
    ];
    let args = with_menus(&base, [&bet[0], &bet[1]], [&raise[0], &raise[1]]);
    same_as_an_ordinary_solve(&out["simplified"], &args, &format!("{board} chosen"));
    // A slot's split: adds up to 1, its sizes are `use`; both bet slots are one decision here, so they are its actions.
    for c in out["chosen"].as_array().unwrap() {
        let what = format!("{board} {} {}", c["player"], c["kind"]);
        let split = c["split"]
            .as_object()
            .unwrap_or_else(|| panic!("{what}: no split"));
        let total: f64 = split.values().map(|x| x.as_f64().unwrap()).sum();
        close(&json!(total), 1.0, 0.004, &what);
        for (k, v) in c["use"].as_object().unwrap() {
            assert_eq!(&split[k], v, "{what} {k}");
        }
        let rest: Vec<&str> = split
            .keys()
            .map(String::as_str)
            .filter(|k| ["check", "call", "fold"].contains(k))
            .collect();
        if c["kind"] == "bet" {
            assert_eq!(rest, ["check"], "{what}");
            let d = &out["simplified"]["decisions"][usize::from(c["player"] == "IP")];
            let acts = by_size(d);
            assert_eq!(acts.len(), split.len(), "{what}: {split:?} {acts:?}");
            for (k, v) in split {
                close(v, acts[k].as_f64().unwrap(), 6e-4, &format!("{what} {k}"));
            }
        } else {
            assert_eq!(rest, ["call", "fold"], "{what}");
        }
    }
    call("postflop_close", &json!({"handle": out["handle"]}));
    out
}

#[test]
fn a_dry_flop_matches_an_ordinary_solve() {
    check("Ks7d2c", 30.0);
}

#[test]
fn a_connected_flop_matches_an_ordinary_solve() {
    check("Ts9d8c", 30.0);
}

#[test]
fn a_two_tone_flop_matches_an_ordinary_solve() {
    check("QsJs4d", 30.0);
}

#[test]
fn a_monotone_flop_matches_an_ordinary_solve() {
    check("Kh8h3h", 30.0);
}

#[test]
fn a_paired_flop_matches_an_ordinary_solve() {
    check("9s9d4c", 30.0);
}

/// Behind 4 into 10 (SPR 0.4): b75 is over the stack, so the menu plays b33 and the all-in, and a raise is all-in.
#[test]
fn a_short_stack_matches_an_ordinary_solve() {
    let out = check("Ks7d2c", 4.0);
    let sizes: Vec<String> = by_size(&out["rich"]["decisions"][0])
        .keys()
        .cloned()
        .collect();
    assert_eq!(sizes, ["check", "b33", "allin"]);
}

/// Behind 1 into 10: the all-in is the only bet, and nobody can raise it.
#[test]
fn a_stack_under_every_size_has_only_the_all_in() {
    let base = spot("Ks7d2c", 1.0);
    let out = call(
        "postflop_auto_sizing",
        &json!({"spot": base, "bets": "33,75,a", "raises": "55,a", "rounds": 1}),
    );
    for d in out["simplified"]["decisions"].as_array().unwrap() {
        assert_eq!(
            by_size(d).keys().collect::<Vec<_>>(),
            ["check", "allin"],
            "{d}"
        );
        assert!(
            d["oop"]["ev_bb"].is_number() && d["ip"]["eqr"].is_number(),
            "{d}"
        );
    }
    call("postflop_close", &json!({"handle": out["handle"]}));
}

/// OOP holds only KdKc on KsKh7d2c: a king on the river leaves OOP without a hand there. That decision has no figures
/// (postflop_node on the open solve), the river's slots leave the card out, and every split is numbers adding up to 1.
#[test]
fn a_card_that_takes_a_players_last_hand_is_left_out() {
    let base = json!({"board": "KsKh7d2c", "pot": 10, "ante": 0, "stack": 20, "oop_range": "KdKc", "ip_range": "QQ,JJ,A7s", "threads": 2, "accuracy": 0.5,
                      "max_iterations": 300, "device": "cpu", "cap": 2});
    let out = call(
        "postflop_auto_sizing",
        &json!({"spot": base, "streets": ["turn", "river"], "bets": "50,a", "raises": "a", "rounds": 1}),
    );
    let n = call(
        "postflop_node",
        &json!({"handle": out["handle"], "line": "check, check, Kd"}),
    );
    assert_eq!(
        n["players"]["oop"]["combos"].as_f64(),
        Some(0.0),
        "the king takes OOP's last hand"
    );
    assert!(
        n["players"]["oop"]["values"]["ev"].is_null()
            && n["players"]["oop"]["values"]["eqr"].is_null()
    );
    let mut river = 0;
    for c in out["chosen"].as_array().unwrap() {
        let Some(split) = c["split"].as_object() else {
            continue;
        };
        river += usize::from(c["street"] == "river");
        let total: f64 = split.values().map(|x| x.as_f64().expect("a number")).sum();
        close(&json!(total), 1.0, 0.004, &format!("{c}"));
    }
    assert!(river > 0, "the other river cards are still read");
    for d in out["simplified"]["decisions"].as_array().unwrap() {
        assert!(
            d["oop"]["eq"].is_number() && d["ip"]["ev_bb"].is_number(),
            "{d}"
        );
    }
    call("postflop_close", &json!({"handle": out["handle"]}));
}

/// A live game's caps: the biggest bet allowed is named as the menu size cut down to it (the all-in, when no size is as
/// big), the smallest as the size raised to it, never as the other bet beside it. Until 2026-12-24 both were "b33".
#[test]
fn bets_at_a_live_games_caps_keep_their_own_names() {
    // Pot, stack, caps, menu; then the root's sizes with their chips.
    type Case = (
        f64,
        f64,
        Value,
        &'static str,
        &'static [(&'static str, f64)],
    );
    let cases: [Case; 8] = [
        (
            10.0,
            30.0,
            json!({"max_bet": 4}),
            "33,50,75,a",
            &[("b33", 3.3), ("b50", 4.0)],
        ),
        (
            10.0,
            30.0,
            json!({"max_bet": 7}),
            "33,50,a",
            &[("b33", 3.3), ("b50", 5.0), ("allin", 7.0)],
        ),
        // 16 is 53.33 % of the pot: rebuilt in every round, it is still 16 chips.
        (
            30.0,
            90.0,
            json!({"max_bet": 16}),
            "33,50,a",
            &[("b33", 9.9), ("b50", 15.0), ("allin", 16.0)],
        ),
        // 46.6 % is 3.495, 3.5 in whole chips and 4 in whole steps: rounded twice, as the tree does.
        (
            7.5,
            60.0,
            json!({"bet_increment": 1}),
            "33.3,46.6,a",
            &[("b33.3", 3.0), ("b46.6", 4.0), ("allin", 60.0)],
        ),
        // One chip step apart: the size itself, and the all-in cut down to the cap.
        (
            30.0,
            90.0,
            json!({"max_bet": 10}),
            "20,33.3,a",
            &[("b20", 6.0), ("b33.3", 9.99), ("allin", 10.0)],
        ),
        (
            30.0,
            90.0,
            json!({"min_bet": 5}),
            "10,16.7,a",
            &[("b10", 5.0), ("b16.7", 5.01), ("allin", 90.0)],
        ),
        (
            10.0,
            30.0,
            json!({"max_bet": 7, "min_bet": 6}),
            "20,75,a",
            &[("b20", 6.0), ("b75", 7.0)],
        ),
        // The stack is under the cap: 9 is b85 in whole steps, not a bigger size cut down.
        (
            10.0,
            9.3,
            json!({"max_bet": 9.5, "bet_increment": 1}),
            "85,100,a",
            &[("b85", 9.0), ("allin", 9.3)],
        ),
    ];
    for (pot, stack, caps, bets, want) in cases {
        let what = format!("{bets} with {caps}");
        let mut base = spot("Kh7d2c5s9h", stack);
        base["pot"] = json!(pot);
        base["caps"] = caps;
        let out = call(
            "postflop_auto_sizing",
            &json!({"spot": base, "bets": bets, "raises": "55,a", "max_bets": 3, "single": [], "choose_raises": false}),
        );
        for d in out["rich"]["decisions"].as_array().unwrap() {
            assert_eq!(bets_of(d), want, "{what}: {d}");
        }
        // The bets kept in the end are bets of the full menu, to the chip, and every slot's split is whole.
        for d in out["simplified"]["decisions"].as_array().unwrap() {
            assert!(bets_of(d).iter().all(|b| want.contains(b)), "{what}: {d}");
        }
        for c in out["chosen"].as_array().unwrap() {
            let Some(split) = c["split"].as_object() else {
                continue;
            };
            let total: f64 = split.values().map(|x| x.as_f64().unwrap()).sum();
            close(&json!(total), 1.0, 0.004, &format!("{what}: {c}"));
        }
        call("postflop_close", &json!({"handle": out["handle"]}));
    }
}

/// On a later street the cap is another % of every pot; it is one size there, the all-in, not one per pot.
#[test]
fn a_cap_is_one_size_on_a_later_street() {
    let mut base = spot("Kh7d2c5s", 60.0);
    base["caps"] = json!({"max_bet": 14});
    let out = call(
        "postflop_auto_sizing",
        &json!({"spot": base, "streets": ["river"], "bets": "33,50,a", "raises": "a", "single": [], "rounds": 1, "choose_raises": false}),
    );
    for slot in out["stages"][0]["rounds"][0]["slots"].as_array().unwrap() {
        let names: Vec<&String> = slot["use"].as_object().unwrap().keys().collect();
        assert!(
            names
                .iter()
                .all(|n| ["b33", "b50", "allin"].contains(&n.as_str())
                    || slot["slot"].as_str().unwrap().contains("raise")),
            "{slot}"
        );
    }
    call("postflop_close", &json!({"handle": out["handle"]}));
}

/// Every size of the menu stays its own under caps: raises lifted to a full raise (r25 over a pot-sized bet: 20 chips, r40:
/// 22), and with the all-in not in the menu a size at the cap (b38 in whole chips is 4), which can be the one kept.
#[test]
fn caps_lose_no_size_of_the_menu() {
    let base = |caps: Value| {
        let mut b = spot("Kh7d2c5s9h", 90.0);
        b["caps"] = caps;
        b
    };
    let out = call(
        "postflop_auto_sizing",
        &json!({"spot": base(json!({"max_bet": 40})), "bets": "100,a", "raises": "25,40,a", "single": [], "max_raises": 3, "rounds": 1}),
    );
    let raises = &out["stages"][1]["rounds"][0]["slots"];
    for slot in raises
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["slot"].as_str().unwrap().ends_with("raise"))
    {
        for r in ["r25", "r40"] {
            assert!(slot["use"][r].is_number(), "{r}: {slot}");
        }
    }
    call("postflop_close", &json!({"handle": out["handle"]}));
    let out = call(
        "postflop_auto_sizing",
        &json!({"spot": base(json!({"max_bet": 4, "bet_increment": 1})), "bets": "20,38", "raises": "55", "single": [], "max_bets": 1, "allin": "choose", "choose_raises": false}),
    );
    assert_eq!(
        bets_of(&out["rich"]["decisions"][0]),
        [("b20", 2.0), ("b38", 4.0)]
    );
    for d in out["simplified"]["decisions"].as_array().unwrap() {
        let got = bets_of(d);
        assert!(
            got.len() == 1 && [("b20", 2.0), ("b38", 4.0)].contains(&got[0]),
            "{d}"
        );
    }
    call("postflop_close", &json!({"handle": out["handle"]}));
}

/// A size over the stack in a menu without the all-in plays the all-in, and that is what is kept: the next round and the
/// last solve still have it (they fell back to the spot's own sizes, with nothing chosen).
#[test]
fn a_size_over_the_stack_is_kept_as_the_all_in() {
    let out = call(
        "postflop_auto_sizing",
        &json!({"spot": spot("Kh7d2c5s9h", 5.0), "bets": "20,75", "raises": "55", "single": [], "max_bets": 1, "allin": "choose"}),
    );
    for player in ["OOP", "IP"] {
        assert_eq!(sizes_of(&out, player, "bet").len(), 1, "{player}");
    }
    for d in out["simplified"]["decisions"].as_array().unwrap() {
        let got = bets_of(d);
        assert!(
            got.len() == 1 && [("b20", 2.0), ("allin", 5.0)].contains(&got[0]),
            "{d}"
        );
    }
    call("postflop_close", &json!({"handle": out["handle"]}));
}

/// A decision's bets: size name and chips.
fn bets_of(d: &Value) -> Vec<(&str, f64)> {
    d["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["action"] == "bet")
        .map(|a| {
            (
                a["size"].as_str().unwrap(),
                a["amount_bb"].as_f64().unwrap(),
            )
        })
        .collect()
}

/// Progress names the street, stage and round, its fraction only grows, and it ends on the chosen sizes' solve.
#[test]
fn progress_says_which_solve_is_running() {
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let log = seen.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            log.lock().unwrap().push(p.clone())
        })),
        ..Control::default()
    };
    let args = json!({"spot": spot("Ks7d2c", 30.0), "bets": "33,75,a", "raises": "55,a", "max_bets": 1, "rounds": 2, "handle": "auto-progress"});
    call_with("postflop_auto_sizing", &args, control).unwrap();
    call("postflop_close", &json!({"handle": "auto-progress"}));
    let seen = seen.lock().unwrap();
    let marks: Vec<&Value> = seen
        .iter()
        .filter(|p| p["phase"] == "postflop")
        .map(|p| &p["auto_sizing"])
        .collect();
    assert!(marks.iter().all(|m| m["steps"] == 5), "{marks:?}");
    let fractions: Vec<f64> = marks
        .iter()
        .map(|m| m["fraction"].as_f64().unwrap())
        .collect();
    assert!(
        fractions.windows(2).all(|w| w[0] <= w[1])
            && fractions.iter().all(|f| (0.0..=1.0).contains(f)),
        "{fractions:?}"
    );
    assert_eq!(
        (&marks[0]["street"], &marks[0]["stage"], &marks[0]["round"]),
        (&json!("flop"), &json!("bets"), &json!(1))
    );
    assert!(
        marks.iter().any(|m| m["stage"] == "raises")
            && marks.iter().any(|m| m["part"] == "measure")
    );
    assert_eq!(marks.last().unwrap()["stage"], "chosen");
    let status = seen.iter().find(|p| p["phase"] == "postflop").unwrap()["status"]
        .as_str()
        .unwrap();
    assert!(status.starts_with("Flop bets, round 1 of 2: "), "{status}");
}

/// A cancel ends the run at once, whether it comes in a solve or while the sizes are measured: no answer from solves
/// that were cut short, and no solve left open.
#[test]
fn a_cancel_leaves_no_half_answer() {
    for part in ["solve", "measure"] {
        let control = Control::default();
        let cancel = control.cancel.clone();
        let after: Arc<Mutex<Vec<Value>>> = Arc::default();
        let log = after.clone();
        let control = Control {
            progress: Some(Arc::new(move |p: &Value| {
                if cancel.load(Ordering::Relaxed) {
                    log.lock().unwrap().push(p["auto_sizing"].clone());
                } else if p["auto_sizing"]["part"] == part {
                    cancel.store(true, Ordering::Relaxed);
                }
            })),
            ..control
        };
        let handle = format!("auto-cancel-{part}");
        let args = json!({"spot": spot("Ks7d2c", 30.0), "bets": "33,75,a", "raises": "55,a", "max_bets": 1, "handle": handle});
        assert_eq!(
            call_with("postflop_auto_sizing", &args, control)
                .err()
                .as_deref(),
            Some("stopped before there was a result")
        );
        assert!(
            after.lock().unwrap().iter().all(|m| m["step"] == 1),
            "{part}: {after:?}"
        );
        assert!(
            theta_api::call("postflop_node", &json!({"handle": handle, "line": ""})).is_err(),
            "{part}: the solve is open"
        );
    }
}

/// The figures in big blinds go by the spot's own: at 2 / 4 chips they are a quarter of the ones where a chip is a blind, and no size is chosen otherwise.
#[test]
fn figures_in_big_blinds_go_by_the_spots_blinds() {
    let at = |more: Value| {
        let mut s = spot("Ks7d2c5h9s", 30.0);
        s["bets"] = json!({"river": {"bet": "", "raise": ""}});
        // (Without the smallest bet, which is one big blind: a third of the pot is less than 4.)
        s["caps"] = json!({"min_bet": "none"});
        s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call("postflop_auto_sizing", &json!({"spot": s, "bets": "33,75,a", "raises": "55,a", "max_bets": 1, "rounds": 1}))
    };
    let (one, four) = (at(json!({})), at(json!({"small_blind": 2, "big_blind": 4})));
    fn figures(v: &Value, key: &str, out: &mut Vec<f64>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, x)| match x {
                Value::Array(l) if k.ends_with(key) => out.extend(l.iter().filter_map(Value::as_f64)),
                Value::Number(n) if k.ends_with(key) => out.extend(n.as_f64()),
                x => figures(x, key, out),
            }),
            Value::Array(l) => l.iter().for_each(|x| figures(x, key, out)),
            _ => {}
        }
    }
    let of = |v: &Value, key: &str| {
        let mut out = vec![];
        figures(v, key, &mut out);
        out
    };
    assert_eq!((one["settings"]["bb"].as_f64(), four["settings"]["bb"].as_f64()), (Some(1.0), Some(4.0)));
    let (a, b) = (of(&one, "_bb"), of(&four, "_bb"));
    assert!(a.len() > 8 && a.len() == b.len() && a.iter().any(|x| *x > 1.0), "{a:?}");
    assert!(a.iter().zip(&b).all(|(x, y)| (x / 4.0 - y).abs() < 1.1e-3), "{a:?} {b:?}");
    assert_eq!(of(&one, "_pct_pot"), of(&four, "_pct_pot"));
}
