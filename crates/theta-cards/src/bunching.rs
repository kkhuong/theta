//! The bunching effect: the cards of the players who folded before the flop are not random.
//!
//! Folded hands are weaker than random, so high cards are a little more likely to be among the
//! cards left (in the two live hands and on the board). Given each folded player's folding range,
//! the joint probability of (OOP hand, IP hand, turn, river) is proportional to the starting
//! range weights times `W(D)`: the weighted number of ways the folded players can hold
//! pairwise-disjoint hands that avoid every card `D` already seen (the four hole cards and the
//! turn and river; the flop is out of the folded hands' card pool from the start).
//!
//! Counting `W(D)` follows postflop-solver's `BunchingData` (Wataru Inariba,
//! https://github.com/b-inary/postflop-solver, `src/bunching.rs`, AGPL-3.0-or-later; theta is
//! AGPL-3.0-or-later too): cards are numbered 0..49 after removing the flop, every set of folded
//! cards is ranked with the combinatorial number system, the joint table of the folded players'
//! cards is built, its superset sums `sum[S]` (total weight of the configurations holding every
//! card of `S`) are taken, and `W(D) = sum over S in D of (-1)^|S| sum[S]` (inclusion-exclusion).
//! Differences from postflop-solver:
//! - every table is filled by "pull" loops (each entry summed by one thread in a fixed order), so
//!   results are the same bits on any thread count; the superset sums use the recursion
//!   `sum_j[S] = sum over c not in S of sum_{j+1}[S + c] / (2k - j)` (each superset of size 2k
//!   is reached 2k - j times), which is far cheaper than pushing every configuration into its
//!   subsets;
//! - folded players are split into exact groups of at most three (`group`): each group is
//!   exact (its players' hands are pairwise disjoint), groups are independent of each other
//!   (two groups may hold the same card). postflop-solver stops at four folded players (3.4 GB);
//!   six folded players (8-max BTN vs BB) are two groups of three here. Error of the grouping:
//!   `results/bunching_2026-12-14.md`;
//! - values are kept as `rho(D) = W(D) / U(|D|)` normalised so that random folding ranges give
//!   exactly 1 (`U` is `W` with every weight 1, `rho(empty) = 1`). The solver's chance nodes keep
//!   `1 / (cards left)` and every terminal's opponent reach is weighted by `rho` of its dead
//!   cards: the street-by-street sums are then the exact joint probability (for one exact group).
//!
//! Three ways to use the weights in the solver (`BunchingMethod`):
//! - `Exact`: a weight per (OOP hand, IP hand) pair per board, from the 4-, 5- and 6-card
//!   tables: terminal evaluation is `O(hands^2)` and the matrices take `4 * n_oop * n_ip` bytes
//!   per board (every turn and river card of a flop: about 1,200 boards). River and turn roots.
//! - `Marginal` (default, the owner 2026-12-24): each hand's own weight `rho(B + h) / rho(B)` and the board's `rho(B)`,
//!   no interaction between the two hands: the ordinary terminal sweep on reweighted reaches, on every GPU kernel too.
//!   Leaves 0.017 % of the pot of the 1.40 % that ignoring bunching loses (35 flops,
//!   `results/bunching_more_spots_2026-12-23`).
//! - `Separable`: `rho(B + h + g) ~ rho(B + h) rho(B + g) / rho(B) * (1 + sum over
//!   x in h, y in g of K_xy)` with `K_xy = rho(B + x + y) rho(B) / (rho(B + x) rho(B + y)) - 1`
//!   (exact for each hand's own two cards and every pair of cards; drops the interactions of
//!   three or more cards, linear in `K`). Terminal evaluation stays a sweep over the opponent's
//!   hands with per-card accumulators (`3 x 52` multiply-adds per opponent hand), the weights
//!   take two vectors and a 52 x 52 table per board, and only the tables up to four dead cards
//!   are needed. Error against `Exact`: `results/bunching_2026-12-14.md`.

use std::collections::HashMap;

use rayon::prelude::*;

use crate::cards::{combo_index, Card, NUM_CARDS};
use crate::combo_range::ComboRange as Range;

/// Cards left after removing the flop.
pub const N: usize = 49;
/// Largest table: 6 folded cards (three folded players in one exact group).
pub const MAX_K: usize = 6;

/// `BINOM[n][k] = C(n, k)` for `n <= 49`, `k <= 6`.
pub const BINOM: [[usize; MAX_K + 1]; N + 1] = {
    let mut t = [[0usize; MAX_K + 1]; N + 1];
    let mut n = 0;
    while n <= N {
        t[n][0] = 1;
        let mut k = 1;
        while k <= MAX_K {
            t[n][k] = if n == 0 { 0 } else { t[n - 1][k - 1] + t[n - 1][k] };
            k += 1;
        }
        n += 1;
    }
    t
};

/// Colex rank of a `k`-card set (bits 0..49): `sum_i C(pos_i, i + 1)` (postflop-solver's
/// `mask_to_index`).
#[inline]
fn rank_of(mut mask: u64) -> usize {
    let mut index = 0;
    let mut i = 1;
    while mask != 0 {
        let tz = mask.trailing_zeros() as usize;
        index += BINOM[tz][i];
        mask &= mask - 1;
        i += 1;
    }
    index
}

/// Inverse of `rank_of` for `k` cards.
fn unrank(mut index: usize, k: usize) -> u64 {
    let mut mask = 0u64;
    for i in (1..=k).rev() {
        // Largest n with C(n, i) <= index.
        let mut n = i - 1;
        while n < N && BINOM[n + 1][i] <= index {
            n += 1;
        }
        index -= BINOM[n][i];
        mask |= 1 << n;
    }
    mask
}

/// The next `k`-set in colex order (Gosper's hack).
#[inline]
fn next_comb(mask: u64) -> u64 {
    let t = mask | (mask - 1);
    (t + 1) | (((!t & (t + 1)) - 1) >> (mask.trailing_zeros() + 1))
}

/// Run `f(index, mask)` over every `k`-set, in parallel chunks (each entry by one thread).
fn par_fill<T: Send + Copy + Default>(k: usize, f: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let len = BINOM[N][k];
    let mut out = vec![T::default(); len];
    const CHUNK: usize = 4096;
    out.par_chunks_mut(CHUNK).enumerate().for_each(|(c, chunk)| {
        let start = c * CHUNK;
        let mut mask = if k == 0 { 0 } else { unrank(start, k) };
        for o in chunk.iter_mut() {
            *o = f(mask);
            if k > 0 {
                mask = next_comb(mask);
            }
        }
    });
    out
}

