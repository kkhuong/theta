#![allow(unused_imports, dead_code)]
// The marginal bunching method against its definition, by an evaluator that shares nothing with the solver's terminals:
// the folded players' hands dealt one by one, each pair of live hands weighed on each board, EVs and best responses
// summed pair by pair (chips, rake, ICM, a nodelock, 16-bit and compact storage). And reduced (suit-isomorphic)
// answers written out on the full tree: what they are worth in the game itself, on every kind of board and storage.
// Pots are dead money at the root (no ante is modelled).

use std::collections::HashMap;
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod};
use theta_postflop::cards::{card_str, combo_index, parse_board, Card};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_16bit, build_compact_with, build_without_sums, CompactLevers, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

#[allow(dead_code)] const FOLDS: [&str; 2] = ["22-55,A2o-A5o,K7o,Q9s,T8o,54s", "33,66:0.5,K2s-K6s,J7o,98o:0.25,A4s"];
const OOP: &str = "AA,KQ,77,T9s:0.5,65s,A5o";
const IP: &str = "KK,KJ:0.25,98s,55,AQs,J9o";

fn config(board: &str, bets: &[f64]) -> TreeConfig {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = StreetSizes { bet: bets.to_vec(), raise: vec![100.0], reraise: vec![], donk: None, allin: !bets.is_empty() };
        }
    }
    cfg
}

/// The folded players' chance of missing `dead` relative to random folded hands, dealt hand by hand.
struct Deals {
    hands: Vec<Vec<(u64, f64)>>,
    flop: u64,
    seen: HashMap<u64, f64>,
}

impl Deals {
    fn new(ranges: &[Range], flop: u64) -> Deals {
        let hands = ranges
            .iter()
            .map(|r| (0..52u8).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| (1u64 << a | 1 << b, r.0[combo_index(a, b)] as f64)).filter(|h| h.1 > 0.0).collect())
            .collect();
        Deals { hands, flop, seen: HashMap::new() }
    }

    fn ways(&self, used: u64, k: usize) -> f64 {
        let Some(h) = self.hands.get(k) else { return 1.0 };
        h.iter().filter(|(m, _)| m & used == 0).map(|&(m, w)| w * self.ways(used | m, k + 1)).sum()
    }

    fn rho(&mut self, dead: u64) -> f64 {
        if let Some(&x) = self.seen.get(&(dead & !self.flop)) {
            return x;
        }
        let pairs = |left: u32| (0..self.hands.len() as u32).map(|i| ((left - 2 * i) * (left - 2 * i - 1) / 2) as f64).product::<f64>();
        let d = dead & !self.flop;
        let x = self.ways(d | self.flop, 0) / self.ways(self.flop, 0) * pairs(49) / pairs(49 - d.count_ones());
        self.seen.insert(d, x);
        x
    }
}

/// What a terminal pays a player: (pot with both bets, his bet, won 1 / split 0.5 / lost 0, folded) -> units.
type Pays<'a> = &'a dyn Fn(usize, [f64; 2], f64, bool) -> f64;

struct Judge<'a> {
    g: &'a Game,
    table: &'a Table,
    pays: Pays<'a>,
    /// Hands of the root's player held to the locked strategy there.
    locked: Vec<bool>,
}

fn mask(h: (Card, Card)) -> u64 {
    1 << h.0 | 1 << h.1
}

