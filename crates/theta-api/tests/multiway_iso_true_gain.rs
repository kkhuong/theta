//! 3-way answers solved with suits reduced (the default) hold on the real, full tree: the true gain, suit twins, the EVs
//! reported, for chip EV and every tournament model, f32 and 16-bit storage. Until 2026-12-24 tournament solves from the
//! flop or turn ended 5 to 14 % of the pot's worth from equilibrium and reported about 1 %
//! (results/3way_icm_baseline_2026-12-24: whole equities in f32 set suit twins apart, and nothing kept them together).
//! No ante in any spot: the dead money is the pot.

mod iso_true;
use iso_true::*;
use serde_json::{json, Value};
use theta_api::postflop::multiway::{parse, report, solve};
use theta_postflop::multiway::payoff::code_of;
use theta_postflop::multiway::save::Index;
use theta_postflop::multiway::tree::EndKey;

/// `iters` iterations of the reduced tree: suit twins play exactly alike, so the gain it reports is the true one, and
/// that is small (at most `bar` % of the pot's worth). The bar alone fails on the engine before the fix.
fn holds(board: &str, model: Value, iters: u32, bar: f64) {
    let args = small_spot(board, model);
    let w = worth(&args);
    for packed in [false, true] {
        let mut g = game(&args, true, packed, false);
        assert!(g.is_reduced(), "{board}: nothing to reduce");
        for _ in 0..iters {
            g.iterate();
        }
        let (said, (truly, _)) = (100.0 * worst(&g) / w, truth(&args, &g));
        let truly = 100.0 * truly / w;
        let what = format!("{board} {} 16-bit {packed}", args["equity"]);
        eprintln!("{what}: {iters} iterations, reported {said:.4} %, true {truly:.4} %");
        assert_eq!(twin_gap(&g).0, 0.0, "{what}: suit twins play apart");
        assert!((said - truly).abs() < 2e-3, "{what}: reported {said:.4} %, true {truly:.4} % of the pot's worth");
        assert!(truly < bar, "{what}: true gain {truly:.4} % (bar {bar} %)");
    }
}

const TWO_PAIRS: &str = "Ks8s4d7d";

#[test]
fn turn_icm() {
    holds(TWO_PAIRS, icm(), 60, 1.2);
}
#[test]
fn turn_satellite() {
    holds(TWO_PAIRS, satellite(), 60, 1.2);
}
#[test]
fn turn_bounty() {
    holds(TWO_PAIRS, bounty(), 60, 1.2);
}
#[test]
fn turn_fgs() {
    holds(TWO_PAIRS, fgs(), 60, 1.2);
}
#[test]
fn turn_mtt_icm() {
    holds(TWO_PAIRS, mtt(), 60, 1.2);
}
#[test]
fn turn_chip_ev() {
    holds(TWO_PAIRS, json!({"model": "chip_ev"}), 60, 1.6);
}
#[test]
fn turn_three_of_a_suit_icm() {
    holds("Ks8s4s7d", icm(), 60, 1.2);
}
/// Three suits in one class: twins through a chain of swaps.
#[test]
fn turn_monotone_icm() {
    holds("Ks8s4s7s", icm(), 60, 2.2);
}
/// Four suits on the board, two of them alike.
#[test]
fn turn_rainbow_pair_icm() {
    holds("KsKh4d7c", icm(), 60, 1.2);
}
#[test]
fn flop_two_tone_icm() {
    holds("Ks8s4d", icm(), 40, 3.0);
}
#[test]
fn flop_monotone_satellite() {
    holds("Ks8s4s", satellite(), 40, 3.0);
}
#[test]
fn flop_rainbow_pair_bounty() {
    holds("KsKh4d", bounty(), 40, 3.0);
}

/// 2 and 4 players in this engine (4-way ICM runs on the general evaluator, so its ranges are a few hands).
fn holds_for(players: usize, equity: Value, iters: u32) {
    let ranges = ["AA,QJs", "77,JTs", "88,AQs", "KQs,99"];
    let mut args = small_spot("Ks8s4d7d", equity);
    args["players"] = (0..players).map(|q| json!({"name": format!("P{q}"), "stack": 35 + 10 * q, "range": (ranges[q])})).collect();
    args["bets"] = json!({"bet": [], "raise": [], "allin": true});
    for packed in [false, true] {
        let mut g = game(&args, true, packed, std::env::var("WHOLE").is_ok());
        assert!(g.is_reduced());
        for _ in 0..iters {
            g.iterate();
        }
        let (said, truly) = (worst(&g), truth(&args, &g).0);
        eprintln!("{players} players, {}, 16-bit {packed}, {iters} iterations: reported {said:.5}, true {truly:.5}", args["equity"]["model"]);
        assert_eq!(twin_gap(&g).0, 0.0, "{players} players: suit twins play apart");
        assert!((said - truly).abs() < 2e-4, "{players} players: reported {said}, true {truly}");
    }
}
#[test]
fn two_players_in_this_engine() {
    holds_for(2, icm(), 200);
    holds_for(2, json!({"model": "chip_ev"}), 200);
}
#[test]
fn four_players() {
    holds_for(4, json!({"model": "chip_ev"}), 60);
    holds_for(4, icm(), 20);
}

