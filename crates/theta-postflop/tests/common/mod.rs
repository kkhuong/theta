//! An independent referee for heads-up postflop games: f64, hand against hand, no code shared with the engine's
//! walks, payoffs or evaluator. It reads only the engine's average strategies (`Game::strategy_at`) and the action
//! names (`Game::children_at`); the money comes from the names (`b120` = that player has put in 120 since the root),
//! the cards from the 52-card deck, the hand ranks from its own evaluator. So a reader, a storage, a reduced tree or
//! a payoff table that says something else than the strategies it shows is caught.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use theta_postflop::cards::card_str;
use theta_postflop::tree::NodeLock;
use theta_postflop::Game;

/// What a hand ends in, in chips or in tournament equity.
#[derive(Clone, Debug)]
pub struct Money {
    pub pot: f64,
    pub stack: f64,
    /// (fraction, cap); taken from the called pot, at folds too.
    pub rake: (f64, f64),
    /// (chips behind of OOP and IP, the other players' stacks, payouts): Malmuth-Harville equity.
    pub icm: Option<([f64; 2], Vec<f64>, Vec<f64>)>,
}

/// Malmuth-Harville by its definition: P(first) = share of the chips, then the same among the rest.
pub fn icm(stacks: &[f64], payouts: &[f64], who: usize) -> f64 {
    fn go(left: &mut Vec<usize>, stacks: &[f64], payouts: &[f64], who: usize) -> f64 {
        if payouts.is_empty() || !left.contains(&who) {
            return 0.0;
        }
        let total: f64 = left.iter().map(|&i| stacks[i]).sum();
        let mut v = 0.0;
        for k in 0..left.len() {
            let i = left[k];
            // Players without chips share what is left equally.
            let p = if total > 0.0 { stacks[i] / total } else { 1.0 / left.len() as f64 };
            if p == 0.0 {
                continue;
            }
            if i == who {
                v += p * payouts[0];
            } else {
                left.remove(k);
                v += p * go(left, stacks, &payouts[1..], who);
                left.insert(k, i);
            }
        }
        v
    }
    go(&mut (0..stacks.len()).collect(), stacks, payouts, who)
}

impl Money {
    /// Both players' payoffs: `winner` 0 OOP, 1 IP, 2 a split pot.
    pub fn pay(&self, inv: [f64; 2], winner: usize) -> [f64; 2] {
        let rake = ((2.0 * inv[0].min(inv[1]) + self.pot) * self.rake.0).min(self.rake.1);
        let total = self.pot + inv[0] + inv[1] - rake;
        let got = |p: usize| if winner == 2 { total / 2.0 } else if winner == p { total } else { 0.0 };
        let net = [got(0) - inv[0], got(1) - inv[1]];
        match &self.icm {
            None => net,
            Some((start, others, payouts)) => {
                let mut stacks = vec![start[0] + net[0], start[1] + net[1]];
                stacks.extend(others);
                [icm(&stacks, payouts, 0), icm(&stacks, payouts, 1)]
            }
        }
    }
}

/// The best five of seven, written from the rules of poker: a number that orders hands.
pub fn rank7(cards: &[u8]) -> u32 {
    let mut count = [0u8; 13];
    let mut suits = [0u16; 4];
    let mut ranks = 0u16;
    for &c in cards {
        count[(c / 4) as usize] += 1;
        suits[(c % 4) as usize] |= 1 << (c / 4);
        ranks |= 1 << (c / 4);
    }
    // The top card of the best straight in a set of ranks (0 = none; the wheel's is the five, 3).
    let straight = |m: u16| -> Option<u32> {
        (4..13u32).rev().find(|&t| (0..5).all(|k| m >> (t - k) & 1 == 1)).or_else(|| [12, 0, 1, 2, 3].iter().all(|&r| m >> r & 1 == 1).then_some(3))
    };
    let pack = |class: u32, kickers: &[u32]| kickers.iter().chain(&[0; 5]).take(5).fold(class, |a, &k| a * 16 + k);
    let high = |skip: &[u32], n: usize| -> Vec<u32> { (0..13u32).rev().filter(|r| count[*r as usize] > 0 && !skip.contains(r)).take(n).collect() };
    let flush = suits.iter().find(|m| m.count_ones() >= 5);
    if let Some(t) = flush.and_then(|&m| straight(m)) {
        return pack(8, &[t]);
    }
    let of = |n: u8| -> Vec<u32> { (0..13u32).rev().filter(|&r| count[r as usize] == n).collect() };
    let (quads, trips, pairs) = (of(4), of(3), of(2));
    if let Some(&q) = quads.first() {
        return pack(7, &[vec![q], high(&[q], 1)].concat());
    }
    if let Some(&t) = trips.first() {
        // The pair of a full house: the second set or the best pair.
        if let Some(p) = trips.get(1).into_iter().chain(pairs.first()).max() {
            return pack(6, &[t, *p]);
        }
    }
    if let Some(&m) = flush {
        return pack(5, &(0..13u32).rev().filter(|&r| m >> r & 1 == 1).take(5).collect::<Vec<_>>());
    }
    if let Some(t) = straight(ranks) {
        return pack(4, &[t]);
    }
    if let Some(&t) = trips.first() {
        return pack(3, &[vec![t], high(&[t], 2)].concat());
    }
    if pairs.len() >= 2 {
        return pack(2, &[vec![pairs[0], pairs[1]], high(&pairs[..2], 1)].concat());
    }
    if let Some(&p) = pairs.first() {
        return pack(1, &[vec![p], high(&[p], 3)].concat());
    }
    pack(0, &high(&[], 5))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Play {
    /// The traverser plays the average strategy the engine shows.
    Average,
    /// The traverser best-responds (nodelocked hands keep their row).
    Best,
}

struct At {
    path: String,
    board: Vec<u8>,
    inv: [f64; 2],
    to_act: usize,
    /// Actions on this street so far; whether a bet is open.
    acted: usize,
    facing: bool,
}

pub struct Referee<'a> {
    pub g: &'a Game,
    pub money: Money,
    pub hands: [Vec<(u8, u8)>; 2],
    pub weights: [Vec<f64>; 2],
    locks: HashMap<String, NodeLock>,
    strengths: RefCell<HashMap<Vec<u8>, [Vec<u32>; 2]>>,
}

