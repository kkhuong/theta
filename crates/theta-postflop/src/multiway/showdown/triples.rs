//! The mass of the deals of three opponents, kept up to date while their hands enter one by one, and read for a hand of
//! the traverser with what its two cards block taken out. What a four-player showdown is counted with (`four.rs`); the
//! derivation is in docs/reference/multiway.md ("Four players").
//!
//! Each opponent `i` is a symmetric 52 x 52 matrix `A_i`: the weight of its hand {c, d} at (c, d). Names used below:
//! `s_i[c]` the weight of i's hands with card c, `T_i` the weight of all of them, and for opponent `i` its neighbours
//! `next(i)` and `prev(i)` in the circle 0, 1, 2. A deal is one hand of each opponent, no card twice.

use crate::simd::v::{add, mul, sub, V};

/// Cards, and a number for each of them in groups of four (one vector register on processors that have AVX).
const CARDS: usize = 52;
const LANES: usize = 4;
type Row = [V<LANES>; CARDS / LANES];
type Grid = Box<[Row; CARDS]>;

const ZERO: Row = [[0.0; LANES]; CARDS / LANES];

fn grid() -> Grid {
    Box::new([ZERO; CARDS])
}

#[inline(always)]
fn at(row: &Row, c: usize) -> f64 {
    row[c / LANES][c % LANES]
}

#[inline(always)]
fn bump(row: &mut Row, c: usize, by: f64) {
    row[c / LANES][c % LANES] += by;
}

#[inline(always)]
fn splat(x: f64) -> V<LANES> {
    [x; LANES]
}

#[inline(always)]
fn sum(x: V<LANES>) -> f64 {
    (x[0] + x[1]) + (x[2] + x[3])
}

/// `row += w * from`.
#[inline(always)]
fn add_scaled(row: &mut Row, w: f64, from: &Row) {
    for (x, &y) in row.iter_mut().zip(from) {
        *x = add(*x, mul(splat(w), y));
    }
}

const fn next(i: usize) -> usize {
    (i + 1) % 3
}

const fn prev(i: usize) -> usize {
    (i + 2) % 3
}

/// One opponent's hands so far.
struct Side {
    /// `A_i`.
    hand: Grid,
    /// `s_i`.
    card: Row,
    /// `T_i`.
    all: f64,
}

/// See the head of the file.
pub(super) struct Triples {
    side: [Side; 3],
    /// `[i]`: the product `A_i A_next(i)`.
    chain: [Grid; 3],
    /// `[i][j][c]`: `sum_d A_i[c][d] s_j[d]`.
    dot: [[Row; 3]; 3],
    /// `[i]`, of the two opponents other than i: the weight of the same hand twice less `s . s`.
    rest: [f64; 3],
    /// The mass of all deals.
    all: f64,
}

impl Triples {
    pub(super) fn new() -> Triples {
        Triples {
            side: std::array::from_fn(|_| Side { hand: grid(), card: ZERO, all: 0.0 }),
            chain: std::array::from_fn(|_| grid()),
            dot: [[ZERO; 3]; 3],
            rest: [0.0; 3],
            all: 0.0,
        }
    }

    pub(super) fn clear(&mut self) {
        for side in &mut self.side {
            side.hand.fill(ZERO);
            side.card = ZERO;
            side.all = 0.0;
        }
        self.chain.iter_mut().for_each(|c| c.fill(ZERO));
        self.dot = [[ZERO; 3]; 3];
        self.rest = [0.0; 3];
        self.all = 0.0;
    }

    /// Whether no deal is in yet (an opponent without a hand).
    pub(super) fn is_empty(&self) -> bool {
        self.side.iter().any(|s| s.all == 0.0)
    }

