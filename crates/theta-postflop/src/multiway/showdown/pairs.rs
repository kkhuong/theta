//! The pairs of hands of two opponents: what they weigh together beside some cards, without a pair being listed.
//!
//! An example. One opponent has Qh Qd or As Qs, the other Qh Jh or 9c 9d, each with weight 1: four pairs. Qh Qd with Qh Jh uses the Qh twice: three are
//! left (`all x all + touching`). Beside a hand with the As the two pairs with As Qs go too: 1.
//!
//! Three sums are kept while hands enter: one number, one by card, one by two cards (`touching`, `card_out`, `both_out`). With them a question takes the same few
//! steps however many hands the two hold. The formula: docs/reference/multiway.md, "Three players, many hands" and "Few hands".
//!
//! Two kernels ask, and one table serves both:
//!
//! - `three_way.rs`, with many hands: in f32, and a hand enters by whole rows (`cross_by_rows`), as many steps however many hands share a card with it.
//! - `few_hands.rs`, four players: in f64, and a hand enters by the few that share a card with it (`cross_by_partners`). There a question comes for every one of
//!   the fewest hands, so what it reads is added up before. (By rows: 4 to 12 % slower. results/four_way_2027-01-01, "One table of pairs".)
//!
//! The method is GTOpen's (github.com/MatthewPDingle/GTOpen, by MatthewPDingle, Apache License 2.0; the licence:
//! third_party/GTOpen-LICENSE-2.0.txt). `cross_by_rows`, and what it needs, is made from crates/solver/src/multiway/pairs.rs at commit
//! 9d951ccdb831397b8b1d05d1f6d3a032381bd7d0 (version 1.133.1). The same sums for four players (there `rest`, `u`, `g`), how an entering hand changes them, and
//! four of the traverser's hands asked side by side follow crates/solver/src/multiway4/pairs.rs at the same commit, written anew. Changed by Theta: every
//! name, the tables' layout, one table for both, the walk through the strengths, what counts as rounding noise, the tests.

use super::four::DealCounter;
use super::holdings::{at, bump, Holdings, Number, Partners, Row, LANES};
use super::live::{LiveHand, CARDS};
use crate::cards::{cards_in, mask_of_two};
use crate::simd::v::{add, mul, sub, V};

type Four = V<LANES>;

/// The pairs of hands of two opponents: what of them holds none of some cards. `T`: what the tables are kept in, in rows of `N` groups of `G`. `BY_ROWS`: how a hand
/// enters (head of the file).
pub(super) struct Pairs<T, const G: usize, const N: usize, const BY_ROWS: bool> {
    pub range: [Holdings<T, G, N>; 2],
    /// Only kept where hands do not enter `BY_ROWS`.
    partners: [Partners; 2],
    /// The weight of the pairs that hold the same hand twice, less the product of the two `by_card` over all cards.
    touching: f64,
    /// By card a: what of `touching` goes through hands with a, and so goes back to the pairs when a is out. For the hands with a, their weight times the
    /// other range's `by_card` of their other card, in both ranges, less twice the pairs with the same hand on it.
    through: Row<T, G, N>,
    /// The same for what is added to one card alone. (Apart: a number that is written alone and then read in a whole register makes the processor wait.)
    through_own: [f64; CARDS],
    /// At (a, b): over the other cards c, the weight of one opponent's {b, c} times the other's {a, c}. Both directions count (`both_out`). `BY_ROWS` they
    /// are added up when they are read, and so are the pairs with the same hand {a, b}, which come off; else here.
    crossed: [Row<T, G, N>; CARDS],
}
/// For four players.
pub(super) type F64Pairs = Pairs<f64, LANES, { CARDS / LANES }, false>;
/// For three. (52 cards: four places at the end are never used.)
pub(super) type F32Pairs = Pairs<f32, 8, 7, true>;

