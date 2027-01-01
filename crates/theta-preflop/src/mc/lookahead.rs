//! Hands for players whose ranges want the same cards: three players on almost only AA.
//!
//! Drawn one by one and dropped when two share a card, such hands may need millions of draws ([`super::branch`]). Here
//! every player's hand is drawn knowing how well the players after them can still be dealt.
//!
//! **Why the hands come out in the same shares.** Wanted: hands `h1..hn` with probability proportional to
//! `w1(h1) .. wn(hn)` (the ranges) over the deals in which no two share a card. Let `u` say how many cards of each rank
//! are gone, `B(c, u)` be a number never below the combos of class `c` that are left ([`Gone::places`]), and
//! `V_k(u) = sum over c of w_k(c) B(c, u) V_k+1(u + c)`, with `V = 1` after the last player. Player `k` gets class `c`
//! with probability `w_k(c) B(c, u) V_k+1(u + c) / V_k(u)`, then one of `B` places; a place without a combo drops the whole
//! deal. A deal that is kept so had the probability `product of (w B V' / V) (1 / B) = w1 .. wn / V_1(dead cards)`: all
//! `V` but the first cancel. No deal carries a weight, so nothing that is learned or counted from them has to know.

use super::Rng;
use crate::cards::CardSet;
use crate::hands::{class_weight, combos, is_pair, is_suited};
use std::collections::HashMap;

/// How many cards of each rank are gone: three bits per rank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Gone(u64);

impl Gone {
    fn of(cards: CardSet) -> Self {
        Gone(
            (0..13)
                .map(|rank| u64::from((cards >> (4 * rank) & 0xF).count_ones()) << (3 * rank))
                .sum(),
        )
    }

    /// With one more hand of `class` gone. Only where [`Self::places`] is not 0: a rank has four cards.
    fn and(self, class: usize) -> Self {
        Gone(self.0 + (1 << (3 * (class / 13))) + (1 << (3 * (class % 13))))
    }

    /// The most combos of `class` that can be left, whatever the suits of the cards that are gone.
    fn places(self, class: usize) -> u32 {
        let left = |rank: usize| 4 - (self.0 >> (3 * rank) & 7) as u32;
        let (a, b) = (left(class / 13), left(class % 13));
        if is_pair(class) {
            a * a.saturating_sub(1) / 2
        } else if is_suited(class) {
            a.min(b)
        } else {
            // Of the pairs of a card each, those of one suit are not offsuit: at least so many suits have both cards.
            a * b - (a + b).saturating_sub(4)
        }
    }
}

/// The players dealt together, and what each hand leaves for the players after them.
#[derive(Debug)]
pub(super) struct Lookahead {
    /// The players in the order they are dealt, each with the hand classes of their range, the likeliest first.
    players: Vec<(usize, Vec<(usize, f64)>)>,
    /// `V_k(u)`. `u` alone says which `k`: every hand takes two cards.
    left: HashMap<Gone, f64>,
}

