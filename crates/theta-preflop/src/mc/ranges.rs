//! Dealing for a calculation that starts after the flop: hole cards drawn
//! from each player's range, around a board that is partly given.
//!
//! Ported from HRC `lw` (the range sampler), the part of `lu` that deals
//! around a fixed board, and `GuideTableDiscreteSampler` of Apache Commons
//! RNG 1.6, which `lw` draws with. The table is built exactly as there, so
//! the same random numbers give the same hands.

use super::Rng;
use crate::cards::CardSet;
use crate::betting::Compat;
use crate::hands::{combos, NUM_COMBOS};

/// Draws an index with given probabilities (`GuideTableDiscreteSampler` with
/// `alpha` = 10, as HRC creates it): a table over equal slices of `[0, 1)`
/// says where in the cumulative probabilities to start looking.
#[derive(Debug, Clone)]
pub(crate) struct GuideTable {
    cumulative: Vec<f64>,
    /// For each slice, one more than the largest index whose cumulative
    /// probability starts in it or before.
    guide: Vec<u32>,
}

impl GuideTable {
    /// `None` where Commons RNG throws: a weight that is negative or not
    /// finite, or weights that add up to nothing.
    pub(crate) fn new(weights: &[f64]) -> Option<Self> {
        let size = weights.len();
        let mut cumulative = Vec::with_capacity(size);
        let mut sum = 0.0;
        for &w in weights {
            if !(w >= 0.0 && w.is_finite()) {
                return None;
            }
            sum += w;
            cumulative.push(sum);
        }
        if !(sum > 0.0 && sum.is_finite()) {
            return None;
        }
        let mut guide = vec![0u32; (10.0 * size as f64).ceil() as usize + 1];
        let slices = (guide.len() - 1) as f64;
        for (x, c) in cumulative.iter_mut().enumerate() {
            let norm = *c / sum;
            *c = if norm < 1.0 { norm } else { 1.0 };
            guide[(*c * slices) as usize] = x as u32 + 1;
        }
        cumulative[size - 1] = 1.0;
        *guide.last_mut().unwrap() = size as u32;
        for i in 1..guide.len() {
            guide[i] = guide[i].max(guide[i - 1]);
        }
        Some(GuideTable { cumulative, guide })
    }

    /// One draw. Commons RNG returns index 0 when the generator gives
    /// exactly 0.0, whatever its weight, and so does HRC mode
    /// (`compat`); otherwise that draw gives the first index with
    /// a weight, which is what 0.0 stands for (no other number is used up,
    /// so every other draw is the same as HRC's).
    // Always inlined, as `McSolver::try_branch_hands`: with calls `solve_branch` was 10 % slower.
    #[inline(always)]
    pub(crate) fn sample(&self, rng: &mut Rng, compat: Compat) -> usize {
        let u = rng.next_double();
        let mut x = self.guide[(u * (self.guide.len() - 1) as f64) as usize] as usize;
        while x != 0 && u <= self.cumulative[x - 1] {
            x -= 1;
        }
        if !compat.is_hrc() {
            while !self.has_weight(x) {
                x += 1;
            }
        }
        x
    }

    /// Whether index `x` has a weight above zero. [`Self::sample`] returns
    /// index 0 when the generator gives exactly 0.0, whatever its weight.
    fn has_weight(&self, x: usize) -> bool {
        self.cumulative[x] > if x == 0 { 0.0 } else { self.cumulative[x - 1] }
    }
}

/// One draw of an index with the given weights, as HRC's range sampler
/// makes it (Commons RNG's guide table, see [`GuideTable::sample`]); `None`
/// for weights the sampler refuses (negative, not finite, or adding up to
/// nothing). `compat`: the draw of HRC mode or the fixed one ([`GuideTable::sample`]).
pub fn sample_weighted(weights: &[f64], rng: &mut Rng, compat: Compat) -> Option<usize> {
    GuideTable::new(weights).map(|table| table.sample(rng, compat))
}

