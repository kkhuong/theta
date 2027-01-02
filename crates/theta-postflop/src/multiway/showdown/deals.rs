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
//! not hit their side cards. That takes products of the tables (`products`), and is why the count for three players
//! does not simply take a fourth. The formulas, with the names used here: docs/reference/multiway.md, "Four players".
//!
//! `i`, `next(i)`, `prev(i)` are the three opponents, in a circle.
//!
//! A running weight of all deals, to which each entering hand adds the pairs of the two others beside it, is GTOpen's method
//! (github.com/MatthewPDingle/GTOpen, by MatthewPDingle, Apache License 2.0, crates/solver/src/multiway4/pairs.rs
//! at 9d951cc; written anew after it and changed by Theta; the licence: third_party/GTOpen-LICENSE-2.0.txt). It takes the blocked deals out hand by
//! hand; the sums by card and the products of tables that do it here are Theta's.

use super::four::{DealCounter, OPPONENTS as N};
use super::holdings::{at, bump, grid, F64Row as Row, Grid, Holdings, Partners, LANES, ZERO};
use super::live::{LiveHand, CARDS};
use crate::cards::cards_in;
use crate::simd::v::{add, mul, sub, V};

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

/// `row` gains `w` times the other.
#[inline(always)]
fn add_times(row: &mut Row, w: f64, other: &Row) {
    for (x, &y) in row.0.iter_mut().zip(&other.0) {
        *x = add(*x, mul(splat(w), y));
    }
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

/// Two opponents together (`[i]`: those other than i).
struct Couple {
    /// The weight of one on a hand times the weight of the other on the same hand.
    same_hand: Grid,
    /// That, over the hands with this card.
    same_hand_by_card: Row,
    /// That, over all hands, less one's `by_card` times the other's over all cards: what touching hands take from all pairs.
    touching: f64,
}

/// See the head of the file.
pub(super) struct Deals {
    range: Box<[Holdings<f64, LANES, { CARDS / LANES }>; N]>,
    /// `[i]`: those of opponent i.
    partners: [Partners; N],
    /// `[i][j][c]`: for opponent i's hands with card c, each one's weight times opponent j's `by_card` of its other card, added up.
    beside_cards_of: [[Row; N]; N],
    /// `[i]`, opponent i and the one after him: at (c, e), over the cards d, his weight of {c, d} times the other's of {d, e}, added up. (The matrix
    /// product of the two tables.)
    products: [Grid; N],
    /// `[i][d]`: what the pairs of the two others lose or gain by opponent i's other card d (`work_out_any_card`).
    by_other_card: [Row; N],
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
            range: Box::new([const { Holdings::EMPTY }; N]),
            partners: [[0; CARDS]; N],
            beside_cards_of: [[ZERO; N]; N],
            products: std::array::from_fn(|_| grid()),
            by_other_card: [ZERO; N],
            couple: std::array::from_fn(|_| Couple {
                same_hand: grid(),
                same_hand_by_card: ZERO,
                touching: 0.0,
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
                    through: [ZERO; N],
                }; CARDS],
            ),
            known: 0,
        }
    }

    fn clear_all(&mut self) {
        let held = self
            .range
            .iter_mut()
            .fold(0, |held, range| held | range.clear());
        self.partners = [[0; CARDS]; N];
        self.beside_cards_of = [[ZERO; N]; N];
        for c in cards_in(held) {
            self.products.iter_mut().for_each(|table| table[c] = ZERO);
            self.couple
                .iter_mut()
                .for_each(|couple| couple.same_hand[c] = ZERO);
        }
        for couple in &mut self.couple {
            couple.same_hand_by_card = ZERO;
            couple.touching = 0.0;
        }
        self.total = 0.0;
    }

    /// Whether no deal is in yet (an opponent without a hand).
    pub(super) fn is_empty(&self) -> bool {
        self.range.iter().any(|s| s.all == 0.0)
    }

    /// Opponent `i`'s hand {p, q} gains the weight `w`.
    fn add_weight(&mut self, i: usize, (p, q): (usize, usize), w: f64) {
        self.known = 0;
        let (x, y) = (&self.range[next(i)], &self.range[prev(i)]);
        // What the hand changes in the tables of the two others, x and y, and in the products that his own table is in. Nothing while
        // the other has no hand in yet: those who folded enter first.
        for (j, theirs) in [(next(i), x), (prev(i), y)] {
            if theirs.all != 0.0 {
                for card in [p, q] {
                    add_times(&mut self.beside_cards_of[j][i], w, &theirs.weight[card]);
                }
            }
        }
        if x.all != 0.0 {
            add_times(&mut self.products[i][p], w, &x.weight[q]);
            add_times(&mut self.products[i][q], w, &x.weight[p]);
        }
        if y.all != 0.0 {
            let before_him = &mut self.products[prev(i)];
            for (card, other) in [(p, q), (q, p)] {
                for c in cards_in(self.partners[prev(i)][card]) {
                    bump(&mut before_him[c], other, w * at(&y.weight[card], c));
                }
            }
        }
        for (j, theirs) in [(next(i), x), (prev(i), y)] {
            if theirs.all == 0.0 {
                continue;
            }
            let (sp, sq) = (at(&theirs.by_card, p), at(&theirs.by_card, q));
            bump(&mut self.beside_cards_of[i][j], p, w * sq);
            bump(&mut self.beside_cards_of[i][j], q, w * sp);
            let both = w * at(&theirs.weight[p], q);
            let couple = &mut self.couple[N - i - j];
            couple.touching += both - w * (sp + sq);
            if both != 0.0 {
                bump(&mut couple.same_hand[p], q, both);
                bump(&mut couple.same_hand[q], p, both);
                bump(&mut couple.same_hand_by_card, p, both);
                bump(&mut couple.same_hand_by_card, q, both);
            }
        }
        self.range[i].add((p, q), w);
        self.partners[i][p] |= 1 << q;
        self.partners[i][q] |= 1 << p;
        if [next(i), prev(i)].iter().any(|&j| self.range[j].all == 0.0) {
            return;
        }
        // The pairs of the two others (i's own hands are not in this).
        let (at_p, at_q) = (self.on(p), self.on(q));
        let both = each(|j| at(&self.range[j].weight[p], q));
        let product = &self.products[next(i)];
        let both_ways = at(&product[p], q) + at(&product[q], p);
        self.total += w * self.pairs(&at_p, &at_q, both, splat(both_ways))[i];
    }

    #[inline(always)]
    fn on(&self, c: usize) -> CardWeights {
        let beside_cards_of = |i: usize, j: usize| at(&self.beside_cards_of[i][j], c);
        let same_hand = each(|i| at(&self.couple[i].same_hand_by_card, c));
        let (to_next, to_prev) = (
            each(|i| beside_cards_of(i, next(i))),
            each(|i| beside_cards_of(i, prev(i))),
        );
        CardWeights {
            by_card: each(|i| at(&self.range[i].by_card, c)),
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
        let all = each(|i| self.range[i].all);
        let free = mul(
            add(sub(sub(of_next(all), xp), xq), x),
            add(sub(sub(of_prev(all), yp), yq), y),
        );
        let hit = sub(
            add(add(each(|i| self.couple[i].touching), p.blocked), q.blocked),
            products,
        );
        let back = add(
            mul(x, y),
            add(mul(sub(xp, x), sub(yp, y)), mul(sub(xq, x), sub(yq, y))),
        );
        add(add(free, hit), back)
    }

    /// The mass of the deals without the cards a and b.
    pub(super) fn beside(&mut self, (a, b): (usize, usize)) -> f64 {
        for c in [a, b] {
            if self.known == 0 {
                self.work_out_any_card();
            }
            if self.known >> c & 1 == 0 {
                self.work_out(c);
                self.known |= 1 << c;
            }
        }
        let (of_a, of_b) = (&self.of_card[a], &self.of_card[b]);
        self.total - of_a.deals_with_card - of_b.deals_with_card + self.deals_with_both(of_a, of_b)
    }

    /// What `deals_with_card` needs alike for every card.
    fn work_out_any_card(&mut self) {
        for i in 0..N {
            let (x, y) = (&self.range[next(i)], &self.range[prev(i)]);
            for g in 0..CARDS / LANES {
                let same_hand = self.couple[i].same_hand_by_card.0[g];
                let blocked = sub(
                    add(
                        self.beside_cards_of[next(i)][prev(i)].0[g],
                        self.beside_cards_of[prev(i)][next(i)].0[g],
                    ),
                    add(same_hand, same_hand),
                );
                let both = mul(x.by_card.0[g], y.by_card.0[g]);
                self.by_other_card[i].0[g] = add(blocked, add(both, both));
            }
        }
    }

    /// Fills `of_card[c]`.
    fn work_out(&mut self, c: usize) {
        let range = &self.range;
        let of_card = &mut self.of_card[c];
        for j in 0..N {
            let (x, y) = (&range[next(j)], &range[prev(j)]);
            for g in 0..CARDS / LANES {
                let (xc, yc) = (x.weight[c].0[g], y.weight[c].0[g]);
                let once = sub(
                    add(mul(xc, sub(y.by_card.0[g], yc)), mul(yc, x.by_card.0[g])),
                    mul(yc, xc),
                );
                of_card.through[j].0[g] = add(self.products[next(j)][c].0[g], add(once, once));
            }
        }
        let on = self.on(c);
        let deals_with_card = self.deals_with_card(c, &on);
        let of_card = &mut self.of_card[c];
        (of_card.c, of_card.on, of_card.deals_with_card) = (c, on, deals_with_card);
    }

    /// The mass of the deals in which an opponent holds the card c: `pairs(i, c, d)` by opponent i's other card d.
    #[inline(always)]
    fn deals_with_card(&self, c: usize, on: &CardWeights) -> f64 {
        let range = &self.range;
        // What runs over opponent i's other card d, card by card. All else of `pairs(i, c, d)` is a sum by card already.
        let (mut by_other, mut shared, mut around) = (splat(0.0), splat(0.0), splat(0.0));
        for g in 0..CARDS / LANES {
            for i in 0..N {
                let (y, couple) = (&range[prev(i)], &self.couple[i]);
                by_other = add(
                    by_other,
                    mul(range[i].weight[c].0[g], self.by_other_card[i].0[g]),
                );
                shared = add(shared, mul(couple.same_hand[c].0[g], range[i].by_card.0[g]));
                // Hands {c, d}, {d, e}, {e, c}, one of each opponent: each of the three can be the first, in two directions.
                around = add(around, mul(self.products[i][c].0[g], y.weight[c].0[g]));
            }
        }
        let all_three = dot(&self.couple[0].same_hand[c], &range[0].weight[c]);
        let (x, y) = (of_next(on.by_card), of_prev(on.by_card));
        let all = each(|i| range[i].all);
        let (x_left, y_left) = (sub(of_next(all), x), sub(of_prev(all), y));
        let fixed = add(
            add(mul(x_left, y_left), mul(x, y)),
            add(each(|i| self.couple[i].touching), on.blocked),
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
        let range = &self.range;
        // Everything that runs over the other cards, in one pass.
        let (mut once, mut twice) = ([splat(0.0); N], [splat(0.0); N]);
        for g in 0..CARDS / LANES {
            for i in 0..N {
                let (ia, ib) = (range[i].weight[a].0[g], range[i].weight[b].0[g]);
                once[i] = add(
                    once[i],
                    add(
                        mul(of_a.through[i].0[g], ib),
                        mul(ia, self.products[next(i)][b].0[g]),
                    ),
                );
                twice[i] = add(twice[i], mul(ia, self.couple[i].same_hand[b].0[g]));
            }
        }
        let mut total = sum(add(add(once[0], once[1]), once[2]))
            - 4.0 * sum(add(add(twice[0], twice[1]), twice[2]));
        let both = each(|i| at(&range[i].weight[a], b));
        // The product of i's table and the next one's at the cards (a, b), and at (b, a).
        let (ab, ba) = (
            each(|i| at(&self.products[i][a], b)),
            each(|i| at(&self.products[i][b], a)),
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
        let left = add(sub(sub(of_prev(each(|i| self.range[i].all)), kx), ky), kb);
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
    /// `Deals::beside_cards_of` the one after him, the one before him.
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
    /// `[j]`: what opponent j's hands {b, d} are multiplied with, by their side card d, when another opponent holds c.
    through: [Row; N],
}

impl DealCounter for Deals {
    fn clear(&mut self) {
        self.clear_all();
    }

    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64) {
        self.add_weight(opponent, hand.cards(), part * hand.reach);
    }

    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]) {
        if !self.is_empty() {
            for h in hands {
                values[h.at as usize] += pay * self.beside(h.cards());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example at the head of the file.
    #[test]
    fn five_hands() {
        let card = |text: &str| crate::cards::parse_board(text).unwrap()[0] as usize;
        let hand = |a: &str, b: &str| (card(a), card(b));
        let mut deals = Deals::new();
        for (i, cards) in [
            (0, hand("Qh", "Qd")),
            (0, hand("As", "Qs")),
            (1, hand("Jh", "Jd")),
            (2, hand("Jh", "Th")),
            (2, hand("9c", "9d")),
        ] {
            deals.add_weight(i, cards, 1.0);
        }
        assert!((deals.total - 2.0).abs() < 1e-12);
        assert!((deals.beside(hand("As", "Ks")) - 1.0).abs() < 1e-12);
        assert!((deals.beside(hand("2c", "3c")) - 2.0).abs() < 1e-12);
        assert!(deals.beside(hand("Jd", "3c")).abs() < 1e-12);
    }
}