/// Card -> its number among the 49 non-flop cards (`None` for a flop card).
#[derive(Clone, Copy, Debug)]
struct Compress {
    flop: [Card; 3],
}

impl Compress {
    #[inline]
    fn card(&self, c: Card) -> Option<u32> {
        if self.flop.contains(&c) {
            return None;
        }
        Some(c as u32 - self.flop.iter().filter(|&&f| f < c).count() as u32)
    }

    /// A 52-card mask (flop cards ignored) as a 49-card mask.
    #[inline]
    fn mask(&self, m52: u64) -> u64 {
        let mut m = m52;
        // Flop sorted ascending; remove from the highest so lower positions stay put.
        for &f in self.flop.iter().rev() {
            let low = (1u64 << f) - 1;
            m = (m & low) | ((m >> 1) & !low);
        }
        m
    }
}

/// One exact group of up to three folded players.
struct Group {
    players: usize,
    /// `sums[j][rank(S)]`: total weight of the configurations holding every card of the `j`-set
    /// `S`, for `j <= levels`.
    sums: Vec<Vec<f64>>,
    /// `U(j) / U(0)`: the same ratio with every weight 1 (random folded hands).
    uniform: [f64; MAX_K + 1],
}

impl Group {
    /// `ranges`: per folded player, a weight per 2-card set of the 49 cards (rank order).
    fn build(ranges: &[Vec<f64>], levels: usize) -> Group {
        let k = ranges.len();
        assert!((1..=3).contains(&k));
        // Joint table of the group's 2k cards: player 1's hand, then player 2's, ...
        let mut joint = ranges[0].clone();
        for (i, r) in ranges.iter().enumerate().skip(1) {
            let size = 2 * (i + 1);
            let prev = &joint;
            joint = par_fill(size, |x| {
                // Every way to give two of X's cards to the new player.
                let mut bits = [0u64; MAX_K];
                let mut m = x;
                for b in bits.iter_mut().take(size) {
                    *b = m.isolate_lowest_one();
                    m ^= *b;
                }
                let mut s = 0.0;
                for a in 0..size {
                    for b in a + 1..size {
                        let z = bits[a] | bits[b];
                        let w = r[rank_of(z)];
                        if w != 0.0 {
                            s += prev[rank_of(x & !z)] * w;
                        }
                    }
                }
                s
            });
        }
        // Superset sums, from 2k cards down.
        let top = 2 * k;
        let mut sums: Vec<Vec<f64>> = vec![Vec::new(); top + 1];
        sums[top] = joint;
        for j in (0..top).rev() {
            let up = &sums[j + 1];
            let div = (top - j) as f64;
            let next = par_fill(j, |s| {
                let mut acc = 0.0;
                let mut free = !s & ((1u64 << N) - 1);
                while free != 0 {
                    let c = free.isolate_lowest_one();
                    free ^= c;
                    acc += up[rank_of(s | c)];
                }
                acc / div
            });
            sums[j] = next;
        }
        sums.truncate(levels.min(top) + 1);
        let mut uniform = [0.0; MAX_K + 1];
        for (j, u) in uniform.iter_mut().enumerate() {
            // U(j) = prod_i C(49 - j - 2i, 2).
            let f = |j: usize| (0..k).map(|i| BINOM[N - j - 2 * i][2] as f64).product::<f64>();
            *u = f(j) / f(0);
        }
        Group { players: k, sums, uniform }
    }

    /// `W(D)` for a 49-card mask `d`: inclusion-exclusion over the subsets of `d`.
    fn weight(&self, d: u64) -> f64 {
        let n = d.count_ones() as usize;
        let top = 2 * self.players;
        let stored = self.sums.len() - 1;
        assert!(n <= stored || stored >= top, "bunching table too small for {n} dead cards");
        let mut acc = 0.0;
        // Enumerate submasks of d (including 0).
        let mut s = d;
        loop {
            let j = s.count_ones() as usize;
            if j <= top {
                let v = self.sums[j][rank_of(s)];
                if j.is_multiple_of(2) {
                    acc += v;
                } else {
                    acc -= v;
                }
            }
            if s == 0 {
                break;
            }
            s = (s - 1) & d;
        }
        acc
    }

    /// `rho(D) = W(D) / W(0) / (U(|D|) / U(0))`.
    fn rho(&self, d: u64) -> f64 {
        let n = d.count_ones() as usize;
        self.weight(d) / self.sums[0][0] / self.uniform[n]
    }
}

/// How the bunching weights enter the solver (module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BunchingMethod {
    /// Pairwise card model: `O(hands x 52)` per terminal, small tables (the default until 2026-12-24). CPU only.
    Separable,
    /// A weight per hand pair and board: `O(hands^2)` per terminal, `4 * n_oop * n_ip` bytes per
    /// board.
    Exact,
    /// The separable model without the cross terms between the two hands (`K = 0`): each hand's
    /// weight `rho(B + h) / rho(B)` and the board's `rho(B)`. The ordinary terminal sweep on
    /// reweighted reaches (1.13x the time of no bunching with the same walk); what multiway uses.
    #[default]
    Marginal,
}

impl BunchingMethod {
    pub fn parse(s: &str) -> Result<BunchingMethod, String> {
        match s {
            "separable" | "fast" => Ok(BunchingMethod::Separable),
            "exact" => Ok(BunchingMethod::Exact),
            "marginal" | "default" => Ok(BunchingMethod::Marginal),
            _ => Err(format!("unknown bunching method '{s}' (marginal, separable, exact or none)")),
        }
    }
}

/// The folded players' card counting for one flop (`Bunching::new`), shared by every game on
/// that flop (any turn or river root and any ranges).
pub struct Bunching {
    flop: [Card; 3],
    method: BunchingMethod,
    groups: Vec<Group>,
    /// `Exact`: `rho` of every 4-, 5- and 6-card set (product over groups), f32.
    exact: Vec<Vec<f32>>,
    /// Each folded player's hands (two-card masks): who can hold what, for `deal::possible`.
    folded: Vec<Vec<u64>>,
    counting: Counting,
}

/// How the folded players' cards are counted (`Bunching::build`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counting {
    /// Exact up to three folded players; more: `Sampled` for the separable model, `Groups(3)`
    /// for the exact one.
    Auto,
    /// Exact groups of at most this many (1 to 3) folded players, independent of each other.
    Groups(usize),
    /// This many accepted deals of every folded player's hand (rejection sampling, HRC's way):
    /// unbiased for any number of folded players, noise ~ 1 / sqrt(samples); tables up to four
    /// cards (the separable model). Same bits on every run and thread count.
    Sampled(u64),
}

