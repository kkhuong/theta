//! The mass of the deals of three opponents, kept up to date while their hands enter one by one, and read for a hand of
//! the traverser with what its two cards block taken out. What a four-player showdown is counted with (`four.rs`); the
//! derivation is in docs/reference/multiway.md ("Four players").
//!
//! Each opponent `i` is a symmetric 52 x 52 matrix `A_i`: the weight of its hand {c, d} at (c, d). Names used below:
//! `s_i[c]` the weight of i's hands with card c, `T_i` the weight of all of them; `i`, `j`, `k` are the three opponents
//! in some order. A deal is one hand of each opponent, no card twice.

use crate::simd::v::{add, mul, sub, V};

/// Opponents.
const N: usize = 3;
/// Cards, and a number for each of them in groups of four (one vector register on processors that have AVX).
const CARDS: usize = 52;
const LANES: usize = 4;

/// (Aligned: no vector lies across two cache lines.)
#[derive(Clone, Copy)]
#[repr(align(32))]
struct Row([V<LANES>; CARDS / LANES]);
type Grid = Box<[Row; CARDS]>;

const ZERO: Row = Row([[0.0; LANES]; CARDS / LANES]);

fn grid() -> Grid {
    Box::new([ZERO; CARDS])
}

#[inline(always)]
fn at(row: &Row, c: usize) -> f64 {
    row.0[c / LANES][c % LANES]
}

#[inline(always)]
fn bump(row: &mut Row, c: usize, by: f64) {
    row.0[c / LANES][c % LANES] += by;
}

#[inline(always)]
fn splat(x: f64) -> V<LANES> {
    [x; LANES]
}

#[inline(always)]
fn sum(x: V<LANES>) -> f64 {
    (x[0] + x[1]) + (x[2] + x[3])
}

const fn next(i: usize) -> usize {
    (i + 1) % N
}

const fn prev(i: usize) -> usize {
    (i + N - 1) % N
}

/// A number for each opponent (and 0): what is the same work for all three is done side by side.
type Each = V<LANES>;

#[inline(always)]
fn each(f: impl Fn(usize) -> f64) -> Each {
    [f(0), f(1), f(2), 0.0]
}

const NOTHING: Each = [0.0; LANES];

/// Each opponent gets the number of the one after him.
#[inline(always)]
fn of_next(x: Each) -> Each {
    [x[1], x[2], x[0], 0.0]
}

/// Each opponent gets the number of the one before him.
#[inline(always)]
fn of_prev(x: Each) -> Each {
    [x[2], x[0], x[1], 0.0]
}

/// One opponent's hands so far.
struct Side {
    /// `A_i`.
    hand: Grid,
    /// By card c: the cards d of i's hands {c, d} (bits).
    with: [u64; CARDS],
    /// `s_i`.
    card: Row,
    /// `T_i`.
    all: f64,
    /// `[j][c]`: `sum_d A_i[c][d] s_j[d]`.
    along: [Row; N],
}

impl Side {
    /// Row c of `A_i A_j`.
    #[inline(always)]
    fn linked(&self, c: usize, other: &Side) -> Row {
        let mut row = ZERO;
        let mut left = self.with[c];
        while left != 0 {
            let d = left.trailing_zeros() as usize;
            left &= left - 1;
            let w = splat(at(&self.hand[c], d));
            for (x, &y) in row.0.iter_mut().zip(&other.hand[d].0) {
                *x = add(*x, mul(w, y));
            }
        }
        row
    }
}

/// Two opponents together (`[i]`: those other than i).
struct Couple {
    /// Their weights on each hand multiplied.
    same: Grid,
    /// The same by card.
    same_card: Row,
    /// The same of all hands, less `s_j . s_k`.
    rest: f64,
}

/// See the head of the file.
pub(super) struct Triples {
    side: [Side; N],
    couple: [Couple; N],
    /// The mass of all deals.
    all: f64,
    /// What hangs on one card of the hand that is read, by card: worked out once, until a hand enters.
    of_card: Box<[OfCard; CARDS]>,
    /// The cards for which it is (bits).
    known: u64,
}

