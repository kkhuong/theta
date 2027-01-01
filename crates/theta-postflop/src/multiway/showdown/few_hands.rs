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
use super::live::{LiveHand, CARDS};
use crate::simd::v::{add, mul, sub, V};

const LANES: usize = 4;
type Four = V<LANES>;
type Table = Box<[[f64; CARDS]; CARDS]>;

fn table() -> Table {
    Box::new([[0.0; CARDS]; CARDS])
}

/// A range, as far as it is in.
struct Holdings {
    /// At (c, d) and (d, c) the weight of the hand {c, d}.
    weight: Table,
    /// By card c: the cards d for which the hand {c, d} is in (bits).
    partners: [u64; CARDS],
    by_card: [f64; CARDS],
    all: f64,
}

/// The pairs of hands of two opponents: what of them holds none of some cards.
struct Pairs {
    range: [Holdings; 2],
    /// The weight of the pairs that hold the same hand twice, less the product of the two `by_card` over all cards.
    touching: f64,
    /// What goes back to the pairs when a card is out, by card: for the hands with it, their weight times the other range's `by_card`
    /// of their other card, in both ranges, less twice the pairs with the same hand on it.
    card_out: [f64; CARDS],
    /// The same for two cards out together: the pairs with the same hand on them, less those with one each and a third card in common.
    both_out: Table,
}

impl Pairs {
    fn new() -> Pairs {
        Pairs {
            range: std::array::from_fn(|_| Holdings {
                weight: table(),
                partners: [0; CARDS],
                by_card: [0.0; CARDS],
                all: 0.0,
            }),
            touching: 0.0,
            card_out: [0.0; CARDS],
            both_out: table(),
        }
    }

    fn clear(&mut self) {
        let held = self
            .range
            .iter()
            .flat_map(|r| r.partners.iter().enumerate())
            .fold(0u64, |held, (c, with)| held | u64::from(*with != 0) << c);
        for c in cards_of(held) {
            self.both_out[c] = [0.0; CARDS];
            for range in &mut self.range {
                range.weight[c] = [0.0; CARDS];
                range.partners[c] = 0;
            }
        }
        for range in &mut self.range {
            range.by_card = [0.0; CARDS];
            range.all = 0.0;
        }
        self.touching = 0.0;
        self.card_out = [0.0; CARDS];
    }

    fn add(&mut self, i: usize, (p, q): (usize, usize), w: f64) {
        let [first, second] = &mut self.range;
        let (mine, other) = if i == 0 {
            (first, second)
        } else {
            (second, first)
        };
        let same = w * other.weight[p][q];
        self.touching += same - w * (other.by_card[p] + other.by_card[q]);
        for (c, d) in [(p, q), (q, p)] {
            self.card_out[c] += w * other.by_card[d] - 2.0 * same;
            self.both_out[c][d] += same;
            for e in cards_of(other.partners[d]) {
                let linked = w * other.weight[d][e];
                self.card_out[e] += linked;
                self.both_out[c][e] -= linked;
                self.both_out[e][c] -= linked;
            }
            mine.weight[c][d] += w;
            mine.partners[c] |= 1 << d;
            mine.by_card[c] += w;
        }
        mine.all += w;
    }
}

/// The cards of a set (bits), lowest first.
#[inline(always)]
pub(super) fn cards_of(mut set: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let card = set.trailing_zeros() as usize;
        (set != 0).then(|| {
            set &= set - 1;
            card
        })
    })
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

/// Four of the traverser's hands (fewer: the rest hold every card, so no deal is beside them).
struct Beside<'a> {
    pairs: &'a Pairs,
    cards: [u64; LANES],
    left: [Four; 2],
    a_alone: [Four; 2],
    b_alone: [Four; 2],
    fixed: Four,
    of_card: &'a [OfCard; CARDS],
}

impl Pairs {
    /// `asked`: the cards of the hands that will be asked for.
    #[inline(always)]
    fn beside<'a>(
        &'a self,
        hands: &[LiveHand],
        asked: u64,
        of_card: &'a mut [OfCard; CARDS],
    ) -> Beside<'a> {
        let hand = |k: usize| hands.get(k).unwrap_or(&hands[0]);
        let a: [usize; LANES] = std::array::from_fn(|k| hand(k).low as usize);
        let b: [usize; LANES] = std::array::from_fn(|k| hand(k).high as usize);
        let each =
            |f: &dyn Fn(usize, usize) -> f64| -> Four { std::array::from_fn(|k| f(a[k], b[k])) };
        for c in cards_of(asked) {
            let of = &mut of_card[c];
            for (i, r) in self.range.iter().enumerate() {
                let row = &r.weight[c];
                of.with_a[i] = a.map(|a| row[a]);
                of.with_b[i] = b.map(|b| row[b]);
                of.with_others[i] = sub([r.by_card[c]; LANES], add(of.with_a[i], of.with_b[i]));
            }
            let row = &self.both_out[c];
            of.out = add(
                [self.card_out[c]; LANES],
                add(a.map(|a| row[a]), b.map(|b| row[b])),
            );
        }
        let [x, y] = &self.range;
        Beside {
            pairs: self,
            cards: std::array::from_fn(|k| hands.get(k).map_or(!0, |h| 1 << h.low | 1 << h.high)),
            left: [x, y]
                .map(|r| each(&|a, b| r.all - r.by_card[a] - r.by_card[b] + r.weight[a][b])),
            a_alone: [x, y].map(|r| each(&|a, b| r.by_card[a] - r.weight[a][b])),
            b_alone: [x, y].map(|r| each(&|a, b| r.by_card[b] - r.weight[a][b])),
            fixed: each(&|a, b| {
                self.touching + self.card_out[a] + self.card_out[b] + self.both_out[a][b]
            }),
            of_card,
        }
    }
}

impl Beside<'_> {
    /// The pairs without the cards of each of the four hands and of {c, d}; 0 where these two share a card.
    #[inline(always)]
    fn and(&self, (c, d): (usize, usize)) -> Four {
        let (of_c, of_d) = (&self.of_card[c], &self.of_card[d]);
        // By range: the weight of the hands with none of the four cards, and with just one of them.
        let of = [0, 1].map(|i| {
            let cd = [self.pairs.range[i].weight[c][d]; LANES];
            [
                add(
                    sub(sub(self.left[i], of_c.with_others[i]), of_d.with_others[i]),
                    cd,
                ),
                sub(of_c.with_others[i], cd),
                sub(of_d.with_others[i], cd),
                sub(sub(self.a_alone[i], of_c.with_a[i]), of_d.with_a[i]),
                sub(sub(self.b_alone[i], of_c.with_b[i]), of_d.with_b[i]),
            ]
        });
        let mut pairs = add(
            add(self.fixed, [self.pairs.both_out[c][d]; LANES]),
            add(of_c.out, of_d.out),
        );
        for n in 0..5 {
            pairs = add(pairs, mul(of[0][n], of[1][n]));
        }
        let hand = 1u64 << c | 1 << d;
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
        if self.his.is_empty() || self.pairs.range.iter().any(|r| r.all == 0.0) {
            return;
        }
        let asked = self
            .his
            .iter()
            .fold(0u64, |cards, (h, _)| cards | 1 << h.low | 1 << h.high);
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
