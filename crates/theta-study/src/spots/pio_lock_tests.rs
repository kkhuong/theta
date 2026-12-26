//! Nodelocks on spots solved with Pio's algorithms: held while the spot solves, whatever part of the range they name. Asked of the solved
//! strategy, never of the lock as stored. (Until 2026-12-26 `pio_cfr` and `original_pio` took a nodelock on part of a range, listed it and let
//! its hands learn: QQ nodelocked to check 10 % checked 90 %.)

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
        "board": board, "pot": 100, "stack": 100, "oop_range": "KK,65s,AQ,T9s", "ip_range": "QQ,AJs,KJs,A5s",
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
                for ending in ["theta"] {
                    let what = format!("{algorithm}, {board}, {kind}, .{ending}");
                    let file = d.join(format!("spot.{ending}")).to_string_lossy().into_owned();
                    save_spot(&mut get(&h).unwrap().lock().unwrap(), &file, false).unwrap();
                    let mut open = load_spot(&file, false, None).unwrap();
                    bad.extend(wrong(&mut open, "r:0", held).into_iter().map(|w| format!("{what}: {w}")));
                    if open.locked != ["r:0"] || open.engine.locked_paths().unwrap() != ["r:0"] {
                        bad.push(format!("{what}: listed {:?}, in the tree {:?}", open.locked, open.engine.locked_paths().unwrap()));
                    }
                    run_solver(&mut open, 0.0, 60, None, None).unwrap();
                    bad.extend(wrong(&mut open, "r:0", held).into_iter().map(|w| format!("{what}, solved on: {w}")));
                }
                spots().remove(&h);
            }
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}
