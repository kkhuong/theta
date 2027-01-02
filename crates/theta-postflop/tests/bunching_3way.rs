//! Bunching with three players in the pot: a checked-down turn's EVs from the definition (every deal of three hands and a
//! river, weighted by the folded players' chance of missing the cards), and suit-reduced answers written out on the full
//! tree, whose gain there is what they are worth in the game itself. Chip EV; the pot is dead money (no ante modelled).

use theta_runtime::error::Error;
use std::sync::Arc;
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::parse_board;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::{combo_cards_table, Kind};
use theta_postflop::method::CfrVariant;
use theta_postflop::multiway::solver::{build_without_sums, Game};
use theta_postflop::multiway::tree::{Node, TreeConfig, UNIT};
use theta_postflop::tree::StreetSizes;
use theta_postflop::range::Range;

struct Chips;

impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn game(board: &str, menus: [StreetSizes; 3], ranges: [&str; 3], iso: bool, sixteen: bool) -> Game {
    let u = |x: f64| (x * UNIT as f64).round() as i64;
    let stacks = vec![u(60.0); 3];
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: u(10.0),
        stacks: stacks.clone(),
        menus: vec![menus; 3],
        cap: 1,
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: Default::default(),
        round_to: UNIT,
        chip: UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [iso; 6],
    };
    let payoff = PayoffModel { value: Arc::new(Chips), seat: vec![0, 1, 2], behind: stacks, pot: u(10.0), before: Default::default(), rake: None, baseline: vec![60.0; 3] };
    let ranges: Vec<Vec<f32>> = ranges.iter().map(|r| Range::parse(r).unwrap().0).collect();
    Game::new_with(cfg, &ranges, &payoff, Kind::Fast, 8 << 30, Some(sixteen)).unwrap()
}

fn menu(bet: &[f64]) -> StreetSizes {
    StreetSizes { bet: bet.to_vec(), raise: vec![], allin: false, ..Default::default() }
}

fn folds() -> Vec<Range> {
    default_folded("8max", &["CO", "BTN", "BB"], 60.0).unwrap().0.into_iter().map(|f| f.1).collect()
}

fn bunched(g: &mut Game, board: &str) {
    let folds = folds();
    let b = Bunching::build(&folds, &parse_board(board).unwrap(), BunchingMethod::Marginal, Counting::Sampled(500_000)).unwrap();
    g.set_bunching(folds.len(), &|dead| b.rho_mask(dead)).unwrap();
}

#[test]
fn a_checked_down_turn_is_the_definition() {
    let board = "Kh9h5d2d";
    let ranges = ["AA,KQs,77,T9s", "KK,AQs,98s,55", "QQ,AJs,65s,KTs"];
    let mut g = game(board, [menu(&[]), menu(&[]), menu(&[])], ranges, true, false);
    bunched(&mut g, board);
    let folds = folds();
    let b = Bunching::build(&folds, &parse_board(board).unwrap(), BunchingMethod::Marginal, Counting::Sampled(500_000)).unwrap();
    let cc = combo_cards_table();
    let root = g.ctx.board_mask;
    let mask = |c: u16| 1u64 << cc[c as usize].0 | 1 << cc[c as usize].1;
    let weight = |bd: u64, m: [u64; 3]| {
        let rb = b.rho_mask(bd);
        m.iter().map(|&h| b.rho_mask(bd | h) / rb).product::<f64>() * rb
    };
    let boards: Vec<(u64, Vec<u8>)> = (0..52u8)
        .filter(|&r| root & 1 << r == 0)
        .map(|r| (root | 1 << r, (0..52).filter(|&c| (root | 1 << r) & 1u64 << c != 0).collect()))
        .collect();
    let strength = |bd: &[u8], c: u16| {
        let mut s = bd.to_vec();
        s.extend([cc[c as usize].0, cc[c as usize].1]);
        theta_postflop::eval::eval(&s)
    };
    let st: Vec<[Vec<u32>; 3]> = boards
        .iter()
        .map(|(m, bd)| [0, 1, 2].map(|p| g.ctx.hands[p].iter().map(|&h| if mask(h) & m != 0 { 0 } else { strength(bd, h) }).collect()))
        .collect();
    let (mut won, mut all) = ([0.0; 3], 0.0);
    for (i, &a) in g.ctx.hands[0].iter().enumerate() {
        for (j, &bb) in g.ctx.hands[1].iter().enumerate() {
            for (k, &c) in g.ctx.hands[2].iter().enumerate() {
                let m = [mask(a), mask(bb), mask(c)];
                if (m[0] | m[1] | m[2] | root).count_ones() != 10 {
                    continue;
                }
                let w = [g.ctx.init[0][i], g.ctx.init[1][j], g.ctx.init[2][k]].iter().map(|&x| x as f64).product::<f64>();
                all += w * weight(root, m);
                for ((bm, _), s) in boards.iter().zip(&st) {
                    if (m[0] | m[1] | m[2]) & bm == 0 {
                        let s = [s[0][i], s[1][j], s[2][k]];
                        let top = *s.iter().max().unwrap();
                        let n = s.iter().filter(|&&x| x == top).count() as f64;
                        // 52 less the board and three hands: 42 rivers.
                        let x = w * weight(*bm, m) * 10.0 / n / 42.0;
                        (0..3).for_each(|p| won[p] += if s[p] == top { x } else { 0.0 });
                    }
                }
            }
        }
    }
    let ev = g.ev();
    eprintln!("EV {ev:?}, by hand {:?}; sum {}", won.map(|x| x / all), ev.iter().sum::<f64>());
    for p in 0..3 {
        assert!((ev[p] - won[p] / all).abs() < 2e-5, "player {p}: {} by hand {}", ev[p], won[p] / all);
    }
    g.clear_bunching();
    assert!((g.ev()[0] - ev[0]).abs() > 1e-3, "bunching moves the EV");
}

