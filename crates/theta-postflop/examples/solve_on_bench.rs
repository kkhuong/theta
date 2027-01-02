//! What solving a part of a solved hand on its own does to the whole hand (docs/design/solve_on_from_here_2027-01-01.md): how exact the whole hand is
//! for each player before and after every turn (or river) behind one line was solved again from there, with the ranges as they come and guarded.
//!
//! `cargo run --release -p theta-postflop --example solve_on_bench -- [spot] [iterations of the hand] [every n-th card]`
//!
//! With `sizes` first: another bet size for OOP tried at one decision after a deal (the ranges those of the hand without it), against the whole hand solved
//! with the size at that decision on every card, `-- sizes [spot] [iterations] [every n-th card] [size] [everywhere] [one-size]` (everywhere: the
//! whole hand has the size at every bet of that street, for both players, as somebody adds it to the sizes; one-size: the tree has one river bet, 66 %, not two): how often the size is bet, and OOP's EV there.
//!
//! With `far` first: how far off OOP's EV is by how far the size is from the one bet of the tree, `-- far [spot] [every n-th card] [no-all-in] [here]`: a line for
//! each size of the tree and each tried, the whole hand with the size at every bet of the river (here: at this one decision alone).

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
const CALLER: [&str; 2] = ["22+,A2s+,KTs+,QTs+,JTs,T9s,98s,AJo+,KQo", "55+,A8s+,K9s+,Q9s+,J9s+,T8s+,97s+,ATo+,KJo+"];
const RIVER: [f64; 2] = [33.0, 75.0];
const TIGHT: [&str; 2] = ["QQ-88,AQs-ATs,KQs,KJs,QJs,JTs,T9s,AQo", "AA-TT,AKs-AJs,A5s,A4s,KQs,AKo,AQo"];

