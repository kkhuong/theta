//! What a node shows with bunching (`node_chip_evs`, `node_equity`) against a count of the deals: a second reader's check of
//! `node_values.rs` (2026-12-24). It shares nothing with the solver's walks nor with `bunching_marginal.rs`: for every pair of
//! live hands the betting below the node is played out with both average strategies, and each end is weighed by
//! - `exact`: the number of ways the folded players can be dealt around the board and both hands (the definition: worlds counted);
//! - `marginal`, `separable`: the formulas of theta-cards' `bunching` module docs, over the same counts.
//!
//! Rivers and turns, both players, nodes after a check, a bet and a dealt card, and folded ranges that hold cards the live hands
//! need: every ace gone (a hand that cannot be dealt has no EV and no weight), three of a rank gone. The pot is dead money
//! (100, no ante modelled), 150 behind.

use std::collections::HashMap;
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::{card_str, combo_index, parse_board, Card};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const POT: f64 = 100.0;

fn cards(h: (Card, Card)) -> u64 {
    1 << h.0 | 1 << h.1
}

/// Ways to deal the folded players' hands (weighted) around `dead`, and the same for random hands.
struct Folded {
    hands: Vec<Vec<(u64, f64)>>,
    seen: HashMap<u64, f64>,
}

impl Folded {
    fn new(ranges: &[&str]) -> Folded {
        let one = |r: &&str| {
            let r = Range::parse(r).unwrap();
            let mut v = vec![];
            for a in 0..52u8 {
                for b in 0..a {
                    let w = r.0[combo_index(a, b)] as f64;
                    if w > 0.0 {
                        v.push((cards((a, b)), w));
                    }
                }
            }
            v
        };
        Folded { hands: ranges.iter().map(one).collect(), seen: HashMap::new() }
    }

    fn ways(&mut self, dead: u64) -> f64 {
        fn deal(hands: &[Vec<(u64, f64)>], used: u64) -> f64 {
            match hands.split_first() {
                None => 1.0,
                Some((h, rest)) => h.iter().filter(|x| x.0 & used == 0).map(|x| x.1 * deal(rest, used | x.0)).sum(),
            }
        }
        if let Some(&w) = self.seen.get(&dead) {
            return w;
        }
        let w = deal(&self.hands, dead);
        self.seen.insert(dead, w);
        w
    }

    /// `ways` relative to random hands, 1 on `flop`.
    fn rho(&mut self, flop: u64, dead: u64) -> f64 {
        let random = |k: usize, dead: u64| {
            let left = 52 - dead.count_ones() as usize;
            (0..k).map(|i| ((left - 2 * i) * (left - 2 * i - 1)) as f64 / 2.0).product::<f64>()
        };
        let k = self.hands.len();
        self.ways(dead) / self.ways(flop) * random(k, flop) / random(k, dead)
    }
}

struct Count<'a> {
    g: &'a Game,
    f: Folded,
    flop: u64,
    method: BunchingMethod,
    /// Average strategy by path: (player, actions x hands).
    plays: HashMap<String, (usize, Vec<f32>)>,
}

