//! The bunching effect inside a game: per-board weights of a game's terminals from theta-cards' card-removal
//! counting ([`Bunching`]; the model and its two uses, `BunchingMethod`, are described there), and the
//! terminal sweeps that apply them.

use std::collections::HashMap;

use rayon::prelude::*;

use crate::cards::{Card, NUM_CARDS};
pub use theta_cards::bunching::*;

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

/// `a / b`, and 0 where `b` is: a board or hand the folded players' cards rule out (narrow folding ranges that must hold
/// the card) weighs nothing. 0 / 0 made every value of the game NaN until 2026-12-24.
pub(crate) fn ratio(a: f64, b: f64) -> f64 {
    if b > 0.0 { a / b } else { 0.0 }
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

    /// Whether two games weigh every hand alike with the `Marginal` model (one spot edited in its stacks or sizes, the same
    /// players folded): what a head start between them needs (`warm::edit_refusal`).
    pub fn same_marginals(&self, o: &GameBunching) -> bool {
        self.boards.len() == o.boards.len()
            && self.boards.iter().all(|(m, a)| match (a, o.boards.get(m)) {
                (BoardWeights::Marginal { rb, q }, Some(BoardWeights::Marginal { rb: r2, q: q2 })) => rb == r2 && q == q2,
                _ => false,
            })
    }

    /// Whether any two live hands can be dealt on the root `board`: apart, off the board, and not always held by the folded
    /// players. (By cards and not by a sum: `Separable`'s rounding leaves a little where nothing can come.)
    pub(crate) fn any_deal(&self, board: &[Card], hands: &[Vec<(Card, Card)>; 2], weights: [&[f32]; 2]) -> bool {
        let bm = board.iter().fold(0u64, |m, &c| m | 1 << c);
        let mask = |(a, c): (Card, Card)| 1u64 << a | 1 << c;
        let live = |p: usize| (0..hands[p].len()).filter(|&h| weights[p][h] > 0.0 && mask(hands[p][h]) & bm == 0).collect::<Vec<_>>();
        let (l0, l1) = (live(0), live(1));
        let apart = |h: usize, g: usize| mask(hands[0][h]) & mask(hands[1][g]) == 0;
        match self.at(bm) {
            BoardWeights::Marginal { q, .. } | BoardWeights::Separable { q, .. } => l0.iter().any(|&h| q[0][h] > 0.0 && l1.iter().any(|&g| q[1][g] > 0.0 && apart(h, g))),
            BoardWeights::Exact { m } => l0.iter().any(|&h| l1.iter().any(|&g| m[h * hands[1].len() + g] > 0.0)),
            BoardWeights::ExactRiver { ord, m, .. } => {
                ord[0].iter().enumerate().any(|(i, &h)| weights[0][h as usize] > 0.0 && ord[1].iter().enumerate().any(|(j, &g)| weights[1][g as usize] > 0.0 && m[i * ord[1].len() + j] > 0.0))
            }
        }
    }

    /// Whether the swaps a tree uses (`sym`, on the starting board `root`) take the weights of every board to those of its twin, bit
    /// for bit: a left-out card's terminals are valued with its twin's board.
    pub(crate) fn twins_alike(&self, root: &[Card], sym: &[bool; 6], seats: &[crate::twins::Seat<'_>; 2]) -> Result<(), String> {
        use crate::tree::{swap_suits, SUIT_PAIRS};
        let to = |mask: u64, pair| (0..NUM_CARDS as Card).filter(|&c| mask >> c & 1 == 1).fold(0u64, |m, c| m | 1 << swap_suits(c, pair));
        let boards: Vec<(&u64, &BoardWeights)> = self.boards.iter().collect();
        (0..6).filter(|&k| sym[k]).try_for_each(|k| {
            let swaps: [&[u32]; 2] = [0, 1].map(|p| seats[p].swaps[k].as_deref().expect("checked by twins::swaps"));
            boards.par_iter().try_for_each(|&(&bm, w)| {
                let twin = to(bm, SUIT_PAIRS[k]);
                if twin < bm || self.boards.get(&twin).is_some_and(|v| w.same_swapped(v, SUIT_PAIRS[k], swaps)) {
                    return Ok(());
                }
                Err(format!(
                    "suit twins: the bunching weights of a board below {} differ from its twin's in another suit",
                    root.iter().map(|&c| crate::cards::card_str(c)).collect::<String>()
                ))
            })
        })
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
        let flop = flop_mask(b.flop());
        let built: Vec<(u64, BoardWeights)> = boards
            .par_iter()
            .map(|&bm| {
                let dead = bm & !flop;
                let w = match b.method() {
                    BunchingMethod::Separable | BunchingMethod::Marginal => {
                        let rb = b.rho_mask(dead);
                        let mut s = [0.0f64; NUM_CARDS];
                        for (x, sx) in s.iter_mut().enumerate() {
                            // (A board or a card that cannot be live, held by the folded players on every deal: weight 0, not 0 / 0.)
                            if bm & 1 << x == 0 {
                                *sx = ratio(b.rho_mask(dead | 1 << x), rb);
                            }
                        }
                        let mut k = vec![0.0f64; NUM_CARDS * NUM_CARDS];
                        for x in 0..NUM_CARDS {
                            if bm & 1 << x != 0 {
                                continue;
                            }
                            for y in 0..x {
                                if bm & 1 << y != 0 || s[x] * s[y] == 0.0 {
                                    continue;
                                }
                                // `s[x] * s[y]` first: the same bits for a suit twin, whose cards may come in the other order.
                                let v = ratio(b.rho_mask(dead | 1 << x | 1 << y), rb * (s[x] * s[y])) - 1.0;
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
                        if b.method() == BunchingMethod::Marginal {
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
        GameBunching { boards: built.into_iter().collect(), method: b.method(), folded: b.folded(), groups: b.groups() }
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
    /// Time per iteration relative to the same solve without bunching (`estimate_game`).
    pub time_factor: f64,
    /// `Exact` weights over `exact_limit_bytes`: `Game::set_bunching` refuses.
    pub refused: Option<String>,
}

/// Estimate bunching's memory and time for a game with `hands` per player on a root board of
/// `board_len` cards and `folded` folded players.
pub fn estimate_game(folded: usize, method: BunchingMethod, hands: [usize; 2], board_len: usize) -> GameBunchingEstimate {
    let tables = if folded > 3 && method != BunchingMethod::Exact {
        BunchingEstimate { seconds: 0.4 * auto_samples(method) as f64 / 1e6 * folded as f64 / 6.0, ..Bunching::estimate_sampled(folded) }
    } else {
        Bunching::estimate(folded, method, 3)
    };
    let boards = boards_count(board_len);
    // Time per iteration against no bunching, by street (river, turn, flop), on a 4-core x86 machine (results/bunching_everywhere_2026-12-24,
    // `bunching_exact_time`). Where solves without weights have the faster river walk (`kernel::phases`), which none of the methods
    // has, the same work weighs more against them.
    let fast = crate::kernel::phases();
    let street = |by: [f64; 3]| by[5 - board_len.clamp(3, 5)];
    let marginal = if fast { street([2.2, 1.8, 1.35]) } else { 1.13 };
    let exact = if fast { street([0.15, 0.1, 0.05]) } else { street([0.07, 0.055, 0.03]) };
    let (weight_bytes, time_factor) = match method {
        BunchingMethod::Separable => (boards * ((hands[0] + hands[1]) as u64 * 4 + 52 * 52 * 8), 5.0),
        BunchingMethod::Marginal => (boards * (hands[0] + hands[1]) as u64 * 4, marginal),
        BunchingMethod::Exact => (GameBunching::exact_bytes(hands, board_len), (exact * hands[0].min(hands[1]) as f64).max(marginal)),
    };
    let refused = (method == BunchingMethod::Exact && weight_bytes > exact_limit_bytes()).then(|| {
        format!("exact weights need {:.1} GB (limit {:.1} GB): use the marginal or the separable model", weight_bytes as f64 / 1e9, exact_limit_bytes() as f64 / 1e9)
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
    /// Whether `other` holds these weights with the suits of `pair` swapped (`swaps`: each player's hands), to the bit.
    fn same_swapped(&self, other: &BoardWeights, pair: (u8, u8), swaps: [&[u32]; 2]) -> bool {
        let rows = |a: &[f32], b: &[f32], q: &[u32]| a.len() == b.len() && a.iter().zip(q).all(|(x, &h)| x.to_bits() == b[h as usize].to_bits());
        let hands = |a: &[Vec<f32>; 2], b: &[Vec<f32>; 2]| (0..2).all(|p| rows(&a[p], &b[p], swaps[p]));
        match (self, other) {
            (BoardWeights::Marginal { rb, q }, BoardWeights::Marginal { rb: rb2, q: q2 }) => rb.to_bits() == rb2.to_bits() && hands(q, q2),
            (BoardWeights::Separable { rb, q, k }, BoardWeights::Separable { rb: rb2, q: q2, k: k2 }) => {
                let to: [usize; NUM_CARDS] = std::array::from_fn(|c| crate::tree::swap_suits(c as Card, pair) as usize);
                rb.to_bits() == rb2.to_bits()
                    && hands(q, q2)
                    && k.chunks_exact(NUM_CARDS).zip(&to).all(|(row, &y)| {
                        let twin = &k2[y * NUM_CARDS..(y + 1) * NUM_CARDS];
                        row.iter().zip(&to).all(|(x, &z)| x.to_bits() == twin[z].to_bits())
                    })
            }
            (BoardWeights::Exact { m }, BoardWeights::Exact { m: m2 }) => {
                let n1 = swaps[1].len();
                m.len() == m2.len() && m.chunks_exact(n1).zip(swaps[0]).all(|(row, &h)| rows(row, &m2[h as usize * n1..(h as usize + 1) * n1], swaps[1]))
            }
            (BoardWeights::ExactRiver { ord, m, .. }, BoardWeights::ExactRiver { ord: ord2, m: m2, .. }) => {
                // The hands by strength: where each hand's twin stands in the other board's order.
                let at: [Option<Vec<u32>>; 2] = [0, 1].map(|p| {
                    let mut place = vec![u32::MAX; swaps[p].len()];
                    ord2[p].iter().enumerate().for_each(|(i, &h)| place[h as usize] = i as u32);
                    let to: Vec<u32> = ord[p].iter().map(|&h| place[swaps[p][h as usize] as usize]).collect();
                    (ord[p].len() == ord2[p].len() && !to.contains(&u32::MAX)).then_some(to)
                });
                let ([Some(rows_to), Some(cols_to)], n1) = (&at, ord[1].len()) else { return false };
                n1 == 0 || m.chunks_exact(n1).zip(rows_to).all(|(row, &i)| rows(row, &m2[i as usize * n1..(i as usize + 1) * n1], cols_to))
            }
            _ => false,
        }
    }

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
    use crate::range::Range;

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
        let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: !bets.is_empty() };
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

    /// A reduced tree is exact with sampled counts: per board, twin hands and card pairs weigh the same to the bit, and
    /// the answer written out on the full tree has the reported gain (before 2026-12-24 the sampling noise of the
    /// left-out cards came on top: 20,000 deals here, so it shows).
    #[test]
    fn a_reduced_tree_reports_its_true_gain_with_sampled_counts() {
        for (board, method) in [("Qs7s2h5s", BunchingMethod::Marginal), ("Kh5d5hKd", BunchingMethod::Separable), ("Qh7h5h2c", BunchingMethod::Marginal)] {
            let mut g = game(board, &[75.0], BB, BTN);
            assert!(g.is_isomorphic(), "{board}");
            let b = Bunching::build(&folds(6), &g.cfg.board, method, Counting::Sampled(20_000)).unwrap();
            g.set_bunching(&b).unwrap();
            for _ in 0..30 {
                g.iterate();
            }
            let (said, ev) = (g.exploitability_fast().0, g.ev_fast());
            g.expand_isomorphic();
            let (gain, full) = (g.exploitability_fast().0, g.ev_fast());
            assert!((said - gain).abs() < 1e-4, "{board} {method:?}: reported {said}, on the full tree {gain}");
            assert!((ev[0] - full[0]).abs() < 1e-4 && (ev[1] - full[1]).abs() < 1e-4, "{board} {method:?}: {ev:?} vs {full:?}");
        }
    }

    /// The per-board weights themselves: every suit swap that takes one board of the game into another takes the weights
    /// of its hands and card pairs along, to the bit.
    #[test]
    fn twin_boards_have_the_same_weights() {
        let mut g = game("KhKd5h", &[], BB, BTN);
        let b = Bunching::build(&folds(6), &g.cfg.board, BunchingMethod::Separable, Counting::Sampled(20_000)).unwrap();
        g.set_bunching(&b).unwrap();
        let flop = flop_mask(b.flop());
        let w = g.bunching().unwrap();
        let mut seen = 0;
        for (&bm, x) in &w.boards {
            for sw in crate::tree::SUIT_PAIRS {
                let to = |c: Card| c - c % 4 + if c % 4 == sw.0 { sw.1 } else if c % 4 == sw.1 { sw.0 } else { c % 4 };
                let other = (0..52u8).filter(|&c| bm >> c & 1 == 1).fold(0u64, |m, c| m | 1 << to(c));
                if other & flop != flop {
                    continue;
                }
                let (BoardWeights::Separable { rb, q, k }, BoardWeights::Separable { rb: rb2, q: q2, k: k2 }) = (x, w.at(other)) else { panic!() };
                assert_eq!(rb.to_bits(), rb2.to_bits());
                for p in 0..2 {
                    for (h, &(a, c)) in g.t.hands[p].iter().enumerate() {
                        if bm & (1 << a | 1 << c) != 0 {
                            continue; // on the board: weight 0, and its twin may lie on the flop
                        }
                        let (y, z) = (to(a), to(c));
                        let t = g.t.hands[p].iter().position(|&u| u == (y, z) || u == (z, y)).unwrap();
                        assert_eq!(q[p][h].to_bits(), q2[p][t].to_bits(), "board {bm:x}, hand {a} {c}");
                    }
                }
                for a in 0..52u8 {
                    for c in 0..52u8 {
                        let at = |x: Card, y: Card| x as usize * NUM_CARDS + y as usize;
                        assert_eq!(k[at(a, c)].to_bits(), k2[at(to(a), to(c))].to_bits(), "board {bm:x}, cards {a} {c}");
                    }
                }
                seen += 1;
            }
        }
        assert!(seen > 1000, "{seen} twins");
    }
}
