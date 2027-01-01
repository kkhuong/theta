//! The deals of three opponents: how much weight the deals have in which nobody holds a card twice, kept up to date while
//! hands enter one by one, and read for the traverser's hand with the deals its two cards block taken out. `four.rs`
//! counts four-player showdowns with it.
//!
//! An example with five hands. The traverser holds As Ks. The first opponent has Qh Qd or As Qs, the second Jh Jd, the
//! third Jh Th or 9c 9d, each with weight 1.
//!
//! - Of the four ways to give each of them a hand, two use the Jh twice. Two deals are left: `total` is 2.
//! - In one of them somebody holds the As (`deals_with_card`: 1), in none the Ks (0), in none both (`deals_with_both`: 0).
//! - Beside As Ks: 2 - 1 - 0 + 0 = 1 deal, Qh Qd with Jh Jd and 9c 9d. (`beside`; a deal with both cards was taken out
//!   twice, so it is added once.)
//!
//! With real ranges the deals are never listed: 300 hands each are 27 million. For each opponent there is a table of 52 x 52
//! cards, `weight[c][d]` the weight of the hand {c, d}. The deals without a card are then sums over rows of these tables.
//! The one sum that is more: one opponent holds one of the traverser's cards, another the other one, and the third must
//! not hit their side cards. That takes a product of tables (`products`), and is why the count for three players
//! does not simply take a fourth. The formulas, with the names used here: docs/reference/multiway.md, "Four players".
//!
//! `i`, `next(i)`, `prev(i)` are the three opponents, in a circle.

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

#[inline(always)]
fn dot(x: &Row, y: &Row) -> f64 {
    sum(x
        .0
        .iter()
        .zip(&y.0)
        .fold(splat(0.0), |total, (&x, &y)| add(total, mul(x, y))))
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
    /// At (c, d) and (d, c) the weight of the hand {c, d}.
    weight: Grid,
    /// By card c: the cards d for which the hand {c, d} is in (bits).
    partners: [u64; CARDS],
    /// The weight of the hands with this card.
    by_card: Row,
    /// The weight of all hands.
    all: f64,
    /// `[j][c]`: for the hands with card c, each one's weight times opponent j's `by_card` of its other card, added up.
    beside_cards_of: [Row; N],
}

impl Side {
    /// By card e: over the cards d, this one's weight of {c, d} times the other's of {d, e}, added up. (Row c of the matrix
    /// product of the two tables.)
    #[inline(always)]
    fn products(&self, c: usize, other: &Side) -> Row {
        let mut row = ZERO;
        let mut left = self.partners[c];
        while left != 0 {
            let d = left.trailing_zeros() as usize;
            left &= left - 1;
            let w = splat(at(&self.weight[c], d));
            for (x, &y) in row.0.iter_mut().zip(&other.weight[d].0) {
                *x = add(*x, mul(w, y));
            }
        }
        row
    }
}

/// Two opponents together (`[i]`: those other than i).
struct Couple {
    /// The weight of one on a hand times the weight of the other on the same hand.
    same_hand: Grid,
    /// That, over the hands with this card.
    same_hand_by_card: Row,
    /// That, over all hands, less one's `by_card` times the other's over all cards: what touching hands take from all pairs.
    rest: f64,
}

/// See the head of the file.
pub(super) struct Deals {
    side: [Side; N],
    couple: [Couple; N],
    /// The weight of all deals.
    total: f64,
    /// What is known of the traverser's cards, by card: worked out once, and again when a hand has entered.
    of_card: Box<[OfCard; CARDS]>,
    /// The cards for which it is (bits).
    known: u64,
}

impl Deals {
    pub(super) fn new() -> Deals {
        Deals {
            side: std::array::from_fn(|_| Side {
                weight: grid(),
                partners: [0; CARDS],
                by_card: ZERO,
                all: 0.0,
                beside_cards_of: [ZERO; N],
            }),
            couple: std::array::from_fn(|_| Couple {
                same_hand: grid(),
                same_hand_by_card: ZERO,
                rest: 0.0,
            }),
            total: 0.0,
            of_card: Box::new(
                [OfCard {
                    c: 0,
                    on: CardWeights {
                        by_card: NOTHING,
                        same_hand: NOTHING,
                        to_next: NOTHING,
                        to_prev: NOTHING,
                        blocked: NOTHING,
                    },
                    deals_with_card: 0.0,
                    products: [ZERO; N],
                    through: [ZERO; N],
                }; CARDS],
            ),
            known: 0,
        }
    }

