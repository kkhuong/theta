//! Four players whose likely hands block each other: the quick counts taken apart, so that they keep their precision.
//!
//! An example. Each opponent nearly always has two kings, KhKc or KhKd, and now and then something else, each such hand with the weight
//! 0.000001. No two of them can have kings at once, so nearly all triples of hands cannot be dealt. A quick count (`deals.rs`,
//! `few_hands.rs`) starts from all triples, 2 x 2 x 2 = 8, and takes the blocked ones out again: what is left, about a millionth of a
//! millionth, drowns in the rounding of the 8, and that for every hand of the traverser.
//!
//! So the likely hands are taken out of a range and counted apart. One part: the first opponent has KhKc. The others' hands with one of these cards
//! are dropped before anything is counted; no kings are left to cancel. Another part: he has KhKd. The last: he has neither. The
//! parts together are all deals, each just once, and they are only added up. A part that still has likely hands which block each other is taken
//! apart in turn, the largest first.
//!
//! What is saved: a part is one quick count, where counting with care (`hardly_dealt.rs`) goes through the opponents' hands again for every hand of the
//! traverser.

use super::four::OPPONENTS;
use super::live::AllHands;
use super::{combo_cards_table, Terminal};

/// A count of a showdown, quick but with the rounding of all triples of hands: fills the values and the weight of the deals beside each of the
/// traverser's hands.
pub(super) type QuickCount<'a> = &'a dyn Fn(&Terminal, &mut Vec<f64>, &mut Vec<f64>);

/// A hand is likely when it has at least this part of its range's weight.
const LIKELY: f64 = 0.05;

/// At most this many parts. (Three opponents who always have aces, and one hand in a million something else, make about 40.)
const MOST_PARTS: usize = 64;

/// All deals in which the opponents' hands are from these ranges.
struct Part {
    /// By opponent: the weight of each of his hands, 0 for those that are not in this part.
    ranges: [Vec<f32>; OPPONENTS],
    /// The weight of all triples of hands, those that cannot be dealt too: the count's rounding is a part of this.
    triples: f64,
    values: Vec<f64>,
    left: Vec<f64>,
    /// Whether an opponent has likely hands beside others, so that it can be taken apart.
    has_likely_hands: bool,
}

impl Part {
    /// Counts the deals of these ranges. None where an opponent has no hand.
    fn count(
        t: &Terminal,
        quick: QuickCount,
        ranges: [Vec<f32>; OPPONENTS],
        hands: &mut AllHands,
    ) -> Option<Part> {
        let mut reach = [&[][..]; OPPONENTS + 1];
        for (&p, range) in t.opponents().iter().zip(&ranges) {
            reach[p] = range;
        }
        let part = Terminal {
            reach: &reach,
            ..*t
        };
        let triples = part.triples();
        if triples == 0.0 {
            return None;
        }
        let (mut values, mut left) = (vec![], vec![]);
        quick(&part, &mut values, &mut left);
        // Beside the only hand of an opponent a hand with one of its cards has no deal: exactly 0, not about 0.
        hands.read(&part);
        for only in hands.theirs.iter().filter(|his| his.len() == 1) {
            for h in hands.mine.iter().filter(|h| h.shares_a_card(&only[0])) {
                values[h.at as usize] = 0.0;
                left[h.at as usize] = 0.0;
            }
        }
        Some(Part {
            has_likely_hands: ranges.iter().any(|range| !likely_hands(range).is_empty()),
            ranges,
            triples,
            values,
            left,
        })
    }