impl<'a> Referee<'a> {
    pub fn new(g: &'a Game, money: Money) -> Self {
        let weights = [0, 1].map(|p| g.t.weights[p].iter().map(|&w| w as f64).collect());
        let locks = g.strategy_locks().into_iter().collect();
        Referee { g, money, hands: g.t.hands.clone(), weights, locks, strengths: Default::default() }
    }

    fn clash(a: (u8, u8), b: (u8, u8)) -> bool {
        a.0 == b.0 || a.0 == b.1 || a.1 == b.0 || a.1 == b.1
    }

    fn showdown(&self, board: &[u8], inv: [f64; 2], p: usize, reach_o: &[f64], out: &mut [f64], scale: f64) {
        let mut key = board.to_vec();
        key.sort_unstable();
        let mut cache = self.strengths.borrow_mut();
        let s = cache.entry(key).or_insert_with(|| {
            [0, 1].map(|q| {
                self.hands[q]
                    .iter()
                    .map(|&(a, b)| if board.contains(&a) || board.contains(&b) { 0 } else { 1 + rank7(&[board, &[a, b]].concat()) })
                    .collect()
            })
        });
        let pay = [0, 1, 2].map(|w| self.money.pay(inv, w)[p]);
        for (h, &a) in self.hands[p].iter().enumerate().filter(|(h, _)| s[p][*h] > 0) {
            for (o, &b) in self.hands[1 - p].iter().enumerate() {
                if reach_o[o] > 0.0 && s[1 - p][o] > 0 && !Self::clash(a, b) {
                    let w = match s[p][h].cmp(&s[1 - p][o]) {
                        std::cmp::Ordering::Greater => p,
                        std::cmp::Ordering::Less => 1 - p,
                        std::cmp::Ordering::Equal => 2,
                    };
                    out[h] += scale * reach_o[o] * pay[w];
                }
            }
        }
    }

    /// Every way the missing cards can come, each with its chance for a pair of hands that leaves it open.
    fn deal(&self, at: At, p: usize, reach_o: &[f64], play: Play, runout: bool) -> Vec<f64> {
        let mut out = vec![0.0; self.hands[p].len()];
        if at.board.len() == 5 {
            self.showdown(&at.board, at.inv, p, reach_o, &mut out, 1.0);
            return out;
        }
        let left = (52 - 4 - at.board.len()) as f64;
        for c in (0..52u8).filter(|c| !at.board.contains(c)) {
            let mut board = at.board.clone();
            board.push(c);
            let reach: Vec<f64> = reach_o.iter().zip(&self.hands[1 - p]).map(|(&r, h)| if h.0 == c || h.1 == c { 0.0 } else { r }).collect();
            let next = At { path: format!("{}:{}", at.path, card_str(c)), board, inv: at.inv, to_act: 0, acted: 0, facing: false };
            let v = if runout { self.deal(next, p, &reach, play, true) } else { self.walk(next, p, &reach, play) };
            for (h, x) in v.into_iter().enumerate() {
                if self.hands[p][h].0 != c && self.hands[p][h].1 != c {
                    out[h] += x / left;
                }
            }
        }
        out
    }

