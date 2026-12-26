//! How good are the folds a spot is given? (results/bunching_everywhere_2026-12-24)
//!
//! A preflop game solved by Theta gives the ranges in the pot and what every folded player folded: the right folds. The flop
//! is then solved without bunching, with each way of guessing the folds, and with the right folds, all with the default method
//! (`marginal`). Every answer is put into the finest game (`separable`, 4 million deals, the right folds) and what perfect
//! opponents gain there is read, % of the pot, the mean of the two players.
//!
//!   cargo run --release -p theta-api --example bunching_folds_check -- SPOTS.json [spot filter]
//!
//! SPOTS.json: [{"name", "game" (nash's JSON answer), "line" (["F", "R2", ..]), "board", "bb", "ante", "guesses": {name: bunching or seats},
//! "payouts" (a tournament: the prizes from first place down; else chip EV), "elsewhere" (the stacks at its other tables, bb)}].

use serde_json::{json, Value};
use std::time::Instant;
use theta_postflop::bunching::{Bunching, BunchingMethod, Counting};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

/// The accuracy of the solves, % of the pot, and the most iterations.
const TARGET: f64 = 0.3;
const CAP: u32 = 600;
const TRACE: f32 = 0.03;

struct Line {
    /// Seat, range, chips put in, still in; preflop order.
    players: Vec<(String, Range, f64, bool)>,
}