/// The board and ranges a calculation starts from (HRC keeps them as the
/// board of the editor, `bM.a`, and in the root node, `mg`).
#[derive(Debug, Clone, PartialEq)]
pub struct Subtree {
    /// Cumulative boards up to the street the calculation starts on:
    /// `[0, flop]`, `[0, flop, flop + turn]` or all four.
    pub boards: Vec<CardSet>,
    /// One weight per combo for each player; `None` deals that player any
    /// two cards. HRC gives every player a range, those who folded too:
    /// their hands are drawn as well and take cards out of the deck.
    pub ranges: Vec<Option<Vec<f64>>>,
}

impl Subtree {
    /// The street the calculation starts on, 1 to 3.
    pub fn street(&self) -> usize {
        self.boards.len() - 1
    }

    /// All board cards that are given.
    pub fn dead(&self) -> CardSet {
        *self.boards.last().unwrap()
    }
}

/// A range without the combos that share a card with `dead` (`lq.b(double[], long)`).
pub fn mask_range(range: &[f64], dead: CardSet) -> Vec<f64> {
    let cards = &combos().cards;
    range.iter().enumerate().map(|(combo, &w)| if cards[combo] & dead == 0 { w } else { 0.0 }).collect()
}

/// Mode 1 of HRC's sampling loop (`mn` created by `mn.b(..)`): what it needs
/// to deal one hand.
#[derive(Clone)]
pub(crate) struct RangeDealer {
    pub(crate) subtree: Subtree,
    samplers: Vec<Option<GuideTable>>,
    /// The hand's mode, for the draws ([`GuideTable::sample`]).
    compat: Compat,
}

impl RangeDealer {
    /// `lw.a(double[][], long)`. HRC cannot deal when a range has no combo
    /// left on the board (it fails with an exception when the run starts).
    pub(crate) fn new(subtree: Subtree, players: usize, compat: Compat) -> Result<Self, String> {
        let mask = subtree.dead();
        Self::with_mask(subtree, players, mask, compat)
    }

    /// As [`Self::new`], but the hands that leave the ranges up front are
    /// those sharing a card with `mask` (`lw.a(double[][], long)` given
    /// another board than the dealing later avoids, as HRC's line
    /// statistics do: hands on the other given board cards stay in the
    /// sampler and are drawn again when they come up).
    pub(crate) fn with_mask(subtree: Subtree, players: usize, mask: CardSet, compat: Compat) -> Result<Self, String> {
        let count = subtree.boards.len();
        if !(2..=4).contains(&count) || subtree.boards[0] != 0 {
            return Err("a subtree needs the boards [0, flop], [0, flop, turn] or [0, flop, turn, river]".into());
        }
        for street in 1..count {
            let cards = [0, 3, 4, 5][street];
            if subtree.boards[street].count_ones() != cards || subtree.boards[street] & subtree.boards[street - 1] != subtree.boards[street - 1] {
                return Err(format!("the board of street {street} must be the one before plus {} cards", cards - [0, 0, 3, 4][street]));
            }
        }
        if subtree.ranges.len() != players {
            return Err(format!("{} ranges for {players} players", subtree.ranges.len()));
        }
        let dead = mask;
        let mut samplers = Vec::with_capacity(players);
        for (player, range) in subtree.ranges.iter().enumerate() {
            samplers.push(match range {
                None => None,
                Some(range) if range.len() != NUM_COMBOS => {
                    return Err(format!("the range of player {player} has {} weights instead of {NUM_COMBOS}", range.len()))
                }
                Some(range) => Some(
                    GuideTable::new(&mask_range(range, dead))
                        .ok_or_else(|| format!("the range of player {player} has no hand left on this board"))?,
                ),
            });
        }
        let dealer = RangeDealer { subtree, samplers, compat };
        // HRC would try forever to deal ranges that never fit together.
        let mut rng = Rng::new([0x9E37_79B9_7F4A_7C15, 2, 3, 4]);
        let mut hands = vec![0; players];
        if !(0..100_000).any(|_| dealer.try_hands(&mut rng, &mut hands).is_some()) {
            return Err("the ranges cannot be dealt together: they always share a card".into());
        }
        Ok(dealer)
    }