impl Judge<'_> {
    /// Per hand of `p`: the sum over the other's compatible hands of reach x weights x payoff; `br`: `p` plays the best action.
    fn value(&mut self, node: &Node, path: &str, board: u64, p: usize, reach: &[f64], br: bool) -> Vec<f64> {
        let hands = [self.g.t.hands[0].clone(), self.g.t.hands[1].clone()];
        match node {
            Node::Fold { folder, invested, .. } => self.terminal(&hands, board, p, reach, *invested, Some(*folder)),
            Node::Showdown { invested, .. } => self.terminal(&hands, board, p, reach, *invested, None),
            Node::Action(a) => {
                let (q, st) = self.g.strategy_at(path).unwrap();
                assert_eq!(q, a.player);
                let tokens = self.g.children_at(path).unwrap();
                let n = hands[q].len();
                let mut out = (0..hands[p].len()).map(|h| if br && q == p && !(path == "r:0" && self.locked.get(h).is_some_and(|&l| l)) { f64::NEG_INFINITY } else { 0.0 }).collect::<Vec<f64>>();
                for (i, token) in tokens.iter().enumerate() {
                    let row = &st[i * n..(i + 1) * n];
                    let r: Vec<f64> = if q == p { reach.to_vec() } else { reach.iter().zip(row).map(|(x, &s)| x * s as f64).collect() };
                    let v = self.value(&a.children[i], &format!("{path}:{token}"), board, p, &r, br);
                    for (h, o) in out.iter_mut().enumerate() {
                        let free = path != "r:0" || !self.locked.get(h).is_some_and(|&l| l);
                        *o = match (q == p, br && free) {
                            (true, true) => o.max(v[h]),
                            (true, false) => *o + v[h] * row[h] as f64,
                            _ => *o + v[h],
                        };
                    }
                }
                out
            }
            Node::Chance(c) => {
                assert!(c.mirrors.is_empty(), "the judge reads full trees");
                let mut out = vec![0.0; hands[p].len()];
                for (&card, child) in c.cards.iter().zip(c.children().iter()) {
                    let r: Vec<f64> = reach.iter().zip(&hands[1 - p]).map(|(&x, &h)| if mask(h) & 1 << card != 0 { 0.0 } else { x }).collect();
                    let v = self.value(child, &format!("{path}:{}", card_str(card)), board | 1 << card, p, &r, br);
                    // 52 less the board and both hands.
                    let left = 48 - board.count_ones();
                    for ((o, x), &h) in out.iter_mut().zip(v).zip(&hands[p]) {
                        *o += if mask(h) & 1 << card != 0 { 0.0 } else { x / left as f64 };
                    }
                }
                out
            }
        }
    }

    fn weight(&mut self, board: u64, h: (Card, Card), o: (Card, Card)) -> f64 { self.table.at(board, &[mask(h), mask(o)]) }

    fn terminal(&mut self, hands: &[Vec<(Card, Card)>; 2], board: u64, p: usize, reach: &[f64], inv: [f64; 2], folder: Option<usize>) -> Vec<f64> {
        let cards: Vec<Card> = (0..52).filter(|c| board & 1 << c != 0).collect();
        let strength = |h: (Card, Card)| {
            let mut s = cards.clone();
            s.extend([h.0, h.1]);
            theta_postflop::eval::eval(&s)
        };
        let run = |j: &mut Self, full: u64, h: (Card, Card), o: (Card, Card)| {
            let won = match folder {
                Some(f) => (f != p) as u32 as f64,
                None => match strength(h).cmp(&strength(o)) {
                    std::cmp::Ordering::Greater => 1.0,
                    std::cmp::Ordering::Equal => 0.5,
                    std::cmp::Ordering::Less => 0.0,
                },
            };
            (if p == 0 { j.weight(full, h, o) } else { j.weight(full, o, h) }) * (j.pays)(p, inv, won, folder.is_some())
        };
        hands[p]
            .iter()
            .map(|&h| {
                if mask(h) & board != 0 {
                    return 0.0;
                }
                let mut s = 0.0;
                for (&o, &r) in hands[1 - p].iter().zip(reach) {
                    if r > 0.0 && mask(o) & (board | mask(h)) == 0 {
                        s += r * run(self, board, h, o);
                    }
                }
                s
            })
            .collect()
    }

    /// (EVs, best responses' values) of both players per dealt pair.
    fn answer(&mut self) -> ([f64; 2], [f64; 2], [Vec<f64>; 2]) {
        let g = self.g;
        let root = g.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
        let w = |p: usize| g.t.weights[p].iter().map(|&x| x as f64).collect::<Vec<_>>();
        let (w0, w1) = (w(0), w(1));
        let mut pairs = 0.0;
        let mut per = [vec![0.0; w0.len()], vec![0.0; w1.len()]];
        for (i, &h) in g.t.hands[0].iter().enumerate() {
            for (j, &o) in g.t.hands[1].iter().enumerate() {
                if mask(h) & mask(o) == 0 && (mask(h) | mask(o)) & root == 0 {
                    let x = self.weight(root, h, o);
                    pairs += w0[i] * w1[j] * x;
                    per[0][i] += w1[j] * x;
                    per[1][j] += w0[i] * x;
                }
            }
        }
        let mut all = [[0.0; 2]; 2];
        let mut hand = [vec![], vec![]];
        for p in 0..2 {
            let (own, opp) = if p == 0 { (&w0, &w1) } else { (&w1, &w0) };
            for br in [false, true] {
                let v = self.value(&g.root, "r:0", root, p, opp, br);
                all[br as usize][p] = v.iter().zip(own).map(|(x, w)| x * w).sum::<f64>() / pairs;
                if !br {
                    hand[p] = v.iter().zip(&per[p]).map(|(x, n)| if *n > 0.0 { x / n } else { 0.0 }).collect();
                }
            }
        }
        (all[0], all[1], hand)
    }
}

