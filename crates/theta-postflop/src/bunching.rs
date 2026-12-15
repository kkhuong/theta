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
//! Two ways to use the weights in the solver (`BunchingMethod`):
//! - `Exact`: a weight per (OOP hand, IP hand) pair per board, from the 4-, 5- and 6-card
//!   tables: terminal evaluation is `O(hands^2)` and the matrices take `4 * n_oop * n_ip` bytes
//!   per board (every turn and river card of a flop: about 1,200 boards). River and turn roots.
//! - `Separable` (default): `rho(B + h + g) ~ rho(B + h) rho(B + g) / rho(B) * (1 + sum over
//!   x in h, y in g of K_xy)` with `K_xy = rho(B + x + y) rho(B) / (rho(B + x) rho(B + y)) - 1`
//!   (exact for each hand's own two cards and every pair of cards; drops the interactions of
//!   three or more cards, linear in `K`). Terminal evaluation stays a sweep over the opponent's
//!   hands with per-card accumulators (`3 x 52` multiply-adds per opponent hand), the weights
//!   take two vectors and a 52 x 52 table per board, and only the tables up to four dead cards
//!   are needed. Error against `Exact`: `results/bunching_2026-12-14.md`.

use std::collections::HashMap;

use rayon::prelude::*;

use crate::cards::{combo_index, Card, NUM_CARDS};
use crate::range::Range;

/// Cards left after removing the flop.
const N: usize = 49;
/// Largest table: 6 folded cards (three folded players in one exact group).
const MAX_K: usize = 6;

/// `BINOM[n][k] = C(n, k)` for `n <= 49`, `k <= 6`.
const BINOM: [[usize; MAX_K + 1]; N + 1] = {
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
    /// Pairwise card model: `O(hands x 52)` per terminal, small tables (default).
    #[default]
    Separable,
    /// A weight per hand pair and board: `O(hands^2)` per terminal, `4 * n_oop * n_ip` bytes per
    /// board.
    Exact,
    /// The separable model without the cross terms between the two hands (`K = 0`): each hand's
    /// weight `rho(B + h) / rho(B)` and the board's `rho(B)`. The ordinary terminal sweep on
    /// reweighted reaches (about 1.2x the time of no bunching); what theta-multiway uses.
    Marginal,
}

