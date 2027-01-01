//! The reduced tree against the full one with everything a caller can attach to a spot, at random: nodelocks (by
//! class and by combo, whole decisions and some hands), incentives, player models, menus by runout, line and SPR,
//! set one after another on flops and turns with interchangeable suits. The two trees are the same game, so every
//! EV and frequency agrees; a rule that keeps the tree reduced where it may not fails here. The pot is dead money at
//! the root (no ante is modelled).

mod common;

use theta_runtime::error::Error;
use theta_runtime::err;
use common::Rng;
use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, RunoutRule, RunoutSizes, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BOARDS: [&str; 7] = ["Ks7s2s", "Ks7s2d", "Ks7h2d", "7c7dAh", "Ks7s2d5s", "8h8d3c3s", "QsJsTd2d"];
const OOP: &str = "AA,AK,KQs,76s,55";
const IP: &str = "KK,AQs,KJs,77,65s";

fn sizes(bet: &[f64]) -> StreetSizes {
    StreetSizes { bet: bet.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: false }
}

fn config(r: &mut Rng) -> TreeConfig {
    let mut c = TreeConfig { board: parse_board(r.pick(&BOARDS)).unwrap(), pot: 100.0, eff_stack: 200.0, cap: 1, ..Default::default() };
    let flop = c.board.len() == 3;
    for p in 0..2 {
        c.sizes[p] = [sizes(&[50.0]), sizes(if flop { &[] } else { &[75.0] }), sizes(&[100.0])];
    }
    let free: Vec<u8> = (0..52).filter(|x| !c.board.contains(x)).collect();
    for _ in 0..r.below(3) {
        let street = if flop { 1 + r.below(2) } else { 2 };
        let named = r.chance(0.6);
        let cards = if named { (0..1 + r.below(street + 3 - c.board.len())).map(|_| r.chance(0.7).then(|| *r.pick(&free))).collect() } else { vec![] };
        let spr = (cards.iter().all(Option::is_none) && r.chance(0.5)).then(|| *r.pick(&[(0.0, 0.8), (0.8, 5.0), (0.0, 2.5)]));
        c.runout.rules.push(RunoutRule {
            street,
            spr,
            cards,
            line: r.chance(0.3).then(|| vec!["c".into(), "c".into()]),
            sizes: [Some(sizes(&[*r.pick(&[33.0, 60.0, 150.0])])), r.chance(0.5).then(|| sizes(&[80.0]))],
        });
    }
    c
}

/// A random path to a decision.
fn random_path(g: &Game, r: &mut Rng) -> String {
    let (mut path, mut depth) = ("r:0".to_string(), 0);
    loop {
        let (cards, tokens) = match g.walk_path(&path).unwrap().node {
            Node::Action(_) => (false, g.children_at(&path).unwrap()),
            Node::Chance(_) => (true, g.children_at(&path).unwrap()),
            _ => unreachable!(),
        };
        if !cards && (depth > 6 || r.chance(0.25)) {
            return path;
        }
        let next = format!("{path}:{}", r.pick(&tokens));
        match g.walk_path(&next).unwrap().node {
            Node::Action(_) | Node::Chance(_) => path = next,
            // A deal whose cards all end the hand (all-in, to showdown): no decision below, so start again.
            _ if cards => return random_path(g, r),
            _ => {}
        }
        depth += 1;
    }
}

fn runouts(rules: &RunoutSizes) -> String {
    rules.rules.iter().map(|x| format!("[{} {} {:?} {:?}]", x.street, x.cards.iter().map(|c| c.map_or("*".into(), card_str)).collect::<String>(), x.spr, x.line)).collect()
}