/// Accepted deals of `Counting::Auto` beyond three folded players (the separable model).
pub const DEFAULT_SAMPLES: u64 = 4_000_000;

/// The same for `Marginal`, whose own error is larger: 500,000 deals cost a solved strategy at most 0.005 % of the pot against
/// 16 M (results/bunching_default_2026-12-24, two rivers and two turns, six folded players) and count 8 times faster.
pub const MARGINAL_SAMPLES: u64 = 500_000;

/// The deals `Counting::Auto` counts for a method, beyond three folded players.
pub fn auto_samples(method: BunchingMethod) -> u64 {
    if method == BunchingMethod::Marginal { MARGINAL_SAMPLES } else { DEFAULT_SAMPLES }
}

/// Memory and time of `Bunching::new` (`Bunching::estimate`).
#[derive(Clone, Debug)]
pub struct BunchingEstimate {
    pub folded: usize,
    pub groups: Vec<usize>,
    /// Peak bytes while building the tables, and kept afterwards.
    pub peak_bytes: u64,
    pub kept_bytes: u64,
    /// Approximate build time on the M3 Pro (11 threads).
    pub seconds: f64,
}

/// Each range's hands as two-card masks.
pub fn hand_masks(ranges: &[Range]) -> Vec<Vec<u64>> {
    ranges
        .iter()
        .map(|r| (0..NUM_CARDS as Card).flat_map(|a| (0..a).map(move |b| (a, b))).filter(|&(a, b)| r.0[combo_index(a, b)] > 0.0).map(|(a, b)| 1u64 << a | 1 << b).collect())
        .collect()
}

/// Split `k` players into groups of at most `size` (as equal as possible, larger first).
fn split(k: usize, size: usize) -> Vec<usize> {
    if k == 0 {
        return vec![];
    }
    let n = k.div_ceil(size);
    (0..n).map(|i| k / n + usize::from(i < k % n)).collect()
}

impl Bunching {
    /// Most folded players accepted (8 = 10-max with two players in the pot).
    pub const MAX_FOLDED: usize = 8;

    /// Tables for `folded` (each folded player's folding range, 1326 weights in [0, 1]; the
    /// order does not matter) on `board`'s flop (its first three cards), with
    /// `Counting::Auto`: an exact count up to three folded players; more are sampled
    /// (`Separable`) or split into exact groups of three (`Exact`).
    pub fn new(folded: &[Range], board: &[Card], method: BunchingMethod) -> Result<Bunching, String> {
        Bunching::build(folded, board, method, Counting::Auto)
    }

    /// `new` with exact groups of at most `group_size` (1 to 3) folded players.
    pub fn with_groups(folded: &[Range], board: &[Card], method: BunchingMethod, group_size: usize) -> Result<Bunching, String> {
        Bunching::build(folded, board, method, Counting::Groups(group_size))
    }

    /// `new` with a chosen way of counting the folded players' cards.
    pub fn build(folded: &[Range], board: &[Card], method: BunchingMethod, counting: Counting) -> Result<Bunching, String> {
        let counting = match counting {
            Counting::Auto if folded.len() > 3 && method != BunchingMethod::Exact => Counting::Sampled(auto_samples(method)),
            Counting::Auto => Counting::Groups(3),
            c => c,
        };
        if let Counting::Sampled(n) = counting {
            if method == BunchingMethod::Exact {
                return Err("sampled counting gives the separable model's tables (up to four cards): use exact groups with the exact model".into());
            }
            let mut b = Bunching::sampled(folded, board, n)?;
            b.method = method;
            return Ok(b);
        }
        let Counting::Groups(group_size) = counting else { unreachable!() };
        if board.len() < 3 {
            return Err("bunching needs a flop".into());
        }
        if !(1..=3).contains(&group_size) {
            return Err("bunching group size must be 1 to 3".into());
        }
        if folded.len() > Self::MAX_FOLDED {
            return Err(format!("at most {} folded players", Self::MAX_FOLDED));
        }
        let mut flop = [board[0], board[1], board[2]];
        flop.sort_unstable();
        if flop[0] == flop[1] || flop[1] == flop[2] || flop[2] as usize >= NUM_CARDS {
            return Err("invalid flop".into());
        }
        let comp = Compress { flop };
        let mut tables = Vec::new();
        for (i, r) in folded.iter().enumerate() {
            if r.0.len() != 1326 {
                return Err(format!("folded range {} must have 1326 weights", i + 1));
            }
            if !suit_symmetric(r) {
                return Err(format!("folded range {} is not suit-symmetric (give weights per hand class)", i + 1));
            }
            let mut t = vec![0.0f64; BINOM[N][2]];
            for a in 0..NUM_CARDS as Card {
                for b in 0..a {
                    let (Some(x), Some(y)) = (comp.card(a), comp.card(b)) else { continue };
                    let w = r.0[combo_index(a, b)] as f64;
                    if !(0.0..=1.0).contains(&w) {
                        return Err(format!("folded range {}: weights must be in [0, 1]", i + 1));
                    }
                    t[rank_of(1 << x | 1 << y)] = w;
                }
            }
            if t.iter().all(|&w| w == 0.0) {
                return Err(format!("folded range {} is empty", i + 1));
            }
            tables.push(t);
        }
        let levels = match method {
            BunchingMethod::Separable | BunchingMethod::Marginal => 4,
            BunchingMethod::Exact => 6,
        };
        let mut groups = Vec::new();
        let mut at = 0;
        for size in split(tables.len(), group_size) {
            let g = Group::build(&tables[at..at + size], levels);
            if g.sums[0][0] <= 0.0 {
                return Err("the folded ranges cannot all be dealt (no disjoint hands)".into());
            }
            groups.push(g);
            at += size;
        }
        let mut b = Bunching { flop, method, groups, exact: Vec::new(), folded: hand_masks(folded), counting: Counting::Groups(group_size) };
        if method == BunchingMethod::Exact && !b.groups.is_empty() {
            let gs = &b.groups;
            b.exact = (4..=6)
                .map(|k| par_fill(k, |d| gs.iter().map(|g| g.rho(d)).product::<f64>() as f32))
                .collect();
            // The 5- and 6-card sums are only needed for the tables above.
            for g in b.groups.iter_mut() {
                g.sums.truncate(5);
            }
        }
        Ok(b)
    }

