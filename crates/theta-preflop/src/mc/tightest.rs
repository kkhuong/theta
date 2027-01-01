//! Hands below a decision whose ranges seldom fit together, dealt without waiting for luck. The other way
//! ([`McSolver::deal_branch_hands`]) draws every hand from its range and starts over when two share a card: with three players on
//! almost only aces that is thousands of draws a deal, up to millions. Here the tightest range is drawn first and each other one only
//! from the hands that still fit, and every draw looks ahead: a hand is taken more often the more it leaves of the ranges to come. The
//! deal gets a weight, the chance the ranges give it over the chance it had here, so weighted deals are as fair as drawn ones (the
//! tests count them against every deal there is). Without the look ahead they are fair too, but of three players on aces a few deals
//! with the rare hand in the first range weigh a thousand times the others, and 60,000 deals are worth a few hundred.

use super::branch::Branch;
use super::ranges::GuideTable;
use super::{McSolver, Rng};
use crate::betting::Compat;
use crate::cards::{CardSet, NUM_CARDS};
use crate::hands::combos;

/// Draws of the trial that says whether a decision's ranges seldom fit ...
const TRIAL: u32 = 20_000;
/// ... which they do when fewer of them than this fit: one in four hundred. Above it, drawing again is the faster way.
const FEW: u32 = 50;
/// Deals that say what the average weight is, so that a weighted deal counts as much as any other.
const WEIGHED: u32 = 5_000;
/// A range as good as at most this many hands is tight: the draws before it look at what they leave of it.
const TIGHT: f64 = 60.0;
/// Draws from a wide range before its hands are gone through for those that fit.
const DRAWS: u32 = 50;
/// The least of a later range that a hand is taken to leave, as a share: rounding must not rule out a hand that does fit.
const LEAST_LEFT: f64 = 1e-9;

/// The two cards of a combo.
fn two(combo: usize) -> [usize; 2] {
    let cards = combos().cards[combo];
    [cards.trailing_zeros() as usize, 63 - cards.leading_zeros() as usize]
}

/// The cards of a set.
fn each(mut cards: CardSet) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let card = (cards != 0).then(|| cards.trailing_zeros() as usize);
        cards &= cards.wrapping_sub(1);
        card
    })
}

/// One player's range; its weights sum to 1.
#[derive(Clone)]
struct Held {
    player: usize,
    tight: bool,
    /// The hands in it, each with its two cards and its weight.
    hands: Vec<(usize, [usize; 2], f64)>,
    /// The weight of a hand by its two cards (either way round), and of all hands with a card.
    of: Vec<[f64; NUM_CARDS]>,
    with: [f64; NUM_CARDS],
    draw: GuideTable,
}

/// What is left of a range beside the cards dealt so far: its weight, and how much of that has each card.
struct Left<'a> {
    range: &'a Held,
    all: f64,
    with: [f64; NUM_CARDS],
}

impl Left<'_> {
    /// What a hand of two more cards leaves of it.
    fn after(&self, [x, y]: [usize; 2]) -> f64 {
        // (A hand of these very two cards was taken off with each of them.)
        (self.all - self.with[x] - self.with[y] + self.range.of[x][y]).max(self.all * LEAST_LEFT)
    }
}

impl Held {
    fn new(player: usize, weights: &[f64]) -> Option<Held> {
        let total: f64 = weights.iter().sum();
        let hands: Vec<_> = (0..weights.len()).filter(|&c| weights[c] > 0.0).map(|c| (c, two(c), weights[c] / total)).collect();
        let (mut of, mut with) = (vec![[0.0; NUM_CARDS]; NUM_CARDS], [0.0; NUM_CARDS]);
        for &(_, [x, y], w) in &hands {
            (of[x][y], of[y][x]) = (w, w);
            with[x] += w;
            with[y] += w;
        }
        let mut range = Held { player, tight: false, hands, of, with, draw: GuideTable::new(weights)? };
        range.tight = range.size() <= TIGHT;
        Some(range)
    }

    /// How many hands it is as good as: 6 aces and a trace of everything else are about 6.
    fn size(&self) -> f64 {
        1.0 / self.hands.iter().map(|(_, _, w)| w * w).sum::<f64>()
    }