impl BunchingMethod {
    pub fn parse(s: &str) -> Result<BunchingMethod, String> {
        match s {
            "separable" | "fast" | "default" => Ok(BunchingMethod::Separable),
            "exact" => Ok(BunchingMethod::Exact),
            "marginal" => Ok(BunchingMethod::Marginal),
            _ => Err(format!("unknown bunching method '{s}' (separable, marginal or exact)")),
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
    folded: usize,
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

/// Accepted deals of `Counting::Auto` beyond three folded players.
pub const DEFAULT_SAMPLES: u64 = 4_000_000;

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
            Counting::Auto if folded.len() > 3 && method != BunchingMethod::Exact => Counting::Sampled(DEFAULT_SAMPLES),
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
        let mut b = Bunching { flop, method, groups, exact: Vec::new(), folded: folded.len(), counting: Counting::Groups(group_size) };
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
        self.folded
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
    pub fn rho_mask(&self, dead: u64) -> f64 {
        let d = Compress { flop: self.flop }.mask(dead & !flop_mask(self.flop));
        let n = d.count_ones() as usize;
        if !self.exact.is_empty() && (4..=6).contains(&n) {
            return self.exact[n - 4][rank_of(d)] as f64;
        }
        self.groups.iter().map(|g| g.rho(d)).product()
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
        Ok(Bunching { flop, method: BunchingMethod::Separable, groups: vec![g], exact: Vec::new(), folded: k, counting: Counting::Sampled(kept) })
    }
}

fn flop_mask(flop: [Card; 3]) -> u64 {
    flop.iter().fold(0u64, |m, &c| m | 1 << c)
}

/// Whether a range gives every combo of a hand class the same weight (needed so the weights
/// keep the suit symmetry the isomorphic tree uses).
pub fn suit_symmetric(r: &Range) -> bool {
    let mut first = [f32::NAN; 169];
    for a in 0..NUM_CARDS as Card {
        for b in 0..a {
            let k = crate::range::grid_index((a, b));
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
            r.0[combo_index(a, b)] = w[crate::range::grid_index((a, b))] as f32;
        }
    }
    Ok(r)
}

// ---------------------------------------------------------------------------------------------
// Default folding ranges.

/// The default table (`data/bunching_8max.txt`): GTO Wizard custom trees saved by poker-coach,
/// 8-max ChipEV, equal stacks, BB ante 1bb, at 10/15/20/25/30/40/50/60/80/100bb. Regenerate with
/// `cargo run --release -p theta-library --example bunching_folds -- <gtow dir> <file>`.
const TABLE_8MAX: &str = include_str!("../data/bunching_8max.txt");

/// Seats of an 8-max table in action order (our names: U8 = GTO Wizard's UTG).
pub const SEATS_8MAX: [&str; 8] = ["U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];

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
    let depths = default_depths();
    let depth = *depths
        .iter()
        .min_by(|a, b| (*a - depth_bb).abs().total_cmp(&(*b - depth_bb).abs()))
        .ok_or("empty table")?;
    // Class names -> grid index.
    let mut by_name = HashMap::new();
    for r in 0..13 {
        for c in 0..13 {
            by_name.insert(crate::range::grid_class_name(r, c), r * 13 + c);
        }
    }
    let mut order: Vec<usize> = vec![];
    let mut rows: HashMap<String, Vec<f64>> = HashMap::new();
    let mut here = false;
    for line in TABLE_8MAX.lines() {
        if let Some(rest) = line.strip_prefix("order ") {
            order = rest.split_whitespace().map(|n| by_name.get(n).copied().ok_or(format!("bad class {n}"))).collect::<Result<_, _>>()?;
        } else if let Some(rest) = line.strip_prefix("depth ") {
            here = rest.split_whitespace().next().and_then(|d| d.parse::<f64>().ok()) == Some(depth);
        } else if here && (line.starts_with("first ") || line.starts_with("vs ")) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let nkey = if parts[0] == "first" { 2 } else { 3 };
            let mut w = vec![0.0; 169];
            for (k, x) in parts[nkey..].iter().enumerate() {
                w[order[k]] = x.parse::<f64>().map_err(|_| format!("bad number in {line:.40}"))? / 1000.0;
            }
            rows.insert(parts[..nkey].join(" "), w);
        }
    }
    let mut out = vec![];
    for s in 0..8 {
        if pot.contains(&s) {
            continue;
        }
        let key = if s < opener { format!("first {}", SEATS_8MAX[s]) } else { format!("vs {} {}", SEATS_8MAX[opener], SEATS_8MAX[s]) };
        let w = rows.get(&key).ok_or(format!("the {depth}bb table has no '{key}'"))?;
        out.push((SEATS_8MAX[s].to_string(), range_from_classes(w)?));
    }
    Ok((out, depth))
}

// ---------------------------------------------------------------------------------------------
// Weights inside a game.

/// Per-board weights a game's terminals use (`Game::set_bunching`).
pub(crate) enum BoardWeights {
    /// `rho(B)`, per player `q[h] = rho(B + h) / rho(B)` (0 for hands touching the board), and
    /// `k[x * 52 + y] = K_xy` (0 on the diagonal and for board cards).
    Separable { rb: f64, q: [Vec<f32>; 2], k: Vec<f64> },
    /// `Marginal`: `rho(B)` and the per-hand weights only.
    Marginal { rb: f64, q: [Vec<f32>; 2] },
    /// `m[h * n_ip + g] = rho(B + h + g)` (0 when the hands overlap or touch the board).
    Exact { m: Vec<f32> },
    /// `Exact` on a river board: the hands that miss the board sorted by strength (`ord`, their
    /// strengths `st`), `m` in that order (OOP rows, IP columns), so a showdown is three
    /// contiguous dot products (or multiply-adds) per row.
    ExactRiver { ord: [Vec<u32>; 2], st: [Vec<u32>; 2], m: Vec<f32> },
}

/// Every board of a game with its weights.
pub struct GameBunching {
    pub(crate) boards: HashMap<u64, BoardWeights>,
    pub method: BunchingMethod,
    pub folded: usize,
    pub groups: Vec<usize>,
}

impl GameBunching {
    pub(crate) fn at(&self, board: u64) -> &BoardWeights {
        self.boards.get(&board).expect("bunching weights for every board of the game")
    }

    /// Bytes held by the per-board weights.
    pub fn memory_bytes(&self) -> u64 {
        self.boards
            .values()
            .map(|b| match b {
                BoardWeights::Separable { q, k, .. } => (q[0].len() + q[1].len()) * 4 + k.len() * 8,
                BoardWeights::Marginal { q, .. } => (q[0].len() + q[1].len()) * 4,
                BoardWeights::Exact { m } => m.len() * 4,
                BoardWeights::ExactRiver { ord, m, .. } => m.len() * 4 + (ord[0].len() + ord[1].len()) * 8,
            })
            .sum::<usize>() as u64
    }