/// One attachment on both games; what it was.
fn attach(games: &mut [Game; 2], r: &mut Rng) -> String {
    // The full tree, where every path exists as it is.
    let path = random_path(&games[1], r);
    let (p, st) = games[1].strategy_at(&path).unwrap();
    let hands = games[1].t.hands[p].clone();
    let (n, acts) = (hands.len(), st.len() / hands.len());
    match r.below(4) {
        0 => {
            let row: Vec<f32> = (0..acts).map(|_| (r.unit() * 30.0 - 15.0) as f32).collect();
            games.iter_mut().for_each(|g| g.set_incentives(&path, Some(row.clone())).unwrap());
            format!("incentives at {path}")
        }
        1 => {
            let share = r.unit() as f32;
            let keep = path.clone();
            for g in games.iter_mut() {
                g.lock_player_with(p, &|x| x == keep, &|node, avg, _| {
                    // The first action with `share`, the rest as solved.
                    let k = node.tokens.len();
                    let h = avg.len() / k;
                    (Some((0..avg.len()).map(|i| if i < h { share } else { (1.0 - share) * (avg[i] + 0.1) }).collect()), ())
                })
                .unwrap();
            }
            format!("a model for {p}")
        }
        kind => {
            // By class (suit twins alike), or by combo.
            let (class, part) = (kind == 2, r.chance(0.5));
            let salt = r.below(1000) as u64;
            let key = |h: usize| {
                let (a, b) = hands[h];
                if class { (a / 4) as u64 * 1000 + (b / 4) as u64 * 10 + (a % 4 == b % 4) as u64 } else { a as u64 * 100 + b as u64 }
            };
            let number = |h: usize, i: usize| Rng((key(h) * 31 + i as u64 * 7 + salt) * 0x9E37_79B9 + 1).unit();
            let row: Vec<f32> = (0..acts).flat_map(|i| (0..n).map(move |h| (h, i))).map(|(h, i)| 0.02 + number(h, i) as f32).collect();
            let mask: Vec<bool> = (0..n).map(|h| !part || number(h, 9) < 0.5).collect();
            games.iter_mut().for_each(|g| g.lock_strategy(&path, &row, Some(&mask)).unwrap());
            format!("nodelock at {path} by {} {}", if class { "class" } else { "combo" }, if part { "(some)" } else { "(all)" })
        }
    }
}

/// Whether the trees agree, and whether the reduced one stayed so.
fn check(seed: u64) -> Result<bool, Error> {
    let mut r = Rng(0xA076_1D64_78BD_642F ^ (seed + 1).wrapping_mul(0xE703_7ED1_A0B4_28DB));
    let c = config(&mut r);
    let (a, b) = (Range::parse(OOP).unwrap(), Range::parse(IP).unwrap());
    let mut games = [true, false].map(|isomorphic| Game::with_options(c.clone(), [&a, &b], BuildOptions { compressed: false, isomorphic }).unwrap());
    let mut text = format!("seed {seed}: {} menus {}", c.board.iter().map(|&x| card_str(x)).collect::<String>(), runouts(&c.runout));
    let mut paths = vec!["r:0".to_string()];
    for _ in 0..1 + r.below(3) {
        games.iter_mut().for_each(|g| (0..8).for_each(|_| g.iterate()));
        text.push_str(&format!("; {}", attach(&mut games, &mut r)));
    }
    if !games[0].attachments_symmetric() {
        return Err(err!("{text}\n  the reduced tree holds an attachment that tells suits apart"));
    }
    games.iter_mut().for_each(|g| (0..12).for_each(|_| g.iterate()));
    paths.extend((0..12).map(|_| random_path(&games[1], &mut r)));
    let [x, y] = &games;
    for p in 0..2 {
        for (h, (u, v)) in x.hand_evs_fast(p).iter().zip(y.hand_evs_fast(p)).enumerate() {
            if (u - v).abs() > 0.02 {
                return Err(err!("{text}\n  EV of hand {h} of {p}: {u} reduced, {v} full"));
            }
        }
    }
    let (u, v) = (x.exploitability_fast().0, y.exploitability_fast().0);
    if (u - v).abs() > 0.02 {
        return Err(err!("{text}\n  exploitability {u} reduced, {v} full"));
    }
    for path in &paths {
        let (s, t) = (x.strategy_at(path).unwrap(), y.strategy_at(path).unwrap());
        let gap = s.1.iter().zip(&t.1).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        if gap > 0.01 {
            return Err(err!("{text}\n  a frequency at {path} off by {gap}"));
        }
    }
    Ok(x.is_isomorphic())
}

#[test]
fn a_reduced_tree_with_anything_attached_is_the_full_game() {
    let env = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (n, from) = (env("THETA_SYMMETRY", 60), env("THETA_SYMMETRY_FROM", 0));
    let results: Vec<_> = (from..from + n).map(check).collect();
    let reduced = results.iter().filter(|r| matches!(r, Ok(true))).count();
    let wrong: Vec<String> = results.into_iter().filter_map(|r| Some(r.err()?.to_string())).collect();
    println!("{reduced} of {n} stayed reduced");
    assert!(wrong.is_empty(), "{} of {n}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(n < 60 || reduced > 5, "only {reduced} of {n} trees stayed reduced: the test proves little");
}
