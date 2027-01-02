//! 3-way answers solved with suits reduced (the default) hold on the real, full tree: the true gain, suit twins, the EVs
//! reported, for chip EV and every tournament model, f32 and 16-bit storage. Until 2026-12-24 tournament solves from the
//! flop or turn ended up to 40 % of the pot's worth from equilibrium and reported a fraction of it
//! (results/3way_icm_baseline_2026-12-24: whole equities in f32 set suit twins apart, and nothing kept them together).
//! No ante in any spot: the dead money is the pot.

mod iso_true;
use iso_true::*;
use serde_json::{json, Value};
use theta_api::postflop::multiway::{parse, report, solve};
use theta_postflop::multiway::payoff::code_of;
use theta_postflop::multiway::save::{install_file, save_file, Options, Precision};
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{EndKey, Node};

/// `iters` iterations of the reduced tree: suit twins play exactly alike, so the gain it reports is the true one, and
/// that is small (at most `bar` % of the pot's worth).
fn holds(board: &str, stacks: [i64; 3], model: Value, iters: u32, bar: f64) {
    let args = small_spot(board, stacks, model);
    let w = worth(&args);
    for packed in [false, true] {
        let mut g = game(&args, true, packed, false);
        assert!(g.is_reduced(), "{board}: nothing to reduce");
        for _ in 0..iters {
            g.iterate();
        }
        let (said, (truly, _)) = (100.0 * worst(&g) / w, truth(&args, &g));
        let truly = 100.0 * truly / w;
        let what = format!("{board} {stacks:?} {} 16-bit {packed}", args["equity"]);
        eprintln!("{what}: {iters} iterations, reported {said:.4} %, true {truly:.4} %");
        assert_eq!(twin_gap(&g).0, 0.0, "{what}: suit twins play apart");
        assert!((said - truly).abs() < 2e-3, "{what}: reported {said:.4} %, true {truly:.4} % of the pot's worth");
        assert!(truly < bar, "{what}: true gain {truly:.4} % (bar {bar} %)");
    }
}

/// Stacks behind a pot of 10: short, middle, deep, very deep and far apart.
const SHORT: [i64; 3] = [12, 15, 10];
const MIDDLE: [i64; 3] = [20, 30, 25];
const DEEP: [i64; 3] = [50, 35, 60];
const HUNDRED: [i64; 3] = [100, 90, 110];
const UNEQUAL: [i64; 3] = [12, 100, 45];
const TWO_PAIRS: &str = "Ks8s4d7d";

// Turns: two suits twice each, three of a suit, one suit, a pair, trips; high and low cards.
#[test]
fn turn_two_tone_icm_deep() {
    holds(TWO_PAIRS, DEEP, icm(), 60, 1.2);
}
#[test]
fn turn_two_tone_satellite_short() {
    holds("9s6s5d2d", SHORT, satellite(), 60, 1.2);
}
#[test]
fn turn_two_tone_fgs_100() {
    holds("AsTs6d3d", HUNDRED, fgs(), 60, 3.5);
}
#[test]
fn turn_three_of_a_suit_bounty_middle() {
    holds("Js8s4s7d", MIDDLE, bounty(), 60, 1.2);
}
/// Three suits in one class: twins through a chain of swaps.
#[test]
fn turn_monotone_icm_short() {
    holds("8s6s5s2s", SHORT, icm(), 60, 1.2);
}
#[test]
fn turn_monotone_chip_ev_100() {
    // (Deep stacks: 2.3 to 2.9 % after 60 rounds, on a path that the last digits move; 0.7 to 0.8 % after 100.)
    holds("Ks8s4s7s", HUNDRED, json!({"model": "chip_ev"}), 100, 1.2);
}
/// Four suits on the board, two of them alike.
#[test]
fn turn_paired_mtt_icm_unequal() {
    holds("KsKh4d7c", UNEQUAL, mtt(), 60, 1.2);
}
#[test]
fn turn_trips_icm_middle() {
    holds("7s7h7d2c", MIDDLE, icm(), 60, 1.2);
}

/// All four of a rank: every suit stands for every other (24 orders of the suits), one river card a rank.
#[test]
fn turn_quads_icm_middle() {
    holds(QUADS, MIDDLE, icm(), 100, 1.2);
}
#[test]
fn turn_quads_chip_ev_deep() {
    holds(QUADS, DEEP, json!({"model": "chip_ev"}), 100, 1.2);
}
const QUADS: &str = "JhJsJcJd";