    /// Opponent `i`'s hand {p, q} gains the weight `w`.
    pub(super) fn add(&mut self, i: usize, (p, q): (u8, u8), w: f64) {
        let (p, q) = (p as usize, q as usize);
        let (n, v) = (next(i), prev(i));
        self.all += w * self.pairs(i, p, q);
        // A_i changes by w at (p, q) and (q, p): two rows of A_i A_n, two columns of A_v A_i.
        add_scaled(&mut self.chain[i][p], w, &self.side[n].hand[q]);
        add_scaled(&mut self.chain[i][q], w, &self.side[n].hand[p]);
        for (row, hands) in self.chain[v].iter_mut().zip(self.side[v].hand.iter()) {
            bump(row, p, w * at(hands, q));
            bump(row, q, w * at(hands, p));
        }
        for (j, other) in [(n, v), (v, n)] {
            let Side { hand, card, .. } = &self.side[j];
            let (sp, sq) = (at(card, p), at(card, q));
            self.rest[other] += w * (at(&hand[p], q) - sp - sq);
            bump(&mut self.dot[i][j], p, w * sq);
            bump(&mut self.dot[i][j], q, w * sp);
            for ((x, &a), &b) in self.dot[j][i].iter_mut().zip(&hand[p]).zip(&hand[q]) {
                *x = add(*x, mul(splat(w), add(a, b)));
            }
        }
        let side = &mut self.side[i];
        side.all += w;
        bump(&mut side.card, p, w);
        bump(&mut side.card, q, w);
        bump(&mut side.hand[p], q, w);
        bump(&mut side.hand[q], p, w);
    }

    /// The mass of the pairs of hands of the opponents other than `i`, disjoint and without the cards p and q.
    #[inline(always)]
    fn pairs(&self, i: usize, p: usize, q: usize) -> f64 {
        let (j, k) = (next(i), prev(i));
        let (a, b, ab) = (&self.side[j], &self.side[k], &self.chain[j]);
        let (apq, bpq) = (at(&a.hand[p], q), at(&b.hand[p], q));
        let (ap, aq, bp, bq) = (at(&a.card, p), at(&a.card, q), at(&b.card, p), at(&b.card, q));
        let blocked = |c: usize| at(&self.dot[j][k], c) + at(&self.dot[k][j], c) - 2.0 * at(&ab[c], c);
        (a.all - ap - aq + apq) * (b.all - bp - bq + bpq) + self.rest[i] + blocked(p) + blocked(q) - at(&ab[p], q) - at(&ab[q], p)
            + apq * bpq
            + (ap - apq) * (bp - bpq)
            + (aq - apq) * (bq - bpq)
    }

    /// The mass of the deals in which an opponent holds the card c: `pairs(i, c, d)` by opponent i's other card d.
    fn with_card(&self, c: usize) -> f64 {
        let mut total = splat(0.0);
        for i in 0..3 {
            let (j, k) = (next(i), prev(i));
            let (a, b, ab) = (&self.side[j], &self.side[k], &self.chain[j]);
            let (ac, bc) = (at(&a.card, c), at(&b.card, c));
            let (a_left, b_left) = (splat(a.all - ac), splat(b.all - bc));
            let fixed = splat(self.rest[i] + at(&self.dot[j][k], c) + at(&self.dot[k][j], c) - 2.0 * at(&ab[c], c));
            let (ac, bc) = (splat(ac), splat(bc));
            for g in 0..CARDS / LANES {
                let held = self.side[i].hand[c][g];
                if held == [0.0; LANES] {
                    continue;
                }
                let d = g * LANES;
                let (acd, bcd, ad, bd) = (a.hand[c][g], b.hand[c][g], a.card[g], b.card[g]);
                let column: V<LANES> = [at(&ab[d], c), at(&ab[d + 1], c), at(&ab[d + 2], c), at(&ab[d + 3], c)];
                let twice: V<LANES> = [at(&ab[d], d), at(&ab[d + 1], d + 1), at(&ab[d + 2], d + 2), at(&ab[d + 3], d + 3)];
                let free = mul(add(sub(a_left, ad), acd), add(sub(b_left, bd), bcd));
                let hit = sub(sub(add(self.dot[j][k][g], self.dot[k][j][g]), add(twice, twice)), add(ab[c][g], column));
                let back = add(mul(acd, bcd), add(mul(sub(ac, acd), sub(bc, bcd)), mul(sub(ad, acd), sub(bd, bcd))));
                total = add(total, mul(held, add(add(free, fixed), add(hit, back))));
            }
        }
        sum(total)
    }