    pub fn method(&self) -> BunchingMethod {
        self.method
    }

    pub fn flop(&self) -> [Card; 3] {
        self.flop
    }

    /// Number of folded players.
    pub fn folded(&self) -> usize {
        self.folded.len()
    }

    /// The hands each folded player can hold (two-card masks; the board's cards not taken out).
    pub fn folded_hands(&self) -> &[Vec<u64>] {
        &self.folded
    }

    /// Players per exact group.
    pub fn groups(&self) -> Vec<usize> {
        self.groups.iter().map(|g| g.players).collect()
    }

    /// Whether every group is one exact count (at most `group_size` folded players in all).
    pub fn is_exact_count(&self) -> bool {
        matches!(self.counting, Counting::Groups(_)) && self.groups.len() <= 1
    }

    /// Bytes held by the tables.
    pub fn memory_bytes(&self) -> u64 {
        let g: usize = self.groups.iter().map(|g| g.sums.iter().map(|s| s.len() * 8).sum::<usize>()).sum();
        let e: usize = self.exact.iter().map(|v| v.len() * 4).sum();
        (g + e) as u64
    }

    /// `rho` of a set of dead cards (52-card mask; flop cards are ignored): the folded players'
    /// weight of avoiding them relative to random folded hands. 1 without folded players.
    ///
    /// Suit twins get the same bits: folded ranges are suit-symmetric, so a dead set and its image under a suit swap
    /// that keeps the flop (or takes the flop into the dead board) are worth the same, but sampled counts differ by
    /// their noise, and even exact ones by rounding. Both read one table entry (`twin`), so a suit-isomorphic tree,
    /// which reads a left-out card through its twin, is exactly the full tree with bunching too (2026-12-24).
    pub fn rho_mask(&self, dead: u64) -> f64 {
        let flop = flop_mask(self.flop);
        let d = Compress { flop: self.flop }.mask(twin(dead | flop, flop) & !flop);
        let n = d.count_ones() as usize;
        let r = if !self.exact.is_empty() && (4..=6).contains(&n) {
            self.exact[n - 4][rank_of(d)] as f64
        } else {
            self.groups.iter().map(|g| g.rho(d)).product()
        };
        // Cards the folded players always hold one of (every ace folded): 0, not what the alternating sum's rounding leaves.
        if r < 1e-12 { 0.0 } else { r }
    }

    /// `rho_mask` of a list of cards.
    pub fn rho(&self, dead: &[Card]) -> f64 {
        self.rho_mask(dead.iter().fold(0u64, |m, &c| m | 1 << c))
    }

    /// Memory and time to build the tables for `folded` players in groups of `group_size`.
    /// Measured on the M3 Pro (`results/bunching_2026-12-14.md`): a group of three takes about
    /// 0.2 GB at its peak (the 6-card joint table, 14 M f64) and one to two seconds; `Exact`
    /// adds the 4/5/6-card tables (64 MB) and their inclusion-exclusion (about 2 s per group).
    pub fn estimate(folded: usize, method: BunchingMethod, group_size: usize) -> BunchingEstimate {
        let groups = split(folded, group_size.clamp(1, 3));
        let levels = if method == BunchingMethod::Exact { 6 } else { 4 };
        let mut peak = 0u64;
        let mut kept = 0u64;
        let mut secs = 0.0;
        for &k in &groups {
            let top = 2 * k;
            let all: u64 = (0..=top).map(|j| BINOM[N][j] as u64 * 8).sum();
            peak = peak.max(kept + all + BINOM[N][top] as u64 * 8);
            kept += (0..=levels.min(top)).map(|j| BINOM[N][j] as u64 * 8).sum::<u64>();
            secs += match k {
                1 => 0.001,
                2 => 0.02,
                _ => 1.5,
            };
        }
        if method == BunchingMethod::Exact && folded > 0 {
            let e: u64 = (4..=6).map(|k| BINOM[N][k] as u64 * 4).sum();
            peak = peak.max(kept + e);
            kept += e;
            secs += 1.0 + 1.0 * groups.len() as f64;
        }
        BunchingEstimate { folded, groups, peak_bytes: peak, kept_bytes: kept, seconds: secs }
    }

    /// [`Bunching::estimate`] of tables counted by sampled deals.
    pub fn estimate_sampled(folded: usize) -> BunchingEstimate {
        let sets = (BINOM[N][4] + BINOM[N][3] + BINOM[N][2] + N) as u64;
        // (Seconds: a sample count's own, `theta-postflop`'s `estimate_game`.)
        BunchingEstimate { folded, groups: vec![folded], peak_bytes: 64 * 4 * sets, kept_bytes: 8 * (sets + 1), seconds: 0.0 }
    }

    /// How the cards were counted.
    pub fn counting(&self) -> Counting {
        self.counting
    }