    /// Bytes `Exact` weights need for a game with these hands per player on a root board of
    /// `board_len` cards (every turn and river card).
    pub fn exact_bytes(hands: [usize; 2], board_len: usize) -> u64 {
        boards_count(board_len) * hands[0] as u64 * hands[1] as u64 * 4
    }

    /// Build the weights for every board reachable from `root` (52-card list).
    pub(crate) fn build(b: &Bunching, hands: &[Vec<(Card, Card)>; 2], root: &[Card]) -> GameBunching {
        let root_mask = root.iter().fold(0u64, |m, &c| m | 1 << c);
        let mut boards = vec![root_mask];
        let free: Vec<Card> = (0..NUM_CARDS as Card).filter(|c| root_mask & 1 << c == 0).collect();
        if root.len() <= 4 {
            for &t in &free {
                boards.push(root_mask | 1 << t);
            }
        }
        if root.len() == 3 {
            for (i, &t) in free.iter().enumerate() {
                for &r in &free[i + 1..] {
                    boards.push(root_mask | 1 << t | 1 << r);
                }
            }
        }
        let flop = flop_mask(b.flop);
        let built: Vec<(u64, BoardWeights)> = boards
            .par_iter()
            .map(|&bm| {
                let dead = bm & !flop;
                let w = match b.method {
                    BunchingMethod::Separable | BunchingMethod::Marginal => {
                        let rb = b.rho_mask(dead);
                        let mut s = [0.0f64; NUM_CARDS];
                        for (x, sx) in s.iter_mut().enumerate() {
                            if bm & 1 << x == 0 {
                                *sx = b.rho_mask(dead | 1 << x) / rb;
                            }
                        }
                        let mut k = vec![0.0f64; NUM_CARDS * NUM_CARDS];
                        for x in 0..NUM_CARDS {
                            if bm & 1 << x != 0 {
                                continue;
                            }
                            for y in 0..x {
                                if bm & 1 << y != 0 {
                                    continue;
                                }
                                let v = b.rho_mask(dead | 1 << x | 1 << y) / (rb * s[x] * s[y]) - 1.0;
                                k[x * NUM_CARDS + y] = v;
                                k[y * NUM_CARDS + x] = v;
                            }
                        }
                        let q = [0, 1].map(|p| {
                            hands[p]
                                .iter()
                                .map(|&(a, c)| {
                                    if bm & (1 << a | 1 << c) != 0 {
                                        0.0
                                    } else {
                                        (s[a as usize] * s[c as usize] * (1.0 + k[a as usize * NUM_CARDS + c as usize])) as f32
                                    }
                                })
                                .collect()
                        });
                        if b.method == BunchingMethod::Marginal {
                            BoardWeights::Marginal { rb, q }
                        } else {
                            BoardWeights::Separable { rb, q, k }
                        }
                    }
                    BunchingMethod::Exact if bm.count_ones() == 5 => {
                        let board: Vec<Card> = (0..NUM_CARDS as Card).filter(|c| bm & 1 << c != 0).collect();
                        let sorted = |p: usize| -> (Vec<u32>, Vec<u32>) {
                            let mut v: Vec<(u32, u32)> = hands[p]
                                .iter()
                                .enumerate()
                                .filter(|(_, &(a, c))| bm & (1 << a | 1 << c) == 0)
                                .map(|(i, &(a, c))| {
                                    let mut seven = board.clone();
                                    seven.extend([a, c]);
                                    (crate::eval::eval(&seven), i as u32)
                                })
                                .collect();
                            v.sort_unstable();
                            (v.iter().map(|x| x.1).collect(), v.iter().map(|x| x.0).collect())
                        };
                        let ((o0, s0), (o1, s1)) = (sorted(0), sorted(1));
                        let n1 = o1.len();
                        let mut m = vec![0.0f32; o0.len() * n1];
                        for (i, &h) in o0.iter().enumerate() {
                            let (a, c) = hands[0][h as usize];
                            let hm = 1u64 << a | 1 << c;
                            for (o, &g) in m[i * n1..(i + 1) * n1].iter_mut().zip(&o1) {
                                let (x, y) = hands[1][g as usize];
                                let gm = 1u64 << x | 1 << y;
                                if gm & hm == 0 {
                                    *o = b.rho_mask(dead | hm | gm) as f32;
                                }
                            }
                        }
                        BoardWeights::ExactRiver { ord: [o0, o1], st: [s0, s1], m }
                    }
                    BunchingMethod::Exact => {
                        let (n0, n1) = (hands[0].len(), hands[1].len());
                        let mut m = vec![0.0f32; n0 * n1];
                        for (h, &(a, c)) in hands[0].iter().enumerate() {
                            let hm = 1u64 << a | 1 << c;
                            if hm & bm != 0 {
                                continue;
                            }
                            let row = &mut m[h * n1..(h + 1) * n1];
                            for (o, &(x, y)) in row.iter_mut().zip(&hands[1]) {
                                let gm = 1u64 << x | 1 << y;
                                if gm & (bm | hm) == 0 {
                                    *o = b.rho_mask(dead | hm | gm) as f32;
                                }
                            }
                        }
                        BoardWeights::Exact { m }
                    }
                };
                (bm, w)
            })
            .collect();
        GameBunching { boards: built.into_iter().collect(), method: b.method, folded: b.folded, groups: b.groups() }
    }
}

/// Most memory `Game::set_bunching` gives `Exact` weights: `THETA_BUNCHING_EXACT_MB`, default
/// 2048 MB (a turn root fits easily, a flop root with full ranges does not).
pub fn exact_limit_bytes() -> u64 {
    std::env::var("THETA_BUNCHING_EXACT_MB").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(2048) << 20
}

/// What bunching adds to a solve (`estimate_game`).
#[derive(Clone, Debug)]
pub struct GameBunchingEstimate {
    /// Building the folded players' tables (`Bunching::new`).
    pub tables: BunchingEstimate,
    /// Per-board weights kept by the game (`Game::set_bunching`).
    pub weight_bytes: u64,
    /// Time per iteration relative to the same solve without bunching (measured on the M3 Pro,
    /// results/bunching_2026-12-14.md).
    pub time_factor: f64,
    /// `Exact` weights over `exact_limit_bytes`: `Game::set_bunching` refuses.
    pub refused: Option<String>,
}

/// Estimate bunching's memory and time for a game with `hands` per player on a root board of
/// `board_len` cards and `folded` folded players.
pub fn estimate_game(folded: usize, method: BunchingMethod, hands: [usize; 2], board_len: usize) -> GameBunchingEstimate {
    let tables = if folded > 3 && method != BunchingMethod::Exact {
        BunchingEstimate {
            folded,
            groups: vec![folded],
            peak_bytes: 64 * 4 * (BINOM[N][4] + BINOM[N][3] + BINOM[N][2] + N) as u64,
            kept_bytes: 8 * (BINOM[N][4] + BINOM[N][3] + BINOM[N][2] + N + 1) as u64,
            seconds: 0.4 * DEFAULT_SAMPLES as f64 / 1e6 * folded as f64 / 6.0,
        }
    } else {
        Bunching::estimate(folded, method, 3)
    };
    let boards = boards_count(board_len);
    let (weight_bytes, time_factor) = match method {
        BunchingMethod::Separable => (boards * ((hands[0] + hands[1]) as u64 * 4 + 52 * 52 * 8), 5.0),
        BunchingMethod::Marginal => (boards * (hands[0] + hands[1]) as u64 * 4, 1.3),
        BunchingMethod::Exact => (GameBunching::exact_bytes(hands, board_len), 0.4 * hands[0].min(hands[1]) as f64),
    };
    let refused = (method == BunchingMethod::Exact && weight_bytes > exact_limit_bytes()).then(|| {
        format!("exact weights need {:.1} GB (limit {:.1} GB): use the separable model", weight_bytes as f64 / 1e9, exact_limit_bytes() as f64 / 1e9)
    });
    GameBunchingEstimate { tables, weight_bytes, time_factor: if folded == 0 { 1.0 } else { time_factor }, refused }
}

/// Boards below a root of `board_len` cards, the root included.
fn boards_count(board_len: usize) -> u64 {
    match board_len {
        3 => 1 + 49 + 49 * 48 / 2,
        4 => 1 + 48,
        _ => 1,
    }
}

// ---------------------------------------------------------------------------------------------
// Terminal values with bunching (called by the fast walk in place of `fold_into` /
// `showdown_into`).

/// Per-card accumulators of the separable model over the opponent hands added so far:
/// `cum` reach, `card[c]` reach holding `c`, `t[x] = sum_g rr_g (K[x][g1] + K[x][g2])`,
/// `d[c][x] = sum over g holding c of rr_g K[x][other card of g]`.
struct Acc {
    cum: f64,
    card: [f64; NUM_CARDS],
    t: [f64; NUM_CARDS],
    d: Vec<f64>,
}

impl Acc {
    fn new() -> Acc {
        Acc { cum: 0.0, card: [0.0; NUM_CARDS], t: [0.0; NUM_CARDS], d: vec![0.0; NUM_CARDS * NUM_CARDS] }
    }