impl Triples {
    pub(super) fn new() -> Triples {
        Triples {
            side: std::array::from_fn(|_| Side {
                hand: grid(),
                with: [0; CARDS],
                card: ZERO,
                all: 0.0,
                along: [ZERO; N],
            }),
            couple: std::array::from_fn(|_| Couple {
                same: grid(),
                same_card: ZERO,
                rest: 0.0,
            }),
            all: 0.0,
            of_card: Box::new(
                [OfCard {
                    c: 0,
                    on: OnCard {
                        card: NOTHING,
                        same: NOTHING,
                        to_next: NOTHING,
                        to_prev: NOTHING,
                        blocked: NOTHING,
                    },
                    held: 0.0,
                    linked: [ZERO; N],
                    through: [ZERO; N],
                }; CARDS],
            ),
            known: 0,
        }
    }

    fn clear(&mut self) {
        let mut held = 0;
        for side in &mut self.side {
            for (c, with) in side
                .with
                .iter_mut()
                .enumerate()
                .filter(|(_, with)| **with != 0)
            {
                side.hand[c] = ZERO;
                *with = 0;
                held |= 1u64 << c;
            }
            side.card = ZERO;
            side.all = 0.0;
            side.along = [ZERO; N];
        }
        for couple in &mut self.couple {
            (0..CARDS)
                .filter(|c| held >> c & 1 != 0)
                .for_each(|c| couple.same[c] = ZERO);
            couple.same_card = ZERO;
            couple.rest = 0.0;
        }
        self.all = 0.0;
    }

    /// Empty but for opponents whose hands are all in from the start: `hands(i)`, `None` for who enters hand by hand.
    pub(super) fn start<H: Iterator<Item = ((u8, u8), f64)>>(&mut self, hands: [Option<H>; N]) {
        self.clear();
        for (i, mine) in hands.into_iter().enumerate() {
            mine.into_iter()
                .flatten()
                .for_each(|(cards, w)| self.add(i, cards, w));
        }
    }

    /// Whether no deal is in yet (an opponent without a hand).
    pub(super) fn is_empty(&self) -> bool {
        self.side.iter().any(|s| s.all == 0.0)
    }

    /// Opponent `i`'s hand {p, q} gains the weight `w`.
    pub(super) fn add(&mut self, i: usize, (p, q): (u8, u8), w: f64) {
        self.known = 0;
        let (p, q) = (p as usize, q as usize);
        let Ok([mine, x, y]) = self.side.get_disjoint_mut([i, next(i), prev(i)]) else {
            unreachable!("three opponents")
        };
        // What i's hand changes for the two others, and (A_x A_y)[p][q] + (A_x A_y)[q][p].
        let mut linked = splat(0.0);
        for g in 0..CARDS / LANES {
            let (xp, xq, yp, yq) = (
                x.hand[p].0[g],
                x.hand[q].0[g],
                y.hand[p].0[g],
                y.hand[q].0[g],
            );
            x.along[i].0[g] = add(x.along[i].0[g], mul(splat(w), add(xp, xq)));
            y.along[i].0[g] = add(y.along[i].0[g], mul(splat(w), add(yp, yq)));
            linked = add(linked, add(mul(xp, yq), mul(xq, yp)));
        }
        for (j, theirs) in [(next(i), &*x), (prev(i), &*y)] {
            let (sp, sq) = (at(&theirs.card, p), at(&theirs.card, q));
            bump(&mut mine.along[j], p, w * sq);
            bump(&mut mine.along[j], q, w * sp);
            let both = w * at(&theirs.hand[p], q);
            let couple = &mut self.couple[N - i - j];
            couple.rest += both - w * (sp + sq);
            if both != 0.0 {
                bump(&mut couple.same[p], q, both);
                bump(&mut couple.same[q], p, both);
                bump(&mut couple.same_card, p, both);
                bump(&mut couple.same_card, q, both);
            }
        }
        mine.all += w;
        bump(&mut mine.card, p, w);
        bump(&mut mine.card, q, w);
        bump(&mut mine.hand[p], q, w);
        bump(&mut mine.hand[q], p, w);
        mine.with[p] |= 1 << q;
        mine.with[q] |= 1 << p;
        // The pairs of the two others (i's own hands are not in this).
        let (at_p, at_q) = (self.on(p), self.on(q));
        let both = each(|j| at(&self.side[j].hand[p], q));
        self.all += w * self.pairs(&at_p, &at_q, both, [sum(linked); LANES])[i];
    }