    /// Sampled counting: the probabilities that the folded cards hold each set of up to four
    /// cards, from `samples` accepted deals (64 random streams, summed in order).
    fn sampled(folded: &[Range], board: &[Card], samples: u64) -> Result<Bunching, String> {
        let mut flop = [board[0], board[1], board[2]];
        flop.sort_unstable();
        let comp = Compress { flop };
        if folded.is_empty() || folded.len() > Self::MAX_FOLDED {
            return Err(format!("sampled counting needs 1 to {} folded players", Self::MAX_FOLDED));
        }
        // Per player: cumulative weights and the hands' 49-card masks.
        let mut tables = vec![];
        for (i, r) in folded.iter().enumerate() {
            if !suit_symmetric(r) {
                return Err(format!("folded range {} is not suit-symmetric (give weights per hand class)", i + 1));
            }
            let (mut cum, mut masks, mut s) = (vec![], vec![], 0.0f64);
            for a in 0..NUM_CARDS as Card {
                for b in 0..a {
                    let (Some(x), Some(y)) = (comp.card(a), comp.card(b)) else { continue };
                    let w = r.0[combo_index(a, b)] as f64;
                    if w > 0.0 {
                        s += w;
                        cum.push(s);
                        masks.push(1u64 << x | 1 << y);
                    }
                }
            }
            if masks.is_empty() {
                return Err(format!("folded range {} is empty", i + 1));
            }
            tables.push((cum, masks));
        }
        const STREAMS: u64 = 64;
        let per = samples.div_ceil(STREAMS).max(1);
        let sizes: Vec<usize> = (0..=4).map(|j| BINOM[N][j]).collect();
        let counts: Vec<(Vec<Vec<u32>>, u64)> = (0..STREAMS)
            .into_par_iter()
            .map(|st| {
                let mut rng = 0x9E37_79B9_7F4A_7C15u64 ^ (st + 1).wrapping_mul(0xD1B5_4A32_D192_ED03);
                let mut next = || {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    (rng >> 11) as f64 / (1u64 << 53) as f64
                };
                let mut c: Vec<Vec<u32>> = sizes.iter().map(|&n| vec![0u32; n]).collect();
                let (mut kept, mut tries) = (0u64, 0u64);
                while kept < per {
                    tries += 1;
                    if tries > per * 10_000 {
                        break;
                    }
                    let mut used = 0u64;
                    let mut ok = true;
                    for (cum, masks) in &tables {
                        let x = next() * cum[cum.len() - 1];
                        let i = cum.partition_point(|&v| v <= x).min(cum.len() - 1);
                        if used & masks[i] != 0 {
                            ok = false;
                            break;
                        }
                        used |= masks[i];
                    }
                    if !ok {
                        continue;
                    }
                    kept += 1;
                    // Every subset of up to four of the folded cards.
                    let mut pos = [0usize; 16];
                    let mut n = 0;
                    let mut m = used;
                    while m != 0 {
                        pos[n] = m.trailing_zeros() as usize;
                        m &= m - 1;
                        n += 1;
                    }
                    for a in 0..n {
                        let ra = BINOM[pos[a]][1];
                        c[1][ra] += 1;
                        for b in a + 1..n {
                            let rb = ra + BINOM[pos[b]][2];
                            c[2][rb] += 1;
                            for cc in b + 1..n {
                                let rc = rb + BINOM[pos[cc]][3];
                                c[3][rc] += 1;
                                for d in cc + 1..n {
                                    c[4][rc + BINOM[pos[d]][4]] += 1;
                                }
                            }
                        }
                    }
                }
                (c, kept)
            })
            .collect();
        let kept: u64 = counts.iter().map(|c| c.1).sum();
        if kept == 0 {
            return Err("the folded ranges cannot all be dealt (no disjoint hands)".into());
        }
        let mut sums: Vec<Vec<f64>> = sizes.iter().map(|&n| vec![0.0; n]).collect();
        sums[0][0] = 1.0;
        for j in 1..=4 {
            for (c, _) in &counts {
                for (s, &x) in sums[j].iter_mut().zip(&c[j]) {
                    *s += x as f64;
                }
            }
            for s in sums[j].iter_mut() {
                *s /= kept as f64;
            }
        }
        let k = folded.len();
        let mut uniform = [0.0; MAX_K + 1];
        let f = |j: usize| -> f64 { (0..2 * k).map(|i| (N - j - i) as f64 / (N - i) as f64).product() };
        for (j, u) in uniform.iter_mut().enumerate() {
            *u = f(j);
        }
        let g = Group { players: k, sums, uniform };
        Ok(Bunching { flop, method: BunchingMethod::Separable, groups: vec![g], exact: Vec::new(), folded: hand_masks(folded), counting: Counting::Sampled(kept) })
    }
}

/// The cards of a flop as a mask.
pub fn flop_mask(flop: [Card; 3]) -> u64 {
    flop.iter().fold(0u64, |m, &c| m | 1 << c)
}

/// The 24 ways to rename the suits (`p[s]`: suit `s`'s new name).
const SUIT_NAMES: [[u8; 4]; 24] = {
    let mut t = [[0u8; 4]; 24];
    let (mut n, mut i) = (0, 0);
    while i < 256 {
        let p = [(i >> 6) as u8 & 3, (i >> 4) as u8 & 3, (i >> 2) as u8 & 3, i as u8 & 3];
        if 1u8 << p[0] | 1 << p[1] | 1 << p[2] | 1 << p[3] == 15 {
            t[n] = p;
            n += 1;
        }
        i += 1;
    }
    t
};

/// The one of `cards`' suit renamings holding the flop that stands for them all (the smallest mask). `cards` holds the
/// flop.
fn twin(cards: u64, flop: u64) -> u64 {
    const RANKS: u64 = 0x1111_1111_1111_1111;
    let suit = [0, 1, 2, 3].map(|s| cards >> s & RANKS);
    SUIT_NAMES
        .iter()
        .map(|p| (0..4).fold(0, |m, s| m | suit[s] << p[s]))
        .filter(|m| m & flop == flop)
        .min()
        .unwrap_or(cards)
}

/// Whether a range gives every combo of a hand class the same weight (needed so the weights
/// keep the suit symmetry the isomorphic tree uses).
pub fn suit_symmetric(r: &Range) -> bool {
    let mut first = [f32::NAN; 169];
    for a in 0..NUM_CARDS as Card {
        for b in 0..a {
            let k = crate::combo_range::grid_index((a, b));
            let w = r.0[combo_index(a, b)];
            if first[k].is_nan() {
                first[k] = w;
            } else if (first[k] - w).abs() > 1e-6 {
                return false;
            }
        }
    }
    true
}

/// A range from 169 class weights in 13x13 grid order (AA AKs .. A2s / AKo KK .. / .. 22).
pub fn range_from_classes(w: &[f64]) -> Result<Range, String> {
    if w.len() != 169 {
        return Err(format!("{} class weights (169 needed)", w.len()));
    }
    let mut r = Range::default();
    for a in 0..NUM_CARDS as Card {
        for b in 0..a {
            r.0[combo_index(a, b)] = w[crate::combo_range::grid_index((a, b))] as f32;
        }
    }
    Ok(r)
}

// ---------------------------------------------------------------------------------------------
// How far the marginal model can be trusted.

/// A player's hands in the pot: the two cards and the weight of each.
pub type LiveHands<'a> = &'a [((Card, Card), f32)];

/// Two cards the folded players never leave live together: their term of [`weighed`]'s `k`.
const NEVER_TOGETHER: f64 = 1e-9 - 1.0;