    fn left(&self, used: CardSet) -> Left<'_> {
        let mut left = Left { range: self, all: self.left_over(used), with: self.with };
        for z in each(used) {
            for (with, of) in left.with.iter_mut().zip(&self.of[z]) {
                *with -= of;
            }
        }
        left
    }

    /// The weight of the hands without a card of `used`.
    fn left_over(&self, used: CardSet) -> f64 {
        let twice: f64 = each(used).map(|x| each(used).map(|y| self.of[x][y]).sum::<f64>()).sum();
        (1.0 - each(used).map(|x| self.with[x]).sum::<f64>() + twice / 2.0).max(0.0)
    }

    /// A hand that fits, by its weight times what `chance` says of it; and how much more often it came than its weight says.
    fn draw_from(&self, used: CardSet, rng: &mut Rng, chance: impl Fn([usize; 2]) -> f64) -> Option<(usize, f64)> {
        let fits = self.hands.iter().filter(|(_, [x, y], _)| used & (1 << x | 1 << y) == 0);
        let chances: Vec<(usize, f64, f64)> = fits.map(|&(c, two, w)| (c, w, w * chance(two))).collect();
        let sum: f64 = chances.iter().map(|c| c.2).sum();
        let mut to_go = rng.next_double() * sum;
        let drawn = chances.iter().find(|c| {
            to_go -= c.2;
            to_go < 0.0
        });
        drawn.or(chances.last()).map(|&(hand, w, chance)| (hand, chance / sum / w))
    }
}

/// The dealer, for the decisions of one player below the decision (who is dealt any two cards after the others).
#[derive(Clone)]
pub(super) struct TightestFirst {
    /// The others with a range, the tightest first.
    ranges: Vec<Held>,
    /// The first draw, the same for every deal: its hands with how much more often each comes than its weight says.
    first: GuideTable,
    oftener: Vec<f64>,
    /// The average weight of the deals that fit.
    average: f64,
}

impl TightestFirst {
    /// `ranges`: of every player who is dealt from one, the weight of each combo. None: no deal of the trial fitted.
    fn new(seats: usize, ranges: impl Iterator<Item = (usize, Vec<f64>)>) -> Option<TightestFirst> {
        let mut ranges = ranges.map(|(player, weights)| Held::new(player, &weights)).collect::<Option<Vec<Held>>>()?;
        ranges.sort_by(|a, b| a.size().total_cmp(&b.size()));
        let tightest = ranges.first()?;
        let later: Vec<Left> = ranges[1..].iter().filter(|r| r.tight).map(|r| r.left(0)).collect();
        let mut chances = vec![0.0; combos().cards.len()];
        for &(hand, two, w) in &tightest.hands {
            chances[hand] = later.iter().fold(w, |c, l| c * l.after(two));
        }
        let sum: f64 = chances.iter().sum();
        let mut oftener = vec![0.0; chances.len()];
        for &(hand, _, w) in &tightest.hands {
            oftener[hand] = chances[hand] / sum / w;
        }
        let mut dealer = TightestFirst { first: GuideTable::new(&chances)?, oftener, ranges, average: 1.0 };
        // Numbers of its own: the run's generators are not touched.
        let (mut rng, mut hands) = (Rng::new([0x9E37_79B9_7F4A_7C15, 2, 3, 4]), vec![0; seats]);
        let weights: Vec<f64> = (0..WEIGHED).filter_map(|_| dealer.deal(&mut rng, &mut hands)).map(|(_, w)| w).collect();
        dealer.average = weights.iter().sum::<f64>() / weights.len() as f64;
        (!weights.is_empty()).then_some(dealer)
    }

    /// Hands for the players with a range: their cards, and what the deal counts. None: there was no hand left for one of them.
    pub(super) fn deal(&self, rng: &mut Rng, hands: &mut [usize]) -> Option<(CardSet, f64)> {
        let cards = &combos().cards;
        let first = self.first.sample(rng, Compat::Fixed);
        hands[self.ranges[0].player] = first;
        let (mut used, mut weight) = (cards[first], 1.0 / self.oftener[first]);
        for (i, range) in self.ranges.iter().enumerate().skip(1) {
            // (Most hands of a wide range fit: drawn until one does, which is the same chance for each that fits.)
            let wide = (!range.tight).then(|| (0..DRAWS).map(|_| range.draw.sample(rng, Compat::Fixed)).find(|&c| cards[c] & used == 0)).flatten();
            let (hand, oftener) = match wide {
                Some(hand) => (hand, 1.0 / range.left_over(used)),
                None => {
                    let later: Vec<Left> = self.ranges[i + 1..].iter().filter(|r| r.tight).map(|r| r.left(used)).collect();
                    range.draw_from(used, rng, |two| later.iter().map(|l| l.after(two)).product())?
                }
            };
            hands[range.player] = hand;
            used |= cards[hand];
            weight /= oftener;
        }
        Some((used, weight / self.average))
    }
}