/// Every EV the operation reports under a tournament model is the player's whole equity, as before the payoffs were made
/// net: the root EVs, the hand EVs, the EVs of nodes and lines (after a dealt card too). Compared with the same
/// strategies on the full tree under whole-equity payoffs, which need no adding back.
#[test]
fn reported_evs_are_whole_equities() {
    for model in [icm(), satellite(), bounty(), fgs(), mtt()] {
        let args = small_spot(TWO_PAIRS, model);
        let what = args["equity"].to_string();
        let mut g = game(&args, true, false, false);
        for _ in 0..12 {
            g.iterate();
        }
        let mut whole = game(&args, false, false, true);
        expand(&g, &mut whole);
        let near = |a: f64, b: f64, tol: f64, at: &str| assert!((a - b).abs() < tol, "{what}, {at}: {a} against {b}");
        let (ev, gain) = g.exploitability();
        let (ev_w, gain_w) = whole.exploitability();
        let (two_ev, two_gain) = g.exploitability_two_walks();
        assert_eq!((&ev, &gain), (&two_ev, &two_gain), "{what}: one walk and two");
        let (_, _, roots) = g.exploitability_values();
        let best = g.best_response();
        for p in 0..3 {
            let size = 1e-5 * ev_w[p].max(1.0);
            assert!(ev_w[p] > 1.0, "{what}: an equity of {}", ev_w[p]);
            near(ev[p], ev_w[p], size, "ev");
            near(gain[p], gain_w[p], 2.0 * size, "gain");
            near(best[p], ev[p] + gain[p], 1e-9, "best_response");
            let (h, hw) = (g.hand_evs(p), whole.hand_evs(p));
            assert_eq!(h, g.hand_evs_from(p, &roots[p]), "{what}: hand_evs_from");
            for (a, b) in h.iter().zip(&hw) {
                near(*a, *b, size, "hand_evs");
            }
        }
        // The reports of nodes and lines, rounded to 4 decimals.
        let names: Vec<String> = ["SB", "BB", "CO"].map(String::from).to_vec();
        for line in ["", "x", "x-b5", "x-x-x-/2s", "x-x-x-/2s-x"] {
            let (a, b) = (report(&g, &names, line, true).unwrap(), report(&whole, &names, line, true).unwrap());
            for p in 0..3 {
                near(a["ev"][p].as_f64().unwrap(), b["ev"][p].as_f64().unwrap(), 2e-3, line);
            }
            let (ha, hb) = (a["hand_ev"].as_object().unwrap(), b["hand_ev"].as_object().unwrap());
            assert!(ha.len() > 5 && ha.len() == hb.len(), "{what}, {line}");
            for (hand, x) in ha {
                near(x.as_f64().unwrap(), hb[hand].as_f64().unwrap(), 2e-2, line);
            }
            for (class, x) in a["classes"].as_object().unwrap() {
                near(x["ev"].as_f64().unwrap(), b["classes"][class]["ev"].as_f64().unwrap(), 2e-2, line);
            }
        }
        let before = g.ev()[0];
        let v = g.install_best_response(0);
        near(v, before + gain[0], 1e-6, "install_best_response");
    }
}

/// With nobody else in the tournament the three EVs the operation returns are all the prize money (and the
/// three bounties, the survivors' own included).
#[test]
fn the_evs_of_the_last_three_add_up_to_the_prizes() {
    let bounties = json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}});
    for (model, prizes) in [(json!({"model": "icm", "payouts": [50, 30, 20]}), 100.0), (json!({"model": "satellite", "seats": 2, "seat_value": 100}), 200.0), (bounties, 130.0)] {
        let mut a = small_spot(TWO_PAIRS, model);
        a["others"] = json!([]);
        a["iterations"] = json!(10);
        a["hand_evs"] = json!(true);
        for packed in [false, true] {
            a["compress"] = json!(packed);
            let r = solve(a.clone()).unwrap();
            let sum = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum::<f64>();
            let total: f64 = r["players"].as_array().unwrap().iter().map(|p| p["ev"].as_f64().unwrap()).sum();
            let node = sum(&r["nodes"][0]["ev"]);
            assert!((total - prizes).abs() < 1e-4, "{}: the EVs add up to {total}", a["equity"]);
            assert!((node - total).abs() < 2e-3, "{}: {node} at the first node, {total} in all", a["equity"]);
        }
    }
}