impl Count<'_> {
    /// The weight of a pair of hands on a board.
    fn weight(&mut self, board: u64, x: (Card, Card), y: (Card, Card)) -> f64 {
        let flop = self.flop;
        if self.method == BunchingMethod::Exact {
            return self.f.rho(flop, board | cards(x) | cards(y));
        }
        let rb = self.f.rho(flop, board);
        if rb == 0.0 {
            return 0.0;
        }
        let mut w = self.f.rho(flop, board | cards(x)) * self.f.rho(flop, board | cards(y)) / rb;
        if self.method == BunchingMethod::Separable {
            let mut k = 1.0;
            for a in [x.0, x.1] {
                for b in [y.0, y.1] {
                    let (ra, rb1, rab) = (self.f.rho(flop, board | 1 << a), self.f.rho(flop, board | 1 << b), self.f.rho(flop, board | 1 << a | 1 << b));
                    k += if ra * rb1 > 0.0 { rab * rb / (ra * rb1) - 1.0 } else { 0.0 };
                }
            }
            w *= k;
        }
        w
    }

    /// Chips `p` ends with from the pot less what he put in, summed over the runouts by weight; `showdown`: no betting, the
    /// share of the pot won.
    fn play(&mut self, node: &Node, path: &str, board: u64, p: usize, i: [usize; 2]) -> f64 {
        let h = [self.g.t.hands[0][i[0]], self.g.t.hands[1][i[1]]];
        match node {
            Node::Action(a) => {
                let kids = self.g.children_at(path).unwrap();
                let g = self.g;
                let (q, st) = self.plays.entry(path.to_string()).or_insert_with(|| g.strategy_at(path).unwrap()).clone();
                let n = self.g.t.hands[q].len();
                let mut v = 0.0;
                for (k, token) in kids.iter().enumerate() {
                    let f = st[k * n + i[q]] as f64;
                    if f > 0.0 {
                        v += f * self.play(&a.children[k], &format!("{path}:{token}"), board, p, i);
                    }
                }
                v
            }
            Node::Chance(c) => {
                let gone = board | cards(h[0]) | cards(h[1]);
                let mut v = 0.0;
                for (&card, child) in c.cards.iter().zip(c.children()) {
                    if gone & 1 << card == 0 {
                        v += self.play(child, &format!("{path}:{}", card_str(card)), board | 1 << card, p, i);
                    }
                }
                v / (52 - gone.count_ones()) as f64
            }
            Node::Fold { folder, invested, .. } => {
                let won = if *folder == p { 0.0 } else { POT + invested[0] + invested[1] };
                self.weight(board, h[0], h[1]) * (won - invested[p])
            }
            Node::Showdown { invested, .. } => {
                let pot = POT + invested[0] + invested[1];
                self.weight(board, h[0], h[1]) * (share(board, h, p) * pot - invested[p])
            }
        }
    }

    fn showdowns(&mut self, board: u64, p: usize, i: [usize; 2]) -> (f64, f64) {
        let h = [self.g.t.hands[0][i[0]], self.g.t.hands[1][i[1]]];
        if board.count_ones() == 5 {
            let w = self.weight(board, h[0], h[1]);
            return (w * share(board, h, p), w);
        }
        let gone = board | cards(h[0]) | cards(h[1]);
        (0..52).filter(|c| gone & 1 << c == 0).fold((0.0, 0.0), |(a, b), c| {
            let (x, y) = self.showdowns(board | 1 << c, p, i);
            (a + x, b + y)
        })
    }
}

fn share(board: u64, h: [(Card, Card); 2], p: usize) -> f64 {
    let s = |x: (Card, Card)| theta_postflop::eval::eval(&(0..52u8).filter(|&c| (board | cards(x)) & 1 << c != 0).collect::<Vec<Card>>());
    let (a, b) = (s(h[p]), s(h[1 - p]));
    if a == b { 0.5 } else { (a > b) as u8 as f64 }
}

fn node_at<'a>(mut node: &'a Node, g: &Game, path: &str) -> &'a Node {
    let mut at = "r:0".to_string();
    for tok in path.trim_start_matches("r:0").split(':').filter(|t| !t.is_empty()) {
        node = match node {
            Node::Action(a) => &a.children[g.children_at(&at).unwrap().iter().position(|k| k == tok).unwrap_or_else(|| panic!("no {tok} at {at}"))],
            Node::Chance(c) => &c.children()[c.cards.iter().position(|&x| card_str(x) == tok).unwrap()],
            _ => panic!("{path}"),
        };
        at = format!("{at}:{tok}");
    }
    node
}

/// (board, folded ranges, the live ranges)
type Case = (&'static str, &'static [&'static str], [&'static str; 2]);

const CASES: [Case; 5] = [
    ("Kh7d2c5s9h", &["22+,A2+,K9+:0.5,Q8o,T9s", "33,66:0.5,K2s-K6s,J7o,98o:0.25,A4s"], ["AK,KQs,77,T9s:0.5,65s,A5o", "KK,KJ:0.25,98s,55,AQs,J8s"]),
    ("Kh7d2c5s", &["22+,A2+,K9+:0.5,Q8o,T9s", "33,66:0.5,K2s-K6s,J7o,98o:0.25,A4s"], ["AKs,KQs,77,T9s:0.5,65s", "KK,KJs:0.25,98s,A6s,Q8s"]),
    // Every ace folded: AK, A5 and AQ cannot be dealt.
    ("Kh7d2c5s9h", &["AA", "AA"], ["AK,KQs,77,T9s:0.5,65s,A5o", "KK,KJ:0.25,98s,55,AQs,J8s"]),
    ("Kh7d2c5s", &["AA", "AA"], ["AKs,KQs,77,T9s:0.5,65s", "KK,KJs:0.25,98s,A6s,Q8s"]),
    // Three folded, two of them holding queens: QQ cannot be dealt, one queen can (0) or not by who holds them.
    ("Kh9h5d2d", &["QQ,JTs", "QQ,87s", "AA,66"], ["AKs,QJs,99,QQ", "KQs,AA,T9s,66"]),
];