/// The same with one range that tells hearts apart (three suits are left), with one hand nodelocked (no swap is left), and on a river, where nothing is reduced: the gain is the true one and
/// the EVs are those of every suit solved, within both gains.
#[test]
fn quads_whose_suits_differ_and_a_quads_river() {
    for (board, first, lock) in [(QUADS, "AA,KQ,QJ,99,AhTh:0.5", false), (QUADS, "AA,KQ,QJ,99", true), ("JhJsJcJd2s", "AA,KQ,QJ,99", false), ("JhJsJcJd2s", "AA,KQ,QJ,99,AhTh:0.5", false), ("JhJsJcJd2s", "AA,KQ,QJ,99", true)] {
        for model in [icm(), json!({"model": "chip_ev"})] {
            let mut args = small_spot(board, MIDDLE, model);
            args["players"][0]["range"] = json!(first);
            if lock {
                args["locks"] = json!([{"line": "", "player": "SB", "strategy": {"x": "AhAc"}}]);
            }
            let w = worth(&args);
            for packed in [false, true] {
                let solved = |reduced: bool| {
                    let mut g = game(&args, reduced, packed, false);
                    if lock {
                        let all = |hand: &str| theta_postflop::range::Range::parse(hand).unwrap();
                        let (hand, Node::Action(root)) = (all("AhAc"), &g.root) else { panic!() };
                        let na = root.actions.len();
                        let mask: Vec<bool> = hand.0.iter().map(|&x| x > 0.0).collect();
                        let play: Vec<Vec<f32>> = (0..na).map(|a| vec![f32::from(u8::from(a == 0)); 1326]).collect();
                        g.lock("", 0, &play, &mask).unwrap();
                    }
                    (0..100).for_each(|_| g.iterate());
                    g
                };
                let (g, full) = (solved(true), solved(false));
                assert_eq!(g.is_reduced(), board == QUADS && !lock, "{board}, {first}, nodelock {lock}");
                let what = format!("{board}, {first}, nodelock {lock}, {} 16-bit {packed}", args["equity"]["model"]);
                let ((ev, gain), (ev2, gain2)) = (g.exploitability(), full.exploitability());
                let said = 100.0 * worst(&g) / w;
                eprintln!("{what}: reported {said:.4} %, every suit solved {:.4} %", 100.0 * worst(&full) / w);
                if !lock {
                    // (Written out the strategy, not the nodelock, which holds a hand's best response back.)
                    let truly = 100.0 * truth(&args, &g).0 / w;
                    assert!((said - truly).abs() < 2e-3, "{what}: reported {said:.4} %, true {truly:.4} %");
                }
                assert!(said < 1.2 && g.left_out_walks() == 0, "{what}: {said:.4} %");
                let within: f64 = gain.iter().chain(&gain2).sum();
                assert!(ev.iter().zip(&ev2).all(|(a, b)| (a - b).abs() <= within + 1e-6), "{what}: {ev:?} against {ev2:?}, gains {gain:?} and {gain2:?}");
            }
        }
    }
}

// Flops: two-tone, monotone, paired, trips (an unpaired rainbow flop has nothing to reduce).
#[test]
fn flop_two_tone_icm_deep() {
    holds("Ks8s4d", DEEP, icm(), 40, 3.0);
}
#[test]
fn flop_monotone_satellite_short() {
    holds("9s7s5s", SHORT, satellite(), 40, 3.0);
}
#[test]
fn flop_paired_bounty_middle() {
    holds("QsQh3d", MIDDLE, bounty(), 40, 3.0);
}
#[test]
fn flop_trips_chip_ev_unequal() {
    holds("8s8h8d", UNEQUAL, json!({"model": "chip_ev"}), 40, 3.0);
}