    #[inline]
    fn add(&mut self, k: &[f64], a: usize, b: usize, rr: f64) {
        self.cum += rr;
        self.card[a] += rr;
        self.card[b] += rr;
        let (ka, kb) = (&k[a * NUM_CARDS..(a + 1) * NUM_CARDS], &k[b * NUM_CARDS..(b + 1) * NUM_CARDS]);
        for ((t, &x), &y) in self.t.iter_mut().zip(ka).zip(kb) {
            *t += rr * (x + y);
        }
        let (lo, hi) = (a.min(b), a.max(b));
        let (d_lo, d_hi) = self.d.split_at_mut(hi * NUM_CARDS);
        let d_lo = &mut d_lo[lo * NUM_CARDS..(lo + 1) * NUM_CARDS];
        let d_hi = &mut d_hi[..NUM_CARDS];
        // d[a] += rr K[b], d[b] += rr K[a] (K symmetric).
        let (k_lo, k_hi) = if lo == a { (ka, kb) } else { (kb, ka) };
        for (d, &x) in d_lo.iter_mut().zip(k_hi) {
            *d += rr * x;
        }
        for (d, &x) in d_hi.iter_mut().zip(k_lo) {
            *d += rr * x;
        }
    }

    /// Bunched opponent reach compatible with our hand `(a, b)`: `sum_g rr_g (1 + sum K)`;
    /// `back` = rr of our own combo in the opponent's list when it was added (subtracted twice).
    #[inline]
    fn query(&self, k: &[f64], a: usize, b: usize, back: f64) -> f64 {
        let base = self.cum - self.card[a] - self.card[b] + back;
        let kab = k[a * NUM_CARDS + b];
        let cross = self.t[a] + self.t[b]
            - (self.d[a * NUM_CARDS + a] + kab * self.card[b] + self.d[b * NUM_CARDS + a])
            - (kab * self.card[a] + self.d[a * NUM_CARDS + b] + self.d[b * NUM_CARDS + b])
            + back * 2.0 * kab;
        base + cross
    }
}

/// Fold terminal: `u` times the bunched compatible opponent reach (`fast::fold_into`).
pub(crate) fn fold_into(
    hands: &[Vec<(Card, Card)>; 2],
    same: &[Vec<i32>; 2],
    w: &BoardWeights,
    trav: usize,
    reach_o: &[f32],
    u: f64,
    out: &mut [f32],
) {
    let opp = 1 - trav;
    match w {
        BoardWeights::Separable { rb, q, k } => {
            let mut acc = Acc::new();
            let mut rr = vec![0.0f64; reach_o.len()];
            for (j, (&(a, b), &r)) in hands[opp].iter().zip(reach_o).enumerate() {
                if r != 0.0 && q[opp][j] != 0.0 {
                    rr[j] = r as f64 * q[opp][j] as f64;
                    acc.add(k, a as usize, b as usize, rr[j]);
                }
            }
            for (h, (o, &(a, b))) in out.iter_mut().zip(&hands[trav]).enumerate() {
                let qt = q[trav][h];
                if qt == 0.0 {
                    *o = 0.0;
                    continue;
                }
                let s = same[trav][h];
                let back = if s >= 0 { rr[s as usize] } else { 0.0 };
                *o = (u * rb * qt as f64 * acc.query(k, a as usize, b as usize, back)) as f32;
            }
        }
        BoardWeights::Exact { m } => exact_terminal(hands, m, trav, reach_o, out, |_, _| u),
        BoardWeights::ExactRiver { ord, st, m } => river_terminal(ord, st, m, trav, reach_o, out, 0.0, 0.0, u),
        BoardWeights::Marginal { rb, q } => {
            // The separable sweep with K = 0 (the fast walk uses its own sweep instead).
            let zero = vec![0.0f64; NUM_CARDS * NUM_CARDS];
            let w = BoardWeights::Separable { rb: *rb, q: q.clone(), k: zero };
            fold_into(hands, same, &w, trav, reach_o, u, out)
        }
    }
}

impl BoardWeights {
    /// `Marginal` weights: `(rho(B), q)`.
    pub(crate) fn marginal(&self) -> Option<(f64, &[Vec<f32>; 2])> {
        match self {
            BoardWeights::Marginal { rb, q } => Some((*rb, q)),
            _ => None,
        }
    }
}

/// A river terminal on `ExactRiver` weights: `cw * W + cl * L + cm * matched` (a fold: `cw = cl
/// = 0`, `cm = u`), from three contiguous segments of each strength-sorted row.
#[allow(clippy::too_many_arguments)]
fn river_terminal(ord: &[Vec<u32>; 2], st: &[Vec<u32>; 2], m: &[f32], trav: usize, reach_o: &[f32], out: &mut [f32], cw: f64, cl: f64, cm: f64) {
    let opp = 1 - trav;
    let n1 = ord[1].len();
    let r: Vec<f32> = ord[opp].iter().map(|&h| reach_o[h as usize]).collect();
    out.fill(0.0);
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(&x, &y)| (x * y) as f64).sum::<f64>();
    // Per OOP row i: IP columns [0, lo) are weaker, [lo, hi) tie, [hi, n1) stronger.
    let (mut lo, mut hi) = (0usize, 0usize);
    if trav == 0 {
        for (i, &h) in ord[0].iter().enumerate() {
            let s = st[0][i];
            while lo < n1 && st[1][lo] < s {
                lo += 1;
            }
            hi = hi.max(lo);
            while hi < n1 && st[1][hi] <= s {
                hi += 1;
            }
            let row = &m[i * n1..(i + 1) * n1];
            let (w, l, all) = (dot(&row[..lo], &r[..lo]), dot(&row[hi..], &r[hi..]), dot(row, &r));
            out[h as usize] = (cw * w + cl * l + cm * all) as f32;
        }
    } else {
        let mut acc = vec![0.0f64; n1];
        for (i, &x) in r.iter().enumerate() {
            if x == 0.0 {
                continue;
            }
            let s = st[0][i];
            while lo < n1 && st[1][lo] < s {
                lo += 1;
            }
            hi = hi.max(lo);
            while hi < n1 && st[1][hi] <= s {
                hi += 1;
            }
            let row = &m[i * n1..(i + 1) * n1];
            let x = x as f64;
            let (cweak, ctie, cstrong) = (x * (cl + cm), x * cm, x * (cw + cm));
            for (a, &y) in acc[..lo].iter_mut().zip(&row[..lo]) {
                *a += cweak * y as f64;
            }
            for (a, &y) in acc[lo..hi].iter_mut().zip(&row[lo..hi]) {
                *a += ctie * y as f64;
            }
            for (a, &y) in acc[hi..].iter_mut().zip(&row[hi..]) {
                *a += cstrong * y as f64;
            }
        }
        for (j, &g) in ord[1].iter().enumerate() {
            out[g as usize] = acc[j] as f32;
        }
    }
}