/// The rows of `from` (a reduced tree's node, read through the suit swaps `perm`: a hand of ours -> its hand there) into `to`.
fn write_out(from: &Node, to: &mut Node, perm: &[Vec<u32>], ctx: &theta_postflop::multiway::solver::Ctx, back: &dyn Fn(u8) -> u8) {
    match (from, to) {
        (Node::Action(a), Node::Action(b)) => {
            let p = a.player;
            let n = perm[p].len();
            let (r, s) = a.state();
            b.update(|r2, s2| {
                for (src, dst) in [(&r[..], r2), (&s[..], s2)] {
                    for (i, d) in dst.iter_mut().enumerate() {
                        let h = perm[p][i % n];
                        *d = if h == u32::MAX { 0.0 } else { src[i / n * n + h as usize] };
                    }
                }
            });
            a.children.iter().zip(b.children.iter_mut()).for_each(|(x, y)| write_out(x, y, perm, ctx, back));
        }
        (Node::Chance(a), Node::Chance(b)) => {
            let cards = b.cards.to_vec();
            for (i, &card) in cards.iter().enumerate() {
                // The card in the reduced node's frame, built there or a twin's.
                let c = back(card);
                if let Some(k) = a.cards.iter().position(|&x| x == c) {
                    write_out(&a.children[k], &mut b.children[i], perm, ctx, back);
                } else {
                    let &(_, k, sw) = a.iso.iter().find(|x| x.0 == c).expect("a card built or left out");
                    let swapped: Vec<Vec<u32>> = perm
                        .iter()
                        .enumerate()
                        .map(|(p, v)| v.iter().map(|&h| if h == u32::MAX { h } else { ctx.perm[p][sw as usize][h as usize] }).collect())
                        .collect();
                    let next = move |x: u8| theta_postflop::multiway::tree::swap_card(back(x), sw as usize);
                    write_out(&a.children[k as usize], &mut b.children[i], &swapped, ctx, &next);
                }
            }
        }
        (Node::Terminal(_), Node::Terminal(_)) => {}
        _ => panic!("two shapes of tree"),
    }
}

/// `BUNCHING_LONG=1`: every kind of board, longer, and without bunching beside it.
#[test]
fn reduced_3way_answers_hold_on_the_full_tree() {
    let long = std::env::var("BUNCHING_LONG").is_ok();
    let turn = ["99-77,AJs-A9s,KTs+,QJs,T9s", "TT-88,AQs-ATs,KJs+,QTs+,98s", "JJ-99,AJs,KQs,QJs,JTs,87s"];
    let flop = ["99,AJs,KTs,T9s", "TT,AQs,KJs,98s", "JJ,ATs,KQs,87s"];
    let mut cases = vec![("Kh9h5d2d", turn), ("8h8d3c3s", turn)];
    if long {
        cases.extend([("Ks7h2dKc", turn), ("Qh7h5h", flop), ("Kh9h5d", flop), ("7c7d5h", flop), ("6s6d6h", flop), ("9h8h4h2d", turn)]);
    }
    for (board, ranges) in cases {
        let menus = if board.len() == 6 { [menu(&[]), menu(&[75.0]), menu(&[75.0])] } else { [menu(&[]), menu(&[66.0]), menu(&[75.0])] };
        let iters = if long { 500 } else { 60 };
        for storage in ["f32", "16bit", "low_memory"] {
            for on in if long { &[false, true][..] } else { &[true][..] } {
                let on = *on;
                let make = |iso: bool| {
                    let mut g = match storage {
                        "low_memory" => {
                            let mut g = build_without_sums(|| game(board, menus.clone(), ranges, iso, false));
                            g.set_last_iterate();
                            g
                        }
                        s => game(board, menus.clone(), ranges, iso, s == "16bit"),
                    };
                    g.algorithm = CfrVariant::parse("dcfr").unwrap();
                    if on {
                        bunched(&mut g, board);
                    }
                    g
                };
                let (mut red, mut full) = (make(true), make(false));
                for _ in 0..iters {
                    red.iterate();
                    full.iterate();
                }
                let pot = 10.0;
                let gain = |g: &Game| g.exploitability().1.iter().fold(0.0, |m: f64, &x| m.max(x)) / pot * 100.0;
                let (said, own) = (gain(&red), gain(&full));
                let id: Vec<Vec<u32>> = red.ctx.hands.iter().map(|h| (0..h.len() as u32).collect()).collect();
                let mut out = make(false);
                write_out(&red.root, &mut out.root, &id, &red.ctx, &|c| c);
                let truth = gain(&out);
                eprintln!("{board} {storage} {}: reported {said:.4} %, true {truth:.4} %, the full tree's own {own:.4} %", if on { "bunching" } else { "none" });
                assert!((said - truth).abs() < 0.01 + 0.05 * said, "{board} {storage} bunching {on}: reported {said} % of the pot, true {truth} %");
            }
        }
    }
}