/// Keeping twins equal cannot hide a real difference between suits: a range, for any one player, or a nodelock that
/// treats two suits differently takes that swap (a lock: every swap) out of the reduction, and no hand is tied over it.
#[test]
fn suits_that_differ_are_not_tied() {
    use theta_postflop::multiway::tree::Node;
    fn tied(n: &Node) -> bool {
        match n {
            Node::Action(a) => a.twins.is_some() || a.children.iter().any(tied),
            Node::Chance(c) => c.children.iter().any(tied),
            Node::Terminal(_) => false,
        }
    }
    let args = small_spot(TWO_PAIRS, DEEP, icm());
    let g = game(&args, true, false, false);
    assert!(g.is_reduced() && tied(&g.root));
    for player in 0..3 {
        let mut a = args.clone();
        let range = format!("{},AhTh:0.5", a["players"][player]["range"].as_str().unwrap());
        a["players"][player]["range"] = json!(range);
        let g = game(&a, true, false, false);
        assert!(!g.is_reduced() && !tied(&g.root), "player {player}'s hearts are not its clubs");
    }
    let mut a = args.clone();
    a["locks"] = json!([{"line": "", "player": "SB", "strategy": {"x": "AhAc"}}]);
    let g = game(&a, true, false, false);
    assert!(!g.is_reduced() && !tied(&g.root), "a nodelock");
    // On a monotone board one odd suit leaves the swap of the other two.
    let mut a = small_spot("Ks8s4s7s", DEEP, icm());
    a["players"][0]["range"] = json!("AA,KQ,QJ,99,AhTh:0.5");
    let g = game(&a, true, false, false);
    assert!(g.is_reduced());
    let Node::Action(root) = &g.root else { panic!() };
    let suit = |c: u8| c % 4;
    let hearts = suit(theta_postflop::cards::parse_card("Ah").unwrap());
    let hands = &g.ctx.hands[root.player];
    for &(h, from) in &root.twins.as_ref().unwrap().pairs {
        let of = |h: u32| {
            let (x, y) = theta_postflop::cards::combo_cards(hands[h as usize] as usize);
            [x, y].map(|c| suit(c) == hearts).iter().filter(|&&b| b).count()
        };
        assert_eq!(of(h), of(from), "a hand with hearts tied to one without");
    }
}

/// The predictive variants play from the regrets plus a prediction that is not stored tied: what they play is.
#[test]
fn predictive_variants_play_suit_twins_alike() {
    use theta_postflop::method::CfrVariant;
    use theta_postflop::multiway::tree::Node;
    fn apart(g: &Game, n: &Node, seen: &mut (usize, usize)) {
        match n {
            Node::Action(a) => {
                if let Some(t) = &a.twins {
                    let nh = g.ctx.hands[a.player].len();
                    let rules = [CfrVariant::PcfrPlus, CfrVariant::SapcfrPlus, CfrVariant::ApcfrPlus];
                    for s in rules.into_iter().filter_map(|rule| g.plays_expected(a, rule.step(2))) {
                        for (row, &(h, from)) in s.chunks_exact(nh).flat_map(|row| t.pairs.iter().map(move |x| (row, x))) {
                            seen.0 += 1;
                            seen.1 += (row[h as usize].to_bits() != row[from as usize].to_bits()) as usize;
                        }
                    }
                }
                a.children.iter().for_each(|x| apart(g, x, seen));
            }
            Node::Chance(c) => c.children.iter().for_each(|x| apart(g, x, seen)),
            Node::Terminal(_) => {}
        }
    }
    for algorithm in ["pcfr+", "sapcfr+", "apcfr+", "apdcfr+"] {
        let mut g = game(&small_spot(TWO_PAIRS, DEEP, icm()), true, false, false);
        g.algorithm = CfrVariant::parse(algorithm).unwrap();
        (0..8).for_each(|_| g.iterate());
        let mut seen = (0, 0);
        apart(&g, &g.root, &mut seen);
        assert!(seen.0 > 10_000 && seen.1 == 0, "{algorithm}: {} of {} differ", seen.1, seen.0);
    }
}

/// 2 and 4 players in this engine (4 players have a few hands each: the full tree is large).
fn holds_for(players: usize, equity: Value, iters: u32) {
    let ranges = ["AA,QJs", "77,JTs", "88,AQs", "KQs,99"];
    let mut args = small_spot(TWO_PAIRS, DEEP, equity);
    args["players"] = (0..players).map(|q| json!({"name": format!("P{q}"), "stack": 35 + 10 * q, "range": (ranges[q])})).collect();
    args["bets"] = json!({"bet": ["a"], "raise": []});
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
        let args = small_spot(TWO_PAIRS, DEEP, model);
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
        let roots = g.gains().root;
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
        let mut a = small_spot(TWO_PAIRS, DEEP, model);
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
    let mut bad = small_spot(TWO_PAIRS, DEEP, icm());
    bad["equity"] = json!({"model": "no such model"});
    let msg = parse(&bad).err().unwrap();
    let names: Vec<&str> = msg[msg.rfind('(').unwrap() + 1..msg.len() - 1].split(", ").collect();
    assert_eq!(names, ["chip_ev", "icm", "mtt_icm", "satellite", "fgs"], "a new model needs a row below");
    let big = json!({"model": "icm", "payouts": [4e6, 2.5e6, 1.5e6, 1e6, 6e5, 4e5]});
    let many = json!({"model": "satellite", "seats": 5, "seat_value": 100, "other_stacks": [40, 80, 90]});
    for model in [json!({"model": "chip_ev"}), icm(), mtt(), satellite(), fgs(), bounty(), big, many] {
        let args = small_spot(TWO_PAIRS, DEEP, model);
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
        // Taken off in f64: the f32 cell is the rounded difference, not the difference of two rounded equities.
        for ranks in [[2, 1, 0], [0, 2, 1], [1, 1, 0]] {
            let v = p.value.value(&p.end_state(&key, &ranks.map(Some)).0).unwrap();
            let code = code_of(&ranks.map(Some));
            for q in 0..3 {
                let net = v[p.seat[q]] - p.baseline[q];
                let gap = (t[code * 3 + q] as f64 - net).abs();
                assert!(gap <= 6e-8 * net.abs() + 1e-12 * p.baseline[q], "{what}: player {q}, {ranks:?}: {} against {net}", t[code * 3 + q]);
            }
        }
    }
}