    /// The ranges of the parts this one falls into: one for each likely hand of each opponent, with the others' hands that it blocks left out,
    /// and one without any likely hand. (Once an opponent's likely hands had their parts they are in no other: each deal stands in just one.)
    fn take_apart(&self, t: &Terminal) -> Vec<[Vec<f32>; OPPONENTS]> {
        let cards = combo_cards_table();
        let opponents = t.opponents();
        let cards_of_hand = |opponent: usize, at: usize| {
            let (low, high) = cards[t.hands[opponents[opponent]][at] as usize];
            1u64 << low | 1 << high
        };
        let mut rest = self.ranges.clone();
        let mut parts = vec![];
        for opponent in 0..OPPONENTS {
            let likely = likely_hands(&rest[opponent]);
            for &hand in &likely {
                let his = cards_of_hand(opponent, hand);
                parts.push(std::array::from_fn(|i| {
                    let mut range = rest[i].clone();
                    for (at, weight) in range.iter_mut().enumerate().filter(|(_, w)| **w != 0.0) {
                        let stays = if i == opponent {
                            at == hand
                        } else {
                            cards_of_hand(i, at) & his == 0
                        };
                        if !stays {
                            *weight = 0.0;
                        }
                    }
                    range
                }));
            }
            for hand in likely {
                rest[opponent][hand] = 0.0;
            }
        }
        parts.push(rest);
        parts
    }
}

/// The likely hands of a range that has others too, as places in the player's list.
fn likely_hands(range: &[f32]) -> Vec<usize> {
    let all: f64 = range.iter().map(|&w| f64::from(w)).sum();
    if range.iter().filter(|w| **w != 0.0).count() < 2 {
        return vec![];
    }
    (0..range.len())
        .filter(|&at| f64::from(range[at]) >= LIKELY * all)
        .collect()
}

/// The deals of a showdown in parts.
pub(super) struct Parts<'a> {
    terminal: &'a Terminal<'a>,
    quick: QuickCount<'a>,
    parts: Vec<Part>,
    hands: AllHands,
}

impl<'a> Parts<'a> {
    /// All deals in one part, which was counted: `values`, `left`.
    pub(super) fn whole(
        terminal: &'a Terminal<'a>,
        quick: QuickCount<'a>,
        values: &[f64],
        left: &[f64],
    ) -> Parts<'a> {
        let opponents = terminal.opponents();
        let ranges = std::array::from_fn(|i| terminal.reach[opponents[i]].to_vec());
        let whole = Part {
            has_likely_hands: ranges
                .iter()
                .any(|range: &Vec<f32>| !likely_hands(range).is_empty()),
            ranges,
            triples: terminal.triples(),
            values: values.to_vec(),
            left: left.to_vec(),
        };
        Parts {
            terminal,
            quick,
            parts: vec![whole],
            hands: AllHands::default(),
        }
    }

    /// Takes the largest part that has likely hands apart. Gives how many parts were counted for it: 0 where
    /// there is none to take apart, or where there are `MOST_PARTS`.
    pub(super) fn split(&mut self) -> usize {
        let can_be_split = self
            .parts
            .iter()
            .enumerate()
            .filter(|(_, part)| part.has_likely_hands);
        let largest = can_be_split.max_by(|x, y| x.1.triples.total_cmp(&y.1.triples));
        let Some((at, _)) = largest.filter(|_| self.parts.len() < MOST_PARTS) else {
            return 0;
        };
        let ranges = self.parts.swap_remove(at).take_apart(self.terminal);
        let counted = ranges.len();
        for ranges in ranges {
            let part = Part::count(self.terminal, self.quick, ranges, &mut self.hands);
            self.parts.extend(part);
        }
        counted
    }

    /// Adds the parts up, and gives the weight of all their triples.
    pub(super) fn add_up(&self, values: &mut [f64], left: &mut [f64]) -> f64 {
        values.fill(0.0);
        left.fill(0.0);
        for part in &self.parts {
            values
                .iter_mut()
                .zip(&part.values)
                .for_each(|(sum, x)| *sum += x);
            left.iter_mut()
                .zip(&part.left)
                .for_each(|(sum, x)| *sum += x);
        }
        self.parts.iter().map(|part| part.triples).sum()
    }
}