/// The marginal weights of the live hands on `board` (hands without any left out), and `k[x * NUM_CARDS + y]`: how much likelier cards x and y are
/// live together than each alone says, less 1. None: the folded players hold a card of the board on every deal.
#[allow(clippy::type_complexity)]
fn weighed(b: &Bunching, board: &[Card], live: &[LiveHands]) -> Option<(Vec<f64>, Vec<Vec<(usize, usize, f64)>>)> {
    let flop = flop_mask(b.flop());
    let bm = board.iter().fold(0u64, |m, &c| m | 1 << c);
    let dead = bm & !flop;
    let rb = b.rho_mask(dead);
    if rb <= 0.0 {
        return None;
    }
    let mut s = [0.0f64; NUM_CARDS];
    for (x, sx) in s.iter_mut().enumerate().filter(|(x, _)| bm & 1 << x == 0) {
        *sx = b.rho_mask(dead | 1 << x) / rb;
    }
    let mut k = vec![0.0f64; NUM_CARDS * NUM_CARDS];
    for x in 0..NUM_CARDS {
        for y in (0..x).filter(|&y| s[x] * s[y] > 0.0) {
            let v = b.rho_mask(dead | 1 << x | 1 << y) / (rb * (s[x] * s[y])) - 1.0;
            (k[x * NUM_CARDS + y], k[y * NUM_CARDS + x]) = (v, v);
        }
    }
    let weighed = live
        .iter()
        .map(|hands| {
            hands
                .iter()
                .filter(|((a, c), w)| *w > 0.0 && bm & (1 << a | 1 << c) == 0)
                .map(|&((a, c), w)| (a as usize, c as usize, w as f64 * s[a as usize] * s[c as usize] * (1.0 + k[a as usize * NUM_CARDS + c as usize])))
                .filter(|h| h.2 > 0.0)
                .collect()
        })
        .collect();
    Some((k, weighed))
}

/// Whether two players' hands can never be dealt together on `board` though each can alone: every pair of them holds two cards
/// that the folded players never leave live together (AK and KQ on a king with KK folded). The marginal weights do not see it.
pub fn never_dealt(b: &Bunching, board: &[Card], one: LiveHands, two: LiveHands) -> bool {
    let Some((k, w)) = weighed(b, board, &[one, two]) else { return false };
    let apart = |x: usize, y: usize| k[x * NUM_CARDS + y] < NEVER_TOGETHER;
    let mut pairs = w[0].iter().flat_map(|h| w[1].iter().map(move |g| (h, g))).filter(|(h, g)| h.0 != g.0 && h.0 != g.1 && h.1 != g.0 && h.1 != g.1).peekable();
    pairs.peek().is_some() && pairs.all(|(h, g)| apart(h.0, g.0) || apart(h.0, g.1) || apart(h.1, g.0) || apart(h.1, g.1))
}

/// The share of the deals (0 to 1) that the marginal model gives to the wrong hands of the players in the pot, on `board`.
///
/// `Marginal` weighs each live hand by itself, so two hands that need the same cards beside the folded players' still count
/// as often as each does alone: AK against KQ on a king with KK folded, which can never come. This compares, over the pairs of live
/// hands that share no card, how often each pair comes by the marginal weights with how often it comes with the cards the
/// two hands take from each other (the card-pair terms of `Separable`, no less than 0), both as shares of all deals; half
/// the sum of the differences is the share of deals on the wrong pairs. No EV of the model is further from the true one than
/// this share of what the hand can win or lose. Three players and more: the sum over the pairs of players (each pair's share counts once).
///
/// Needs counts of up to four cards beside the flop, which every method has: about 1 ms for two ranges of 400 hands.
pub fn misdealt_share(b: &Bunching, board: &[Card], live: &[LiveHands]) -> f64 {
    let Some((k, weighed)) = weighed(b, board, live) else { return 0.0 };
    let pair = |one: &[(usize, usize, f64)], two: &[(usize, usize, f64)]| -> f64 {
        // Two cards that are never live together make the pair impossible, whatever the other cards add.
        let factor = |a: usize, c: usize, x: usize, y: usize| {
            let f = [k[a * NUM_CARDS + x], k[a * NUM_CARDS + y], k[c * NUM_CARDS + x], k[c * NUM_CARDS + y]];
            if f.iter().any(|&v| v < NEVER_TOGETHER) { 0.0 } else { (1.0 + f.iter().sum::<f64>()).max(0.0) }
        };
        let each = |f: &mut dyn FnMut(f64, f64)| {
            for &(a, c, w) in one {
                for &(x, y, v) in two.iter().filter(|h| h.0 != a && h.0 != c && h.1 != a && h.1 != c) {
                    f(w * v, factor(a, c, x, y));
                }
            }
        };
        let (mut model, mut truth) = (0.0, 0.0);
        each(&mut |w, f| {
            model += w;
            truth += w * f;
        });
        if model <= 0.0 {
            return 0.0;
        }
        // (Rounding can leave a little where nothing can come.)
        if truth <= 1e-9 * model {
            return 1.0;
        }
        let mut off = 0.0;
        each(&mut |w, f| off += (w / model - w * f / truth).abs());
        off / 2.0
    };
    let mut sum = 0.0;
    for i in 0..weighed.len() {
        for j in 0..i {
            sum += pair(&weighed[i], &weighed[j]);
        }
    }
    sum.min(1.0)
}

// ---------------------------------------------------------------------------------------------
// Default folding ranges.

/// The default table (`data/bunching_8max.txt`): GTO Wizard custom trees saved by poker-coach,
/// 8-max ChipEV, equal stacks, BB ante 1bb, at 10/15/20/25/30/40/50/60/80/100bb. Regenerate with
/// `cargo run --release -p theta-library --example bunching_folds -- <gtow dir> <file>`.
const TABLE_8MAX: &str = include_str!("../data/bunching_8max.txt");

