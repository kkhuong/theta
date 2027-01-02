//! Nodelocks on spots solved with Pio's algorithms: held while the spot solves, whatever part of the range they name. Asked of the solved
//! strategy, never of the lock as stored.

use super::*;

const ALGORITHMS: [&str; 6] = ["theta", "auto", "v4_small", "v4_large", "pio_cfr", "original_pio"];

/// What a nodelock says, the hands it holds (a class or a combo) and their first action's frequency.
type Case = (&'static str, Value, &'static [(&'static str, f64)]);

fn cases(hand: &'static str, one: &'static str) -> Vec<Case> {
    let held = |hand: &'static str, x: f64| -> &'static [(&'static str, f64)] { Box::leak(Box::new([(hand, x)])) };
    vec![
        ("part, 10 %", json!({"partial": true, "strategy": {hand: [0.1, 0.9]}}), held(hand, 0.1)),
        ("part, 25 %", json!({"partial": true, "strategy": {hand: [0.25, 0.75]}}), held(hand, 0.25)),
        ("part, never", json!({"partial": true, "strategy": {hand: [0.0, 1.0]}}), held(hand, 0.0)),
        ("one suit", json!({"partial": true, "strategy": {one: [0.4, 0.6]}}), held(one, 0.4)),
        ("whole", json!({"strategy": {"all": [0.3, 0.7]}}), held(hand, 0.3)),
    ]
}

fn spot_of(algorithm: &str, board: &str) -> Value {
    json!({
        "board": board, "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,65s,AQ,T9s", "ip_range": "QQ,AJs,KJs,A5s",
        "bets": {"flop": {"bet": "50"}, "turn": {"bet": "50"}, "river": {"bet": "50"}},
        "max_iterations": 20, "accuracy": 0, "threads": 1, "algorithm": algorithm,
    })
}

/// The hands of `hand` that `spot` deals at `path`, with their first action's frequency in the solved strategy.
fn played(spot: &mut Spot, path: &str, hand: &str) -> Vec<(String, f64)> {
    let rows = spot.strategy(path).unwrap();
    let hands = if hand.len() == 4 { vec![spot.hands.iter().position(|h| h == hand).unwrap()] } else { class_members(&spot.classes, hand) };
    let dealt: Vec<_> = hands.into_iter().filter(|&i| rows.iter().map(|r| r[i]).sum::<f64>() > 0.5).map(|i| (spot.hands[i].clone(), rows[0][i])).collect();
    assert!(!dealt.is_empty(), "{hand} at {path}: no hand of it is dealt");
    dealt
}

fn wrong(spot: &mut Spot, path: &str, held: &[(&str, f64)]) -> Vec<String> {
    let mut out = vec![];
    for &(hand, want) in held {
        out.extend(played(spot, path, hand).into_iter().filter(|(_, x)| (x - want).abs() > 1e-3).map(|(h, x)| format!("{h} plays {x:.4} for {want}")));
    }
    out
}

/// Every algorithm holds a nodelock on part of a range, on one suit and on a whole decision: after the solve that follows it, and solved on.
#[test]
fn every_algorithm_holds_a_nodelock() {
    let mut bad = vec![];
    for algorithm in ALGORITHMS {
        for (board, line, hand, one) in [
            ("Kc Qd 7h 4s 2c", "", "AQ", "AsQs"),
            ("Kc Qd 7h 4s 2c", "check", "QQ", "QsQh"),
            ("Kc Qd 7h 4s", "", "AQ", "AsQs"),
            ("Kc Qd 7h 4s", "check", "QQ", "QsQh"),
            ("Kc Qd 7h 4s", "check, check, 2c", "AQ", "AsQs"),
        ] {
            for (kind, how, held) in cases(hand, one) {
                let what = format!("{algorithm}, {board}, {kind} at \"{line}\"");
                let h = solve(&spot_of(algorithm, board)).unwrap().json["handle"].as_str().unwrap().to_string();
                let mut a = json!({"handle": h, "line": line, "max_iterations": 100, "accuracy": 0});
                a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
                let l = lock(&a).unwrap_or_else(|e| panic!("{what}: {e}"));
                let path = l.json["path"].as_str().unwrap().to_string();
                {
                    let spot = get(&h).unwrap();
                    let mut spot = spot.lock().unwrap();
                    bad.extend(wrong(&mut spot, &path, held).into_iter().map(|w| format!("{what}: {w}")));
                    run_solver(&mut spot, 0.0, 30, None, None).unwrap();
                    bad.extend(wrong(&mut spot, &path, held).into_iter().map(|w| format!("{what}, solved on: {w}")));
                }
                spots().remove(&h);
            }
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// The solve around a nodelock reaches its accuracy: what the nodelocked hands could win is not counted.
#[test]
fn a_solve_around_a_nodelock_gets_accurate() {
    let mut bad = vec![];
    for algorithm in ALGORITHMS {
        for (kind, how, _) in cases("AQ", "AsQs") {
            let h = solve(&spot_of(algorithm, "Kc Qd 7h 4s 2c")).unwrap().json["handle"].as_str().unwrap().to_string();
            let mut a = json!({"handle": h, "line": "", "max_iterations": 3000, "accuracy": 0.3});
            a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
            let after = lock(&a).unwrap().json["after"].clone();
            if after["exploitability_pct"].as_f64().unwrap() > 0.3 {
                bad.push(format!("{algorithm}, {kind}: {after}"));
            }
            spots().remove(&h);
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// Part of both players' ranges, one decision after the other: both stay, also when the first is nodelocked otherwise later, and an unlocked hand learns again.
#[test]
fn nodelocks_of_both_players_hold_together() {
    let mut bad = vec![];
    for algorithm in ALGORITHMS {
        for board in ["Kc Qd 7h 4s 2c", "Kc Qd 7h 4s"] {
            let h = solve(&spot_of(algorithm, board)).unwrap().json["handle"].as_str().unwrap().to_string();
            let set = |line: &str, how: Value| {
                let mut a = json!({"handle": h, "line": line, "max_iterations": 200, "accuracy": 0});
                a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
                lock(&a).unwrap().json["path"].as_str().unwrap().to_string()
            };
            let mut check = |when: &str, held: &[(&str, &str, f64)]| {
                let spot = get(&h).unwrap();
                let mut spot = spot.lock().unwrap();
                for &(path, hand, x) in held {
                    bad.extend(wrong(&mut spot, path, &[(hand, x)]).into_iter().map(|w| format!("{algorithm}, {board}, {when}: {w}")));
                }
            };
            let root = set("", json!({"partial": true, "strategy": {"AQ": [0.6, 0.4]}}));
            let next = set("check", json!({"partial": true, "strategy": {"QQ": [0.3, 0.7]}}));
            check("both", &[(&root, "AQ", 0.6), (&next, "QQ", 0.3)]);
            set("", json!({"partial": true, "strategy": {"AQ": [0.2, 0.8]}}));
            check("the first again", &[(&root, "AQ", 0.2), (&next, "QQ", 0.3)]);
            set("", json!({"unlock": true}));
            check("the first unlocked", &[(&next, "QQ", 0.3)]);
            let spot = get(&h).unwrap();
            let free = played(&mut spot.lock().unwrap(), &root, "AQ");
            assert!(free.iter().any(|(_, x)| (x - 0.2).abs() > 0.05), "{algorithm}, {board}: unlocked, and still {free:?}");
            spots().remove(&h);
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// Every hand of IP nodelocked to half and half, or all but one of weight 0.001: what is left to win is about the same. Nodelocked by `postflop_lock` and by Pio's commands.
#[test]
fn one_free_hand_does_not_free_the_others() {
    for algorithm in ALGORITHMS {
        let mut left = vec![];
        for part in [false, true] {
            for upi_commands in [false, true] {
                let mut a = spot_of(algorithm, "Kc Qd 7h 4s 2c");
                a["oop_range"] = json!("AcQh");
                a["ip_range"] = json!("KhKs,6c5d,JhTh:0.001");
                a["bets"] = json!({"river": {"bet": "100"}});
                let h = solve(&a).unwrap().json["handle"].as_str().unwrap().to_string();
                if upi_commands {
                    let spot = get(&h).unwrap();
                    let free: Vec<usize> = spot.lock().unwrap().hands.iter().enumerate().filter(|x| part && (*x.1 == "JhTh" || *x.1 == "ThJh")).map(|x| x.0).collect();
                    let mask: Vec<&str> = (0..NUM_COMBOS).map(|i| if free.contains(&i) { "0" } else { "1" }).collect();
                    drop(spot);
                    let mut commands = vec![format!("set_strategy r:0:c{}", " 0.5".repeat(2 * NUM_COMBOS)), format!("combo_lock_node r:0:c {}", mask.join(" "))];
                    if algorithm != "theta" {
                        commands.extend(["go 3000 steps".into(), "wait_for_solver".into()]);
                    }
                    let r = upi(&json!({"handle": h, "commands": commands})).unwrap();
                    assert!(!r.text.contains("ERROR"), "{algorithm}: {}", r.text);
                    if algorithm == "theta" {
                        run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.0, 3000, None, None).unwrap();
                    }
                } else {
                    let strategy = if part { json!({"KK": [0.5, 0.5], "65s": [0.5, 0.5], "65o": [0.5, 0.5]}) } else { json!({"all": [0.5, 0.5]}) };
                    lock(&json!({"handle": h, "line": "check", "strategy": strategy, "partial": part, "max_iterations": 3000, "accuracy": 0})).unwrap();
                }
                left.push(get(&h).unwrap().lock().unwrap().results.exploitability);
                spots().remove(&h);
            }
        }
        assert!(left.iter().all(|x| (-0.001..0.05).contains(x)), "{algorithm}: {left:?}");
    }
}

/// ICM and bounties are Theta's algorithm's: Pio's refuse them, before anything is solved.
#[test]
fn pios_algorithms_refuse_a_payout_model() {
    for algorithm in &ALGORITHMS[1..] {
        let mut a = spot_of(algorithm, "Kc Qd 7h 4s 2c");
        a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        a["table"] = json!({"stacks": [150, 150], "other_stacks": [300]});
        let e = solve(&a).map(|o| o.json["algorithm"].clone()).expect_err(algorithm);
        assert!(e.contains("theta"), "{algorithm}: {e}");
    }
}

/// The same through a file: opened, read, solved on.
#[test]
fn every_algorithm_holds_a_nodelock_through_a_file() {
    let d = theta_runtime::tempdir::TempDir::new("pio-locks");
    let mut bad = vec![];
    for algorithm in ALGORITHMS {
        for board in ["Kc Qd 7h 4s 2c", "Kc Qd 7h 4s"] {
            for (kind, how, held) in cases("AQ", "AsQs") {
                let h = solve(&spot_of(algorithm, board)).unwrap().json["handle"].as_str().unwrap().to_string();
                let mut a = json!({"handle": h, "line": "", "max_iterations": 40, "accuracy": 0});
                a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
                lock(&a).unwrap();
                for ending in ["theta", "cfr"] {
                    let what = format!("{algorithm}, {board}, {kind}, .{ending}");
                    let file = d.join(format!("spot.{ending}")).to_string_lossy().into_owned();
                    save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false).unwrap();
                    let mut open = load_spot(&file, false, false, None).unwrap();
                    bad.extend(wrong(&mut open, "r:0", held).into_iter().map(|w| format!("{what}: {w}")));
                    if open.kept.nodelocks.locked() != ["r:0"] || open.engine.locked_paths().unwrap() != ["r:0"] {
                        bad.push(format!("{what}: listed {:?}, in the tree {:?}", open.kept.nodelocks.locked(), open.engine.locked_paths().unwrap()));
                    }
                    run_solver(&mut open, 0.0, 60, None, None).unwrap();
                    bad.extend(wrong(&mut open, "r:0", held).into_iter().map(|w| format!("{what}, solved on: {w}")));
                    if board.len() == 14 {
                        // The other player learns against the nodelock, not against what the hands began with.
                        run_solver(&mut open, 0.3, 3000, None, None).unwrap();
                        let left = open.results.exploitability / open.scale * 100.0;
                        if left > 0.3 {
                            bad.push(format!("{what}, solved on: {left} % left"));
                        }
                    }
                }
                spots().remove(&h);
            }
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// A spot of Theta's own algorithm locked by Pio's commands, `how` more of its settings.
fn thetas(how: Value) -> String {
    let mut a = spot_of("theta", "Kc Qd 7h 4s 2c");
    a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
    solve(&a).unwrap().json["handle"].as_str().unwrap().to_string()
}

/// `set_strategy` (first action `x`) and a lock of Pio's at `path`: the whole decision, or `hands` of it.
fn pios(h: &str, path: &str, x: f64, hands: Option<&str>) -> Vec<String> {
    let set = format!("set_strategy {path}{}{}", format!(" {x}").repeat(NUM_COMBOS), format!(" {}", 1.0 - x).repeat(NUM_COMBOS));
    let Some(hands) = hands else { return vec![set, format!("lock_node {path}")] };
    let held = class_members(&get(h).unwrap().lock().unwrap().classes, hands);
    let mask: Vec<&str> = (0..NUM_COMBOS).map(|i| if held.contains(&i) { "1" } else { "0" }).collect();
    vec![set, format!("combo_lock_node {path} {}", mask.join(" "))]
}

fn say(h: &str, commands: &[String]) -> String {
    upi(&json!({"handle": h, "commands": commands})).unwrap().text
}

fn first(h: &str, path: &str, hand: &str) -> Vec<(String, f64)> {
    played(&mut get(h).unwrap().lock().unwrap(), path, hand)
}

/// A lock of Pio's on a spot of Theta's stays where the averages begin again for another reason: another averaging weight. And `set_strategy` on the locked decision changes what is held, for the solve too.
#[test]
fn pios_lock_stays_when_the_averages_begin_again() {
    for hands in [None, Some("AQ")] {
        let h = thetas(json!({}));
        say(&h, &pios(&h, "r:0", 0.3, hands));
        let mut held = 0.3;
        for when in ["another weight", "set_strategy"] {
            if when == "set_strategy" {
                say(&h, &pios(&h, "r:0", 0.6, hands)[..1]);
                held = 0.6;
            }
            {
                let spot = get(&h).unwrap();
                let mut spot = spot.lock().unwrap();
                if when == "another weight" {
                    let variant = theta_postflop::kernel::CfrVariant::parse("dcfr-g4").unwrap();
                    spot.engine.set_kernel_options(theta_postflop::kernel::KernelOptions { variant, ..Default::default() }).unwrap();
                }
                run_solver(&mut spot, 0.03, 3000, None, None).unwrap();
                assert!(spot.results.exploitability < 0.06, "{hands:?}, {when}: {} chips left", spot.results.exploitability);
            }
            let now = first(&h, "r:0", "AQ");
            assert!(now.iter().all(|x| (x.1 - held).abs() < 1e-3), "{hands:?}, {when}: {now:?}");
        }
        spots().remove(&h);
    }
}

/// With a trusted read the hero's hands under `combo_lock_node` hold too.
#[test]
fn a_trusted_read_holds_the_heros_locked_hands() {
    let h = thetas(json!({}));
    lock(&json!({"handle": h, "line": "check", "partial": true, "strategy": {"QQ": [0.9, 0.1]}, "max_iterations": 100})).unwrap();
    exploit::trust(&json!({"handle": h, "hero": "oop", "trust": 0.5, "max_iterations": 50})).unwrap();
    // (Together only in a file of before 2026-12-26: the command itself is refused beside a read now.)
    pios(&h, "r:0", 0.3, Some("AQ")).iter().for_each(|c| drop(get(&h).unwrap().lock().unwrap().engine.cmd(c).unwrap()));
    get(&h).unwrap().lock().unwrap().engine.look_for_raw_locks().unwrap();
    run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.0, 1000, None, None).unwrap();
    let spot = get(&h).unwrap();
    let spot = spot.lock().unwrap();
    // The match of the regrets, which plays, and the average, which is shown.
    let (rows, sums) = spot
        .engine
        .with_game(|g| {
            let theta_postflop::tree::Node::Action(a) = &g.root else { panic!() };
            let n = g.t.hands[0].len();
            let held = a.frozen().unwrap();
            let share = |row: &[f32]| (0..n).filter(|&h| held[h]).map(|h| row[h].max(0.0) / (row[h].max(0.0) + row[n + h].max(0.0))).collect::<Vec<_>>();
            (share(&a.regrets), share(&a.strat_sum))
        })
        .unwrap();
    drop(spot);
    assert!(!rows.is_empty() && rows.iter().chain(&sums).all(|x| (x - 0.3).abs() < 1e-3), "plays {rows:?}, shows {sums:?}");
    spots().remove(&h);
}

/// Pio's algorithms on a flop with twin suits: a nodelock on one turn card is on that card, and the other stays free, as with Theta's own algorithm. (Until
/// 2026-12-26 a lock on the 4d went to the 4s, whose hands then held a strategy nobody had asked for.)
#[test]
fn a_nodelock_on_one_of_two_twin_cards_is_on_that_card() {
    let mut bad = vec![];
    for (cards, runouts, count) in [(&["4s"][..], false, 1), (&["4d"], false, 1), (&["4s", "4d"], false, 2), (&["4d"], true, 49)] {
        let mut value = vec![];
        for algorithm in ["theta", "auto", "pio_cfr"] {
            let h = solve(&json!({
                "board": "Kh 7h 2c", "pot": 100, "ante": 0, "stack": 60, "oop_range": "KQs,99", "ip_range": "AKs,QJs", "bets": {"turn": {"bet": "60"}},
                "max_iterations": 20, "accuracy": 0, "threads": 2, "algorithm": algorithm, "isomorphic": if algorithm == "theta" { json!(false) } else { Value::Null },
            }))
            .unwrap()
            .json["handle"]
                .as_str()
                .unwrap()
                .to_string();
            for (i, card) in cards.iter().enumerate() {
                let its = if i + 1 == cards.len() { 250 } else { 0 };
                let line = format!("r:0:c:c:{card}");
                lock(&json!({"handle": h, "line": line, "strategy": {"all": [0.0, 1.0]}, "all_runouts": runouts, "max_iterations": its, "accuracy": 0.02})).unwrap();
            }
            let spot = get(&h).unwrap();
            let mut spot = spot.lock().unwrap();
            let held = spot.engine.locked_paths().unwrap();
            let there = cards.iter().all(|c| held.contains(&format!("r:0:c:c:{c}")));
            if held.len() != count || !there {
                bad.push(format!("{algorithm}, {cards:?}, every card {runouts}: {} held, {:?}", held.len(), &held[..held.len().min(3)]));
            }
            let kept = cards.iter().all(|c| wrong(&mut spot, &format!("r:0:c:c:{c}"), &[("99", 0.0)]).is_empty());
            if !kept {
                bad.push(format!("{algorithm}, {cards:?}, every card {runouts}: not held"));
            }
            value.push((algorithm, spot.results.ev[0]));
            drop(spot);
            spots().remove(&h);
        }
        if value.iter().any(|v| (v.1 - value[0].1).abs() > 0.05) {
            bad.push(format!("{cards:?}, every card {runouts}: OOP's EV {value:?}"));
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// Rows of rounded numbers cannot hold some hands beside others that learn: refused, and nothing changed. A whole decision holds.
#[test]
fn combo_lock_node_is_refused_where_rows_are_rounded() {
    for storage in ["16bit", "compact", "compact_avg"] {
        let h = thetas(json!({"storage": storage}));
        let text = say(&h, &pios(&h, "r:0", 0.3, Some("AQ"))[1..]);
        assert!(text.contains("ERROR") && text.contains("cannot hold some hands"), "{storage}: {text}");
        assert!(get(&h).unwrap().lock().unwrap().engine.locked_paths().unwrap().is_empty(), "{storage}");
        spots().remove(&h);
    }
}

/// The predictive variants learn against a lock of Pio's as the others do: what it plays is its row, with no prediction beside it.
#[test]
fn predictive_variants_learn_against_pios_lock() {
    let mut bad = vec![];
    for variant in ["dcfr", "pcfr+", "sapcfr+", "apcfr+", "iro-prm+"] {
        for hands in [None, Some("AQ")] {
            let h = thetas(json!({"cfr_variant": variant}));
            say(&h, &pios(&h, "r:0", 0.3, hands));
            run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.01, 3000, None, None).unwrap();
            let left = get(&h).unwrap().lock().unwrap().results.exploitability;
            if left > 0.03 {
                bad.push(format!("{variant}, {hands:?}: {left} chips left"));
            }
            spots().remove(&h);
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `lock_node` and `go` in one call: the solve of that call learns against the lock already.
#[test]
fn a_lock_and_go_in_one_call() {
    let h = thetas(json!({}));
    let mut commands = pios(&h, "r:0", 0.3, None)[1..].to_vec();
    commands.extend(["go 2000 steps".into(), "wait_for_solver".into()]);
    say(&h, &commands);
    let left = get(&h).unwrap().lock().unwrap().results.exploitability;
    assert!(left < 0.1, "{left} chips left");
    spots().remove(&h);
}

/// Every edit of nodelocks, and of what is attached like them, on a spot with a lock of Pio's commands: refused in the same words, and nothing changed. A new
/// edit goes on this list; one that forgets to ask is refused by the engine's own functions (those that `lock::door` calls ask as well). One thing is
/// allowed: `unlock` of that decision.
#[test]
fn every_edit_is_refused_beside_a_lock_of_pios() {
    type Op = fn(&Value) -> Result<Output, String>;
    let ladder: Op = |a| ladder::call("postflop_ladder", a).unwrap();
    let profile = json!({"name": "m", "version": 1});
    let edits: Vec<(&str, Op, Value)> = vec![
        ("nodelock", lock, json!({"line": "check", "strategy": {"QQ": [0.2, 0.8]}})),
        ("part", lock, json!({"line": "", "partial": true, "strategy": {"KK": [0.2, 0.8]}})),
        ("frequency", lock, json!({"line": "check", "frequency": {"action": "check", "frequency": 0.5}})),
        ("least exploitable", lock, json!({"line": "check", "frequency": {"action": "check", "frequency": 0.5}, "fit": "exploit"})),
        ("earlier play", lock, json!({"line": "check", "strategy": {"all": [0.2, 0.8]}, "earlier": "line"})),
        ("unlock elsewhere", lock, json!({"line": "check", "unlock": true})),
        ("unlock_all", lock, json!({"unlock_all": true})),
        ("undo", lock, json!({"undo": true})),
        ("undo_all", lock, json!({"undo_all": true})),
        ("incentives", incentives, json!({"line": "check", "incentives": [0.0, 1.0]})),
        ("incentives cleared", incentives, json!({"clear": true})),
        ("a player model", as_model::run, json!({"model": profile, "player": "ip"})),
        ("a player model off", as_model::run, json!({"off": true, "player": "ip"})),
        ("a trusted read", exploit::trust, json!({"trust": 0.5, "hero": "oop"})),
        ("a trusted read off", exploit::trust, json!({})),
        ("why, with a private copy", |a| exploit::call("postflop_why", a).unwrap(), json!({"line": "check"})),
        ("a ladder", ladder, json!({"line": "check", "leak": "overfold", "steps": [5]})),
    ];
    for hands in [None, Some("AQ")] {
        let h = thetas(json!({}));
        say(&h, &pios(&h, "r:0", 0.3, hands));
        // (IP hardly checks: postflop_why wants a private copy.)
        say(&h, &pios(&h, "r:0:c", 0.01, None)[..1]);
        let state = || get(&h).unwrap().lock().unwrap().engine.state().unwrap();
        let before = state();
        for (name, op, more) in &edits {
            let mut a = json!({"handle": h});
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let e = op(&a).map(|o| o.text).expect_err(name);
            assert!(e.contains("lock set by a PioSolver command"), "{name}: {e}");
            assert_eq!(state(), before, "{name}: refused, and yet the spot changed");
        }
        {
            let spot = get(&h).unwrap();
            let mut spot = spot.lock().unwrap();
            let rows = vec![vec![0.5; NUM_COMBOS]; 2];
            let mut copy = Spot::new(Engine::new(), spot.kept.clone(), spot.board.clone(), spot.pot, spot.stack).unwrap();
            let refused = [
                lock::door::nodelock_unasked(&mut spot, "r:0:c", &rows, None).err().map(String::from), lock::door::take_off(&mut spot, "r:0").err().map(String::from),
                lock::door::bonus(&mut spot, "r:0", None).err().map(String::from), lock::door::copy_to(&mut copy, &spot).err().map(String::from), spot.engine.set_trust(None).err(),
            ];
            assert!(refused.iter().all(|e| e.as_ref().is_some_and(|e| e.contains("PioSolver command"))), "{refused:?}");
            assert!(spot.kept.nodelocks.is_empty(), "refused, and yet on the list");
        }
        // Read, and explained, it can be.
        exploit::call("postflop_why", &json!({"handle": h, "line": "check", "aside": false})).unwrap().unwrap();
        lock(&json!({"handle": h, "line": "", "unlock": true, "max_iterations": 2000, "accuracy": 0.05})).unwrap();
        assert!(get(&h).unwrap().lock().unwrap().engine.locked_paths().unwrap().is_empty());
        assert!(get(&h).unwrap().lock().unwrap().results.exploitability < 0.06);
        // The other way round: no lock of Pio's beside a nodelock.
        lock(&json!({"handle": h, "line": "", "partial": true, "strategy": {"KK": [0.2, 0.8]}, "max_iterations": 100})).unwrap();
        let before = state();
        let shown = first(&h, "r:0", "KK");
        let strategy = pios(&h, "r:0", 0.9, None).remove(0);
        for command in ["lock_node r:0:c", "lock_line r:0:c", "lock_up_to river", "combo_lock_node r:0:c 1", &strategy, "set_equal_strats", "set_mes OOP", "go 300 steps", "go_cfr 300", "solve_partial r:0", "load_script lines.txt", "load_script_silent lines.txt"] {
            let (name, text) = (&command[..command.len().min(30)], say(&h, &[command.into()]));
            assert!(text.contains("ERROR") && text.contains("Theta's nodelocks"), "{name}: {text}");
            assert_eq!((state(), first(&h, "r:0", "KK")), (before, shown.clone()), "{name}");
        }
        for command in ["unlock_node r:0", "unlock_all"] {
            let text = say(&h, &[command.into()]);
            assert!(text.contains("ok!") && text.contains("Theta's nodelocks stay"), "{command}: {text}");
            assert_eq!(state(), before, "{command}");
        }
        spots().remove(&h);
    }
}

/// A `.theta` of before 2026-12-26 with a lock of Pio's beside another last iterate: opened, it is learned against as shown.
#[test]
fn an_older_file_with_pios_lock_is_learned_against_as_shown() {
    let d = theta_runtime::tempdir::TempDir::new("older-lock");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    let h = thetas(json!({}));
    let spot = get(&h).unwrap();
    let mut spot = spot.lock().unwrap();
    // (Pio's command alone, as the program did then.)
    spot.engine.cmd("lock_node r:0").unwrap();
    save_spot(&mut spot, &file, false).unwrap();
    drop(spot);
    let mut open = load_native(&file, None).unwrap();
    run_solver(&mut open, 0.01, 3000, None, None).unwrap();
    assert!(open.results.exploitability < 0.03, "{} chips left", open.results.exploitability);
    spots().remove(&h);
}

/// A small file (the strategies alone) and a file opened to study show every nodelock as it is held, whoever set it.
#[test]
fn small_files_and_files_to_study_show_the_nodelocks() {
    let d = theta_runtime::tempdir::TempDir::new("studied-locks");
    let (full, small) = (d.join("full.theta").to_string_lossy().into_owned(), d.join("small.theta").to_string_lossy().into_owned());
    let mut bad = vec![];
    // (theta: by Pio's commands. The others: by postflop_lock, which gives them.)
    for algorithm in ALGORITHMS {
        for hands in [None, Some("AQ")] {
            let h = solve(&spot_of(algorithm, "Kc Qd 7h 4s 2c")).unwrap().json["handle"].as_str().unwrap().to_string();
            if algorithm == "theta" {
                say(&h, &pios(&h, "r:0", 0.3, hands));
                run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.0, 100, None, None).unwrap();
            } else {
                let strategy = json!({hands.unwrap_or("all"): [0.3, 0.7]});
                lock(&json!({"handle": h, "line": "", "strategy": strategy, "partial": hands.is_some(), "max_iterations": 100, "accuracy": 0})).unwrap();
            }
            {
                let spot = get(&h).unwrap();
                let mut spot = spot.lock().unwrap();
                save_spot(&mut spot, &full, false).unwrap();
                save_spot(&mut spot, &small, true).unwrap();
            }
            let own = || opening::own(json!({"device": "cpu"}));
            for (how, mut open) in [("full", opening::open(&full, own(), opening::Take::All).unwrap()), ("small", opening::open(&small, own(), opening::Take::All).unwrap()), ("to study", opening::open(&full, own(), opening::Take::Strategies).unwrap())] {
                let off: Vec<_> = played(&mut open, "r:0", "AQ").into_iter().filter(|x| (x.1 - 0.3).abs() > 0.005).collect();
                if !off.is_empty() || open.engine.locked_paths().unwrap() != ["r:0"] {
                    bad.push(format!("{algorithm}, {hands:?}, {how}: {off:?}, held {:?}", open.engine.locked_paths().unwrap()));
                }
            }
            spots().remove(&h);
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// `postflop_load` with `resolve` on a flop with twin suits: a nodelock on the 4d comes back on the 4d, from both kinds of file, and the 4s stays free.
#[test]
fn a_file_solved_again_keeps_the_nodelock_on_its_card() {
    let d = theta_runtime::tempdir::TempDir::new("twin-again");
    let mut bad = vec![];
    for algorithm in ["theta", "auto", "v4_large", "pio_cfr", "original_pio"] {
        for part in [false, true] {
            let h = solve(&json!({
                "board": "Kh 7h 2c", "pot": 100, "ante": 0, "stack": 60, "oop_range": "KQs,99", "ip_range": "AKs,QJs", "bets": {"turn": {"bet": "60"}},
                "max_iterations": 40, "accuracy": 0, "threads": 2, "algorithm": algorithm,
            }))
            .unwrap()
            .json["handle"]
                .as_str()
                .unwrap()
                .to_string();
            let at = "r:0:c:c:4d";
            lock(&json!({"handle": h, "line": at, "strategy": {if part { "99" } else { "all" }: [0.2, 0.8]}, "partial": part, "max_iterations": 0})).unwrap();
            for ending in ["theta", "cfr"] {
                let what = format!("{algorithm}, part {part}, .{ending}");
                let file = d.join(format!("flop.{ending}")).to_string_lossy().into_owned();
                save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false).unwrap();
                let again = cfr_parked::load(&json!({"file": file, "resolve": true})).unwrap().json["handle"].as_str().unwrap().to_string();
                {
                    let spot = get(&again).unwrap();
                    let mut spot = spot.lock().unwrap();
                    let held = spot.engine.locked_paths().unwrap();
                    if held != [at] {
                        bad.push(format!("{what}: held {held:?}"));
                    }
                    bad.extend(wrong(&mut spot, at, &[("99", 0.2)]).into_iter().map(|w| format!("{what}: {w}")));
                    // (The free twin finds its own play.)
                    if wrong(&mut spot, "r:0:c:c:4s", &[("99", 0.2)]).is_empty() {
                        bad.push(format!("{what}: the 4s is held too"));
                    }
                }
                spots().remove(&again);
            }
            spots().remove(&h);
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// Solved again, a lock of Pio's commands is Theta's nodelock, said and listed, also beside one of Theta's (a file of before 2026-12-26 may hold both):
/// neither is lost, the solve gets accurate around them, and they can be edited.
#[test]
fn a_file_solved_again_has_one_kind_of_lock() {
    let d = theta_runtime::tempdir::TempDir::new("raw-again");
    for hands in [None, Some("AQ")] {
        for both in [false, true] {
            let what = format!("{hands:?}, beside Theta's {both}");
            let h = thetas(json!({}));
            if both {
                lock(&json!({"handle": h, "line": "check", "partial": true, "strategy": {"QQ": [0.6, 0.4]}, "max_iterations": 0})).unwrap();
            }
            // (The commands alone, which upi refuses beside a nodelock now.)
            for c in pios(&h, "r:0", 0.3, hands) {
                get(&h).unwrap().lock().unwrap().engine.cmd(&c).unwrap();
            }
            run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.0, 1500, None, None).unwrap();
            get(&h).unwrap().lock().unwrap().aimed(0.05, 1500, None, true);
            for ending in ["theta", "cfr"] {
                let file = d.join(format!("river.{ending}")).to_string_lossy().into_owned();
                save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false).unwrap();
                let out = cfr_parked::load(&json!({"file": file, "resolve": true})).unwrap().json;
                let again = out["handle"].as_str().unwrap().to_string();
                {
                    let spot = get(&again).unwrap();
                    let spot = spot.lock().unwrap();
                    let want: &[&str] = if both { &["r:0", "r:0:c"] } else { &["r:0"] };
                    let mut listed = spot.kept.nodelocks.locked();
                    listed.sort();
                    assert_eq!((spot.engine.locked_paths().unwrap(), listed), (want.iter().map(|p| p.to_string()).collect(), want.iter().map(|p| p.to_string()).collect::<Vec<_>>()), "{what}, .{ending}");
                    assert!(want.iter().all(|p| spot.engine.lock_at(p).unwrap().is_some() && !spot.engine.has_pios_lock(p).unwrap()), "{what}, .{ending}");
                    assert!(spot.results.exploitability < 0.2, "{what}, .{ending}: {} chips left", spot.results.exploitability);
                }
                assert!(first(&again, "r:0", "AQ").iter().all(|x| (x.1 - 0.3).abs() < 1e-3), "{what}, .{ending}: {:?}", first(&again, "r:0", "AQ"));
                assert!(!both || first(&again, "r:0:c", "QQ").iter().all(|x| (x.1 - 0.6).abs() < 1e-3), "{what}, .{ending}: {:?}, saved {:?}", first(&again, "r:0:c", "QQ"), first(&h, "r:0:c", "QQ"));
                assert!(ending == "cfr" || out["file_info"]["notes"].to_string().contains("nodelocked by Theta now: r:0"), "{what}: {}", out["file_info"]);
                lock(&json!({"handle": again, "unlock_all": true, "max_iterations": 0})).unwrap();
                assert!(get(&again).unwrap().lock().unwrap().engine.locked_paths().unwrap().is_empty(), "{what}, .{ending}");
                spots().remove(&again);
            }
            spots().remove(&h);
        }
    }
}

/// A lock of Pio's in a file whose storage takes no nodelock: `resolve` keeps the file's storage, so it names `plain`, which works.
#[test]
fn a_file_solved_again_names_plain_where_its_storage_takes_no_nodelock() {
    let d = theta_runtime::tempdir::TempDir::new("raw-again-packed");
    let file = d.join("river.theta").to_string_lossy().into_owned();
    for storage in ["16bit", "compact", "compact_avg"] {
        let h = thetas(json!({"storage": storage}));
        assert!(!say(&h, &pios(&h, "r:0", 0.3, None)[1..]).contains("ERROR"), "{storage}");
        save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false).unwrap();
        let e = cfr_parked::load(&json!({"file": file, "resolve": true})).err().unwrap_or_else(|| panic!("{storage}: solved again"));
        assert!(e.contains("r:0 is locked by a PioSolver command") && e.contains("plain: true") && !e.contains("f32"), "{storage}: {e}");
        assert_eq!(theta_runtime::fault::of(&e).unwrap().code, theta_runtime::fault::Code::StorageLock, "{e}");
        let plain = opening::load(&json!({"file": file, "resolve": true, "plain": true})).unwrap().json["handle"].as_str().unwrap().to_string();
        assert!(get(&plain).unwrap().lock().unwrap().engine.locked_paths().unwrap().is_empty(), "{storage}");
        for h in [h, plain] {
            spots().remove(&h);
        }
    }
}

/// A nodelock on a tree not solved yet is shown and held after a first `upi` command, which makes the rows of Pio's walks.
#[test]
fn a_first_upi_command_leaves_a_nodelock_as_it_is() {
    for part in [false, true] {
        let mut a = spot_of("theta", "Kc Qd 7h 4s 2c");
        a["max_iterations"] = json!(0);
        let h = solve(&a).unwrap().json["handle"].as_str().unwrap().to_string();
        lock(&json!({"handle": h, "line": "", "strategy": {if part { "AQ" } else { "all" }: [0.2, 0.8]}, "partial": part, "max_iterations": 0})).unwrap();
        let mut seen = vec![("set", first(&h, "r:0", "AQ"))];
        say(&h, &["show_strategy r:0".into()]);
        seen.push(("after a command", first(&h, "r:0", "AQ")));
        run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.05, 2000, None, None).unwrap();
        seen.push(("solved", first(&h, "r:0", "AQ")));
        let wrong: Vec<_> = seen.iter().filter(|(_, r)| r.iter().any(|x| (x.1 - 0.2).abs() > 1e-3)).collect();
        assert!(wrong.is_empty(), "part {part}: {wrong:?}");
        let left = get(&h).unwrap().lock().unwrap().results.exploitability;
        assert!((-0.001..0.06).contains(&left), "part {part}: {left} chips left");
        spots().remove(&h);
    }
}

/// A nodelock set before the first iteration (`max_iterations` 0, or the lock of a file solved again) is what the other player learns against, in every
/// algorithm and storage. (`v4_large` made its rows at the first iteration, at an equal share of every action: 6.9 % of the pot was left however long
/// it solved, until `v4_play_held_rows`.)
#[test]
fn a_nodelock_before_the_first_iteration_is_learned_against() {
    let mut bad = vec![];
    let storages = ["f32", "low_memory", "compact_avg", "compact"];
    let kinds = ALGORITHMS.iter().map(|a| (*a, "")).chain(storages.iter().map(|s| ("theta", *s)));
    for (algorithm, storage) in kinds {
        for (board, line) in [("As 7d 2c 9h 4s", "check"), ("As 7d 2c 9h", "check"), ("As 7d 2c 9h", "check, check, 4s, check")] {
            for part in [false, true] {
                let what = format!("{algorithm} {storage}, {board} at \"{line}\", part {part}");
                let mut a = json!({
                    "board": board, "pot": 100, "ante": 0, "stack": 100, "oop_range": "AcAd,KcQc,JcTc", "ip_range": "AhKs,QsQd,8h8d", "cap": 1,
                    "bets": {"turn": {"bet": "100", "raise": []}, "river": {"bet": "100", "raise": []}},
                    "max_iterations": 0, "accuracy": 0, "threads": 1, "algorithm": algorithm,
                });
                match storage {
                    "" => {}
                    "low_memory" => a["low_memory"] = json!(true),
                    s => a["storage"] = json!(s),
                }
                let h = solve(&a).unwrap().json["handle"].as_str().unwrap().to_string();
                let strategy = if part { json!({"QsQd": [0, 1], "8h8d": [0.2, 0.8]}) } else { json!({"all": [0, 1]}) };
                let l = match lock(&json!({"handle": h, "line": line, "strategy": strategy, "partial": part, "max_iterations": 3000, "accuracy": 0.05})) {
                    // (8-bit rows take no nodelock.)
                    Err(e) if storage.starts_with("compact") && e.contains("8-bit") => {
                        spots().remove(&h);
                        continue;
                    }
                    l => l.unwrap_or_else(|e| panic!("{what}: {e}")).json,
                };
                let left = l["after"]["exploitability_pct"].as_f64().unwrap();
                // (A last iterate goes up and down there, also without a nodelock: 2.35 % was seen in low memory and 4.32 % in compact on the
                // river, 1.32 % on the turn. The fault this test is for leaves 6.9 %.)
                let most = match storage {
                    "low_memory" => 3.0,
                    "compact" => 5.0,
                    _ => 0.1,
                };
                if left > most {
                    bad.push(format!("{what}: {left} % left"));
                }
                bad.extend(wrong(&mut get(&h).unwrap().lock().unwrap(), l["path"].as_str().unwrap(), &[("QsQd", 0.0)]).into_iter().map(|w| format!("{what}: {w}")));
                spots().remove(&h);
            }
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}

/// No hand of the player gets to this decision (a raise after a bet that is never made): there is no range whose share could be set. Every fit
/// says so.
#[test]
fn no_frequency_is_fitted_where_no_hand_gets_to() {
    let lock = |args: Value| super::lock::lock(&args);
    super::solve(&json!({"handle": "no_hands", "board": "Kh7d2c9s4h", "pot": 10, "stack": 30, "oop_range": "AA,QQ,76s", "ip_range": "KK,JJ,T9s",
        "bets": {"river": {"bet": "50", "raise": "60"}}, "max_iterations": 50, "accuracy": 0.0})).unwrap();
    lock(json!({"handle": "no_hands", "line": "", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 0})).unwrap();
    for fit in ["ev", "scale", "exploit"] {
        let why = lock(json!({"handle": "no_hands", "line": "bet 50, raise 60", "frequency": {"action": "call", "frequency": 0.3}, "fit": fit, "max_iterations": 60}))
            .err().unwrap_or_else(|| panic!("{fit}: a share of no hands was set"));
        assert!(why.contains("no hand of the player to act gets to r:0:b5:b17"), "{fit}: {why}");
    }
    // The hands themselves can be nodelocked there: they play so when the line is taken.
    lock(json!({"handle": "no_hands", "line": "bet 50, raise 60", "strategy": {"AA": [0.0, 1.0, 0.0]}, "partial": true, "max_iterations": 0})).unwrap();
}

/// A runout on which the player has no hand left is left out of `all_runouts`, and the others are nodelocked. (Every hand of OOP's here
/// holds the Ah.)
#[test]
fn a_runout_without_hands_is_left_out_of_all_runouts() {
    for fit in ["ev", "scale"] {
        super::solve(&json!({"handle": "holds_ah", "board": "Kh7d2c9s", "pot": 10, "stack": 30, "oop_range": "AsAh,AhQh", "ip_range": "KK,JJ,T9s",
            "bets": {"turn": {"bet": "50", "raise": []}, "river": {"bet": "50", "raise": []}}, "max_iterations": 50, "accuracy": 0.0})).unwrap();
        let ask = |line: &str| json!({"handle": "holds_ah", "line": line, "frequency": {"action": "bet 50", "frequency": 0.4}, "fit": fit, "all_runouts": true, "max_iterations": 0});
        let out = super::lock::lock(&ask("check, check, 3s")).unwrap_or_else(|e| panic!("{fit}: {e}"));
        assert_eq!((out.json["paths"].as_array().unwrap().len(), &out.json["runouts_without_hands"]), (47, &json!(["r:0:c:c:Ah"])), "{fit}");
        assert!(out.text.contains("1 more runout(s) have no hand"), "{}", out.text);
        assert_eq!(out.json["locked"].as_array().unwrap().len(), 47);
        spots().remove("holds_ah");
    }
}

/// In low memory the last iterate is the strategy, and for a round it can leave a decision without a hand (here the raise that answers a bet of 125 %,
/// three or four rounds of it): the fit goes on, as ever.
#[test]
fn a_fit_goes_on_over_a_round_without_hands() {
    let wide = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32";
    for share in [0.3, 0.5] {
        super::solve(&json!({"handle": "one_round", "board": "Kh7d2c9s4h", "pot": 10, "stack": 40, "low_memory": true, "oop_range": wide, "ip_range": wide,
            "bets": {"river": {"bet": "33,75,125", "raise": "60"}}, "max_iterations": 50, "accuracy": 0.0})).unwrap();
        let out = super::lock::lock(&json!({"handle": "one_round", "line": "bet 125, raise 60", "frequency": {"action": "call", "frequency": share}, "fit": "exploit"}));
        let out = out.unwrap_or_else(|e| panic!("{share}: {e}"));
        assert_eq!(out.json["locked"], json!(["r:0:b12.50:b33.50"]), "{share}: {}", out.text);
        spots().remove("one_round");
    }
}

/// The last round of the fit can be the one without a hand: the decision is nodelocked as the last round with hands played it, and the answer
/// says how near that came.
#[test]
fn a_fit_whose_last_round_has_no_hands_locks_the_round_before() {
    let wide = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32";
    for (line, path, share, max) in [("bet 125, raise 60", "r:0:b12.50:b33.50", 0.6, Some(60)), ("check, bet 125, raise 60", "r:0:c:b12.50:b33.50", 0.9, None)] {
        super::solve(&json!({"handle": "last_round", "board": "Kh7d2c9s4h", "pot": 10, "stack": 40, "low_memory": true, "oop_range": wide, "ip_range": wide,
            "bets": {"river": {"bet": "33,75,125", "raise": "60"}}, "max_iterations": 50, "accuracy": 0.0})).unwrap();
        let out = super::lock::lock(&json!({"handle": "last_round", "line": line, "frequency": {"action": "call", "frequency": share}, "fit": "exploit", "max_iterations": max}));
        let out = out.unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(out.json["locked"], json!([path]), "{line}: {}", out.text);
        assert!(out.json["fit"]["reached"].as_f64().unwrap() > 0.0, "{line}: {}", out.json["fit"]);
        assert!(out.json["fit"]["met"] == true || out.text.contains("give it more max_iterations"), "{line}: {}", out.text);
        eprintln!("{line}: {}", out.json["fit"]);
        spots().remove("last_round");
    }
}

/// A call that is refused leaves the spot as it was: its iterations, values and nodelocks.
#[test]
fn a_refused_lock_leaves_the_spot_as_it_was() {
    for low_memory in [false, true] {
        super::solve(&json!({"handle": "refused", "board": "Kh7d2c9s4h", "pot": 10, "stack": 30, "low_memory": low_memory, "oop_range": "AA,QQ,76s", "ip_range": "KK,JJ,T9s",
            "bets": {"river": {"bet": "50", "raise": "60"}}, "max_iterations": 50, "accuracy": 0.0})).unwrap();
        super::lock::lock(&json!({"handle": "refused", "line": "", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 20})).unwrap();
        let state = || {
            let spot = get("refused").unwrap();
            let spot = spot.lock().unwrap();
            (spot.engine.iteration().unwrap(), spot.kept.iterations, spot.results.ev.map(f64::to_bits), spot.kept.nodelocks.locked())
        };
        let state = || (state(), super::lock::locks(&json!({"handle": "refused"})).unwrap().json);
        let before = state();
        for refused in [
            json!({"line": "bet 50, raise 60", "frequency": {"action": "call", "frequency": 0.3}}),
            json!({"line": "check", "frequency": {"action": "check", "frequency": 1.3}}),
            json!({"line": "check", "frequency": {"action": "fold", "frequency": 0.3}}),
            json!({"line": "check", "frequency": {"action": "check", "frequency": 0.3}, "all_runouts": true}),
        ] {
            let mut ask = json!({"handle": "refused", "fit": "exploit", "max_iterations": 60});
            ask.as_object_mut().unwrap().extend(refused.as_object().unwrap().clone());
            assert!(super::lock::lock(&ask).is_err(), "{refused}: not refused");
            assert_eq!(state(), before, "{refused}");
        }
        spots().remove("refused");
    }
}

/// A card of a typed path in small letters names the same node as "Ah". (The nodelock went in under "ah", and saving the spot broke off: after that
/// every call on it failed.)
#[test]
fn a_card_in_small_letters_is_the_same_node() {
    super::solve(&json!({"handle": "small_letters", "board": "Kh7d2c9s", "pot": 10, "stack": 30, "oop_range": "AA,QQ,76s", "ip_range": "KK,JJ,T9s",
        "bets": {"turn": {"bet": "50", "raise": []}, "river": {"bet": "50", "raise": []}}, "max_iterations": 20, "accuracy": 0.0})).unwrap();
    let out = super::lock::lock(&json!({"handle": "small_letters", "line": "r:0:c:c:ah", "strategy": {"QQ": [1.0, 0.0]}, "partial": true, "max_iterations": 0})).unwrap();
    assert_eq!((&out.json["path"], &out.json["locked"]), (&json!("r:0:c:c:Ah"), &json!(["r:0:c:c:Ah"])));
    let dir = theta_runtime::tempdir::TempDir::new("small_letters");
    super::saving::save(&json!({"handle": "small_letters", "save": dir.file("x.theta"), "ante": 0})).unwrap();
    spots().remove("small_letters");
}

/// A spot on which a call broke off inside Theta says so, in every later call; a new solve under its name goes.
#[test]
fn a_spot_left_half_changed_says_so() {
    let ask = json!({"handle": "broken", "board": "Kh7d2c9s4h", "pot": 10, "stack": 30, "oop_range": "AA,QQ", "ip_range": "KK,JJ", "max_iterations": 10, "accuracy": 0.0});
    super::solve(&ask).unwrap();
    let spot = get("broken").unwrap();
    let broke = std::thread::spawn(move || {
        let _spot = spot.lock().unwrap();
        panic!("for the test");
    });
    assert!(broke.join().is_err());
    for _ in 0..2 {
        let why = super::node(&json!({"handle": "broken", "line": ""})).err().unwrap();
        assert!(why.contains("broke off with an error inside Theta"), "{why}");
    }
    super::solve(&ask).unwrap();
    super::node(&json!({"handle": "broken", "line": ""})).unwrap();
    spots().remove("broken");
}