const SPOTS: &[Spot] = &[
    Spot { name: "flop-turn", board: "Ks7h2d", pot: 55.0, stack: 225.0, ranges: WIDE, icm: None, lines: &["r:0:c:c", "r:0:c:b36:c"] },
    Spot { name: "flop-turn-deep", board: "Th9h4c", pot: 55.0, stack: 900.0, ranges: TIGHT, icm: None, lines: &["r:0:c:c", "r:0:b36:c"] },
    Spot { name: "turn-river", board: "Qs8h3dTc", pot: 100.0, stack: 300.0, ranges: WIDE, icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-short", board: "As9d5d2c", pot: 200.0, stack: 150.0, ranges: WIDE, icm: None, lines: &["r:0:c:c"] },
    Spot { name: "turn-river-icm", board: "Jh8s4s2d", pot: 100.0, stack: 250.0, ranges: WIDE, icm: Some((&[400.0, 120.0], &[50.0, 30.0, 20.0])), lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-small", board: "AhKdQs7c", pot: 100.0, stack: 200.0, ranges: ["JTs,AKs,QQ,A5s,98s", "AA,KQs,JJ,T9s,A4s"], icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-flushes", board: "Kh9h5d2d", pot: 100.0, stack: 250.0, ranges: CALLER, icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-low", board: "7s6s2hQd", pot: 100.0, stack: 400.0, ranges: WIDE, icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-tight", board: "Ac8d3hJs", pot: 100.0, stack: 150.0, ranges: TIGHT, icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-paired", board: "TdTs4c6h", pot: 100.0, stack: 300.0, ranges: CALLER, icm: None, lines: &["r:0:c:c", "r:0:b66:c"] },
    Spot { name: "turn-river-dry", board: "Kh7d2c9s", pot: 100.0, stack: 300.0, ranges: CALLER, icm: None, lines: &["r:0:c:c"] },
    Spot { name: "turn-river-ace", board: "Ac8h5d2s", pot: 100.0, stack: 300.0, ranges: CALLER, icm: None, lines: &["r:0:c:c"] },
];

/// `river`: the bets of the river, % of the pot.
fn game(s: &Spot, river: &[f64], runout: RunoutSizes, allin: bool) -> Game {
    let mut cfg = TreeConfig { board: parse_board(s.board).unwrap(), pot: s.pot, eff_stack: s.stack, cap: 3, runout, ..Default::default() };
    for sizes in &mut cfg.sizes {
        for (st, at) in sizes.iter_mut().enumerate().skip(s.board.len() / 2 - 3) {
            let bets = if st < 2 { &[66.0] } else { river };
            *at = StreetSizes { bet: bets.to_vec(), raise: vec![60.0], reraise: vec![], donk: None, allin };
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
    let left = piece.solve(target, cap, 25, &|| false).unwrap();
    (piece, left)
}

/// How often OOP bets `token` at `path`, and his EV there, % of the pot there.
fn bet_and_ev(g: &Game, path: &str, token: &str, unit: f64) -> (f64, f64) {
    let (_, rows) = g.strategy_at(path).unwrap();
    let reach = &g.walk_path(path).unwrap().reach[0];
    let at = g.children_at(path).unwrap().iter().position(|t| t == token).unwrap();
    let bet = theta_postflop::settle::range_frequencies(&rows, reach)[at];
    let (ev, deals) = g.node_hand_evs(path, 0).unwrap();
    let met = || ev.iter().zip(&deals).filter(|(_, &d)| d > 0.0);
    (100.0 * bet, met().map(|(e, d)| e * d).sum::<f64>() / met().map(|(_, d)| d).sum::<f64>() / unit * 100.0)
}

fn sizes(only: &str, iterations: u32, every: usize, asked: Option<f64>, everywhere: bool, river: &[f64]) {
    println!("spot | line:card | size | bet %: tried, in the whole hand | OOP's EV % of the pot: without, tried, in the whole hand | the two hands exact to %");
    for s in SPOTS.iter().filter(|s| only == "all" || s.name == only) {
        let line = s.lines[0];
        // (Nothing was put in on the way: the pot is the starting pot. A short stack would be all-in with the larger size.)
        let size = asked.unwrap_or(if s.stack < 1.5 * s.pot { 50.0 } else { 125.0 });
        let street = s.board.len() / 2 - 2;
        let menu = |bets: &[f64]| StreetSizes { bet: bets.to_vec(), raise: vec![60.0], reraise: vec![], donk: None, allin: true };
        let base: &[f64] = if street < 2 { &[66.0] } else { river };
        let rule = RunoutRule { street, cards: vec![], line: (!everywhere).then(|| vec!["c".into(), "c".into()]), spr: None, sizes: [true, everywhere].map(|has| has.then(|| menu(&[base, &[size]].concat()))) };
        let mut hands = [RunoutSizes::default(), RunoutSizes { rules: vec![rule] }].map(|r| game(s, river, r, true));
        hands.iter_mut().for_each(|g| (0..iterations).for_each(|_| g.iterate()));
        let [without, with] = &hands;
        let unit = worth(without, s);
        let exact = [without, with].map(|g| g.exploitability_per_player().into_iter().fold(0.0, f64::max) / unit * 100.0);
        let mut apart = [vec![], vec![]];
        for card in without.children_at(line).unwrap().iter().step_by(every) {
            let path = format!("{line}:{card}");
            if without.own_path(&path).unwrap() != path {
                continue; // (As its twin.)
            }
            let mut part = without.cut_out(&path, &[size], Entrance::AsTheyCome).unwrap();
            if let Some((others, payouts)) = s.icm {
                part.game.set_icm([s.stack, s.stack], others, payouts).unwrap();
            }
            part.solve(0.0005 * unit, 2000, 25, &|| false).unwrap();
            let token = format!("b{}", theta_postflop::tree::fmt_chips((size * s.pot / 100.0).round()));
            let (tried, ev) = bet_and_ev(&part.game, "r:0", &token, unit);
            let (whole, ev_whole) = bet_and_ev(with, &path, &token, unit);
            let (_, ev_without) = bet_and_ev(without, &path, "c", unit);
            apart[0].push((ev - ev_whole).abs());
            apart[1].push((tried - whole).abs());
            println!("{} | {line}:{card} | {size} | {tried:.1} {whole:.1} | {ev_without:.2} {ev:.2} {ev_whole:.2} | {:.2} {:.2}", s.name, exact[0], exact[1]);
        }
        let cards = apart[0].len();
        let [ev, used] = apart.map(|mut x| {
            x.sort_by(f64::total_cmp);
            format!("{:.1} at the middle card, {:.1} at the worst", x[x.len() / 2], x[x.len() - 1])
        });
        println!("{} | {} cards | apart: EV {ev}, % of the pot; how often the size is bet {used}, points", s.name, cards);
    }
}

/// Solved until no player can win more than 0.05 % of the pot, or for 3000 iterations.
fn exact(mut g: Game, unit: f64) -> Game {
    for _ in 0..60 {
        (0..50).for_each(|_| g.iterate());
        if g.exploitability_per_player().into_iter().fold(0.0, f64::max) < 0.0005 * unit {
            break;
        }
    }
    g
}

fn far(only: &str, every: usize, allin: bool, here: bool) {
    println!("spot | the tree's bet | tried | times as large or small | EV said less EV in the whole hand, % of the pot: lowest, middle, highest | most said to be won by it, and then in the whole hand");
    for s in SPOTS.iter().filter(|s| s.board.len() == 8 && s.icm.is_none() && (only == "all" || s.name == only)) {
        let line = s.lines[0];
        for tree in [10.0, 25.0, 50.0, 100.0, 250.0] {
            let without = exact(game(s, &[tree], RunoutSizes::default(), allin), s.pot);
            for size in [10.0, 25.0, 50.0, 75.0, 125.0, 200.0].into_iter().filter(|x| *x != tree && x * s.pot < 90.0 * s.stack) {
                let with = if here {
                    let menu = StreetSizes { bet: vec![tree, size], raise: vec![60.0], reraise: vec![], donk: None, allin };
                    let rule = RunoutRule { street: 2, cards: vec![], line: Some(vec!["c".into(), "c".into()]), spr: None, sizes: [Some(menu), None] };
                    game(s, &[tree], RunoutSizes { rules: vec![rule] }, allin)
                } else {
                    game(s, &[tree, size], RunoutSizes::default(), allin)
                };
                let with = exact(with, s.pot);
                let mut rows: Vec<[f64; 3]> = vec![];
                for card in without.children_at(line).unwrap().iter().step_by(every) {
                    let path = format!("{line}:{card}");
                    if without.own_path(&path).unwrap() != path {
                        continue; // (As its twin.)
                    }
                    let mut part = without.cut_out(&path, &[size], Entrance::AsTheyCome).unwrap();
                    part.solve(0.0005 * s.pot, 2000, 25, &|| false).unwrap();
                    let ev = |g: &Game, path: &str| bet_and_ev(g, path, "c", s.pot).1;
                    let (was, said, whole) = (ev(&without, &path), ev(&part.game, "r:0"), ev(&with, &path));
                    rows.push([said - whole, said - was, whole - was]);
                }
                rows.sort_by(|a, b| a[0].total_cmp(&b[0]));
                let most = rows.iter().max_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
                let times = (size / tree).max(tree / size);
                println!("{} | {tree} | {size} | {times:.2} | {:.2} {:.2} {:.2} | {:.2} {:.2}", s.name, rows[0][0], rows[rows.len() / 2][0], rows[rows.len() - 1][0], most[1], most[2]);
            }
        }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "sizes") {
        args.remove(0);
        let number = |i: usize, other: usize| args.get(i).map_or(other, |x| x.parse().unwrap());
        let has = |word: &str| args.iter().any(|a| a == word);
        return sizes(args.first().map_or("all", |s| s.as_str()), number(1, 400) as u32, number(2, 8), args.get(3).map(|x| x.parse().unwrap()), has("everywhere"), if has("one-size") { &[66.0] } else { &RIVER });
    }
    if args.first().is_some_and(|a| a == "far") {
        return far(args.get(1).map_or("all", |s| s.as_str()), args.get(2).map_or(4, |x| x.parse().unwrap()), !args.iter().any(|a| a == "no-all-in"), args.iter().any(|a| a == "here"));
    }
    let only = args.first().map_or("", |s| s.as_str());
    let its: Vec<u32> = args.get(1).map_or(vec![20, 100, 400], |x| vec![x.parse().unwrap()]);
    let every = args.get(2).map_or(1, |x| x.parse::<usize>().unwrap());
    println!("spot | its | line | entrance | whole before oop ip % | whole after oop ip % | here before (mean of cards) | here after | largest more for a hand, % | its, ms a card");
    for s in SPOTS.iter().filter(|s| only.is_empty() || only == "all" || s.name == only) {
        for &n in &its {
            let mut g = game(s, &RIVER, RunoutSizes::default(), true);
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
                        here += at.gain.unwrap().iter().cloned().fold(0.0, f64::max) / pot;
                        let t = Instant::now();
                        let target = 0.05 * pot;
                        let list = if guards {
                            (0..2).map(|p| { let (x, _) = solved(&g, &path, Entrance::Guarded { player: p }, target, 1000); x }).collect::<Vec<_>>()
                        } else {
                            vec![solved(&g, &path, Entrance::AsTheyCome, target, 1000).0]
                        };
                        ms += t.elapsed().as_secs_f64() * 1e3;
                        iters += list.iter().map(CutOut::iterations).max().unwrap();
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
                        list.iter().for_each(|piece| g.put_back(path, piece).unwrap());
                    }
                    for ((path, _, pot), was) in pieces.iter().zip(&was) {
                        after += g.gains_at(path).unwrap().gain.unwrap().iter().cloned().fold(0.0, f64::max) / pot;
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