impl<T: Number, const G: usize, const N: usize, const BY_ROWS: bool> Pairs<T, G, N, BY_ROWS> {
    /// (In one piece: the tables are read together.)
    pub(super) fn new() -> Box<Self> {
        Box::new(Pairs {
            range: [const { Holdings::EMPTY }; 2],
            partners: [[0; CARDS]; 2],
            touching: 0.0,
            through: Row::ZERO,
            through_own: [0.0; CARDS],
            crossed: [Row::ZERO; CARDS],
        })
    }

    pub(super) fn clear(&mut self) {
        let [one, other] = &mut self.range;
        for c in cards_in(one.clear() | other.clear()) {
            self.crossed[c] = Row::ZERO;
        }
        if !BY_ROWS {
            self.partners = [[0; CARDS]; 2];
        }
        self.touching = 0.0;
        self.through = Row::ZERO;
        self.through_own = [0.0; CARDS];
    }

    /// The hand {p, q} of an opponent gains the weight `w`.
    pub(super) fn add(&mut self, opponent: usize, (p, q): (usize, usize), w: f64) {
        let other = &self.range[1 - opponent];
        if other.all != 0.0 {
            let (sp, sq) = (at(&other.by_card, p), at(&other.by_card, q));
            let same = at(&other.weight[p], q);
            self.through_own[p] += w * (sq - 2.0 * same);
            self.through_own[q] += w * (sp - 2.0 * same);
            self.touching += w * (same - sp - sq);
            if BY_ROWS {
                self.cross_by_rows(1 - opponent, (p, q), w);
            } else {
                bump(&mut self.crossed[p], q, -same * w);
                bump(&mut self.crossed[q], p, -same * w);
                self.cross_by_partners(1 - opponent, (p, q), w);
            }
        }
        self.range[opponent].add((p, q), w);
        if !BY_ROWS {
            self.partners[opponent][p] |= 1 << q;
            self.partners[opponent][q] |= 1 << p;
        }
    }

    /// The hands of `other` that share a card with {p, q}, in `through` and `crossed`: as many steps however many they are.
    #[inline(always)]
    fn cross_by_rows(&mut self, other: usize, (p, q): (usize, usize), w: f64) {
        let other = &self.range[other];
        let (with_p, with_q) = (&other.weight[p], &other.weight[q]);
        let Ok([crossed_p, crossed_q]) = self.crossed.get_disjoint_mut([p, q]) else {
            unreachable!("a hand has two cards")
        };
        // (Whole groups in, whole groups out: written so, the compiler makes each step one instruction.)
        let plus = |x: [T; G], y: [T; G]| -> [T; G] { std::array::from_fn(|k| x[k] + y[k]) };
        for g in 0..N {
            let by_p = with_p.0[g].map(|x| x * T::of(w));
            let by_q = with_q.0[g].map(|x| x * T::of(w));
            self.through.0[g] = plus(self.through.0[g], plus(by_p, by_q));
            crossed_p.0[g] = plus(crossed_p.0[g], by_q);
            crossed_q.0[g] = plus(crossed_q.0[g], by_p);
        }
    }

    /// The same, hand by hand, and `crossed` in both directions.
    #[inline(always)]
    fn cross_by_partners(&mut self, other: usize, (p, q): (usize, usize), w: f64) {
        for (c, d) in [(p, q), (q, p)] {
            for e in cards_in(self.partners[other][d]) {
                let linked = w * at(&self.range[other].weight[d], e);
                self.through_own[e] += linked;
                bump(&mut self.crossed[c], e, linked);
                bump(&mut self.crossed[e], c, linked);
            }
        }
    }

    /// Whether one of the two has no hand in yet, so that there is no pair.
    pub(super) fn is_empty(&self) -> bool {
        self.range.iter().any(|r| r.all == 0.0)
    }

    /// The pairs without the cards a and b.
    #[inline(always)]
    fn without(&self, a: usize, b: usize) -> f64 {
        self.left([[a], [b]]).all()[0]
    }