impl McSolver {
    /// Makes the deals of `branch` weighted ones ([`TightestFirst`]) where its ranges seldom fit together, outside HRC mode. The players
    /// who act there are then walked for one at a time, as where they have ranges of their own ([`Branch::per_player`]).
    pub fn deal_tightest_first(&self, branch: &mut Branch) {
        if branch.compat.is_hrc() {
            return;
        }
        let class = &combos().class;
        for &player in &branch.actors {
            let others: Vec<usize> = (0..branch.samplers.len()).filter(|&p| p != player && branch.samplers[p].is_some()).collect();
            let mut rng = Rng::new([0x9E37_79B9_7F4A_7C15, 2, 3, 4]);
            let mut hands = vec![0; branch.samplers.len()];
            let fit = (0..TRIAL).filter(|_| Self::try_branch_hands(branch, &mut rng, &mut hands, |p| others.contains(&p), 0).is_some()).count();
            if fit < FEW as usize {
                let ranges = others.iter().map(|&p| (p, class.iter().map(|&c| branch.ranges[p][c as usize]).collect()));
                branch.tightest[player] = TightestFirst::new(hands.len(), ranges);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::{Compat, HandSetup};
    use crate::hands::NUM_CLASSES;
    use theta_cards::hands::class_name;
    use crate::mc::{Branch, Sampling};
    use crate::nash::EquityModel;
    use crate::tree::TreeRules;
    use std::collections::HashMap;

    /// The weight of each class: `hands`, and `rest` for every other one.
    fn range(hands: &[(&str, f64)], rest: f64) -> Vec<f64> {
        (0..NUM_CLASSES).map(|c| hands.iter().find(|(name, _)| *name == class_name(c)).map_or(rest, |(_, w)| *w)).collect()
    }

    fn by_combo(range: &[f64]) -> Vec<f64> {
        combos().class.iter().map(|&c| range[c as usize]).collect()
    }

    /// Against every deal there is: how often the classes of three tight ranges come, each with aces, another ace or none in a wide one.
    #[test]
    fn weighted_deals_come_as_often_as_every_possible_deal_says() {
        let ranges = [range(&[("AA", 1.0), ("KK", 0.3)], 0.0), range(&[("AKs", 0.5), ("AA", 1.0)], 0.0), range(&[("KK", 1.0), ("AKo", 0.2), ("AA", 0.1), ("QQ", 0.05)], 0.0), range(&[("AA", 1.0), ("KK", 1.0)], 0.2)];
        let weights: Vec<Vec<f64>> = ranges.iter().map(|r| by_combo(r)).collect();
        let (cards, class) = (&combos().cards, &combos().class);
        let held = |p: usize| (0..cards.len()).filter(|&c| weights[p][c] > 0.0).collect::<Vec<_>>();
        let ace_cards = crate::cards::parse_cards("AcAdAhAs").unwrap();
        let aces = |h: usize| (cards[h] & ace_cards).count_ones();
        let (mut exact, mut all): (HashMap<[u32; 4], f64>, f64) = (HashMap::new(), 0.0);
        for &a in &held(0) {
            for &b in held(1).iter().filter(|&&b| cards[b] & cards[a] == 0) {
                for &c in held(2).iter().filter(|&&c| cards[c] & (cards[a] | cards[b]) == 0) {
                    let three = weights[0][a] * weights[1][b] * weights[2][c];
                    for &d in held(3).iter().filter(|&&d| cards[d] & (cards[a] | cards[b] | cards[c]) == 0) {
                        let w = three * weights[3][d];
                        *exact.entry([class[a] as u32, class[b] as u32, class[c] as u32, aces(d)]).or_default() += w;
                        all += w;
                    }
                }
            }
        }
        let dealer = TightestFirst::new(4, weights.iter().cloned().enumerate()).unwrap();
        assert_eq!(dealer.ranges.iter().map(|r| r.tight).collect::<Vec<_>>(), [true, true, true, false]);
        let (mut rng, mut hands) = (Rng::new([5, 6, 7, 8]), vec![0; 4]);
        const DEALS: usize = 400_000;
        let (mut seen, mut sum, mut squares): (HashMap<[u32; 4], f64>, f64, f64) = (HashMap::new(), 0.0, 0.0);
        for _ in 0..DEALS {
            if let Some((_, w)) = dealer.deal(&mut rng, &mut hands) {
                sum += w;
                squares += w * w;
                *seen.entry([class[hands[0]] as u32, class[hands[1]] as u32, class[hands[2]] as u32, aces(hands[3])]).or_default() += w;
            }
        }
        assert!(exact.len() > 8, "{}", exact.len());
        println!("{DEALS} deals are worth {:.0}", sum * sum / squares);
        // As many deals of weight 1 as these are as good as.
        let good_as = sum * sum / squares;
        for (classes, w) in &exact {
            let (want, got) = (w / all, seen.get(classes).copied().unwrap_or(0.0) / sum);
            let noise = (want * (1.0 - want) / good_as).sqrt();
            assert!((got - want).abs() < 5.0 * noise, "{classes:?}: {got} for {want} (noise {noise})");
        }
        assert!(seen.keys().all(|k| exact.contains_key(k)), "a deal that cannot be");
    }

    /// Four players, all in or fold; the first three go in with almost only aces, and the last one decides.
    fn nearly_aces() -> (McSolver, usize) {
        let setup = HandSetup::new(vec![100_000, 120_000, 90_000, 110_000], 10_000, 5_000, 10_000).with_compat(Compat::Fixed);
        let mut mc = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 4, &TreeRules::PushFold, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        let mut at = 0;
        for other in ["KK", "QQ", "AKs"] {
            let children = mc.nodes[at].decision().unwrap().children.clone();
            let all_in = children.len() - 1;
            let crate::mc::NodeKind::Decision(d) = &mut mc.nodes[at].kind else { unreachable!() };
            d.lock(all_in, &range(&[("AA", 1.0), (other, 0.0005)], 2e-6)).unwrap();
            at = children[all_in];
        }
        (mc, at)
    }

    /// The last one's strategy and the EV of going in less that of folding, by hand class.
    fn solved(weighted: bool, seed: u64) -> (Vec<f64>, Vec<f64>) {
        let (mut mc, at) = nearly_aces();
        let mut branch: Branch = mc.branch(at).unwrap();
        if weighted {
            mc.deal_tightest_first(&mut branch);
            let dealer = branch.tightest.iter().flatten().next().expect("the ranges seldom fit");
            let (mut rng, mut hands) = (Rng::new([1, 2, 3, 4]), vec![0; 4]);
            let weights: Vec<f64> = (0..20_000).filter_map(|_| dealer.deal(&mut rng, &mut hands)).map(|(_, w)| w).collect();
            let worth = weights.iter().sum::<f64>().powi(2) / weights.iter().map(|w| w * w).sum::<f64>() / 20_000.0;
            println!("a deal is worth {worth:.3}");
            assert!(worth > 0.2, "{worth}");
        }
        mc.run_branch_parallel(&branch, 15_000, 1, seed).unwrap();
        let d = mc.nodes[at].decision().unwrap();
        let strategy = (0..NUM_CLASSES).map(|c| d.average(c)[1]).collect();
        let evs = (0..NUM_CLASSES).map(|c| d.action_values(c).map_or(0.0, |v| v[1] - v[0])).collect();
        (strategy, evs)
    }

    /// The walk counts a deal as much as its weight says: with every weight doubled the regrets and what they are divided by are
    /// doubled, to the bit, and the strategies are the same.
    #[test]
    fn a_deal_counts_as_much_as_its_weight() {
        let learnt = |average: f64| {
            let (mut mc, at) = nearly_aces();
            let mut branch = mc.branch(at).unwrap();
            mc.deal_tightest_first(&mut branch);
            for dealer in branch.tightest.iter_mut().flatten() {
                dealer.average = average;
            }
            mc.run_branch(&branch, 500).unwrap();
            mc.nodes[at].decision().unwrap().values()
        };
        let (once, twice) = (learnt(1e-4), learnt(0.5e-4));
        // (Behind the counter, per hand: two regrets and their weight, then two strategy sums.)
        let mut dealt = 0;
        for (a, b) in once[1..].chunks(5).zip(twice[1..].chunks(5)) {
            assert_eq!(([2.0 * a[0], 2.0 * a[1], 2.0 * a[2]], &a[3..]), ([b[0], b[1], b[2]], &b[3..]));
            dealt += usize::from(a[2] > 0.0);
        }
        assert!(dealt > 50, "{dealt}");
    }

    /// Both ways of dealing where both work: no further apart than two seeds of either.
    #[test]
    fn a_decision_has_the_same_answer_either_way() {
        // (A hand without an EV was never dealt: aces, which the others have.)
        let apart = |a: &[f64], b: &[f64]| a.iter().zip(b).filter(|(x, y)| !x.is_nan() && !y.is_nan()).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt();
        let (drawn, again, weighted, other) = (solved(false, 1), solved(false, 2), solved(true, 1), solved(true, 2));
        for (what, [d, a, w, o]) in [("strategy", [&drawn.0, &again.0, &weighted.0, &other.0]), ("EV", [&drawn.1, &again.1, &weighted.1, &other.1])] {
            let (noise, weighted_noise) = (apart(d, a), apart(w, o));
            let between = (apart(d, w) + apart(a, o) + apart(d, o) + apart(a, w)) / 4.0;
            println!("{what}: drawn {noise:.4}, weighted {weighted_noise:.4}, between {between:.4}");
            assert!(between < 1.25 * noise.max(weighted_noise), "{what}: {between} apart, two seeds {noise} and {weighted_noise}");
        }
    }
}