    #[inline(always)]
    fn on(&self, c: usize) -> OnCard {
        let along = |i: usize, j: usize| at(&self.side[i].along[j], c);
        let same = each(|i| at(&self.couple[i].same_card, c));
        let (to_next, to_prev) = (each(|i| along(i, next(i))), each(|i| along(i, prev(i))));
        OnCard {
            card: each(|i| at(&self.side[i].card, c)),
            blocked: sub(add(of_next(to_next), of_prev(to_prev)), add(same, same)),
            same,
            to_next,
            to_prev,
        }
    }

    /// For each opponent, the mass of the pairs of hands of the two others, disjoint and without two cards; `both`: each
    /// one's weight on the hand of these cards, `linked`: `A_j A_k` of the others there, both ways.
    #[inline(always)]
    fn pairs(&self, p: &OnCard, q: &OnCard, both: Each, linked: Each) -> Each {
        let (x, y) = (of_next(both), of_prev(both));
        let (xp, xq, yp, yq) = (
            of_next(p.card),
            of_next(q.card),
            of_prev(p.card),
            of_prev(q.card),
        );
        let all = each(|i| self.side[i].all);
        let free = mul(
            add(sub(sub(of_next(all), xp), xq), x),
            add(sub(sub(of_prev(all), yp), yq), y),
        );
        let hit = sub(
            add(add(each(|i| self.couple[i].rest), p.blocked), q.blocked),
            linked,
        );
        let back = add(
            mul(x, y),
            add(mul(sub(xp, x), sub(yp, y)), mul(sub(xq, x), sub(yq, y))),
        );
        add(add(free, hit), back)
    }

    /// The mass of the deals without the cards a and b.
    pub(super) fn beside(&mut self, (a, b): (u8, u8)) -> f64 {
        let (a, b) = (a as usize, b as usize);
        for c in [a, b] {
            if self.known >> c & 1 == 0 {
                self.of_card[c] = self.of_card(c);
                self.known |= 1 << c;
            }
        }
        let (of_a, of_b) = (&self.of_card[a], &self.of_card[b]);
        self.all - of_a.held - of_b.held + self.held_both(of_a, of_b)
    }

    #[inline(always)]
    fn of_card(&self, c: usize) -> OfCard {
        let side = &self.side;
        let linked: [Row; N] = std::array::from_fn(|i| side[i].linked(c, &side[next(i)]));
        let through = std::array::from_fn(|j| {
            let (x, y) = (&side[next(j)], &side[prev(j)]);
            Row(std::array::from_fn(|g| {
                let (xc, yc) = (x.hand[c].0[g], y.hand[c].0[g]);
                let once = sub(
                    add(mul(xc, sub(y.card.0[g], yc)), mul(yc, x.card.0[g])),
                    mul(yc, xc),
                );
                add(linked[next(j)].0[g], add(once, once))
            }))
        });
        let on = self.on(c);
        OfCard {
            c,
            held: self.held(c, &on, &linked),
            on,
            linked,
            through,
        }
    }

    /// The mass of the deals in which an opponent holds the card c: `pairs(i, c, d)` by opponent i's other card d.
    #[inline(always)]
    fn held(&self, c: usize, on: &OnCard, linked: &[Row; N]) -> f64 {
        let mut total = [splat(0.0); N];
        let mut around = [splat(0.0); N];
        for i in 0..N {
            let (j, k) = (next(i), prev(i));
            let (x, y, couple) = (&self.side[j], &self.side[k], &self.couple[i]);
            let (xc, yc) = (on.card[j], on.card[k]);
            let (x_left, y_left) = (splat(x.all - xc), splat(y.all - yc));
            let fixed = splat(couple.rest + on.blocked[i]);
            let (xc, yc) = (splat(xc), splat(yc));
            for g in 0..CARDS / LANES {
                let mine = self.side[i].hand[c].0[g];
                let (xcd, ycd, xd, yd, same) = (
                    x.hand[c].0[g],
                    y.hand[c].0[g],
                    x.card.0[g],
                    y.card.0[g],
                    couple.same_card.0[g],
                );
                let free = mul(add(sub(x_left, xd), xcd), add(sub(y_left, yd), ycd));
                let hit = sub(add(x.along[k].0[g], y.along[j].0[g]), add(same, same));
                let back = add(
                    mul(xcd, ycd),
                    add(
                        mul(sub(xc, xcd), sub(yc, ycd)),
                        mul(sub(xd, xcd), sub(yd, ycd)),
                    ),
                );
                total[i] = add(total[i], mul(mine, add(add(free, fixed), add(hit, back))));
                // (A_i A_j A_k)[c][c]: it stands for both directions in which each of the three hands can be the first.
                around[i] = add(around[i], mul(linked[i].0[g], ycd));
            }
        }
        sum(add(add(total[0], total[1]), total[2]))
            - 2.0 * sum(add(add(around[0], around[1]), around[2]))
    }