    fn walk(&self, at: At, p: usize, reach_o: &[f64], play: Play) -> Vec<f64> {
        let actions = self.g.children_at(&at.path).unwrap();
        let (player, st) = self.g.strategy_at(&at.path).unwrap_or_else(|e| panic!("{}: {e}", at.path));
        assert_eq!(player, at.to_act, "{}: who acts", at.path);
        let n = self.hands[player].len();
        assert_eq!(st.len(), actions.len() * n);
        let mut sums = vec![0.0; self.hands[p].len()];
        let mut each = vec![];
        for (i, tok) in actions.iter().enumerate() {
            let row = &st[i * n..(i + 1) * n];
            let reach: Vec<f64> = if player == p { reach_o.to_vec() } else { reach_o.iter().zip(row).map(|(r, &x)| r * x as f64).collect() };
            let path = format!("{}:{tok}", at.path);
            let me = at.to_act;
            let mut inv = at.inv;
            let v = if tok == "f" {
                assert!(at.facing, "{path}: a fold facing no bet");
                let mut out = vec![0.0; self.hands[p].len()];
                let pay = self.money.pay(inv, 1 - me)[p];
                for (h, &a) in self.hands[p].iter().enumerate() {
                    if at.board.contains(&a.0) || at.board.contains(&a.1) {
                        continue;
                    }
                    for (o, &b) in self.hands[1 - p].iter().enumerate() {
                        if !Self::clash(a, b) && !at.board.contains(&b.0) && !at.board.contains(&b.1) {
                            out[h] += reach[o] * pay;
                        }
                    }
                }
                out
            } else if tok == "c" {
                inv[me] = inv[1 - me];
                let closes = at.facing || at.acted == 1;
                let next = At { path, board: at.board.clone(), inv, to_act: 1 - me, acted: at.acted + 1, facing: false };
                if closes {
                    let all_in = inv[0] >= self.money.stack - 1e-9;
                    self.deal(next, p, &reach, play, all_in)
                } else {
                    self.walk(next, p, &reach, play)
                }
            } else {
                let to: f64 = tok[1..].parse().unwrap();
                assert!(to > inv[1 - me] && to <= self.money.stack + 1e-9, "{path}: a bet below the call or over the stack");
                inv[me] = to;
                self.walk(At { path, board: at.board.clone(), inv, to_act: 1 - me, acted: at.acted + 1, facing: true }, p, &reach, play)
            };
            if player == p {
                each.push((row.to_vec(), v));
            } else {
                sums.iter_mut().zip(&v).for_each(|(s, x)| *s += x);
            }
        }
        if player != p {
            return sums;
        }
        let lock = self.locks.get(&at.path);
        (0..n)
            .map(|h| {
                if play == Play::Best && !lock.is_some_and(|l| l.mask[h]) {
                    each.iter().map(|(_, v)| v[h]).fold(f64::MIN, f64::max)
                } else {
                    each.iter().map(|(r, v)| r[h] as f64 * v[h]).sum()
                }
            })
            .collect()
    }

    /// Each hand's value at the root (times the opponent's compatible weight).
    pub fn root_values(&self, p: usize, play: Play) -> Vec<f64> {
        let at = At { path: "r:0".into(), board: self.g.cfg.board.clone(), inv: [0.0; 2], to_act: 0, acted: 0, facing: false };
        self.walk(at, p, &self.weights[1 - p], play)
    }

    /// The weight of all compatible pairs of hands.
    pub fn pairs(&self) -> f64 {
        let mut t = 0.0;
        for (i, &a) in self.hands[0].iter().enumerate() {
            for (j, &b) in self.hands[1].iter().enumerate() {
                if !Self::clash(a, b) {
                    t += self.weights[0][i] * self.weights[1][j];
                }
            }
        }
        t
    }

    fn mean(&self, p: usize, play: Play) -> f64 {
        self.root_values(p, play).iter().zip(&self.weights[p]).map(|(v, w)| v * w).sum::<f64>() / self.pairs()
    }

    /// Both players' EVs under the average strategies.
    pub fn ev(&self) -> [f64; 2] {
        [self.mean(0, Play::Average), self.mean(1, Play::Average)]
    }

    /// What each player gains by best-responding.
    pub fn gains(&self) -> [f64; 2] {
        let ev = self.ev();
        [self.mean(0, Play::Best) - ev[0], self.mean(1, Play::Best) - ev[1]]
    }
}

/// xorshift64*: seeded, so a failing case repeats.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 33) as usize) % n
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    pub fn pick<'t, T>(&mut self, v: &'t [T]) -> &'t T {
        &v[self.below(v.len())]
    }
}