fn chips(rake: f64, cap: f64) -> impl Fn(usize, [f64; 2], f64, bool) -> f64 {
    move |p, inv, won, _| {
        // The part of the bigger bet nobody called goes back.
        let matched = 100.0 + 2.0 * inv[0].min(inv[1]);
        let taken = (rake * matched).min(cap);
        won * (100.0 + inv[0] + inv[1] - taken) - inv[p]
    }
}


/// Malmuth-Harville by the sum over finishing orders.
fn icm(stacks: &[f64], payouts: &[f64], who: usize) -> f64 {
    let total: f64 = stacks.iter().sum();
    let Some((&first, rest)) = payouts.split_first() else { return 0.0 };
    if total <= 0.0 {
        // Broke: the places left are shared.
        return payouts.iter().take(stacks.len()).sum::<f64>() / stacks.len() as f64;
    }
    (0..stacks.len())
        .filter(|&i| stacks[i] > 0.0)
        .map(|i| {
            stacks[i] / total
                * if i == who {
                    first
                } else {
                    let left: Vec<f64> = stacks.iter().enumerate().filter(|(k, _)| *k != i).map(|x| *x.1).collect();
                    icm(&left, rest, who - (i < who) as usize)
                }
        })
        .sum()
}


use theta_postflop::reference::checks::Rng;
use theta_postflop::reference::checks3::{Lock3, Spot3, Street3};
use theta_postflop::reference::multi::{Profile3, RNode3, RefGame3};
use theta_postflop::multiway::{showdown::Kind, solver::Algorithm, tree::{StreetMenu, UNIT}};
use theta_postflop::bunching::Counting;
use rayon::prelude::*;