    /// The mass of the deals in which the opponents hold both cards a and b: one of them both, or two of them one each
    /// and the third neither.
    fn with_both(&self, a: usize, b: usize) -> f64 {
        let mut total = 0.0;
        for k in 0..3 {
            // The third opponent is k; x and y stand for i's and j's card of {a, b}.
            let (i, j) = (prev(k), next(k));
            let (ai, aj, third) = (&self.side[i], &self.side[j], &self.side[k]);
            let (iab, jab, kab) = (at(&ai.hand[a], b), at(&aj.hand[a], b), at(&third.hand[a], b));
            if iab != 0.0 {
                total += iab * self.pairs(i, a, b);
            }
            let (ik, kj, ji) = (&self.chain[i], &self.chain[k], &self.chain[j]);
            let (ia, ib, ja, jb) = (&ai.hand[a], &ai.hand[b], &aj.hand[a], &aj.hand[b]);
            // Row by row: sum_d A_i[x][d] A_j[y][d] m[d] with m the third's weight on d without a and b, and
            // (A_i A_k)[x] . A_j[y].
            let (mut same_ab, mut same_ba, mut via_ab, mut via_ba) = (splat(0.0), splat(0.0), splat(0.0), splat(0.0));
            for g in 0..CARDS / LANES {
                let m = sub(sub(third.card[g], third.hand[a][g]), third.hand[b][g]);
                same_ab = add(same_ab, mul(mul(ia[g], jb[g]), m));
                same_ba = add(same_ba, mul(mul(ib[g], ja[g]), m));
                via_ab = add(via_ab, mul(ik[a][g], jb[g]));
                via_ba = add(via_ba, mul(ik[b][g], ja[g]));
            }
            let (ka, kb) = (at(&third.card, a), at(&third.card, b));
            let left = third.all - ka - kb + kab;
            for (x, y, same, via, kx, ky) in [(a, b, sum(same_ab), sum(via_ab), ka, kb), (b, a, sum(same_ba), sum(via_ba), kb, ka)] {
                // i's and j's weight on their card without the other one, and the same times m.
                let (ix, jy) = (at(&ai.card, x) - iab, at(&aj.card, y) - jab);
                let im = at(&self.dot[i][k], x) - at(&ik[x], x) - at(&ik[x], y) - iab * (ky - kab);
                let jm = at(&self.dot[j][k], y) - at(&kj[y], y) - at(&kj[x], y) - jab * (kx - kab);
                let through = via - at(&ik[x], x) * jab - iab * (at(&kj[y], y) - kab * jab);
                total += left * (ix * jy - at(&ji[y], x)) - im * jy - ix * jm + through + 2.0 * same;
            }
        }
        total
    }

    /// The masses of the deals that leave a hand its two cards, for hands read one after the other while nothing enters.
    pub(super) fn beside(&self) -> Beside<'_> {
        Beside { of: self, with_card: [f64::NAN; CARDS] }
    }
}

/// See [`Triples::beside`]: what a card blocks is worked out once.
pub(super) struct Beside<'a> {
    of: &'a Triples,
    with_card: [f64; CARDS],
}

impl Beside<'_> {
    /// The mass of the deals without the cards a and b.
    pub(super) fn mass(&mut self, (a, b): (u8, u8)) -> f64 {
        let (a, b) = (a as usize, b as usize);
        for c in [a, b] {
            if self.with_card[c].is_nan() {
                self.with_card[c] = self.of.with_card(c);
            }
        }
        self.of.all - self.with_card[a] - self.with_card[b] + self.of.with_both(a, b)
    }
}
