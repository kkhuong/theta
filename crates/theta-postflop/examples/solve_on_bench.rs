//! What solving a part of a solved hand on its own does to the whole hand (docs/design/solve_on_from_here_2027-01-01.md): how exact the whole hand is
//! for each player before and after every turn (or river) behind one line was solved again from there, with the ranges as they come and guarded.
//!
//! `cargo run --release -p theta-postflop --example solve_on_bench -- [spot] [iterations of the hand] [every n-th card]`
//!
//! With `sizes` first: another bet size for OOP tried at one decision after a deal (the ranges those of the hand without it), against the whole hand solved
//! with the size at that decision on every card: how often the size is bet, and OOP's EV there.

use std::time::Instant;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::cut_out::{CutOut, Entrance};
use theta_postflop::tree::{RunoutRule, RunoutSizes, StreetSizes, TreeConfig};
use theta_postflop::solver::{BuildOptions, Game};

struct Spot {
    name: &'static str,
    board: &'static str,
    pot: f64,
    stack: f64,
    ranges: [&'static str; 2],
    /// Stacks at other tables and payouts.
    icm: Option<(&'static [f64], &'static [f64])>,
    /// Lines up to a deal.
    lines: &'static [&'static str],
}

const WIDE: [&str; 2] = ["22-JJ,A2s-AJs,K8s-KQs,Q9s+,J9s+,T8s+,97s+,87s,76s,65s,ATo-AJo,KTo+,QJo", "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"];
const TIGHT: [&str; 2] = ["QQ-88,AQs-ATs,KQs,KJs,QJs,JTs,T9s,AQo", "AA-TT,AKs-AJs,A5s,A4s,KQs,AKo,AQo"];