/// `out[h] = sum_g reach_o[g] M[h][g] coef(h, g)` (M in OOP x IP order).
fn exact_terminal(
    hands: &[Vec<(Card, Card)>; 2],
    m: &[f32],
    trav: usize,
    reach_o: &[f32],
    out: &mut [f32],
    coef: impl Fn(usize, usize) -> f64,
) {
    let n1 = hands[1].len();
    if trav == 0 {
        for (h, o) in out.iter_mut().enumerate() {
            let row = &m[h * n1..(h + 1) * n1];
            let mut s = 0.0f64;
            for (g, (&x, &r)) in row.iter().zip(reach_o).enumerate() {
                if x != 0.0 && r != 0.0 {
                    s += (x * r) as f64 * coef(h, g);
                }
            }
            *o = s as f32;
        }
    } else {
        let mut acc = vec![0.0f64; out.len()];
        for (h, &r) in reach_o.iter().enumerate() {
            if r == 0.0 {
                continue;
            }
            let row = &m[h * n1..(h + 1) * n1];
            for (g, (a, &x)) in acc.iter_mut().zip(row).enumerate() {
                if x != 0.0 {
                    *a += (x * r) as f64 * coef(g, h);
                }
            }
        }
        for (o, a) in out.iter_mut().zip(&acc) {
            *o = *a as f32;
        }
    }
}

