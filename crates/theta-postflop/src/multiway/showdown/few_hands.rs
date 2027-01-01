//! The deals of three opponents (as `deals.rs`) where one of them has few hands. Then it is quicker to go through those, one
//! by one, and to ask for the pairs of hands of the two others.
//!
//! An example. The traverser has As Ks. The opponent with the fewest hands has Qh Qd or Jc Jd. For each of the two: how much
//! do the pairs of hands of the other two opponents weigh that hold none of the four cards, and no card twice? That times
//! the weight of Qh Qd, and the same for Jc Jd, are all deals beside As Ks.
//!
//! The pairs are not listed. From the product of the two ranges' weights the pairs that share a card are taken out with
//! sums kept by card and by two cards, so a question costs the same few steps however many hands the two hold. Four of
//! the traverser's hands are asked at once, side by side in one register.

use super::four::{Count, OPPONENTS};
use super::holdings::{at, bump, grid, Grid, Holdings, Row, LANES, ZERO};
use super::live::{as_bits, cards_held, cards_of, LiveHand, CARDS};
use crate::simd::v::{add, mul, sub, V};

type Four = V<LANES>;

/// The pairs of hands of two opponents: what of them holds none of some cards.
struct Pairs {
    range: [Holdings; 2],
    /// The weight of the pairs that hold the same hand twice, less the product of the two `by_card` over all cards.
    touching: f64,
    /// What goes back to the pairs when a card is out, by card: for the hands with it, their weight times the other range's `by_card`
    /// of their other card, in both ranges, less twice the pairs with the same hand on it.
    card_out: Row,
    /// The same for two cards out together: the pairs with the same hand on them, less those with one each and a third card in common.
    both_out: Grid,
}

impl Pairs {
    fn new() -> Pairs {
        Pairs {
            range: std::array::from_fn(|_| Holdings::new()),
            touching: 0.0,
            card_out: ZERO,
            both_out: grid(),
        }
    }

    fn clear(&mut self) {
        let [one, other] = &mut self.range;
        for c in cards_of(one.clear() | other.clear()) {
            self.both_out[c] = ZERO;
        }
        self.touching = 0.0;
        self.card_out = ZERO;
    }

    fn add(&mut self, i: usize, (p, q): (usize, usize), w: f64) {
        let [first, second] = &mut self.range;
        let (mine, other) = if i == 0 {
            (first, second)
        } else {
            (second, first)
        };
        let same = w * at(&other.weight[p], q);
        self.touching += same - w * (at(&other.by_card, p) + at(&other.by_card, q));
        for (c, d) in [(p, q), (q, p)] {
            bump(
                &mut self.card_out,
                c,
                w * at(&other.by_card, d) - 2.0 * same,
            );
            bump(&mut self.both_out[c], d, same);
            for e in cards_of(other.partners[d]) {
                let linked = w * at(&other.weight[d], e);
                bump(&mut self.card_out, e, linked);
                bump(&mut self.both_out[c], e, -linked);
                bump(&mut self.both_out[e], c, -linked);
            }
        }
        mine.add((p, q), w);
    }
}

/// What a card of the fewest hands means beside four of the traverser's hands {a, b}.
#[derive(Clone, Copy, Default)]
struct OfCard {
    /// For each of the two ranges: the weight of the hand of this card and a, of this card and b, and of all other hands with it.
    with_a: [Four; 2],
    with_b: [Four; 2],
    with_others: [Four; 2],
    out: Four,
}

/// What four of the traverser's hands {a, b} leave of the pairs.
struct Left {
    /// For each of the two ranges: the weight of the hands with neither card, with a but not b, with b but not a.
    neither: [Four; 2],
    a_alone: [Four; 2],
    b_alone: [Four; 2],
    /// What is added to the products of these.
    fixed: Four,
}

impl Left {
    /// The pairs beside each of the four hands.
    #[inline(always)]
    fn all(&self) -> Four {
        let product = |of: &[Four; 2]| mul(of[0], of[1]);
        add(
            add(self.fixed, product(&self.neither)),
            add(product(&self.a_alone), product(&self.b_alone)),
        )
    }
}

/// The same with the cards of an opponent's hands at hand. (Fewer than four hands: the rest hold every card, so no deal is beside them.)
struct Beside<'a> {
    pairs: &'a Pairs,
    cards: [u64; LANES],
    left: Left,
    of_card: &'a [OfCard; CARDS],
}

impl Pairs {
    /// The cards a and b of up to four hands (the first one's again where there are fewer).
    #[inline(always)]
    fn cards_of_four(hands: &[LiveHand]) -> [[usize; LANES]; 2] {
        let hand = |k: usize| hands.get(k).unwrap_or(&hands[0]);
        [
            std::array::from_fn(|k| hand(k).low as usize),
            std::array::from_fn(|k| hand(k).high as usize),
        ]
    }

    #[inline(always)]
    fn left(&self, [a, b]: [[usize; LANES]; 2]) -> Left {
        let [x, y] = &self.range;
        let each =
            |f: &dyn Fn(usize, usize) -> f64| -> Four { std::array::from_fn(|k| f(a[k], b[k])) };
        Left {
            neither: [x, y].map(|r| {
                each(&|a, b| r.all - at(&r.by_card, a) - at(&r.by_card, b) + at(&r.weight[a], b))
            }),
            a_alone: [x, y].map(|r| each(&|a, b| at(&r.by_card, a) - at(&r.weight[a], b))),
            b_alone: [x, y].map(|r| each(&|a, b| at(&r.by_card, b) - at(&r.weight[a], b))),
            fixed: each(&|a, b| {
                self.touching
                    + at(&self.card_out, a)
                    + at(&self.card_out, b)
                    + at(&self.both_out[a], b)
            }),
        }
    }

