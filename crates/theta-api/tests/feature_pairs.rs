//! Features that came from different branches, turned on together (the merge of 2026-12-24; the 2-way GPU kernels' matrix is
//! theta-postflop's `gpu_feature_pairs_tests`):
//! - flop reports under FGS with the real seats and the automatic depth, against a player model, on ranges with dead-card
//!   rivers, on the CPU, the GPU and both (a GPU build with a GPU; else the CPU part);
//! - 3-way tournament solves (payoffs net of a baseline, suit twins tied) with nodelocks and with the automatic FGS depth.
//!
//! Antes: none on the spots themselves (the pot is dead money); the FGS hands to come post 1 / 0.5 and no ante.

mod ev_bound;
mod iso_true;
use iso_true::*;
use serde_json::{json, Value};

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args)
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .json
}

/// Pot 44, BB (30 behind, out of position) against BTN (44), five-handed: the automatic depth is 2.
fn fgs_spot(depth: Option<u32>) -> Value {
    let mut s = json!({"pot": 44, "stack": 30, "oop_range": "QQ+,AKs,AKo,A5s", "ip_range": "QQ+,AKs,AKo",
        "bets": {"flop": {"bet": "66", "raise": "a"}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}},
        "cap": 2, "accuracy": 0.2, "max_iterations": 1500, "settle": false, "threads": 4,
        "equity": {"model": "fgs", "payouts": [50, 30, 20]},
        "table": {"table_stacks": [60, 25, 44, 18, 30], "seats": [4, 2]}, "ante": 0, "big_blind": 1, "small_blind": 0.5});
    if let Some(d) = depth {
        s["equity"]["depth"] = json!(d);
    }
    s
}

fn fgs_report(depth: Option<u32>, device: &str, model: bool) -> Value {
    report_of(fgs_spot(depth), device, model)
}

fn report_of(spot: Value, device: &str, model: bool) -> Value {
    let mut a = json!({"spot": spot, "flops": ["Ks7s2s", "9d6d3c", "QsQd6h"], "refresh": true, "lead_raise": "", "device": device});
    if model {
        a["villain_model"] = json!({"player": "ip", "model": {"name": "bettor", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}}});
    }
    call("postflop_report", &a)
}

fn evs(report: &Value) -> Vec<[f64; 2]> {
    report["flops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| ["oop", "ip"].map(|p| f(&r[p]["ev"])))
        .collect()
}

/// A report solves every flop, and the solve against the model, with the seats it was given and the depth the table's size
/// asks for: the same numbers as with that depth named, others at another depth.
#[test]
fn reports_under_fgs_take_the_seats_and_the_automatic_depth() {
    for model in [false, true] {
        let auto = evs(&fgs_report(None, "cpu", model));
        assert_eq!(
            auto,
            evs(&fgs_report(Some(2), "cpu", model)),
            "model {model}"
        );
        assert_ne!(
            auto,
            evs(&fgs_report(Some(0), "cpu", model)),
            "model {model}: the depth makes no difference"
        );
    }
}

/// The same reports on the GPU and shared with it. Compared after the same number of iterations: the devices do the same work, and what is left between
/// them is the rounding of f32, 0.2 % of the pot's worth at most. (Until 2026-12-28 each stopped by the accuracy and the EVs were held to what the
/// exploitabilities allow. Under prizes they allow nothing: `ev_bound`.) Each device's own stop by the accuracy is checked by itself.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
#[test]
fn reports_under_fgs_agree_on_every_device() {
    let ready = theta_study::spots::gpu_ready();
    assert!(
        ready || std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"),
        "THETA_GPU_TEST=1 and no GPU"
    );
    if !ready {
        eprintln!("no GPU: skipped");
        return;
    }
    let mut spot = fgs_spot(None);
    (spot["accuracy"], spot["max_iterations"]) = (json!(0), json!(60));
    let mut one = spot.clone();
    (one["board"], one["max_iterations"]) = (json!("Ks7s2s"), json!(0));
    let worth = f(&call("postflop_solve", &one)["pot_value"]) / 100.0;
    let on_gpu = |r: &Value| r["flops"].as_array().unwrap().iter().filter(|r| r["device"] == "gpu").count();
    for model in [false, true] {
        let cpu = report_of(spot.clone(), "cpu", model);
        for device in ["gpu", "both"] {
            let other = report_of(spot.clone(), device, model);
            assert!(on_gpu(&other) >= 1, "{device}: {}", other["run_device"]);
            for (x, y) in cpu["flops"].as_array().unwrap().iter().zip(other["flops"].as_array().unwrap()) {
                assert_eq!(x["flop"], y["flop"]);
                let ran = |r: &Value| (r["iterations"].clone(), r["villain_model"]["solved_again"]["iterations"].clone());
                assert_eq!(ran(x), ran(y), "{}: the same iterations", x["flop"]);
                for p in ["oop", "ip"] {
                    let gap = (f(&x[p]["ev"]) - f(&y[p]["ev"])).abs() / worth;
                    println!("model {model} {} {p} on {}, {:?} iterations: gap {gap:.4} %", x["flop"], y["device"], ran(x));
                    assert!(gap <= 0.2, "model {model} {} {p}: {x} and {y}", x["flop"]);
                }
            }
        }
        let stopped = fgs_report(None, "gpu", model);
        assert!(on_gpu(&stopped) >= 1, "{}", stopped["run_device"]);
        for r in stopped["flops"].as_array().unwrap() {
            let again = &r["villain_model"]["solved_again"];
            for solve in [r, again].into_iter().filter(|s| s.is_object()) {
                assert!(ev_bound::worse(solve) <= 0.2, "model {model} {}: each player within the accuracy: {r}", r["flop"]);
            }
        }
    }
}

/// How far a solve's EVs move from one stop to another, on the CPU alone, for the tests that compare solves which stopped at different iterations: for
/// chips within the worse players' gains; under FGS not (printed), so nothing may be held to that there.
#[test]
fn two_stops_of_one_solve() {
    let model = json!({"name": "bettor", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}});
    for chips in [true, false] {
        let mut spot = fgs_spot(None);
        (spot["board"], spot["device"], spot["storage"]) = (json!("QsQd6h"), json!("cpu"), json!("f32"));
        if chips {
            spot.as_object_mut().unwrap().retain(|k, _| !["equity", "table"].contains(&k.as_str()));
        }
        let at = |iterations: u32| {
            let solved = call("postflop_solve", &spot);
            let worth = f(&solved["pot_value"]) / 100.0;
            let r = call("postflop_play_as_model", &json!({"handle": solved["handle"], "model": model, "player": "ip", "accuracy": 0, "max_iterations": iterations}));
            assert_eq!(r["run"]["iterations"], iterations);
            call("postflop_close", &json!({"handle": solved["handle"]}));
            (["oop", "ip"].map(|p| f(&r["results"]["game_value"][p]) / worth), ev_bound::worse(&r["results"]))
        };
        let stops = [20, 50, 62, 400].map(|n| (n, at(n)));
        for (i, (n, (x, wx))) in stops.iter().enumerate() {
            for (m, (y, wy)) in &stops[i + 1..] {
                for p in 0..2 {
                    let gap = (x[p] - y[p]).abs();
                    println!("{}, {n} and {m} iterations, player {p}: gap {gap:.4} %, worse players {:.4} %", if chips { "chips" } else { "FGS" }, wx + wy);
                    assert!(!chips || gap <= wx + wy + 1e-3, "player {p}: {gap} and {wx} + {wy}");
                }
            }
        }
    }
}