/// Showdown terminal with bunching (`fast::showdown_into`): `cw * W + cl * L + cm * matched`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn showdown_into(
    hands: &[Vec<(Card, Card)>; 2],
    same: &[Vec<i32>; 2],
    w: &BoardWeights,
    t: &crate::tree::Showdown,
    trav: usize,
    reach_o: &[f32],
    cw: f64,
    cl: f64,
    cm: f64,
    out: &mut [f32],
) {
    let opp = 1 - trav;
    match w {
        BoardWeights::ExactRiver { ord, st, m } => river_terminal(ord, st, m, trav, reach_o, out, cw, cl, cm),
        BoardWeights::Exact { m } => {
            let (st, so) = (&t.strength[trav], &t.strength[opp]);
            exact_terminal(hands, m, trav, reach_o, out, |h, g| {
                cm + match st[h].cmp(&so[g]) {
                    std::cmp::Ordering::Greater => cw,
                    std::cmp::Ordering::Less => cl,
                    std::cmp::Ordering::Equal => 0.0,
                }
            });
        }
        BoardWeights::Marginal { .. } => unreachable!("the fast walk evaluates marginal weights itself"),
        BoardWeights::Separable { rb, q, k } => {
            let (mine, theirs) = (&t.items[trav], &t.items[opp]);
            out.fill(0.0);
            let valid = &mine[1..mine.len() - 1];
            let last = theirs.len() - 1;
            let rr = |idx: usize| reach_o[idx] as f64 * q[opp][idx] as f64;
            let mut acc = Acc::new();
            let mut wv = vec![0.0f64; out.len()];
            let mut upto = vec![0.0f64; out.len()];
            let mut added = vec![false; reach_o.len()];
            let mut j = 1;
            let mut i = 0;
            let add = |acc: &mut Acc, added: &mut [bool], it: &crate::tree::ShowItem| {
                let x = rr(it.index as usize);
                if x != 0.0 {
                    acc.add(k, it.cards[0] as usize, it.cards[1] as usize, x);
                    added[it.index as usize] = true;
                }
            };
            let back = |added: &[bool], h: usize| {
                let s = same[trav][h];
                if s >= 0 && added[s as usize] {
                    rr(s as usize)
                } else {
                    0.0
                }
            };
            while i < valid.len() {
                let s = valid[i].strength;
                let mut e = i + 1;
                while e < valid.len() && valid[e].strength == s {
                    e += 1;
                }
                while theirs[j].strength < s {
                    add(&mut acc, &mut added, &theirs[j]);
                    j += 1;
                }
                for it in &valid[i..e] {
                    let h = it.index as usize;
                    wv[h] = acc.query(k, it.cards[0] as usize, it.cards[1] as usize, back(&added, h));
                }
                while theirs[j].strength == s {
                    add(&mut acc, &mut added, &theirs[j]);
                    j += 1;
                }
                for it in &valid[i..e] {
                    let h = it.index as usize;
                    upto[h] = acc.query(k, it.cards[0] as usize, it.cards[1] as usize, back(&added, h));
                }
                i = e;
            }
            for it in &theirs[j..last] {
                add(&mut acc, &mut added, it);
            }
            for it in valid {
                let h = it.index as usize;
                let qt = q[trav][h] as f64;
                if qt == 0.0 {
                    continue;
                }
                let matched = acc.query(k, it.cards[0] as usize, it.cards[1] as usize, back(&added, h));
                let lose = matched - upto[h];
                out[h] = (rb * qt * (cw * wv[h] + cl * lose + cm * matched)) as f32;
            }
        }
    }
}