    /// What goes back to the pairs when the card is out.
    #[inline(always)]
    fn card_out(&self, a: usize) -> f64 {
        at(&self.through, a) + self.through_own[a]
    }

    /// What goes back besides when both cards are out: the pairs with the same hand on them, less those with one each and a third card in common
    /// (`card_out` has them twice).
    #[inline(always)]
    fn both_out(&self, a: usize, b: usize) -> f64 {
        if !BY_ROWS {
            return -at(&self.crossed[a], b);
        }
        let [x, y] = &self.range;
        at(&x.weight[a], b) * at(&y.weight[a], b)
            - (at(&self.crossed[a], b) + at(&self.crossed[b], a))
    }
}

impl<T: Number, const G: usize, const N: usize, const BY_ROWS: bool> DealCounter
    for Pairs<T, G, N, BY_ROWS>
{
    fn clear(&mut self) {
        self.clear();
    }

    #[inline(always)]
    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64) {
        self.add(opponent, hand.cards(), part * hand.reach);
    }

    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]) {
        if !self.is_empty() {
            for hand in hands {
                let (a, b) = hand.cards();
                values[hand.at as usize] += pay * self.without(a, b);
            }
        }
    }
}

/// What a card of the fewest hands means beside four of the traverser's hands {a, b}.
#[derive(Clone, Copy, Default)]
pub(super) struct OfCard {
    /// For each of the two ranges: the weight of the hand of this card and a, of this card and b, and of all other hands with it.
    with_a: [Four; 2],
    with_b: [Four; 2],
    with_others: [Four; 2],
    out: Four,
}

/// What some of the traverser's hands {a, b}, side by side, leave of the pairs.
pub(super) struct Left<const K: usize> {
    /// For each of the two ranges: the weight of the hands with neither card, with a but not b, with b but not a.
    neither: [V<K>; 2],
    a_alone: [V<K>; 2],
    b_alone: [V<K>; 2],
    /// What is added to the products of these.
    fixed: V<K>,
}

impl<const K: usize> Left<K> {
    /// The pairs beside each of the hands.
    #[inline(always)]
    pub(super) fn all(&self) -> V<K> {
        let product = |of: &[V<K>; 2]| mul(of[0], of[1]);
        add(
            add(self.fixed, product(&self.neither)),
            add(product(&self.a_alone), product(&self.b_alone)),
        )
    }
}

/// The same with the cards of an opponent's hands at hand. (Fewer than four hands: the rest hold every card, so no deal is beside them.)
pub(super) struct Beside<'a> {
    pairs: &'a F64Pairs,
    cards: [u64; LANES],
    left: Left<LANES>,
    of_card: &'a [OfCard; CARDS],
}

/// The cards a and b of up to four hands (the first one's again where there are fewer).
#[inline(always)]
pub(super) fn cards_of_four(hands: &[LiveHand]) -> [[usize; LANES]; 2] {
    let hand = |k: usize| hands.get(k).unwrap_or(&hands[0]);
    [
        std::array::from_fn(|k| hand(k).low as usize),
        std::array::from_fn(|k| hand(k).high as usize),
    ]
}

impl<T: Number, const G: usize, const N: usize, const BY_ROWS: bool> Pairs<T, G, N, BY_ROWS> {
    #[inline(always)]
    pub(super) fn left<const K: usize>(&self, [a, b]: [[usize; K]; 2]) -> Left<K> {
        let [x, y] = &self.range;
        let each =
            |f: &dyn Fn(usize, usize) -> f64| -> V<K> { std::array::from_fn(|k| f(a[k], b[k])) };
        Left {
            neither: [x, y].map(|r| {
                each(&|a, b| r.all - at(&r.by_card, a) - at(&r.by_card, b) + at(&r.weight[a], b))
            }),
            a_alone: [x, y].map(|r| each(&|a, b| at(&r.by_card, a) - at(&r.weight[a], b))),
            b_alone: [x, y].map(|r| each(&|a, b| at(&r.by_card, b) - at(&r.weight[a], b))),
            fixed: each(&|a, b| {
                self.touching + (self.card_out(a) + self.card_out(b) + self.both_out(a, b))
            }),
        }
    }
}