/// `fgs()` without a depth: six players, so 2.
fn fgs_auto() -> Value {
    json!({"model": "fgs", "payouts": [40, 25, 15, 10, 6, 4]})
}

/// A 3-way turn with two suits alike: a nodelock (the first player always checks) turns the suit reduction off, so the
/// locked solve runs on the full tree, and must give what the reduced tree gives without that player's bets, under every
/// tournament model. The payoffs are net of the baseline in both; what is reported has it back.
#[test]
fn a_three_way_nodelock_equals_a_menu_without_the_bet_under_every_payoff() {
    for (name, model) in [
        ("chip EV", json!({"model": "chip_ev"})),
        ("ICM", icm()),
        ("satellite", satellite()),
        ("bounties", bounty()),
        ("MTT ICM", mtt()),
        ("FGS", fgs_auto()),
    ] {
        let solve = |locked: bool| {
            let mut a = small_spot("Ks8s4d7d", [20, 30, 25], model.clone());
            let none = json!({"bet": [], "raise": [], "allin": false});
            a["bets"] = json!({"turn": {"bet": [50], "raise": [], "allin": true}, "river": none});
            if locked {
                a["locks"] = json!([{"line": "", "player": "SB", "strategy": {"x": a["players"][0]["range"]}}]);
            } else {
                a["players"][0]["bets"] = json!({"turn": none, "river": none});
            }
            let w = worth(&a);
            a["iterations"] = json!(150);
            a["check_every"] = json!(150);
            (call("postflop_solve_multiway", &a), w)
        };
        let ((locked, w), (menu, _)) = (solve(true), solve(false));
        for p in 0..3 {
            let of = |v: &Value| f(&v["players"][p]["ev"]);
            let gap = (of(&locked) - of(&menu)).abs() / w;
            println!(
                "{name}, player {p}: locked {} without the bet {}, {gap:.1e} of the pot's worth",
                of(&locked),
                of(&menu)
            );
            assert!(
                gap < 1e-3,
                "{name}, player {p}: locked {} without the bet {}",
                of(&locked),
                of(&menu)
            );
        }
    }
}

/// The automatic FGS depth in a 3-way solve with suits reduced: the named depth's game, and what it reports is true on
/// the full tree.
#[test]
fn a_three_way_solve_at_the_automatic_depth_reports_its_true_gain() {
    let args = |model: Value| small_spot("Ks8s4d7d", [20, 30, 25], model);
    let solved = |a: &Value| {
        let mut g = game(a, true, false, false);
        assert!(g.is_reduced());
        (0..60).for_each(|_| g.iterate());
        g
    };
    let mut named = fgs();
    named["depth"] = json!(2);
    let a = args(fgs_auto());
    let (auto, two, one) = (solved(&a), solved(&args(named)), solved(&args(fgs())));
    assert_eq!(auto.ev(), two.ev());
    assert_ne!(auto.ev(), one.ev(), "the depth makes no difference");
    let w = worth(&a);
    let (said, truly) = (100.0 * worst(&auto) / w, 100.0 * truth(&a, &auto).0 / w);
    println!("reported {said:.4} %, true {truly:.4} % of the pot's worth");
    assert!(
        (said - truly).abs() < 2e-3 && truly < 1.5,
        "reported {said:.4} %, true {truly:.4} %"
    );
}