/// Every equity model the operation knows (read from its own error message, so that a new one cannot be forgotten here)
/// goes into the f32 table net of a baseline taken off in f64: a player who wins nothing of the pot gets exactly 0, and
/// what was taken off is added back, except under chip EV.
#[test]
fn every_model_takes_the_baseline_off() {
    let mut bad = small_spot(TWO_PAIRS, icm());
    bad["equity"] = json!({"model": "no such model"});
    let msg = parse(&bad).err().unwrap();
    let names: Vec<&str> = msg[msg.rfind('(').unwrap() + 1..msg.len() - 1].split(", ").collect();
    assert_eq!(names, ["chip_ev", "icm", "mtt_icm", "satellite", "fgs"], "a new model needs a row below");
    let big = json!({"model": "icm", "payouts": [4e6, 2.5e6, 1.5e6, 1e6, 6e5, 4e5]});
    let many = json!({"model": "satellite", "seats": 5, "seat_value": 100, "other_stacks": [40, 80, 90]});
    for model in [json!({"model": "chip_ev"}), icm(), mtt(), satellite(), fgs(), bounty(), big, many] {
        let args = small_spot(TWO_PAIRS, model);
        let what = args["equity"].to_string();
        let p = parse(&args).unwrap().payoff;
        let chip_ev = args["equity"]["model"] == "chip_ev";
        assert!(p.baseline.iter().all(|&b| b > 0.0), "{what}: baseline {:?}", p.baseline);
        assert_eq!(p.add_back(), if chip_ev { vec![0.0; 3] } else { p.baseline.clone() }, "{what}");
        let key = EndKey { invested: vec![0; 3], folded: vec![false; 3] };
        let t = p.table(&key, &mut Default::default()).unwrap();
        for q in 0..3 {
            let own: Vec<f32> = (0..27u32).map(|o| t[code_of(&std::array::from_fn::<_, 3, _>(|i| Some(o / 3u32.pow(i as u32) % 3))) * 3 + q]).collect();
            let (lo, hi) = own.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
            assert!(lo == 0.0 && hi > 0.0, "{what}: player {q} gets {lo} to {hi} when the hand is checked down");
        }
    }
}

/// A save from before the fix (made by theta at cc7a4871) that was solved with suits reduced under a tournament model is
/// refused: its strategies are wrong and its reported gain hides it. A chip-EV one opens; so does a new tournament one.
#[test]
fn an_old_reduced_tournament_save_is_refused() {
    let file = |m: &str| format!("{}/tests/data/multiway_{m}_turn_before_2026-12-24.theta", env!("CARGO_MANIFEST_DIR"));
    let load = |path: &str| theta_api::call("postflop_load_multiway", &json!({"file": path}));
    let Err(e) = load(&file("icm")) else { panic!("an old reduced ICM save was opened") };
    assert!(e.contains("2026-12-24") && e.contains("solve the spot again"), "{e}");
    let mut args = Index::read_file(&file("icm")).unwrap().settings().clone();
    // Solving on from it is refused too.
    args["load"] = json!(file("icm"));
    args["iterations"] = json!(10);
    assert!(solve(args.clone()).unwrap_err().contains("solve the spot again"));
    load(&file("chip_ev")).unwrap();
    // The same spot solved again and saved opens, and says the same as the solve.
    let dir = theta_runtime::tempdir::TempDir::new("iso-true-gain");
    let path = dir.file("new.theta");
    args.as_object_mut().unwrap().remove("load");
    args["save"] = json!(path);
    let solved = solve(args).unwrap();
    let opened = load(&path).unwrap().json;
    assert_eq!(solved["players"], opened["players"]);
}

/// Measuring run (results/3way_icm_baseline_2026-12-24): BOARD, MODEL (part of its name), BITS=16, AT=100,300 iterations;
/// WHOLE=1: whole equities in f32, as before the fix; FULL=1: the full tree solved.
#[test]
#[ignore = "a measuring run"]
fn measure() {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let models = [("chip EV", json!({"model": "chip_ev"})), ("ICM", icm()), ("satellite", satellite()), ("bounty", bounty()), ("FGS", fgs()), ("MTT ICM", mtt())];
    let board = env("BOARD", TWO_PAIRS);
    let packed = env("BITS", "32") == "16";
    let name = env("MODEL", "ICM").replace('_', " ");
    let (name, m) = models.into_iter().find(|m| m.0 == name).unwrap();
    let args = spot(&board, m);
    let w = worth(&args);
    let reduced = env("FULL", "0") != "1";
    let mut g = game(&args, reduced, packed, env("WHOLE", "0") == "1");
    let mut secs = 0.0;
    for k in env("AT", "100,300").split(',').map(|x| x.parse::<u32>().unwrap()) {
        let t0 = std::time::Instant::now();
        while g.iterations < k {
            g.iterate()
        }
        secs += t0.elapsed().as_secs_f64();
        let t = if reduced { truth(&args, &g).0 } else { worst(&g) };
        let tw = twin_gap(&g);
        println!("| {board} | {name} | {} | {k} | {:.4} | {:.4} | {:.1e} | {:.1e} | {:.2} ms |", if packed { "16-bit" } else { "f32" }, 100.0 * worst(&g) / w, 100.0 * t / w, tw.0, tw.1, 1e3 * secs / k as f64);
    }
}