impl F64Pairs {
    /// `asked`: the cards of the hands that will be asked for.
    #[inline(always)]
    pub(super) fn beside<'a>(
        &'a self,
        hands: &[LiveHand],
        asked: u64,
        of_card: &'a mut [OfCard; CARDS],
    ) -> Beside<'a> {
        let [a, b] = cards_of_four(hands);
        for c in cards_in(asked) {
            let of = &mut of_card[c];
            for (i, r) in self.range.iter().enumerate() {
                let row = &r.weight[c];
                of.with_a[i] = a.map(|a| at(row, a));
                of.with_b[i] = b.map(|b| at(row, b));
                of.with_others[i] =
                    sub([at(&r.by_card, c); LANES], add(of.with_a[i], of.with_b[i]));
            }
            let out = |with: [usize; LANES]| with.map(|x| self.both_out(c, x));
            of.out = add([self.card_out(c); LANES], add(out(a), out(b)));
        }
        Beside {
            pairs: self,
            cards: std::array::from_fn(|k| hands.get(k).map_or(!0, LiveHand::mask)),
            left: self.left([a, b]),
            of_card,
        }
    }
}

impl Beside<'_> {
    /// The pairs without the cards of each of the four hands and of {c, d}; 0 where these two share a card.
    #[inline(always)]
    pub(super) fn and(&self, (c, d): (usize, usize)) -> Four {
        let (of_c, of_d) = (&self.of_card[c], &self.of_card[d]);
        // By range: the weight of the hands with none of the four cards, and with just one of them.
        let of = [0, 1].map(|i| {
            let cd = [at(&self.pairs.range[i].weight[c], d); LANES];
            [
                add(
                    sub(
                        sub(self.left.neither[i], of_c.with_others[i]),
                        of_d.with_others[i],
                    ),
                    cd,
                ),
                sub(of_c.with_others[i], cd),
                sub(of_d.with_others[i], cd),
                sub(sub(self.left.a_alone[i], of_c.with_a[i]), of_d.with_a[i]),
                sub(sub(self.left.b_alone[i], of_c.with_b[i]), of_d.with_b[i]),
            ]
        });
        let mut pairs = add(
            add(self.left.fixed, [self.pairs.both_out(c, d); LANES]),
            add(of_c.out, of_d.out),
        );
        for n in 0..5 {
            pairs = add(pairs, mul(of[0][n], of[1][n]));
        }
        let hand = mask_of_two(c, d);
        mul(
            pairs,
            self.cards
                .map(|cards| if cards & hand == 0 { 1.0 } else { 0.0 }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example at the head of the file, in f32 and in f64.
    #[test]
    fn four_hands() {
        four_hands_in(&mut F32Pairs::new());
        four_hands_in(&mut F64Pairs::new());
    }

    fn four_hands_in<T: Number, const G: usize, const N: usize, const BY_ROWS: bool>(
        pairs: &mut Pairs<T, G, N, BY_ROWS>,
    ) {
        let card = |text: &str| crate::cards::parse_board(text).unwrap()[0] as usize;
        for (opponent, p, q) in [
            (0, "Qh", "Qd"),
            (0, "As", "Qs"),
            (1, "Qh", "Jh"),
            (1, "9c", "9d"),
        ] {
            pairs.add(opponent, (card(p), card(q)), 1.0);
        }
        for (a, b, left) in [("2c", "3c", 3.0), ("As", "Ks", 1.0), ("9c", "3c", 1.0)] {
            assert_eq!(pairs.without(card(a), card(b)), left, "{a} {b}");
        }
        pairs.clear();
        assert_eq!(pairs.without(card("2c"), card("3c")), 0.0);
    }
}