/// A saved reduced solve keeps its twins equal whatever it is stored in (re-encoded 16-bit rows are dithered hand by hand).
#[test]
fn saves_keep_suit_twins_equal() {
    let dir = theta_runtime::tempdir::TempDir::new("iso-true-gain");
    let path = dir.file("turn.theta");
    let args = small_spot(TWO_PAIRS, DEEP, icm());
    let mut g = game(&args, true, false, false);
    for _ in 0..12 {
        g.iterate();
    }
    for precision in [Precision::F32, Precision::Strategy16] {
        save_file(&g, &args, &path, Options { precision, ..Default::default() }).unwrap();
        for packed in [false, true] {
            let mut back = game(&args, true, packed, false);
            let index = install_file(&mut back, &path).unwrap();
            assert_eq!(index.meta["suit_twins"], "equal", "without it a file is refused");
            assert_eq!(twin_gap(&back).0, 0.0, "{precision:?} into 16-bit {packed}");
        }
    }
}

#[cfg(feature = "gpu-cubecl")]
fn on_the_gpu(g: &mut Game, iterations: u32) {
    let (client, _) = theta_postflop::gpu_cubecl::device().unwrap();
    let mut s = theta_postflop::gpu_multiway_cubecl::GpuMultiwayCubecl::with_options(client, g, false).unwrap();
    s.iterate(iterations - g.iterations).unwrap();
    s.write_back(g).unwrap();
}
#[cfg(not(feature = "gpu-cubecl"))]
fn on_the_gpu(_: &mut Game, _: u32) {
    panic!("GPU=1 needs the feature gpu-cubecl");
}

/// Measuring run (results/3way_icm_baseline_2026-12-24): BOARD, MODEL (part of its name), BITS=16, AT=100,300 iterations;
/// STACKS=50,35,60; WHOLE=1: whole equities in f32, as before the fix; FULL=1: the full tree solved;
/// GPU=1 (feature gpu-cubecl): on the 3-way GPU kernel, in compensated f32 so that software Vulkan runs it too.
#[test]
#[ignore = "a measuring run"]
fn measure() {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let models = [("chip EV", json!({"model": "chip_ev"})), ("ICM", icm()), ("satellite", satellite()), ("bounty", bounty()), ("FGS", fgs()), ("MTT ICM", mtt())];
    let board = env("BOARD", TWO_PAIRS);
    let packed = env("BITS", "32") == "16";
    let name = env("MODEL", "ICM").replace('_', " ");
    let (name, m) = models.into_iter().find(|m| m.0 == name).unwrap();
    let stacks: Vec<i64> = env("STACKS", "50,35,60").split(',').map(|x| x.parse().unwrap()).collect();
    let args = spot(&board, [stacks[0], stacks[1], stacks[2]], m);
    let w = worth(&args);
    let reduced = env("FULL", "0") != "1";
    let mut g = game(&args, reduced, packed, env("WHOLE", "0") == "1");
    let mut secs = 0.0;
    for k in env("AT", "100,300").split(',').map(|x| x.parse::<u32>().unwrap()) {
        let t0 = std::time::Instant::now();
        if env("GPU", "0") == "1" {
            on_the_gpu(&mut g, k);
        }
        while g.iterations < k {
            g.iterate()
        }
        secs += t0.elapsed().as_secs_f64();
        let t = if reduced { truth(&args, &g).0 } else { worst(&g) };
        let tw = twin_gap(&g);
        println!("| {board} | {stacks:?} | {name} | {} | {k} | {:.4} | {:.4} | {:.1e} | {:.1e} | {:.2} ms |", if packed { "16-bit" } else { "f32" }, 100.0 * worst(&g) / w, 100.0 * t / w, tw.0, tw.1, 1e3 * secs / k as f64);
    }
}