    /// `asked`: the cards of the hands that will be asked for.
    #[inline(always)]
    fn beside<'a>(
        &'a self,
        hands: &[LiveHand],
        asked: u64,
        of_card: &'a mut [OfCard; CARDS],
    ) -> Beside<'a> {
        let [a, b] = Pairs::cards_of_four(hands);
        for c in cards_of(asked) {
            let of = &mut of_card[c];
            for (i, r) in self.range.iter().enumerate() {
                let row = &r.weight[c];
                of.with_a[i] = a.map(|a| at(row, a));
                of.with_b[i] = b.map(|b| at(row, b));
                of.with_others[i] =
                    sub([at(&r.by_card, c); LANES], add(of.with_a[i], of.with_b[i]));
            }
            let row = &self.both_out[c];
            of.out = add(
                [at(&self.card_out, c); LANES],
                add(a.map(|a| at(row, a)), b.map(|b| at(row, b))),
            );
        }
        Beside {
            pairs: self,
            cards: std::array::from_fn(|k| hands.get(k).map_or(!0, LiveHand::mask)),
            left: self.left([a, b]),
            of_card,
        }
    }

    /// Whether one of the two has no hand in yet, so that there is no pair.
    fn is_empty(&self) -> bool {
        self.range.iter().any(|r| r.all == 0.0)
    }
}

impl Beside<'_> {
    /// The pairs without the cards of each of the four hands and of {c, d}; 0 where these two share a card.
    #[inline(always)]
    fn and(&self, (c, d): (usize, usize)) -> Four {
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
            add(self.left.fixed, [at(&self.pairs.both_out[c], d); LANES]),
            add(of_c.out, of_d.out),
        );
        for n in 0..5 {
            pairs = add(pairs, mul(of[0][n], of[1][n]));
        }
        let hand = as_bits((c, d));
        mul(
            pairs,
            self.cards
                .map(|cards| if cards & hand == 0 { 1.0 } else { 0.0 }),
        )
    }
}

/// See the head of the file.
pub(super) struct FewHands {
    pairs: Pairs,
    /// The opponent with the fewest hands.
    fewest: usize,
    /// His hands that are in, and the part of their reach.
    his: Vec<(LiveHand, f64)>,
    of_card: Box<[OfCard; CARDS]>,
}

impl FewHands {
    pub(super) fn new() -> FewHands {
        FewHands {
            pairs: Pairs::new(),
            fewest: 0,
            his: vec![],
            of_card: Box::new([OfCard::default(); CARDS]),
        }
    }

    pub(super) fn go_through(&mut self, fewest: usize) {
        self.fewest = fewest;
    }
}

impl Count for FewHands {
    fn clear(&mut self) {
        self.pairs.clear();
        self.his.clear();
    }

    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64) {
        if opponent == self.fewest {
            // (More of a tied hand: it is among the last that came.)
            match self
                .his
                .iter_mut()
                .rev()
                .take_while(|(h, _)| h.strength == hand.strength)
                .find(|(h, _)| h.at == hand.at)
            {
                Some((_, weight)) => *weight += part * hand.reach,
                None => self.his.push((*hand, part * hand.reach)),
            }
        } else {
            self.pairs.add(
                usize::from(opponent != (self.fewest + 1) % OPPONENTS),
                hand.cards(),
                part * hand.reach,
            );
        }
    }

    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]) {
        if self.his.is_empty() || self.pairs.is_empty() {
            return;
        }
        let asked = cards_held(self.his.iter().map(|(h, _)| h));
        for hands in hands.chunks(LANES) {
            let beside = self.pairs.beside(hands, asked, &mut self.of_card);
            let mut sum = [0.0; LANES];
            for (his, weight) in &self.his {
                sum = add(sum, mul(beside.and(his.cards()), [*weight; LANES]));
            }
            for (h, sum) in hands.iter().zip(sum) {
                values[h.at as usize] += pay * sum;
            }
        }
    }
}

/// The deals in which one opponent has one certain hand, and the two others and the traverser none that it blocks: the pairs of the two others, times
/// its weight. (`four.rs`, `Counting::HandByHand`.)
pub(super) struct OneHand {
    pairs: Pairs,
    /// The opponent whose hand it is.
    whose: usize,
    /// The part of its reach that is in.
    weight: f64,
}

impl OneHand {
    pub(super) fn new() -> OneHand {
        OneHand {
            pairs: Pairs::new(),
            whose: 0,
            weight: 0.0,
        }
    }

    pub(super) fn of(&mut self, opponent: usize) {
        self.whose = opponent;
    }
}

impl Count for OneHand {
    fn clear(&mut self) {
        self.pairs.clear();
        self.weight = 0.0;
    }

    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64) {
        let weight = part * hand.reach;
        if opponent == self.whose {
            self.weight += weight;
        } else {
            let which = usize::from(opponent != (self.whose + 1) % OPPONENTS);
            self.pairs.add(which, hand.cards(), weight);
        }
    }

    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]) {
        if self.weight == 0.0 || self.pairs.is_empty() {
            return;
        }
        for hands in hands.chunks(LANES) {
            let pairs = self.pairs.left(Pairs::cards_of_four(hands)).all();
            for (h, pairs) in hands.iter().zip(pairs) {
                values[h.at as usize] += pay * self.weight * pairs;
            }
        }
    }
}