/// Seats of an 8-max table in action order (our names: U8 = GTO Wizard's UTG).
pub const SEATS_8MAX: [&str; 8] = ["U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
/// The same for nine players.
pub const SEATS_9MAX: [&str; 9] = ["U9", "U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];

/// Depths (bb) of the default 8-max table.
pub fn default_depths() -> Vec<f64> {
    TABLE_8MAX.lines().filter_map(|l| l.strip_prefix("depth ")).filter_map(|l| l.split_whitespace().next()?.parse().ok()).collect()
}

/// The folded players of a single-raised pot and their folding ranges from the default 8-max
/// table (`table` = "8max"; nearest depth to `depth_bb`): `in_pot` names the seats that saw the
/// flop (our names, e.g. `["BTN", "BB"]`). The earliest of them is the opener: seats before it
/// folded when folded to; seats after it not in the pot folded facing its open (a caller before
/// them is ignored: their range facing open + call is taken as facing the open). Returns
/// `(seat, range)` in seat order and the depth used.
pub fn default_folded(table: &str, in_pot: &[&str], depth_bb: f64) -> Result<(Vec<(String, Range)>, f64), String> {
    if table != "8max" {
        return Err(format!("no default folding table '{table}' (available: 8max)"));
    }
    let seat = |s: &str| SEATS_8MAX.iter().position(|&x| x.eq_ignore_ascii_case(s)).ok_or(format!("unknown seat '{s}' (8-max: U8 U7 LJ HJ CO BTN SB BB)"));
    let mut pot: Vec<usize> = in_pot.iter().map(|s| seat(s)).collect::<Result<_, _>>()?;
    pot.sort_unstable();
    pot.dedup();
    if pot.len() < 2 {
        return Err("name at least two seats in the pot".into());
    }
    let opener = pot[0];
    if opener == 7 {
        return Err("the BB cannot open".into());
    }
    let mut out = vec![];
    let mut depth = depth_bb;
    for s in (0..8).filter(|s| !pot.contains(s)) {
        let (r, d) = chart_fold(table, depth_bb, (s > opener).then_some(SEATS_8MAX[opener]), SEATS_8MAX[s])?;
        depth = d;
        out.push((SEATS_8MAX[s].to_string(), r));
    }
    Ok((out, depth))
}

/// One seat's folding range from the default table (nearest depth to `depth_bb`): when folded to (`raiser` None), or facing
/// that seat's open. The table is 8-max; a ninth seat, U9, has the ranges of the seat next to it: it folds as U8 does, its open
/// is met as U8's is, and U8 behind it folds as U7 does behind U8. Returns the range and the depth used.
pub fn chart_fold(table: &str, depth_bb: f64, raiser: Option<&str>, seat: &str) -> Result<(Range, f64), String> {
    if table != "8max" {
        return Err(format!("no default folding table '{table}' (available: 8max)"));
    }
    let at = |s: &str| SEATS_9MAX.iter().position(|x| x.eq_ignore_ascii_case(s)).ok_or(format!("unknown seat '{s}' ({})", SEATS_9MAX.join(" ")));
    let (seat, raiser) = (at(seat)?, raiser.map(at).transpose()?);
    if raiser.is_some_and(|r| r >= seat) {
        return Err(format!("{} does not act after {}'s open", SEATS_9MAX[seat], SEATS_9MAX[raiser.unwrap()]));
    }
    let key = match raiser {
        None => format!("first {}", SEATS_9MAX[seat.max(1)]),
        Some(0) => format!("vs U8 {}", SEATS_9MAX[seat.max(2)]),
        Some(r) => format!("vs {} {}", SEATS_9MAX[r], SEATS_9MAX[seat]),
    };
    let depth = default_depths().into_iter().min_by(|a, b| (a - depth_bb).abs().total_cmp(&(b - depth_bb).abs())).ok_or("empty table")?;
    // Class names -> grid index.
    let mut by_name = HashMap::new();
    for r in 0..13 {
        for c in 0..13 {
            by_name.insert(crate::combo_range::grid_class_name(r, c), r * 13 + c);
        }
    }
    let mut order: Vec<usize> = vec![];
    let mut here = false;
    for line in TABLE_8MAX.lines() {
        if let Some(rest) = line.strip_prefix("order ") {
            order = rest.split_whitespace().map(|n| by_name.get(n).copied().ok_or(format!("bad class {n}"))).collect::<Result<_, _>>()?;
        } else if let Some(rest) = line.strip_prefix("depth ") {
            here = rest.split_whitespace().next().and_then(|d| d.parse::<f64>().ok()) == Some(depth);
        } else if let Some(rest) = line.strip_prefix(&key).filter(|r| here && r.starts_with(' ')) {
            let mut w = vec![0.0; 169];
            for (k, x) in rest.split_whitespace().enumerate() {
                w[order[k]] = x.parse::<f64>().map_err(|_| format!("bad number in {line:.40}"))? / 1000.0;
            }
            return Ok((range_from_classes(&w)?, depth));
        }
    }
    Err(format!("the {depth}bb table has no '{key}'"))
}

/// HRC's bunching panel (a solved preflop line's effect on the deck).
pub mod panel;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;

    /// Hands that can never come together, counted by hand; none wrong without a folded player's cards in the way.
    #[test]
    fn the_share_of_deals_on_the_wrong_hands() {
        let board = parse_board("Kh7d2c5s9h").unwrap();
        let live = |t: &str| -> Vec<((Card, Card), f32)> {
            let r = Range::parse(t).unwrap();
            (0..52u8).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| ((a, b), r.0[combo_index(a, b)])).filter(|x| x.1 > 0.0).collect()
        };
        let share = |folded: &str, a: &str, c: &str| {
            let b = Bunching::new(&[Range::parse(folded).unwrap()], &board, BunchingMethod::Marginal).unwrap();
            misdealt_share(&b, &board, &[&live(a), &live(c)])
        };
        // KK folded leaves one of the three kings, so AK and KQ never meet. Pairs of hands by how often each hand comes alone (one in
        // three with a king): AK and KQ with two kings 96 / 9, AK and 66 24, 88 and KQ 24, 88 and 66 36. Card pairs miss the last 0.0004.
        let x = share("KK", "AK,88", "KQ,66");
        assert!((x - 96.0 / 9.0 / (96.0 / 9.0 + 24.0 + 24.0 + 36.0)).abs() < 1e-3, "{x}");
        assert!(share("44", "AK,88", "KQ,66") < 1e-3);
        assert_eq!(share("KK", "AK", "KQ"), 1.0);
        // Random folded cards weigh nothing.
        assert!(share("22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32", "AK,88,QJ", "KQ,66") < 1e-9);
    }

    /// One seat's row is the pot table's; a ninth seat reads its neighbour's.
    #[test]
    fn a_seats_fold_from_the_charts() {
        for (range, seat) in default_folded("8max", &["HJ", "BB"], 23.0).unwrap().0.iter().map(|(s, r)| (r, s.as_str())) {
            let raiser = (!matches!(seat, "U8" | "U7" | "LJ")).then_some("HJ");
            let (r, d) = chart_fold("8max", 23.0, raiser, seat).unwrap();
            assert_eq!((&r.0, d), (&range.0, 25.0), "{seat}");
        }
        let one = |raiser: Option<&str>, seat: &str| chart_fold("8max", 40.0, raiser, seat).unwrap().0 .0;
        assert_eq!(one(None, "U9"), one(None, "U8"));
        assert_eq!(one(Some("U9"), "U8"), one(Some("U8"), "U7"));
        assert_eq!(one(Some("U9"), "BTN"), one(Some("U8"), "BTN"));
        assert_ne!(one(Some("CO"), "BTN"), one(None, "BTN"));
        assert!(chart_fold("8max", 40.0, Some("BTN"), "CO").is_err() && chart_fold("8max", 40.0, None, "U10").is_err());
    }

    #[test]
    fn ranks_round_trip() {
        for k in 1..=4 {
            let mut m = (1u64 << k) - 1;
            for i in 0..BINOM[N][k].min(50_000) {
                assert_eq!(rank_of(m), i);
                assert_eq!(unrank(i, k), m);
                m = next_comb(m);
            }
        }
    }

    /// Brute force `W(D)` for small folded ranges: every assignment of disjoint hands.
    fn brute(folded: &[Range], flop: &[Card], dead: &[Card]) -> f64 {
        let blocked = flop.iter().chain(dead).fold(0u64, |m, &c| m | 1 << c);
        fn rec(f: &[Range], used: u64) -> f64 {
            let Some((r, rest)) = f.split_first() else { return 1.0 };
            let mut s = 0.0;
            for a in 0..52u8 {
                for b in 0..a {
                    let m = 1u64 << a | 1 << b;
                    let w = r.0[combo_index(a, b)] as f64;
                    if w != 0.0 && used & m == 0 {
                        s += w * rec(rest, used | m);
                    }
                }
            }
            s
        }
        rec(folded, blocked)
    }

    #[test]
    fn counts_match_brute_force() {
        let flop = parse_board("Kh7d2c").unwrap();
        let folded = [
            Range::parse("AA,KK:0.5,QJs,T9o:0.25,72o").unwrap(),
            Range::parse("AK,QQ,J9s:0.75,54o:0.5").unwrap(),
            Range::parse("KQ,88:0.5,A5s").unwrap(),
        ];
        for groups in [1, 2, 3] {
            for k in 1..=3 {
                let b = Bunching::with_groups(&folded[..k], &flop, BunchingMethod::Exact, groups).unwrap();
                let w0 = brute(&folded[..k], &flop, &[]);
                for dead in ["", "As", "AsAd", "AsKs", "AsAdKs", "AsAdKsQs", "AsAdKsQsJs", "AcAdAhKdQhJh", "8s8h"] {
                    let d = if dead.is_empty() { vec![] } else { parse_board(dead).unwrap() };
                    let exact = brute(&folded[..k], &flop, &d) / w0;
                    let u = |n: usize| (0..k).map(|i| BINOM[N - n - 2 * i][2] as f64).product::<f64>();
                    let want = exact / (u(d.len()) / u(0));
                    let got = b.rho(&d);
                    // Independent groups (groups < k) are an approximation, measured in
                    // results/bunching_2026-12-14.md.
                    if groups >= k {
                        assert!((got - want).abs() < 1e-5 * want, "k={k} dead={dead}: {got} vs {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn random_folds_are_the_identity() {
        let flop = parse_board("Qs9h4d").unwrap();
        let all = Range::parse("22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32").unwrap();
        for k in [1, 2, 4] {
            // Exact groups (sampling would add its noise).
            let b = Bunching::with_groups(&vec![all.clone(); k], &flop, BunchingMethod::Separable, 3).unwrap();
            for dead in ["As", "AsKd", "AsKd5c", "AsKd5c3h"] {
                let r = b.rho(&parse_board(dead).unwrap());
                assert!((r - 1.0).abs() < 1e-9, "{k} {dead} {r}");
            }
        }
    }

    #[test]
    fn sampled_counting_matches_the_exact_count() {
        let flop = parse_board("Kh7d2c").unwrap();
        let (f, _) = default_folded("8max", &["BTN", "BB"], 20.0).unwrap();
        let f: Vec<Range> = f[3..].iter().map(|x| x.1.clone()).collect();
        let exact = Bunching::new(&f, &flop, BunchingMethod::Separable).unwrap();
        let s1 = Bunching::build(&f, &flop, BunchingMethod::Separable, Counting::Sampled(2_000_000)).unwrap();
        let s2 = Bunching::build(&f, &flop, BunchingMethod::Separable, Counting::Sampled(2_000_000)).unwrap();
        for dead in ["As", "AsKd", "AsAdQh", "AsKd5c3h", "8s8h4d4c", "AcAdAhKs"] {
            let d = parse_board(dead).unwrap();
            let (a, b) = (exact.rho(&d), s1.rho(&d));
            assert!((a - b).abs() < 0.004, "{dead}: exact {a} sampled {b}");
            assert_eq!(b, s2.rho(&d), "sampling is deterministic");
        }
    }

    /// A dead set and its suit twins weigh the same to the bit, sampled or counted: the swaps the flop keeps (a paired
    /// and a monotone flop), and one only the whole board keeps (the turn completes Kh 5d 5h to a board hearts and
    /// diamonds swap on). A set that is no twin does not.
    #[test]
    fn suit_twins_weigh_the_same() {
        let (f, _) = default_folded("8max", &["BTN", "BB"], 20.0).unwrap();
        let f: Vec<Range> = f.iter().map(|x| x.1.clone()).collect();
        for (k, counting) in [(6, Counting::Sampled(200_000)), (2, Counting::Groups(3))] {
            for (flop, a, b, other) in [
                ("KsKd5h", "AsQd", "AdQs", "AsQs"),
                ("KsKd5h", "KcTsAsQd", "KcTdAdQs", "KcTdAsQd"),
                ("Qh7h5h", "AsKdTc", "AcKsTd", "AsKsTc"),
                ("Kh5d5h", "KdAhQd", "KdAdQh", "KdAhQh"),
            ] {
                let t = Bunching::build(&f[..k], &parse_board(flop).unwrap(), BunchingMethod::Marginal, counting).unwrap();
                let rho = |s: &str| t.rho(&parse_board(s).unwrap());
                assert_eq!(rho(a).to_bits(), rho(b).to_bits(), "{k} folded, {flop}: {a} {b}");
                assert_ne!(rho(a), rho(other), "{k} folded, {flop}: {a} {other}");
            }
        }
    }

    #[test]
    fn default_table_btn_vs_bb() {
        let (f, d) = default_folded("8max", &["BTN", "BB"], 20.0).unwrap();
        assert_eq!(d, 20.0);
        let seats: Vec<&str> = f.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(seats, ["U8", "U7", "LJ", "HJ", "CO", "SB"]);
        let aa = crate::cards::combo_index(48, 49);
        let s72 = crate::cards::combo_index(20, 1);
        for (s, r) in &f {
            assert_eq!(r.0[aa], 0.0, "{s} never folds AA");
            assert!(r.0[s72] > 0.99, "{s} folds 72o");
        }
        assert!(default_folded("8max", &["BB", "BB"], 20.0).is_err());
    }
}