/// The ranges along a line of a solved preflop game: each player's product over the line's decisions.
fn walk(game: &Value, line: &[String]) -> Line {
    const SEATS: [&str; 9] = ["U9", "U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
    let n = game["seats"].as_array().unwrap().len();
    let mut players: Vec<_> = (0..n).map(|i| (SEATS[9 - n + i].to_string(), Range(vec![1.0; 1326]), if i + 2 == n { 0.5 } else if i + 1 == n { 1.0 } else { 0.0 }, true)).collect();
    for k in 0..line.len() {
        let path = format!("[{}]", line[..k].join(", "));
        let node = game["nodes"].as_array().unwrap().iter().find(|x| x["path"] == path.as_str()).unwrap_or_else(|| panic!("no node {path}"));
        let who = node["player"].as_u64().unwrap() as usize;
        let act = node["actions"].as_array().unwrap().iter().find(|a| a["action"].as_str().unwrap().split(", ").any(|x| x == line[k])).unwrap_or_else(|| panic!("no action {} at {path}: {}", line[k], node["actions"]));
        let r = Range::parse(act["range"].as_str().unwrap()).unwrap();
        players[who].1 .0.iter_mut().zip(&r.0).for_each(|(a, b)| *a *= b);
        match line[k].split_at(1) {
            ("F", _) => players[who].3 = false,
            ("R", x) => players[who].2 = x.parse().unwrap(),
            ("C", x) => players[who].2 += x.parse::<f64>().unwrap(),
            _ => {}
        }
    }
    // A sampled strategy leaves traces of hands that do not play the line: out of the ranges in the pot (they cost as much time
    // as the others). The folded ranges stay whole.
    for p in players.iter_mut().filter(|p| p.3) {
        p.1 .0.iter_mut().filter(|w| **w < TRACE).for_each(|w| *w = 0.0);
    }
    Line { players }
}

/// The mean gain of the two players' best responses, % of what the pot is worth to each (chips: the pot).
fn gain(g: &Game, worth: [f64; 2]) -> f64 {
    g.exploitability_per_player().iter().zip(worth).map(|(x, w)| x / w).sum::<f64>() / 2.0 * 100.0
}

fn solve(g: &mut Game, pot: [f64; 2]) -> u32 {
    let mut n = 0;
    while n < CAP {
        (0..20).for_each(|_| g.iterate());
        n += 20;
        if gain(g, pot) <= TARGET {
            break;
        }
    }
    n
}

fn main() {
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let spots: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&args[0]).unwrap()).unwrap();
    println!("spot,board,pot_bb,behind_bb,folds,lost,own_gap,iterations,seconds,folded");
    for s in spots.iter().filter(|s| args.get(1).is_none_or(|f| s["name"].as_str().unwrap().contains(f.as_str()))) {
        let name = s["name"].as_str().unwrap();
        let game: Value = serde_json::from_str(&std::fs::read_to_string(s["game"].as_str().unwrap()).unwrap()).unwrap();
        let line: Vec<String> = serde_json::from_value(s["line"].clone()).unwrap();
        let l = walk(&game, &line);
        let n = l.players.len();
        let stacks: Vec<f64> = game["start_stacks"].as_array().or(s["stacks"].as_array()).expect("stacks").iter().map(|x| x.as_f64().unwrap()).collect();
        // The BB's ante comes out of its stack after the blind.
        let ante = 1.0;
        let behind = |i: usize| stacks[i] - l.players[i].2 - if i + 1 == n { ante } else { 0.0 };
        let pot_bb: f64 = l.players.iter().map(|p| p.2).sum::<f64>() + ante;
        let mut live: Vec<usize> = (0..n).filter(|&i| l.players[i].3).collect();
        assert_eq!(live.len(), 2, "{name}: two players to the flop");
        live.sort_by_key(|&i| (i + 2) % n);
        let (oop, ip) = (live[0], live[1]);
        let stack_bb = behind(oop).min(behind(ip));
        let board = s["board"].as_str().unwrap();
        let cards = parse_board(board).unwrap();
        let build = || {
            let st = |bet: f64| StreetSizes { bet: vec![bet], raise: vec![], reraise: vec![], donk: None, allin: true };
            let player = || [st(33.0), st(75.0), st(75.0)];
            let cfg = TreeConfig { board: cards.clone(), pot: pot_bb * 100.0, eff_stack: stack_bb * 100.0, sizes: [player(), player()], cap: 2, ..Default::default() };
            Game::with_options(cfg, [&l.players[oop].1, &l.players[ip].1], BuildOptions { compressed: false, isomorphic: true }).unwrap()
        };
        // A tournament: every other player's stack once the hand is over, at this table and elsewhere.
        let floats = |k: &str| -> Vec<f64> { s[k].as_array().into_iter().flatten().map(|x| x.as_f64().unwrap()).collect() };
        let payouts = floats("payouts");
        let start = [behind(oop) * 100.0, behind(ip) * 100.0];
        let others: Vec<f64> = (0..n).filter(|i| !live.contains(i)).map(behind).chain(floats("elsewhere")).map(|x| x * 100.0).collect();
        let pot = if payouts.is_empty() { [pot_bb * 100.0; 2] } else { theta_payout::mtt_de::pot_worth(&payouts, start, pot_bb * 100.0, &others).unwrap().map(|w| w.swing) };
        let live_combos = [oop, ip].map(|i| l.players[i].1.combos());
        eprintln!("{name}: {live_combos:?} combos in the pot");
        let folded: Vec<Range> = l.players.iter().filter(|p| !p.3).map(|p| p.1.clone()).collect();
        let judge = Bunching::build(&folded, &cards, BunchingMethod::Separable, Counting::Auto).unwrap();
        let right = Bunching::new(&folded, &cards, BunchingMethod::Marginal).unwrap();
        // The guesses: what Theta does by itself with the seats, and others by hand.
        let mut ways: Vec<(String, Option<std::sync::Arc<Bunching>>, String)> = vec![("none".into(), None, String::new()), ("right".into(), Some(std::sync::Arc::new(right)), String::new())];
        for (g, v) in s["guesses"].as_object().into_iter().flatten() {
            let mut spot = json!({"board": board, "pot": pot_bb, "stack": stack_bb, "oop_range": "AA", "ip_range": "KK"});
            spot[if v.get("default").is_some() || v.get("folded").is_some() { "bunching" } else { "seats" }] = v.clone();
            let b = theta_study::inputs::resolve("postflop_solve", &spot).unwrap()["bunching"].clone();
            let used = theta_study::spots::bunching::used_by(&json!({"bunching": b}));
            let text = format!("{} | random {} | {}bb", used["folded"], used["left_out"], used["depth_bb"]).replace(',', " ");
            let tables = if used["method"] == "none" { None } else { Some(theta_study::spots::bunching::build(&b, board, false).unwrap().0) };
            ways.push((g.clone(), tables, text));
        }
        for (way, tables, text) in ways {
            let t = Instant::now();
            let mut g = build();
            if !payouts.is_empty() {
                g.set_icm(start, &others, &payouts).unwrap();
            }
            if let Some(b) = &tables {
                g.set_bunching(b).unwrap();
            }
            let it = solve(&mut g, pot);
            let own = gain(&g, pot);
            let secs = t.elapsed().as_secs_f64();
            g.restore_bunching(&judge).unwrap();
            println!("{name},{board},{pot_bb:.2},{stack_bb:.2},{way},{:.3},{own:.3},{it},{secs:.1},{text}", gain(&g, pot));
        }
    }
}