/// f64 bunched match weights at the root (`fold_values` with `u = 1`), for normalising EVs.
pub(crate) fn match_weights(
    hands: &[Vec<(Card, Card)>; 2],
    same: &[Vec<i32>; 2],
    w: &BoardWeights,
    trav: usize,
    reach_o: &[f32],
) -> Vec<f64> {
    let mut out = vec![0.0f32; hands[trav].len()];
    // f32 output is enough for normalisation (relative 1e-7).
    fold_into(hands, same, w, trav, reach_o, 1.0, &mut out);
    out.iter().map(|&x| x as f64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;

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

    use crate::solver::{BuildOptions, Game};
    use crate::tree::{StreetSizes, TreeConfig};

    const BB: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
    const BTN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
    /// Folding ranges: everything but an early-position open.
    const FOLDS: [&str; 3] = [
        "22-66,A2s-A9s,K2s-K9s,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o-ATo,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
        "22-44,A2s-A6s,K2s-K8s,Q2s-Q9s,J2s-J9s,T2s-T8s,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o-A9o,K2o-KTo,Q2o-QJo,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
        "22,A2s-A3s,K2s-K6s,Q2s-Q8s,J2s-J7s,T2s-T6s,92s-95s,82s-85s,72s-74s,62s-63s,52s,42s,32s,A2o-A7o,K2o-K9o,Q2o-QTo,J2o-JTo,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
    ];

    fn game(board: &str, bets: &[f64], oop: &str, ip: &str) -> Game {
        let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], donk: None, allin: !bets.is_empty() };
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 200.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = sizes.clone();
            }
        }
        Game::with_options(cfg, [&Range::parse(oop).unwrap(), &Range::parse(ip).unwrap()], BuildOptions::default()).unwrap()
    }

    fn folds(k: usize) -> Vec<Range> {
        (0..k).map(|i| Range::parse(FOLDS[i % 3]).unwrap()).collect()
    }

    /// Check-down from the turn: OOP's EV is a weighted equity, computed here pair by pair and
    /// river by river from `rho` (the definition) and compared with the solver's.
    #[test]
    fn checkdown_ev_matches_the_definition() {
        let board = "Kh7d2c5s";
        let (oop, ip) = ("AA,KQ,77,T9s,65s,A5o", "KK,KJ,98s,55,AQo,J9o");
        for k in [1, 2, 3] {
            let b = Bunching::new(&folds(k), &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
            let mut g = game(board, &[], oop, ip);
            let plain = g.ev_fast()[0];
            // The definition.
            let bc = parse_board(board).unwrap();
            let (mut num, mut den) = (0.0, 0.0);
            for (h, &(a, c)) in g.t.hands[0].iter().enumerate() {
                for (j, &(x, y)) in g.t.hands[1].iter().enumerate() {
                    let m = 1u64 << a | 1 << c | 1 << x | 1 << y;
                    if m.count_ones() < 4 {
                        continue;
                    }
                    let w = (g.t.weights[0][h] * g.t.weights[1][j]) as f64;
                    for r in 0..52u8 {
                        if m & 1 << r != 0 || bc.contains(&r) {
                            continue;
                        }
                        let mut b7 = bc.clone();
                        b7.push(r);
                        let rho = b.rho_mask(m | 1 << r | bc.iter().fold(0, |z, &c| z | 1 << c));
                        let s0 = crate::eval::eval(&[a, c, b7[0], b7[1], b7[2], b7[3], b7[4]]);
                        let s1 = crate::eval::eval(&[x, y, b7[0], b7[1], b7[2], b7[3], b7[4]]);
                        let pay = match s0.cmp(&s1) {
                            std::cmp::Ordering::Greater => 100.0,
                            std::cmp::Ordering::Less => 0.0,
                            std::cmp::Ordering::Equal => 50.0,
                        };
                        num += w * rho * pay;
                        den += w * rho;
                    }
                }
            }
            let want = num / den;
            for method in [BunchingMethod::Exact, BunchingMethod::Separable, BunchingMethod::Marginal] {
                let b = Bunching::new(&folds(k), &parse_board(board).unwrap(), method).unwrap();
                g.set_bunching(&b).unwrap();
                let got = g.ev_fast()[0];
                let tol = if method == BunchingMethod::Exact { 1e-4 } else { 0.02 };
                assert!((got - want).abs() < tol, "k={k} {method:?}: {got} vs {want} (no bunching {plain})");
                assert!((got - plain).abs() > 1e-4, "bunching moves the EV ({got} vs {plain})");
            }
            g.clear_bunching();
            assert_eq!(g.ev_fast()[0], plain);
        }
    }

    /// Random folding ranges are the identity: the solve equals the solve without bunching.
    #[test]
    fn random_folding_ranges_change_nothing() {
        let all = Range::parse("22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32").unwrap();
        for method in [BunchingMethod::Separable, BunchingMethod::Exact, BunchingMethod::Marginal] {
            let mut plain = game("Kh7d2c5s", &[75.0], BB, BTN);
            let mut bun = game("Kh7d2c5s", &[75.0], BB, BTN);
            let b = Bunching::new(&vec![all.clone(); 2], &bun.cfg.board, method).unwrap();
            bun.set_bunching(&b).unwrap();
            for _ in 0..30 {
                plain.iterate();
                bun.iterate();
            }
            let (e0, e1) = (plain.exploitability_fast().0, bun.exploitability_fast().0);
            let (v0, v1) = (plain.ev_fast(), bun.ev_fast());
            assert!((e0 - e1).abs() < 1e-3, "{method:?}: exploitability {e0} vs {e1}");
            assert!((v0[0] - v1[0]).abs() < 1e-3, "{method:?}: EV {v0:?} vs {v1:?}");
        }
    }

    /// The separable model stays close to the exact weights on a solved turn spot.
    #[test]
    fn separable_tracks_exact() {
        let mut ev = vec![];
        for method in [BunchingMethod::Exact, BunchingMethod::Separable] {
            let mut g = game("Kh7d2c5s", &[75.0], BB, BTN);
            let b = Bunching::new(&folds(3), &g.cfg.board, method).unwrap();
            g.set_bunching(&b).unwrap();
            for _ in 0..60 {
                g.iterate();
            }
            assert!(g.exploitability_fast().0 < 1.0, "{method:?} converges");
            ev.push(g.ev_fast()[0]);
        }
        assert!((ev[0] - ev[1]).abs() < 0.05, "{ev:?}");
    }
}