    fn clear(&mut self) {
        let mut deals_with_card = 0;
        for side in &mut self.side {
            for (c, partners) in side
                .partners
                .iter_mut()
                .enumerate()
                .filter(|(_, partners)| **partners != 0)
            {
                side.weight[c] = ZERO;
                *partners = 0;
                deals_with_card |= 1u64 << c;
            }
            side.by_card = ZERO;
            side.all = 0.0;
            side.beside_cards_of = [ZERO; N];
        }
        for couple in &mut self.couple {
            (0..CARDS)
                .filter(|c| deals_with_card >> c & 1 != 0)
                .for_each(|c| couple.same_hand[c] = ZERO);
            couple.same_hand_by_card = ZERO;
            couple.rest = 0.0;
        }
        self.total = 0.0;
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
        // What the hand changes in the tables of the two others, x and y; and their product at the cards p and q, both ways.
        let mut products = splat(0.0);
        for g in 0..CARDS / LANES {
            let (xp, xq, yp, yq) = (
                x.weight[p].0[g],
                x.weight[q].0[g],
                y.weight[p].0[g],
                y.weight[q].0[g],
            );
            x.beside_cards_of[i].0[g] = add(x.beside_cards_of[i].0[g], mul(splat(w), add(xp, xq)));
            y.beside_cards_of[i].0[g] = add(y.beside_cards_of[i].0[g], mul(splat(w), add(yp, yq)));
            products = add(products, add(mul(xp, yq), mul(xq, yp)));
        }
        for (j, theirs) in [(next(i), &*x), (prev(i), &*y)] {
            let (sp, sq) = (at(&theirs.by_card, p), at(&theirs.by_card, q));
            bump(&mut mine.beside_cards_of[j], p, w * sq);
            bump(&mut mine.beside_cards_of[j], q, w * sp);
            let both = w * at(&theirs.weight[p], q);
            let couple = &mut self.couple[N - i - j];
            couple.rest += both - w * (sp + sq);
            if both != 0.0 {
                bump(&mut couple.same_hand[p], q, both);
                bump(&mut couple.same_hand[q], p, both);
                bump(&mut couple.same_hand_by_card, p, both);
                bump(&mut couple.same_hand_by_card, q, both);
            }
        }
        mine.all += w;
        bump(&mut mine.by_card, p, w);
        bump(&mut mine.by_card, q, w);
        bump(&mut mine.weight[p], q, w);
        bump(&mut mine.weight[q], p, w);
        mine.partners[p] |= 1 << q;
        mine.partners[q] |= 1 << p;
        // The pairs of the two others (i's own hands are not in this).
        let (at_p, at_q) = (self.on(p), self.on(q));
        let both = each(|j| at(&self.side[j].weight[p], q));
        self.total += w * self.pairs(&at_p, &at_q, both, [sum(products); LANES])[i];
    }

    #[inline(always)]
    fn on(&self, c: usize) -> CardWeights {
        let beside_cards_of = |i: usize, j: usize| at(&self.side[i].beside_cards_of[j], c);
        let same_hand = each(|i| at(&self.couple[i].same_hand_by_card, c));
        let (to_next, to_prev) = (
            each(|i| beside_cards_of(i, next(i))),
            each(|i| beside_cards_of(i, prev(i))),
        );
        CardWeights {
            by_card: each(|i| at(&self.side[i].by_card, c)),
            blocked: sub(
                add(of_next(to_next), of_prev(to_prev)),
                add(same_hand, same_hand),
            ),
            same_hand,
            to_next,
            to_prev,
        }
    }