/// Deals of the folded players around the flop, drawn one by one (a deal with a card twice is thrown away whole).
fn draw(folds: &[Range], flop: u64, n: usize) -> Vec<u64> {
    let t: Vec<(Vec<f64>, Vec<u64>)> = folds.iter().map(|r| { let mut c = 0.0; (0..52u8).flat_map(|a| (0..a).map(move |b| (a, b))).filter(|&(a, b)| r.0[combo_index(a, b)] > 0.0 && (1u64 << a | 1 << b) & flop == 0).map(|(a, b)| { c += r.0[combo_index(a, b)] as f64; (c, 1u64 << a | 1 << b) }).unzip() }).collect();
    (0..16u64).into_par_iter().flat_map_iter(|s| {
        let mut r = Rng(0x51ED_270B * (s + 3) | 1); for _ in 0..9 { r.next(); }
        let mut v = Vec::with_capacity(n / 16);
        while v.len() < n / 16 {
            let mut m = 0u64; let mut ok = true;
            for (c, h) in &t { let x = (r.next() >> 11) as f64 / (1u64 << 53) as f64 * c[c.len() - 1]; let h = h[c.partition_point(|&y| y <= x).min(c.len() - 1)]; if m & h != 0 { ok = false; break } m |= h; }
            if ok { v.push(m) }
        }
        v
    }).collect()
}
/// The true weight of the live hands together on every board, from the drawn deals.
struct Table { boards: HashMap<u64, Vec<f64>>, index: Vec<HashMap<u64, usize>> }
impl Table {
    fn new(deals: &[u64], k: usize, hands: &[Vec<u64>], root: u64, flop: u64) -> Table {
        let mut boards = vec![root]; let free: Vec<u64> = (0..52).map(|c| 1u64 << c).filter(|c| c & root == 0).collect();
        if root.count_ones() < 5 { boards.extend(free.iter().map(|c| root | c)); }
        if root.count_ones() == 3 { for (i, a) in free.iter().enumerate() { boards.extend(free[i + 1..].iter().map(|b| root | a | b)); } }
        let pairs = |left: u32| (0..k as u32).map(|i| ((left - 2 * i) * (left - 2 * i - 1) / 2) as f64).product::<f64>();
        let mut combos = vec![0u64]; for h in hands { combos = combos.iter().flat_map(|&m| h.iter().map(move |&x| if m == u64::MAX || m & x != 0 { u64::MAX } else { m | x })).collect(); }
        let total = deals.len() as f64;
        let boards = boards.par_iter().map(|&b| {
            let left: Vec<u64> = deals.iter().copied().filter(|d| d & b == 0).collect();
            (b, combos.iter().map(|&m| if m & b != 0 { 0.0 } else { let n: u32 = left.iter().map(|d| (d & m == 0) as u32).sum(); n as f64 / total * pairs(49) / pairs(49 - ((m | b) & !flop).count_ones()) }).collect())
        }).collect();
        Table { boards, index: hands.iter().map(|h| h.iter().enumerate().map(|(i, &m)| (m, i)).collect()).collect() }
    }
    fn at(&self, b: u64, h: &[u64]) -> f64 { let i = h.iter().zip(&self.index).fold(0, |i, (m, x)| i * x.len() + x[m]); self.boards[&b][i] }
}
const OPEN: &str = "22+,A2s+,K9s+,Q9s+,J9s+,T9s,98s,87s,ATo+,KJo+,QJo";
const CALL: &str = "22-JJ,A2s-AJs,K5s+,Q7s+,J8s+,T8s+,97s+,87s,76s,65s,A8o-AQo,KTo+,QTo+,JTo";
const BOARDS: [&str; 10] = ["Kh7d2c9s4d", "Ah8h3dJc6s", "9h8h7h2dKc", "8c8d3hQsAh", "KhKd7s2c9c", "7h7d7cAsTd", "Tc9c8d2h2s", "5d4c2hKsQd", "AhKdQc7h3s", "Js6s2sTh6d"];
/// Half of a range's hands at most `n`, spread evenly over it.
fn thin(r: &str, board: u64, n: usize) -> Range { let mut x = Range::parse(r).unwrap(); let live: Vec<usize> = (0..1326).filter(|&i| x.0[i] > 0.0 && mask(theta_postflop::cards::combo_cards(i)) & board == 0).collect(); let keep: std::collections::HashSet<usize> = (0..n.min(live.len())).map(|k| live[k * live.len() / n.min(live.len())]).collect(); for i in 0..1326 { if !keep.contains(&i) { x.0[i] = 0.0 } } x }
fn seats(n: usize, pot: &[&str]) -> Vec<Range> { default_folded("8max", pot, 40.0).unwrap().0.into_iter().filter(|x| n == 8 || !["U8", "U7"].contains(&x.0.as_str())).map(|x| x.1).collect() }