const SPOTS: &[Spot] = &[
    Spot { name: "flop-turn", board: "Ks7h2d", pot: 55.0, stack: 225.0, ranges: WIDE, icm: None, lines: &["r:0:c:c", "r:0:c:b36:c"] },
    Spot { name: "flop-turn-deep", board: "Th9h4c", pot: 55.0, stack: 900.0, ranges: TIGHT, icm: None, lines: &["r:0:c:c", "r:0:b36:c"] },
    Spot { name: "turn-river", board: "Qs8h3dTc", pot: 100.0, stack: 300.0, ranges: WIDE, icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-short", board: "As9d5d2c", pot: 200.0, stack: 150.0, ranges: WIDE, icm: None, lines: &["r:0:c:c"] },
    Spot { name: "turn-river-icm", board: "Jh8s4s2d", pot: 100.0, stack: 250.0, ranges: WIDE, icm: Some((&[400.0, 120.0], &[50.0, 30.0, 20.0])), lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-small", board: "AhKdQs7c", pot: 100.0, stack: 200.0, ranges: ["JTs,AKs,QQ,A5s,98s", "AA,KQs,JJ,T9s,A4s"], icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
];

fn game(s: &Spot, runout: RunoutSizes) -> Game {
    let mut cfg = TreeConfig { board: parse_board(s.board).unwrap(), pot: s.pot, eff_stack: s.stack, cap: 3, runout, ..Default::default() };
    for sizes in &mut cfg.sizes {
        for (st, at) in sizes.iter_mut().enumerate().skip(s.board.len() / 2 - 3) {
            let river = [vec![33.0, 75.0], vec![66.0]];
            *at = StreetSizes { bet: river[usize::from(st < 2)].clone(), raise: vec![60.0], reraise: vec![], donk: None, allin: true };
        }
    }
    let r = s.ranges.map(|t| Range::parse(t).unwrap());
    let mut g = Game::with_options(cfg, [&r[0], &r[1]], BuildOptions::default()).unwrap();
    if let Some((others, payouts)) = s.icm {
        g.set_icm([s.stack, s.stack], others, payouts).unwrap();
    }
    g
}

/// What the pot is worth: half of what each player has more with it than without (chips: the pot).
fn worth(g: &Game, s: &Spot) -> f64 {
    let Some(table) = &g.payoff else { return s.pot };
    (table.swing(0) + table.swing(1)) / 2.0
}

fn solved(g: &Game, path: &str, entrance: Entrance, target: f64, cap: u32) -> (CutOut, f64) {
    let mut piece = g.cut_out(path, &[], entrance).unwrap();
    let left = piece.solve(target, cap, 25, &|| false);
    (piece, left)
}

/// How often OOP bets `token` at `path`, and his EV there, % of the pot there.
fn bet_and_ev(g: &Game, path: &str, token: &str, unit: f64) -> (f64, f64) {
    let (_, rows) = g.strategy_at(path).unwrap();
    let reach = &g.walk_path(path).unwrap().reach[0];
    let at = g.children_at(path).unwrap().iter().position(|t| t == token).unwrap();
    let all: f64 = reach.iter().map(|&x| x as f64).sum();
    let bet: f64 = reach.iter().zip(&rows[at * reach.len()..]).map(|(&w, &x)| (w * x) as f64).sum();
    let (ev, deals) = g.node_hand_evs(path, 0).unwrap();
    let met = || ev.iter().zip(&deals).filter(|(_, &d)| d > 0.0);
    (100.0 * bet / all, met().map(|(e, d)| e * d).sum::<f64>() / met().map(|(_, d)| d).sum::<f64>() / unit * 100.0)
}

fn sizes(only: &str, iterations: u32, every: usize) {
    println!("spot | line:card | size | bet %: tried, in the whole hand | OOP's EV % of the pot: without, tried, in the whole hand | the two hands exact to %");
    for s in SPOTS.iter().filter(|s| only == "all" || s.name == only) {
        let line = s.lines[0];
        // (Nothing was put in on the way: the pot is the starting pot. A short stack would be all-in with the larger size.)
        let size = if s.stack < 1.5 * s.pot { 50.0 } else { 125.0 };
        let street = s.board.len() / 2 - 2;
        let menu = |bets: &[f64]| StreetSizes { bet: bets.to_vec(), raise: vec![60.0], reraise: vec![], donk: None, allin: true };
        let base: &[f64] = if street < 2 { &[66.0] } else { &[33.0, 75.0] };
        let rule = RunoutRule { street, cards: vec![], line: Some(vec!["c".into(), "c".into()]), spr: None, sizes: [Some(menu(&[base, &[size]].concat())), None] };
        let mut hands = [RunoutSizes::default(), RunoutSizes { rules: vec![rule] }].map(|r| game(s, r));
        hands.iter_mut().for_each(|g| (0..iterations).for_each(|_| g.iterate()));
        let [without, with] = &hands;
        let unit = worth(without, s);
        let exact = [without, with].map(|g| g.exploitability_per_player().into_iter().fold(0.0, f64::max) / unit * 100.0);
        for card in without.children_at(line).unwrap().iter().step_by(every) {
            let path = format!("{line}:{card}");
            let mut part = without.cut_out(&path, &[size], Entrance::AsTheyCome).unwrap();
            if let Some((others, payouts)) = s.icm {
                part.game.set_icm([s.stack, s.stack], others, payouts).unwrap();
            }
            part.solve(0.0005 * unit, 2000, 25, &|| false);
            let token = format!("b{}", theta_postflop::tree::fmt_chips((size * s.pot / 100.0).round()));
            let (tried, ev) = bet_and_ev(&part.game, "r:0", &token, unit);
            let (whole, ev_whole) = bet_and_ev(with, &path, &token, unit);
            let (_, ev_without) = bet_and_ev(without, &path, "c", unit);
            println!("{} | {line}:{card} | {size} | {tried:.1} {whole:.1} | {ev_without:.2} {ev:.2} {ev_whole:.2} | {:.2} {:.2}", s.name, exact[0], exact[1]);
        }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "sizes") {
        args.remove(0);
        let number = |i: usize, other: usize| args.get(i).map_or(other, |x| x.parse().unwrap());
        return sizes(args.first().map_or("all", |s| s.as_str()), number(1, 400) as u32, number(2, 8));
    }
    let only = args.first().map_or("", |s| s.as_str());
    let its: Vec<u32> = args.get(1).map_or(vec![20, 100, 400], |x| vec![x.parse().unwrap()]);
    let every = args.get(2).map_or(1, |x| x.parse::<usize>().unwrap());
    println!("spot | its | line | entrance | whole before oop ip % | whole after oop ip % | here before (mean of cards) | here after | largest more for a hand, % | its, ms a card");
    for s in SPOTS.iter().filter(|s| only.is_empty() || only == "all" || s.name == only) {
        for &n in &its {
            let mut g = game(s, RunoutSizes::default());
            (0..n).for_each(|_| g.iterate());
            let unit = worth(&g, s) / 100.0;
            for line in s.lines {
                let before = g.exploitability_per_player().map(|x| x / unit);
                let cards: Vec<String> = g.children_at(line).unwrap().into_iter().filter(|c| { let p = format!("{line}:{c}"); g.own_path(&p).unwrap() == p }).step_by(every).collect();
                for (what, guards) in [("as they come", false), ("guarded", true)] {
                    // Both ways start from the same numbers.
                    let solved_hand = g.numbers_from("r:0").unwrap();
                    let (mut here, mut after, mut more, mut ms, mut iters) = (0.0, 0.0, 0.0f64, 0.0, 0);
                    let pieces: Vec<_> = cards.iter().map(|c| {
                        let path = format!("{line}:{c}");
                        let at = g.gains_at(&path).unwrap();
                        let pot = at.pot * unit / s.pot; // one percent of the pot here
                        here += at.gain.iter().cloned().fold(0.0, f64::max) / pot;
                        let t = Instant::now();
                        let target = 0.05 * pot;
                        let list = if guards {
                            (0..2).map(|p| { let (x, _) = solved(&g, &path, Entrance::Guarded { player: p }, target, 1000); (x, [p == 0, p == 1]) }).collect::<Vec<_>>()
                        } else {
                            vec![(solved(&g, &path, Entrance::AsTheyCome, target, 1000).0, [true; 2])]
                        };
                        ms += t.elapsed().as_secs_f64() * 1e3;
                        iters += list.iter().map(|x| x.0.iterations()).max().unwrap();
                        (path, list, pot)
                    }).collect();
                    // Each hand's best response, by the share of the other's range it can meet.
                    let worst = |g: &Game, path: &str| {
                        [0, 1].map(|p| {
                            let v = g.walk_path(path).unwrap();
                            let reach = &v.reach;
                            let all: f64 = reach[1 - p].iter().map(|&x| x as f64).sum();
                            let met = |h: usize| {
                                let (a, b) = g.t.hands[p][h];
                                if v.board.contains(&a) || v.board.contains(&b) {
                                    return 0.0;
                                }
                                g.t.hands[1 - p].iter().zip(&reach[1 - p]).filter(|((c, d), _)| ![a, b].contains(c) && ![a, b].contains(d)).map(|(_, &x)| x as f64).sum::<f64>() / all
                            };
                            g.node_hand_values(path, p, true).unwrap().0.into_iter().enumerate().map(|(h, x)| x * met(h)).collect::<Vec<f64>>()
                        })
                    };
                    let was: Vec<_> = pieces.iter().map(|(path, ..)| worst(&g, path)).collect();
                    for (path, list, _) in &pieces {
                        for (piece, of) in list {
                            g.put_back(path, piece, *of).unwrap();
                        }
                    }
                    for ((path, _, pot), was) in pieces.iter().zip(&was) {
                        after += g.gains_at(path).unwrap().gain.iter().cloned().fold(0.0, f64::max) / pot;
                        for (x, y) in worst(&g, path).iter().flatten().zip(was.iter().flatten()).filter(|(x, y)| x.is_finite() && y.is_finite()) {
                            more = more.max((x - y) / pot);
                        }
                    }
                    let now = g.exploitability_per_player().map(|x| x / unit);
                    let k = cards.len() as f64;
                    println!("{} | {n} | {line} ({}) | {what} | {:.3} {:.3} | {:.3} {:.3} | {:.3} | {:.3} | {more:.2} | {} {:.0}", s.name, cards.len(), before[0], before[1], now[0], now[1], here / k, after / k, iters as f64 / k, ms / k);
                    g.go_back("r:0", solved_hand).unwrap();
                }
            }
        }
    }
}