    /// For each opponent, the mass of the pairs of hands of the two others, disjoint and without two cards; `both`: each
    /// one's weight on the hand of these cards, `products`: the product of the others' tables there, both ways.
    #[inline(always)]
    fn pairs(&self, p: &CardWeights, q: &CardWeights, both: Each, products: Each) -> Each {
        let (x, y) = (of_next(both), of_prev(both));
        let (xp, xq, yp, yq) = (
            of_next(p.by_card),
            of_next(q.by_card),
            of_prev(p.by_card),
            of_prev(q.by_card),
        );
        let all = each(|i| self.side[i].all);
        let free = mul(
            add(sub(sub(of_next(all), xp), xq), x),
            add(sub(sub(of_prev(all), yp), yq), y),
        );
        let hit = sub(
            add(add(each(|i| self.couple[i].rest), p.blocked), q.blocked),
            products,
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
        self.total - of_a.deals_with_card - of_b.deals_with_card + self.deals_with_both(of_a, of_b)
    }

    #[inline(always)]
    fn of_card(&self, c: usize) -> OfCard {
        let side = &self.side;
        let products: [Row; N] = std::array::from_fn(|i| side[i].products(c, &side[next(i)]));
        let through = std::array::from_fn(|j| {
            let (x, y) = (&side[next(j)], &side[prev(j)]);
            Row(std::array::from_fn(|g| {
                let (xc, yc) = (x.weight[c].0[g], y.weight[c].0[g]);
                let once = sub(
                    add(mul(xc, sub(y.by_card.0[g], yc)), mul(yc, x.by_card.0[g])),
                    mul(yc, xc),
                );
                add(products[next(j)].0[g], add(once, once))
            }))
        });
        let on = self.on(c);
        OfCard {
            c,
            deals_with_card: self.deals_with_card(c, &on, &products),
            on,
            products,
            through,
        }
    }

    /// The mass of the deals in which an opponent holds the card c: `pairs(i, c, d)` by opponent i's other card d.
    #[inline(always)]
    fn deals_with_card(&self, c: usize, on: &CardWeights, products: &[Row; N]) -> f64 {
        let side = &self.side;
        // What runs over opponent i's other card d, card by card. All else of `pairs(i, c, d)` is a sum by card already.
        let (mut by_other, mut shared, mut around) = (splat(0.0), splat(0.0), splat(0.0));
        for g in 0..CARDS / LANES {
            for i in 0..N {
                let (x, y, couple) = (&side[next(i)], &side[prev(i)], &self.couple[i]);
                let blocked = sub(
                    add(
                        x.beside_cards_of[prev(i)].0[g],
                        y.beside_cards_of[next(i)].0[g],
                    ),
                    add(couple.same_hand_by_card.0[g], couple.same_hand_by_card.0[g]),
                );
                let both = mul(x.by_card.0[g], y.by_card.0[g]);
                by_other = add(
                    by_other,
                    mul(side[i].weight[c].0[g], add(blocked, add(both, both))),
                );
                shared = add(shared, mul(couple.same_hand[c].0[g], side[i].by_card.0[g]));
                // Hands {c, d}, {d, e}, {e, c}, one of each opponent: each of the three can be the first, in two directions.
                around = add(around, mul(products[i].0[g], y.weight[c].0[g]));
            }
        }
        let all_three = dot(&self.couple[0].same_hand[c], &side[0].weight[c]);
        let (x, y) = (of_next(on.by_card), of_prev(on.by_card));
        let all = each(|i| side[i].all);
        let (x_left, y_left) = (sub(of_next(all), x), sub(of_prev(all), y));
        let fixed = add(
            add(mul(x_left, y_left), mul(x, y)),
            add(each(|i| self.couple[i].rest), on.blocked),
        );
        let apart = sub(
            sub(mul(on.by_card, fixed), mul(x_left, on.to_prev)),
            mul(y_left, on.to_next),
        );
        let same_hand = add(
            mul(sub(x_left, x), of_next(on.same_hand)),
            mul(sub(y_left, y), of_prev(on.same_hand)),
        );
        sum(add(apart, same_hand)) + sum(by_other) - 4.0 * sum(shared) + 12.0 * all_three
            - 2.0 * sum(around)
    }

    /// The mass of the deals in which the opponents hold both of two cards: one of them both, or two of them one each and
    /// the third neither.
    #[inline(always)]
    fn deals_with_both(&self, of_a: &OfCard, of_b: &OfCard) -> f64 {
        let (a, b) = (of_a.c, of_b.c);
        let side = &self.side;
        // Everything that runs over the other cards, in one pass.
        let (mut once, mut twice) = ([splat(0.0); N], [splat(0.0); N]);
        for g in 0..CARDS / LANES {
            for i in 0..N {
                let (ia, ib) = (side[i].weight[a].0[g], side[i].weight[b].0[g]);
                once[i] = add(
                    once[i],
                    add(
                        mul(of_a.through[i].0[g], ib),
                        mul(ia, of_b.products[next(i)].0[g]),
                    ),
                );
                twice[i] = add(twice[i], mul(ia, self.couple[i].same_hand[b].0[g]));
            }
        }
        let mut total = sum(add(add(once[0], once[1]), once[2]))
            - 4.0 * sum(add(add(twice[0], twice[1]), twice[2]));
        let both = each(|i| at(&side[i].weight[a], b));
        // The product of i's table and the next one's at the cards (a, b), and at (b, a).
        let (ab, ba) = (
            each(|i| at(&of_a.products[i], b)),
            each(|i| at(&of_b.products[i], a)),
        );
        let one = mul(
            both,
            self.pairs(&of_a.on, &of_b.on, both, of_next(add(ab, ba))),
        );
        let two = add(
            self.one_card_each(&of_a.on, &of_b.on, both, ab, ba),
            self.one_card_each(&of_b.on, &of_a.on, both, ba, ab),
        );
        total += sum(add(one, two));
        total
    }

    /// Opponent i holds the card x, the one after him, j, holds y, and the third, k, neither: for each i the mass of these
    /// deals, but for the sums over other cards (`deals_with_both`). `xy` is the product
    /// of i's table and the next one's at (x, y), `yx` at (y, x).
    #[inline(always)]
    fn one_card_each(
        &self,
        x: &CardWeights,
        y: &CardWeights,
        both: Each,
        xy: Each,
        yx: Each,
    ) -> Each {
        let (jb, kb) = (of_next(both), of_prev(both));
        let (kx, ky) = (of_prev(x.by_card), of_prev(y.by_card));
        let (same_x, same_y) = (of_next(x.same_hand), y.same_hand);
        // i's and j's weight on their card without the other one.
        let (i, j) = (sub(x.by_card, both), sub(of_next(y.by_card), jb));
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
struct CardWeights {
    /// The weight of his hands with the card.
    by_card: Each,
    /// Of the two others, `Couple::same_hand_by_card`.
    same_hand: Each,
    /// `Side::beside_cards_of` the one after him, the one before him.
    to_next: Each,
    to_prev: Each,
    /// What the card adds to the mass of the pairs of the two others (`pairs`).
    blocked: Each,
}

/// What the masses beside a hand with the card c are made of.
#[derive(Clone, Copy)]
struct OfCard {
    c: usize,
    on: CardWeights,
    /// The mass of the deals in which an opponent holds c.
    deals_with_card: f64,
    /// `[i]`: `Side::products` of i and the next one, for the card c.
    products: [Row; N],
    /// `[j]`: what opponent j's hands {b, d} are multiplied with, by their side card d, when another opponent holds c.
    through: [Row; N],
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example at the head of the file.
    #[test]
    fn five_hands() {
        let card = |text: &str| crate::cards::parse_board(text).unwrap()[0];
        let hand = |a: &str, b: &str| (card(a), card(b));
        let mut deals = Deals::new();
        for (i, cards) in [
            (0, hand("Qh", "Qd")),
            (0, hand("As", "Qs")),
            (1, hand("Jh", "Jd")),
            (2, hand("Jh", "Th")),
            (2, hand("9c", "9d")),
        ] {
            deals.add(i, cards, 1.0);
        }
        assert!((deals.total - 2.0).abs() < 1e-12);
        assert!((deals.beside(hand("As", "Ks")) - 1.0).abs() < 1e-12);
        assert!((deals.beside(hand("2c", "3c")) - 2.0).abs() < 1e-12);
        assert!(deals.beside(hand("Jd", "3c")).abs() < 1e-12);
    }
}
