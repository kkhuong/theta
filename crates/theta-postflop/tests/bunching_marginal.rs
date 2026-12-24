//! The marginal bunching method against its definition, by an evaluator that shares nothing with the solver's terminals:
//! the folded players' hands dealt one by one, each pair of live hands weighed on each board, EVs and best responses
//! summed pair by pair (chips, rake, ICM, a nodelock, 16-bit and compact storage). And reduced (suit-isomorphic)
//! answers written out on the full tree: what they are worth in the game itself, on every kind of board and storage.
//! Pots are dead money at the root (no ante is modelled).

use std::collections::HashMap;
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod};
use theta_postflop::cards::{card_str, combo_index, parse_board, Card};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_16bit, build_compact_with, build_without_sums, CompactLevers, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const FOLDS: [&str; 2] = ["22-55,A2o-A5o,K7o,Q9s,T8o,54s", "33,66:0.5,K2s-K6s,J7o,98o:0.25,A4s"];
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
    deals: Deals,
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

    fn weight(&mut self, board: u64, h: (Card, Card), o: (Card, Card)) -> f64 {
        let rb = self.deals.rho(board);
        self.deals.rho(board | mask(h)) * self.deals.rho(board | mask(o)) / rb
    }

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
            j.weight(full, h, o) * (j.pays)(p, inv, won, folder.is_some())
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

fn check(name: &str, g: &mut Game, pays: Pays, unit: f64, sums_to: Option<f64>, locked: Vec<bool>) {
    let flop = g.cfg.board[..3].iter().fold(0u64, |m, &c| m | 1 << c);
    let folds: Vec<Range> = FOLDS.iter().map(|f| Range::parse(f).unwrap()).collect();
    g.set_bunching(&Bunching::new(&folds, &g.cfg.board, BunchingMethod::Marginal).unwrap()).unwrap();
    for _ in 0..40 {
        g.iterate();
    }
    let gains = g.exploitability_per_player();
    let ((mean, br), ev) = (g.exploitability_fast(), g.ev_fast());
    g.expand_isomorphic();
    let hand = [0, 1].map(|p| g.hand_evs_fast(p));
    let mut j = Judge { g, deals: Deals::new(&folds, flop), pays, locked };
    let (e, b, h) = j.answer();
    eprintln!("{name}: EV {ev:?}, by hand {e:?}; best responses {br:?}, {b:?}; EV sum {:.5}", e[0] + e[1]);
    let tol = 2e-5 * unit;
    for p in 0..2 {
        assert!((ev[p] - e[p]).abs() < tol, "{name}: EV {ev:?}, by hand {e:?}");
        assert!((br[p] - b[p]).abs() < tol, "{name}: best response {br:?}, by hand {b:?}");
        assert!((gains[p] - (b[p] - e[p])).abs() < tol, "{name}: gain {gains:?}, by hand {}", b[p] - e[p]);
        for (x, y) in hand[p].iter().zip(&h[p]) {
            assert!((x - y).abs() < 10.0 * tol, "{name}: a hand's EV {x}, by hand {y}");
        }
    }
    assert!((mean - (b[0] - e[0] + b[1] - e[1]) / 2.0).abs() < tol, "{name}: reported gain {mean}");
    if let Some((sum, off)) = sums_to.map(|s| (s, e[0] + e[1] - s)) {
        assert!(off.abs() < 1e-3 * sum, "{name}: the EVs sum to {} of {sum}", e[0] + e[1]);
    }
}