    /// One attempt to draw the hands of the players with a range (`lw.a(int[], long, int)`).
    fn try_hands(&self, rng: &mut Rng, hands: &mut [usize]) -> Option<CardSet> {
        let cards = &combos().cards;
        let mut used = self.subtree.dead();
        for (hand, sampler) in hands.iter_mut().zip(&self.samplers) {
            if let Some(sampler) = sampler {
                let combo = sampler.sample(rng, self.compat);
                // A hand outside the range (see `has_weight`) makes HRC fail; here it is drawn again.
                if cards[combo] & used != 0 || !sampler.has_weight(combo) {
                    return None;
                }
                *hand = combo;
                used |= cards[combo];
            }
        }
        Some(used)
    }

    /// Deals hole cards and the rest of the board (`lw.a(int[], long,
    /// BooleanSupplier)`, then `lu.a(rng, long[], long, long[])`). Returns
    /// the boards after flop, turn and river.
    pub(crate) fn deal(&self, rng: &mut Rng, hands: &mut [usize]) -> [CardSet; 4] {
        let cards = &combos().cards;
        let mut used = loop {
            if let Some(used) = self.try_hands(rng, hands) {
                break used;
            }
        };
        for (hand, sampler) in hands.iter_mut().zip(&self.samplers) {
            if sampler.is_none() {
                *hand = loop {
                    let c = rng.below(NUM_COMBOS as u32) as usize;
                    if cards[c] & used == 0 {
                        break c;
                    }
                };
                used |= cards[*hand];
            }
        }
        deal_board_around(rng, used, &self.subtree.boards)
    }
}

/// Flop, turn and river where `given` (cumulative boards, `given[0]` empty)
/// has them, dealt from the cards not in `used` where it has not
/// (`lu.a(rng, long[], long, long[])`).
pub(crate) fn deal_board_around(rng: &mut Rng, mut used: CardSet, given: &[CardSet]) -> [CardSet; 4] {
    let mut boards = [0; 4];
    for (street, count) in [(1, 3), (2, 1), (3, 1)] {
        boards[street] = match given.get(street) {
            // HRC ORs the given board in, whether it is cumulative or not.
            Some(&fixed) => boards[street - 1] | fixed,
            None => {
                let mut board = boards[street - 1];
                for _ in 0..count {
                    let card = loop {
                        let c = 1u64 << rng.below(52);
                        if c & used == 0 {
                            break c;
                        }
                    };
                    used |= card;
                    board |= card;
                }
                board
            }
        };
        used |= boards[street];
    }
    boards
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_table_matches_commons_rng() {
        // Values printed by GuideTableDiscreteSampler.of(XoShiRo256StarStar(1, 2, 3, 4), p, 10.0).
        let weights = [0.0, 1.0, 0.25, 0.0, 3.0, 0.5, 0.0];
        let table = GuideTable::new(&weights).unwrap();
        let mut rng = Rng::new([1, 2, 3, 4]);
        let drawn: Vec<usize> = (0..24).map(|_| table.sample(&mut rng, Compat::Hrc)).collect();
        assert_eq!(drawn, EXPECTED);
        assert!(GuideTable::new(&[0.0, 0.0]).is_none());
        assert!(GuideTable::new(&[1.0, -1.0, 2.0]).is_none());
    }

    // The second draw is index 0, of weight 0: the generator's second output is 0.0.
    const EXPECTED: [usize; 24] = [1, 0, 1, 1, 1, 1, 4, 4, 4, 1, 4, 1, 4, 4, 5, 4, 1, 2, 1, 4, 4, 4, 5, 2];
}