impl Lookahead {
    /// For `players`, each with the weight of every hand class, where the cards of `dead` are gone.
    pub(super) fn new<'a>(
        players: impl Iterator<Item = (usize, &'a [f64])>,
        dead: CardSet,
    ) -> Self {
        let players = players
            .map(|(player, range)| {
                let mut classes: Vec<(usize, f64)> = range
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|&(_, weight)| weight > 0.0)
                    .collect();
                let mass =
                    |&(class, weight): &(usize, f64)| weight * f64::from(class_weight(class));
                classes.sort_by(|a, b| mass(b).total_cmp(&mass(a)));
                (player, classes)
            })
            .collect();
        let mut new = Lookahead {
            players,
            left: HashMap::new(),
        };
        new.fill(0, Gone::of(dead));
        new
    }

    fn fill(&mut self, k: usize, gone: Gone) -> f64 {
        if k == self.players.len() {
            return 1.0;
        }
        if let Some(&known) = self.left.get(&gone) {
            return known;
        }
        let mut sum = 0.0;
        for i in 0..self.players[k].1.len() {
            let (class, weight) = self.players[k].1[i];
            let places = gone.places(class);
            if places > 0 {
                sum += weight * f64::from(places) * self.fill(k + 1, gone.and(class));
            }
        }
        self.left.insert(gone, sum);
        sum
    }

    /// One attempt to deal: the cards gone after it, `dead` included, or `None` for a deal that is dropped.
    // Not inlined: the loop that draws hands one by one, the usual one, is slower with this in it.
    #[inline(never)]
    pub(super) fn attempt(
        &self,
        rng: &mut Rng,
        hands: &mut [usize],
        dead: CardSet,
    ) -> Option<CardSet> {
        let table = combos();
        let (mut used, mut gone) = (dead, Gone::of(dead));
        for (k, (player, classes)) in self.players.iter().enumerate() {
            let mut r = rng.next_double() * self.left[&gone];
            let last = k + 1 == self.players.len();
            // None: nothing can be dealt, or rounding left the sum short (as good as never).
            let (class, places) = classes.iter().find_map(|&(class, weight)| {
                let places = gone.places(class);
                if places == 0 {
                    return None;
                }
                r -= weight
                    * f64::from(places)
                    * if last {
                        1.0
                    } else {
                        self.left[&gone.and(class)]
                    };
                (r < 0.0).then_some((class, places))
            })?;
            let place = rng.below(places) as usize;
            let hand = table.class_combos[class]
                .iter()
                .map(|&c| usize::from(c))
                .filter(|&c| table.cards[c] & used == 0)
                .nth(place)?;
            hands[*player] = hand;
            used |= table.cards[hand];
            gone = gone.and(class);
        }
        Some(used)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::Compat;
    use crate::hands::{class_index, NUM_CLASSES};
    use crate::mc::branch::{Branch, Dealing};
    use crate::mc::McSolver;

    fn range(hands: &[(&str, f64)]) -> Vec<f64> {
        let mut range = vec![0.0; NUM_CLASSES];
        hands
            .iter()
            .for_each(|&(hand, weight)| range[class_index(hand).unwrap()] = weight);
        range
    }

    fn branch(ranges: Vec<Vec<f64>>) -> Branch {
        Branch::new(0, vec![0], ranges, Compat::Fixed, &[]).unwrap()
    }

    /// `places` is the most combos any suits of the gone cards leave: never fewer (that would deal wrong shares), nor more.
    #[test]
    fn places_are_the_most_combos_that_can_be_left() {
        for class in 0..NUM_CLASSES {
            let (a, b) = (class / 13, class % 13);
            let mut most: HashMap<Gone, u32> = HashMap::new();
            for gone in 0..256u64 {
                let dead = (gone & 0xF) << (4 * a) | (gone >> 4) << (4 * b);
                let left = combos().class_combos[class]
                    .iter()
                    .filter(|&&c| combos().cards[usize::from(c)] & dead == 0)
                    .count() as u32;
                let most = most.entry(Gone::of(dead)).or_default();
                *most = left.max(*most);
            }
            for (gone, most) in most {
                assert_eq!(gone.places(class), most, "class {class}, {gone:?}");
            }
        }
    }

    /// The probability of every deal of `ranges`, by going through all of them.
    fn all_deals(ranges: &[Vec<f64>], dead: CardSet) -> HashMap<Vec<usize>, f64> {
        let mut deals = vec![(Vec::new(), dead, 1.0)];
        for range in ranges {
            let mut next = Vec::new();
            for (hands, used, p) in &deals {
                for (combo, &cards) in combos().cards.iter().enumerate() {
                    let weight = range[usize::from(combos().class[combo])];
                    if weight > 0.0 && cards & used == 0 {
                        next.push(([&hands[..], &[combo]].concat(), used | cards, p * weight));
                    }
                }
            }
            deals = next;
        }
        let total: f64 = deals.iter().map(|d| d.2).sum();
        deals
            .into_iter()
            .map(|(hands, _, p)| (hands, p / total))
            .collect()
    }

    /// Chi-squared of `count` deals against `exact`, in standard deviations from what chance gives. Deals expected
    /// fewer than five times are counted as one.
    fn too_far(
        branch: &Branch,
        dealing: &Dealing,
        exact: &HashMap<Vec<usize>, f64>,
        count: u32,
    ) -> f64 {
        let (mut rng, mut hands) = (Rng::new([5, 6, 7, 8]), vec![0; branch.ranges.len()]);
        let mut seen: HashMap<Vec<usize>, u32> = HashMap::new();
        for _ in 0..count {
            McSolver::deal_branch_hands(branch, dealing, &mut rng, &mut hands).unwrap();
            *seen.entry(hands.clone()).or_default() += 1;
        }
        assert!(
            seen.keys().all(|hands| exact.contains_key(hands)),
            "a deal that cannot be"
        );
        let (mut chi, mut cells, mut rare) = (0.0, 0.0, (0.0, 0.0));
        for (hands, p) in exact {
            let (wanted, got) = (
                p * f64::from(count),
                f64::from(seen.get(hands).copied().unwrap_or(0)),
            );
            if wanted < 5.0 {
                rare = (rare.0 + wanted, rare.1 + got);
            } else {
                chi += (got - wanted).powi(2) / wanted;
                cells += 1.0;
            }
        }
        if rare.0 >= 5.0 {
            chi += (rare.1 - rare.0).powi(2) / rare.0;
            cells += 1.0;
        }
        (chi - (cells - 1.0)) / (2.0 * (cells - 1.0f64)).sqrt()
    }

    /// Three and four players who want the same cards, all deals counted: both ways of dealing give each its share. With
    /// board cards gone too, and hands of every kind (pair, suited, offsuit).
    #[test]
    fn deals_come_in_the_shares_of_all_deals_counted() {
        let three = vec![
            range(&[("AA", 1.0), ("AKs", 0.1)]),
            range(&[("AA", 1.0), ("KK", 0.3)]),
            range(&[("AKo", 0.2), ("KK", 1.0), ("AKs", 0.7)]),
        ];
        let four = [
            three.clone(),
            vec![range(&[("AA", 1.0), ("AKo", 0.02), ("QQ", 0.05)])],
        ]
        .concat();
        for (ranges, dead) in [(&three, 0), (&three, 1 << 51 | 1 << 46), (&four, 0)] {
            let (branch, exact) = (branch(ranges.clone()), all_deals(ranges, dead));
            let players: Vec<usize> = (0..ranges.len()).collect();
            for (what, dealing) in [
                ("draw by draw", branch.draw_by_draw(&players, dead)),
                ("looking ahead", branch.looking_ahead(&players, dead)),
            ] {
                let far = too_far(&branch, &dealing, &exact, 300_000);
                assert!(
                    far.abs() < 4.0,
                    "{what}, {} players, dead {dead:x}: {far:.1} deviations over {} deals",
                    ranges.len(),
                    exact.len()
                );
            }
        }
    }

    /// Nine players, more than one lookahead takes: every player gets every hand class as often as draw by draw.
    #[test]
    fn nine_players_get_their_hands_as_often_as_draw_by_draw() {
        let ranges: Vec<Vec<f64>> = (0..9)
            .map(|player| {
                (0..NUM_CLASSES)
                    .map(|class| {
                        0.02 + if class / 13 >= 4 + player && class % 13 >= 4 {
                            1.0
                        } else {
                            0.0
                        }
                    })
                    .collect()
            })
            .collect();
        let (branch, players) = (branch(ranges), (0..9).collect::<Vec<_>>());
        const DEALS: u32 = 100_000;
        let count = |dealing: Dealing| {
            let (mut rng, mut hands, mut seen) = (
                Rng::new([9, 8, 7, 6]),
                vec![0; 9],
                vec![[0u32; NUM_CLASSES]; 9],
            );
            for _ in 0..DEALS {
                McSolver::deal_branch_hands(&branch, &dealing, &mut rng, &mut hands).unwrap();
                hands
                    .iter()
                    .zip(&mut seen)
                    .for_each(|(&hand, seen)| seen[usize::from(combos().class[hand])] += 1);
            }
            seen
        };
        let (drawn, ahead) = (
            count(branch.draw_by_draw(&players, 0)),
            count(branch.looking_ahead(&players, 0)),
        );
        for player in 0..9 {
            let pairs = || {
                drawn[player]
                    .iter()
                    .zip(&ahead[player])
                    .map(|(&a, &b)| (f64::from(a), f64::from(b)))
                    .filter(|(a, b)| a + b >= 20.0)
            };
            let chi: f64 = pairs().map(|(a, b)| (a - b).powi(2) / (a + b)).sum();
            let far = (chi - pairs().count() as f64) / (2.0 * pairs().count() as f64).sqrt();
            assert!(far.abs() < 4.0, "player {player}: {far:.1} deviations");
        }
    }

    /// Three players on AA with a trace of something else, which no draws would find: dealt at once, nearly every attempt.
    #[test]
    fn a_deal_that_hardly_ever_comes_is_dealt() {
        let ranges = vec![
            range(&[("AA", 1.0)]),
            range(&[("AA", 1.0), ("65s", 1e-7)]),
            range(&[("AA", 1.0), ("94s", 1e-7), ("ATs", 0.5)]),
        ];
        let branch = branch(ranges.clone());
        let dealing = branch.looking_ahead(&[0, 1, 2], 0);
        assert!(too_far(&branch, &dealing, &all_deals(&ranges, 0), 100_000).abs() < 4.0);
        let (mut rng, mut hands) = (Rng::new([1, 2, 3, 4]), vec![0; 3]);
        let ahead = Lookahead::new(ranges.iter().enumerate().map(|(p, r)| (p, &r[..])), 0);
        let kept = (0..10_000)
            .filter(|_| ahead.attempt(&mut rng, &mut hands, 0).is_some())
            .count();
        assert!(kept > 5_000, "{kept} of 10000 attempts");
        let aces = vec![range(&[("AA", 1.0)]); 3];
        let ahead = Lookahead::new(aces.iter().enumerate().map(|(p, r)| (p, &r[..])), 0);
        assert!((0..1_000).all(|_| ahead.attempt(&mut rng, &mut hands, 0).is_none()));
    }
}