#[test]
fn marginal_bunching_is_its_definition() {
    let r = || [Range::parse(OOP).unwrap(), Range::parse(IP).unwrap()];
    let build = |board: &str, bets: &[f64]| {
        let r = r();
        Game::with_options(config(board, bets), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap()
    };
    let plain = chips(0.0, 0.0);
    // On a river the only board is the root's: the EVs sum to the pot exactly.
    let mut g = build("Kh7d2c5s9h", &[50.0]);
    check("river", &mut g, &plain, 100.0, Some(100.0), vec![]);
    check("turn", &mut build("Kh7d2c5s", &[75.0]), &plain, 100.0, Some(100.0), vec![]);
    check("two-tone turn, reduced", &mut build("Kh9h5d2d", &[75.0]), &plain, 100.0, Some(100.0), vec![]);
    check("16-bit", &mut build_16bit(|| build("Kh7d2c5s9h", &[50.0])), &plain, 100.0, Some(100.0), vec![]);
    let mut g = build("Kh7d2c5s", &[75.0]);
    (g.rake_fraction, g.rake_cap) = (0.05, 8.0);
    check("rake", &mut g, &chips(0.05, 8.0), 100.0, None, vec![]);
    let (start, others, prizes) = ([150.0, 220.0], [300.0, 80.0], [50.0, 30.0, 20.0]);
    let mut g = build("Kh7d2c5s", &[75.0]);
    g.set_icm(start, &others, &prizes).unwrap();
    let tournament = |p: usize, inv: [f64; 2], won: f64, _: bool| {
        // A split pot pays the equity of the split stacks.
        let get = [if p == 0 { won } else { 1.0 - won }, if p == 0 { 1.0 - won } else { won }];
        let fin = [0, 1].map(|q| start[q] - inv[q] + get[q] * (100.0 + inv[0] + inv[1]));
        icm(&[fin[0], fin[1], others[0], others[1]], &prizes, p)
    };
    check("ICM turn", &mut g, &tournament, 50.0, None, vec![]);
    let mut g = build("Kh7d2c5s9h", &[50.0]);
    let (p, st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    let lock: Vec<f32> = (0..st.len()).map(|i| 1.0 + ((i / n + i % n) % 3) as f32).collect();
    let locked: Vec<bool> = (0..n).map(|h| h % 3 != 0).collect();
    g.lock_strategy("r:0", &lock, Some(&locked)).unwrap();
    check("nodelock", &mut g, &plain, 100.0, Some(100.0), locked);
}

/// Suit-reduced answers with the charts' folds (counted by sampling), written out on the full tree: the gain reported on the
/// reduced tree is the true one, on two-tone, monotone, paired, trips and rainbow boards in every storage, and as small as
/// the full tree's own. (3-way tournament solves failed this on 2026-12-24: rounding set suit twins apart.) `BUNCHING_LONG=1`: every kind
/// of board, longer, and without bunching beside it.
#[test]
fn reduced_answers_hold_on_the_full_tree() {
    let r = ["22+,A8s+,K9s+,QTs+,J9s+,T9s,98s,87s,ATo+,KJo+", "22-TT,A2s+,K8s+,Q9s+,J9s+,T8s+,97s+,86s+,A9o+,KTo+,QJo"].map(|x| Range::parse(x).unwrap());
    let folds: Vec<Range> = default_folded("8max", &["BTN", "BB"], 40.0).unwrap().0.into_iter().map(|f| f.1).collect();
    let long = std::env::var("BUNCHING_LONG").is_ok();
    let every = ["KhKd5h", "7c7d7h", "Kh9h5d", "Qh7h5h", "9h8h4h2d", "Kh9h5d2d", "8h8d3c3s", "Ks7h2d", "Ks7h2dKc", "JsTs9s8s"];
    let boards = if long { &every[..] } else { &["KhKd5h", "Kh9h5d2d", "8h8d3c3s"][..] };
    for &board in boards {
        let flop = board.len() == 6;
        let mut cfg = config(board, &[66.0]);
        if flop {
            for p in 0..2 {
                cfg.sizes[p][0] = StreetSizes { bet: vec![], raise: vec![], reraise: vec![], donk: None, allin: false };
                cfg.sizes[p][1] = StreetSizes { bet: vec![75.0], raise: vec![], reraise: vec![], donk: None, allin: false };
                cfg.sizes[p][2] = StreetSizes { bet: vec![75.0], raise: vec![], reraise: vec![], donk: None, allin: false };
            }
        }
        let b = Bunching::new(&folds, &cfg.board, BunchingMethod::Marginal).unwrap();
        let make = |storage: &str, isomorphic: bool, bunched: bool| {
            let build = || Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic }).unwrap();
            let mut g = match storage {
                "16bit" => build_16bit(build),
                "low_memory" => build_without_sums(build),
                "compact" => build_compact_with(CompactLevers::ON, build),
                _ => build(),
            };
            if matches!(storage, "low_memory" | "compact") {
                g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            }
            if bunched {
                g.set_bunching(&b).unwrap();
            }
            g
        };
        let iters = match (long, flop) {
            (true, true) => 150,
            (true, false) => 600,
            (false, true) => 30,
            (false, false) => 200,
        };
        let gain = |g: &Game| g.exploitability_per_player().iter().sum::<f64>() / 2.0;
        for storage in ["f32", "16bit", "low_memory", "compact"] {
            let mut line = format!("{board} {storage}:");
            for &bunched in if long { &[false, true][..] } else { &[true][..] } {
                let mut red = make(storage, true, bunched);
                for _ in 0..iters {
                    red.iterate();
                }
                let said = gain(&red);
                red.expand_isomorphic();
                let truth = gain(&red);
                line += &format!(" {} reported {said:.4} true {truth:.4}", if bunched { "bunching" } else { "none" });
                assert!((said - truth).abs() < 2e-3 + 0.02 * said, "{board} {storage} bunching {bunched}: reported {said} % of the pot, true {truth}");
            }
            eprintln!("{line}");
        }
    }
}