fn solved(case: &Case, method: BunchingMethod) -> Game {
    let s = |bet: f64| StreetSizes { bet: vec![bet], raise: vec![100.0], reraise: vec![], donk: None, allin: false };
    let menu = [s(33.0), s(66.0), s(75.0)];
    let cfg = TreeConfig { board: parse_board(case.0).unwrap(), pot: POT, eff_stack: 150.0, cap: 2, sizes: [menu.clone(), menu], ..Default::default() };
    let r = case.2.map(|r| Range::parse(r).unwrap());
    let mut g = Game::with_options(cfg, [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: false }).unwrap();
    let folded: Vec<Range> = case.1.iter().map(|r| Range::parse(r).unwrap()).collect();
    g.set_bunching(&Bunching::new(&folded, &g.cfg.board, method).unwrap()).unwrap();
    for _ in 0..25 {
        g.iterate();
    }
    g
}

#[test]
fn nodes_show_what_the_deals_count() {
    for case in &CASES {
        for method in [BunchingMethod::Marginal, BunchingMethod::Separable, BunchingMethod::Exact] {
            let g = solved(case, method);
            let root = g.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
            let flop = g.cfg.board[..3].iter().fold(0u64, |m, &c| m | 1 << c);
            let mut count = Count { g: &g, f: Folded::new(case.1), flop, method, plays: HashMap::new() };
            let bet = g.children_at("r:0").unwrap().into_iter().find(|t| t.starts_with('b')).expect("a bet");
            let mut paths = vec!["r:0".to_string(), "r:0:c".to_string(), format!("r:0:{bet}"), format!("r:0:{bet}:c")];
            if case.0.len() == 8 {
                paths.extend(["r:0:c:c:3s".to_string(), format!("r:0:{bet}:c:8h")]);
            } else {
                paths.pop();
            }
            let (mut hands, mut worst, mut worst_eq, mut undealt) = (0, 0f64, 0f64, 0);
            for path in &paths {
                let node = node_at(&g.root, &g, path);
                let v = g.walk_path(path).unwrap();
                let board = v.board.iter().fold(0u64, |m, &c| m | 1 << c);
                assert_eq!(board & root, root);
                for p in 0..2 {
                    let (ev, w) = g.node_chip_evs(path, p).unwrap();
                    let (eq, w2) = g.node_equity(path, p).unwrap();
                    for h in 0..g.t.hands[p].len() {
                        if cards(g.t.hands[p][h]) & board != 0 {
                            continue;
                        }
                        let (mut won, mut met, mut shown, mut seen) = (0.0, 0.0, 0.0, 0.0);
                        for o in 0..g.t.hands[1 - p].len() {
                            let (x, y) = (g.t.hands[p][h], g.t.hands[1 - p][o]);
                            let r = v.reach[1 - p][o] as f64;
                            if r == 0.0 || cards(x) & cards(y) != 0 || cards(y) & board != 0 {
                                continue;
                            }
                            let i = if p == 0 { [h, o] } else { [o, h] };
                            met += r * count.weight(board, x, y);
                            won += r * count.play(node, path, board, p, i);
                            let (a, b) = count.showdowns(board, p, i);
                            (shown, seen) = (shown + r * a, seen + r * b);
                        }
                        let name = format!("{} {:?} {method:?} {path} player {p} {}{}", case.0, case.1, card_str(g.t.hands[p][h].0), card_str(g.t.hands[p][h].1));
                        let own = v.reach[p][h] as f64;
                        assert!((w[h] - met * own).abs() < 2e-5 && (w2[h] - w[h]).abs() < 1e-12, "{name}: weight {} by count {}", w[h], met * own);
                        if met < 1e-9 {
                            undealt += 1;
                            assert!(w[h].abs() < 1e-6, "{name}: cannot be dealt, weight {}", w[h]);
                            assert!(ev[h].is_nan() && eq[h].is_nan(), "{name}: cannot be dealt, yet EV {} equity {}", ev[h], eq[h]);
                            continue;
                        }
                        hands += 1;
                        worst = worst.max((ev[h] - won / met).abs());
                        worst_eq = worst_eq.max((eq[h] - shown / seen).abs());
                        assert!((ev[h] - won / met).abs() < 1e-3, "{name}: EV {} by count {}", ev[h], won / met);
                        assert!((eq[h] - shown / seen).abs() < 1e-5, "{name}: equity {} by count {}", eq[h], shown / seen);
                    }
                }
            }
            eprintln!("{} {:?} {method:?}: {hands} hands at {} nodes, EVs within {worst:.1e} chips of {POT}, equities within {worst_eq:.1e}; {undealt} cannot be dealt", case.0, case.1, paths.len());
        }
    }
}