fn two(cards: usize, most: usize, draws: usize, boards: &[usize], payouts: bool) {
    for (i, &k) in boards.iter().enumerate() {
        let t0 = std::time::Instant::now();
        let bd = parse_board(&BOARDS[k][..2 * cards]).unwrap(); let m = |v: &[Card]| v.iter().fold(0u64, |m, &c| m | 1 << c); let (bm, flop) = (m(&bd), m(&bd[..3]));
        let stack = [50.0, 150.0, 400.0, 800.0][i % 4]; let table = if (i / 4) % 2 == 0 { 8 } else { 6 };
        let folds = seats(table, &["CO", "BB"]); let rs = [thin(CALL, bm, most), thin(OPEN, bm, most)];
        let deals = draw(&folds, flop, draws); let hs = [0, 1].map(|p| (0..1326).filter(|&x| rs[p].0[x] > 0.0).map(|x| mask(theta_postflop::cards::combo_cards(x))).collect::<Vec<_>>());
        let truth = Table::new(&deals, folds.len(), &hs, bm, flop);
        let (start, others, prizes) = ([stack + 50.0, stack + 120.0], [300.0, 80.0], [50.0, 30.0, 20.0]);
        for on in [false, true] {
            let mut cfg = config("Kh7d2c", &[75.0]); cfg.board = bd.clone(); cfg.eff_stack = stack;
            for p in 0..2 { for st in 0..3 { cfg.sizes[p][st].raise = vec![]; } }
            let mut g = Game::with_options(cfg, [&rs[0], &rs[1]], BuildOptions { compressed: false, isomorphic: false }).unwrap();
            if payouts { g.set_icm(start, &others, &prizes).unwrap(); }
            if on { g.set_bunching(&Bunching::build(&folds, &bd, BunchingMethod::Marginal, Counting::Auto).unwrap()).unwrap(); }
            for _ in 0..if cards == 3 { 150 } else { 400 } { g.iterate(); }
            let (ev, gains) = (g.ev_fast(), g.exploitability_per_player());
            let plain = chips(0.0, 0.0);
            let tour = |p: usize, inv: [f64; 2], won: f64, _: bool| { let get = [if p == 0 { won } else { 1.0 - won }, if p == 0 { 1.0 - won } else { won }]; let f = [0, 1].map(|q| start[q] - inv[q] + get[q] * (100.0 + inv[0] + inv[1])); icm(&[f[0], f[1], others[0], others[1]], &prizes, p) };
            // The pot's worth in prize money: the mean swing of winning it.
            let unit = if payouts { (0..2).map(|p| tour(p, [0.0; 2], 1.0, false) - tour(p, [0.0; 2], 0.0, false)).sum::<f64>() / 200.0 } else { 1.0 };
            let mut j = Judge { g: &g, table: &truth, pays: if payouts { &tour } else { &plain }, locked: vec![] }; let (e, b2, _) = j.answer();
            println!("TWO{} {} {table}-max behind {:.1} pots, {}x{} hands, {}: EV off {:+.3} {:+.3}; gain shown {:.3} {:.3}, true {:.3} {:.3} (% of the pot) [{:.0}s]", if payouts { " ICM" } else { "" }, &BOARDS[k][..2 * cards], stack / 100.0, hs[0].len(), hs[1].len(), if on { "marginal" } else { "no bunching" }, (ev[0] - e[0]) / unit, (ev[1] - e[1]) / unit, gains[0] / unit, gains[1] / unit, (b2[0] - e[0]) / unit, (b2[1] - e[1]) / unit, t0.elapsed().as_secs_f64());
        }
    }
}
/// 3-way with betting. The value of `p` per own hand: the others' hands weighed together with his on every board.
struct Three<'a> { rg: &'a RefGame3, pr: &'a Profile3, t: &'a Table, hs: Vec<Vec<u64>> }
impl Three<'_> {
    fn value(&self, ni: usize, board: &mut Vec<u8>, p: usize, reach: &[Vec<f64>], br: bool) -> Vec<f64> {
        let n = self.hs[p].len(); let (a, b) = ((p + 1) % 3, (p + 2) % 3);
        match &self.rg.nodes[ni] {
            RNode3::Term { key } => {
                let bm = board.iter().fold(0u64, |m, &c| m | 1 << c); let w = &self.t.boards[&bm]; let (n1, n2) = (self.hs[1].len(), self.hs[2].len());
                let live = key.folded.iter().filter(|x| !**x).count();
                let st: Vec<Vec<Option<u32>>> = (0..3).map(|q| self.rg.hands[q].iter().zip(&self.hs[q]).map(|(&h, m)| if key.folded[q] || m & bm != 0 { None } else if live > 1 { Some(self.rg.strength(board, h)) } else { Some(0) }).collect()).collect();
                let mut out = vec![0.0; n]; let mut h = [0usize; 3];
                for i in 0..n { h[p] = i; for x in 0..self.hs[a].len() { if reach[a][x] == 0.0 { continue } h[a] = x; for y in 0..self.hs[b].len() { h[b] = y; let r = reach[a][x] * reach[b][y]; if r == 0.0 { continue } let k = w[(h[0] * n1 + h[1]) * n2 + h[2]]; if k > 0.0 { out[i] += r * k * self.rg.values_with(key, &[st[0][h[0]], st[1][h[1]], st[2][h[2]]])[p]; } } } }
                out
            }
            RNode3::Chance { cards } => {
                let mut out = vec![0.0; n]; let prob = 1.0 / self.rg.deck_after(board.len());
                for &(c, kid) in cards { board.push(c); let v = self.value(kid, board, p, reach, br); board.pop(); for (i, o) in out.iter_mut().enumerate() { if self.hs[p][i] & 1 << c == 0 { *o += prob * v[i] } } }
                out
            }
            RNode3::Act { player, kids, .. } => {
                let q = *player; let nq = self.hs[q].len(); let mut out = vec![if br && q == p { f64::NEG_INFINITY } else { 0.0 }; n];
                for (k, &kid) in kids.iter().enumerate() {
                    let row = &self.pr.0[ni][k * nq..(k + 1) * nq]; let mut r = reach.to_vec(); if q != p { r[q].iter_mut().zip(row).for_each(|(x, s)| *x *= s) }
                    let v = self.value(kid, board, p, &r, br);
                    for i in 0..n { out[i] = if q != p { out[i] + v[i] } else if br { out[i].max(v[i]) } else { out[i] + row[i] * v[i] } }
                }
                out
            }
        }
    }
}