    /// The mass of the deals in which the opponents hold both of two cards: one of them both, or two of them one each and
    /// the third neither.
    #[inline(always)]
    fn held_both(&self, of_a: &OfCard, of_b: &OfCard) -> f64 {
        let (a, b) = (of_a.c, of_b.c);
        let side = &self.side;
        // Everything that runs over the other cards, in one pass.
        let (mut once, mut twice) = ([splat(0.0); N], [splat(0.0); N]);
        for g in 0..CARDS / LANES {
            for i in 0..N {
                let (ia, ib) = (side[i].hand[a].0[g], side[i].hand[b].0[g]);
                once[i] = add(
                    once[i],
                    add(
                        mul(of_a.through[i].0[g], ib),
                        mul(ia, of_b.linked[next(i)].0[g]),
                    ),
                );
                twice[i] = add(twice[i], mul(ia, self.couple[i].same[b].0[g]));
            }
        }
        let mut total = sum(add(add(once[0], once[1]), once[2]))
            - 4.0 * sum(add(add(twice[0], twice[1]), twice[2]));
        let both = each(|i| at(&side[i].hand[a], b));
        // (A_i A_next(i))[a][b], and [b][a].
        let (ab, ba) = (
            each(|i| at(&of_a.linked[i], b)),
            each(|i| at(&of_b.linked[i], a)),
        );
        let one = mul(
            both,
            self.pairs(&of_a.on, &of_b.on, both, of_next(add(ab, ba))),
        );
        let two = add(
            self.one_each(&of_a.on, &of_b.on, both, ab, ba),
            self.one_each(&of_b.on, &of_a.on, both, ba, ab),
        );
        total += sum(add(one, two));
        total
    }

    /// Opponent i holds the card x, the one after him, j, holds y, and the third, k, neither: for each i the mass of these
    /// deals, but for the sums over other cards (`held_both`). `xy` is (A_i A_next(i))[x][y], `yx` the same at [y][x].
    #[inline(always)]
    fn one_each(&self, x: &OnCard, y: &OnCard, both: Each, xy: Each, yx: Each) -> Each {
        let (jb, kb) = (of_next(both), of_prev(both));
        let (kx, ky) = (of_prev(x.card), of_prev(y.card));
        let (same_x, same_y) = (of_next(x.same), y.same);
        // i's and j's weight on their card without the other one.
        let (i, j) = (sub(x.card, both), sub(of_next(y.card), jb));
        // The same times k's weight on their other card, as far as that is not on x or y.
        let ik = sub(
            sub(sub(x.to_prev, same_x), of_prev(yx)),
            mul(both, sub(ky, kb)),
        );
        let jk = sub(
            sub(sub(of_next(y.to_next), same_y), of_next(yx)),
            mul(jb, sub(kx, kb)),
        );
        let left = add(sub(sub(of_prev(each(|i| self.side[i].all)), kx), ky), kb);
        let apart = sub(sub(mul(left, sub(mul(i, j), xy)), mul(ik, j)), mul(i, jk));
        sub(
            sub(apart, mul(same_x, jb)),
            mul(both, sub(same_y, mul(kb, jb))),
        )
    }
}

/// What the opponents have on one card.
#[derive(Clone, Copy)]
struct OnCard {
    /// `s_i`.
    card: Each,
    /// Of the two others, `Couple::same_card`.
    same: Each,
    /// `Side::along` the one after him, the one before him.
    to_next: Each,
    to_prev: Each,
    /// What the card adds to the mass of the pairs of the two others (`pairs`).
    blocked: Each,
}

/// What the masses beside a hand with the card c are made of.
#[derive(Clone, Copy)]
struct OfCard {
    c: usize,
    on: OnCard,
    /// The mass of the deals in which an opponent holds c.
    held: f64,
    /// `[i]`: row c of `A_i A_next(i)`.
    linked: [Row; N],
    /// `[j]`, with i and k the two others: `(A_next(j) A_prev(j))[c]` and, over both orders of i and k, twice
    /// `A_i[c] (s_k - A_k[c])`, card by card.
    through: [Row; N],
}