/// Random 3-way rivers, narrow and wide folds: `misdealt_share` against what the marginal method gets wrong. Prints CSV.
#[test] fn three_random() {
    let secs: u64 = std::env::var("SECS").ok().and_then(|x| x.parse().ok()).unwrap_or(60); let t0 = std::time::Instant::now();
    let mut r = Rng(std::env::var("SEED").ok().and_then(|x| x.parse().ok()).unwrap_or(5)); const R: &[u8] = b"23456789TJQKA";
    println!("kind,board,folded,folded_combos,live_oop,live_ip,behind_pots,misdealt,ev_off,gain_shown,gain_true,gain_hidden");
    while t0.elapsed().as_secs() < secs {
        let mut bd: Vec<Card> = vec![]; while bd.len() < 5 { let c = r.below(52) as Card; if !bd.contains(&c) { bd.push(c) } }
        let hot: Vec<usize> = (0..4).map(|i| if i < 2 { bd[r.below(5)] as usize / 4 } else { r.below(13) }).collect();
        let class = |r: &mut Rng, heat: f64| { let mut p = |r: &mut Rng| if r.chance(heat) { *r.pick(&hot) } else { r.below(13) }; let (a, b) = (p(r), p(r)); let t = format!("{}{}", R[a.max(b)] as char, R[a.min(b)] as char); if a == b { t } else { format!("{t}{}", r.pick(&["", "s", "o"])) } };
        let mut range = |r: &mut Rng, heat: f64, n: usize| Range::parse(&(0..n).map(|_| class(r, heat)).collect::<Vec<_>>().join(",")).unwrap();
        let (kind, most, heat) = *r.pick(&[("narrow", 6, 0.7), ("narrow", 6, 0.7), ("middle", 45, 0.4), ("wide", 200, 0.1)]);
        let folds: Vec<Range> = (0..1 + r.below(2)).map(|_| { let n = most / 6 + r.below(most); range(&mut r, heat, n) }).collect();
        let m = |v: &[Card]| v.iter().fold(0u64, |m, &c| m | 1 << c); let (bm, flop) = (m(&bd), m(&bd[..3]));
        let mut s = Spot3::random(r.next(), Street3::River, Lock3::None); s.rake = None; let stack = *r.pick(&[0.5, 1.5, 4.0, 8.0]);
        s.cfg.board = bd.clone(); s.cfg.pot = 10 * UNIT; s.cfg.stacks = vec![(stack * 10.0) as i64 * UNIT; 3]; s.cfg.cap = 1; s.cfg.round_to = 1;
        let menu = StreetMenu { bet: vec![75.0], raise: vec![], allin: false }; s.cfg.menus = vec![[menu.clone(), menu.clone(), menu]; 3];
        s.ranges = (0..3).map(|_| { let h = r.below(11) as f64 / 10.0; let n = 1 + r.below(8); let x = range(&mut r, h, n); let live: Vec<usize> = (0..1326).filter(|&i| x.0[i] > 0.0 && mask(theta_postflop::cards::combo_cards(i)) & bm == 0).collect(); let mut y = vec![0.0f32; 1326]; for k in 0..live.len().min(24) { y[live[k * live.len() / live.len().min(24)]] = 1.0 } y }).collect();
        if s.ranges.iter().any(|x| x.iter().all(|&w| w == 0.0)) { continue }
        let hs: Vec<Vec<u64>> = s.ranges.iter().map(|r| (0..1326).filter(|&x| r[x] > 0.0).map(|x| mask(theta_postflop::cards::combo_cards(x))).collect()).collect();
        let Ok(b) = Bunching::new(&folds, &bd, BunchingMethod::Marginal) else { continue };
        let truth = Table::new(&draw(&folds, flop, 60_000), folds.len(), &hs, bm, flop); let all: f64 = truth.boards[&bm].iter().sum(); if all <= 0.0 { continue }
        let live: Vec<Vec<((Card, Card), f32)>> = s.ranges.iter().map(|r| (0..1326).filter(|&x| r[x] > 0.0).map(|x| (theta_postflop::cards::combo_cards(x), 1.0)).collect()).collect();
        let share = theta_postflop::bunching::misdealt_share(&b, &bd, &[&live[0], &live[1], &live[2]]);
        let Ok(mut g) = s.game(Kind::Fast) else { continue }; g.algorithm = Algorithm::parse("dcfr").unwrap(); g.set_bunching(folds.len(), &|d| b.rho_mask(d));
        for _ in 0..200 { g.iterate(); }
        let (ev, gains) = g.exploitability(); let Ok((rg, pr)) = RefGame3::from_game(&g, None, s.cfg.pot) else { continue };
        let j = Three { rg: &rg, pr: &pr, t: &truth, hs: rg.hands.iter().map(|h| h.iter().map(|&x| mask(x)).collect()).collect() }; if j.hs != hs { continue }
        let unit = s.cfg.pot as f64 / 100.0; let ones: Vec<Vec<f64>> = hs.iter().map(|h| vec![1.0; h.len()]).collect();
        let v = |p: usize, br: bool| j.value(0, &mut bd.clone(), p, &ones, br).iter().sum::<f64>() / all / unit;
        let e = [0, 1, 2].map(|p| v(p, false)); let bs = [0, 1, 2].map(|p| v(p, true));
        let off = (0..3).map(|p| (ev[p] / unit - e[p]).abs()).fold(0.0, f64::max); let hidden = (0..3).map(|p| bs[p] - e[p] - gains[p] / unit).fold(0.0, f64::max);
        if !off.is_finite() || !hidden.is_finite() { continue }
        let mx = |f: &dyn Fn(usize) -> f64| (0..3).map(f).fold(0.0, f64::max);
        println!("{kind},{},{},{:.0},{},{},{stack},{share:.5},{off:.4},{:.4},{:.4},{hidden:.4}", bd.iter().map(|&c| card_str(c)).collect::<String>(), folds.len(), folds.iter().map(|f| f.combos() as f64).sum::<f64>() / folds.len() as f64, hs[0].len(), hs[1].len(), mx(&|p| gains[p] / unit), mx(&|p| bs[p] - e[p]));
    }
}
