//! Solves the rest of a hand between two players, every line of it with its own strategy.
//!
//! The lines are laid out once as a tree, read off the rules. What ends at one decision is added up first and settled
//! together. Discounted CFR (1.5, 0.5, 2), the players learning in turn.

use super::super::bucket_rows::{add_to, best, mul_each, normalise, played, regrets, times};
use super::super::error::SolveError;
use super::super::hand_buckets::{BadugiHandBuckets, NEVER};
use super::super::side_by_side::each;
use super::rest::Place;
use super::spec::{acts, after, Detail, Pots, TableSpec};
use super::strategy::TableStrategy;
use super::view::View;
use crate::rules::{Hand, Street};
use crate::solve::stop::{go_on, so_far};
use std::sync::{Arc, Mutex, MutexGuard};
use theta_runtime::error::Error;
use theta_runtime::gains::Rule;

/// Every bucket is held at least this much of the time. An average strategy counts only what a player brings, so without it
/// a bucket nobody holds would play every choice alike, and be worth what that earns. Far below what moves anything else.
const TRACE: f32 = 1e-9;

/// Passes between two looks at how far the answer still is.
const LOOK: u32 = 10;

/// How a way ends for each player, in chips against every hand of the other it can meet: `sure` whatever they hold,
/// and `even` more for the better hand and less for the worse.
#[derive(Clone, Copy)]
pub(super) struct End {
    pub sure: [f32; 2],
    pub even: f32,
}

pub(super) enum Way {
    On(usize),
    Over(End),
    /// To what is not laid out: a [`Leaf`].
    Leaf(usize),
}

/// A spot where the tree stops though the hand goes on, and the players' chips in it.
struct Leaf {
    hand: Hand,
    pot: f32,
    paid: [f32; 2],
}

pub(super) struct Node {
    pub view: View,
    pub actor: usize,
    /// A way for each bet, or for each number of cards.
    pub ways: Vec<Way>,
    /// Bets, or standing pat and drawing.
    pub choices: usize,
    learned: Mutex<Learned>,
}

impl Node {
    pub fn known(&self) -> MutexGuard<'_, Learned> {
        self.learned.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One row of buckets a choice.
pub(super) struct Learned {
    pub regrets: Vec<f32>,
    pub sums: Vec<f32>,
}

/// How much of what was known is left in pass `pass` (from 1): where a choice did well, where it did badly, and in the
/// average.
pub(super) fn fade(pass: u32) -> [f32; 3] {
    let t = pass as f32;
    [
        t.powf(1.5) / (t.powf(1.5) + 1.0),
        0.5,
        (t / (t + 1.0)).powi(2),
    ]
}

/// What a walk is for.
#[derive(Clone, Copy)]
enum Walk {
    /// The player learns; what was known fades by these factors: where a choice did well, where it did badly, and in
    /// the average.
    Learn([f32; 3]),
    /// What the average strategies win.
    Average,
    /// What the player wins at best from the other's average strategy.
    Best,
}

pub(super) struct Duel {
    pub buckets: Arc<BadugiHandBuckets>,
    spec: TableSpec,
    pub nodes: Vec<Node>,
    /// The players' seats and their ranges, the first to act first: so spots whose players sit elsewhere have one tree.
    seats: [usize; 2],
    pub ranges: [Vec<f32>; 2],
    /// Ways the other's whole range takes no more than this are not walked. What is known of them does not fade then.
    pub skips: f32,
    /// The last round laid out, with its draw.
    until: Street,
    leaves: Vec<Leaf>,
    /// What each leaf is worth to every bucket of the two, in its pots, against the part of the other's range it can meet.
    beyond: Vec<[Vec<f32>; 2]>,
}

/// A strategy for the rest of the hand at `at`: what the players could still win by playing otherwise is by the rule no more than the target,
/// a share of the pot; and what it is then. At most `most` passes.
pub(in crate::solve) fn solve(
    spec: &TableSpec,
    at: &Place,
    target: (f64, Rule),
    most: u32,
) -> Result<(TableStrategy, f64), SolveError> {
    let (duel, passes, off) = solved(spec, at, target, most)?;
    Ok((duel.strategy(u64::from(passes)), off))
}

/// What the rest at `at` is worth, solved as by [`solve`] until the mean gain is within `target`, to every bucket of the two players, the first to act first: net
/// chips of the whole hand, times the chance to share no card with the other's range.
pub(in crate::solve) fn worth(
    spec: &TableSpec,
    at: &Place,
    target: f64,
    most: u32,
) -> Result<([Vec<f32>; 2], f64), SolveError> {
    let (duel, _, off) = solved(spec, at, (target, Rule::Average), most)?;
    Ok((duel.worth(false), off))
}

/// What many spots of one game are worth after `passes` passes, on the graphics card where this program has one built in.
pub(in crate::solve) fn worth_of_many(
    spec: &TableSpec,
    spots: &[&Place],
    passes: u32,
) -> Result<Vec<[Vec<f32>; 2]>, Error> {
    /// What a card of 24 GB has room for.
    #[cfg(feature = "gpu-cubecl")]
    const AT_ONCE: usize = 128;
    #[cfg(feature = "gpu-cubecl")]
    let all = spots
        .chunks(AT_ONCE)
        .map(|some| super::card::worth_all(spec, some, passes));
    #[cfg(not(feature = "gpu-cubecl"))]
    let all = spots
        .iter()
        .map(|at| Ok(vec![worth(spec, at, 0.0, passes)?]));
    let all: Vec<_> = all.collect::<Result<Vec<_>, Error>>()?;
    Ok(all.into_iter().flatten().map(|x| x.0).collect())
}

/// The solved rest, after how many passes, and what the players could still win of the pot, by the rule.
fn solved(
    spec: &TableSpec,
    at: &Place,
    (target, rule): (f64, Rule),
    most: u32,
) -> Result<(Duel, u32, f64), SolveError> {
    let duel = Duel::new(spec, at)?;
    let pot = f64::from(at.hand.pot());
    for pass in 1..=most {
        go_on()?;
        duel.pass(pass);
        if pass % LOOK == 0 || pass == most {
            let off = rule.of(&duel.gains()) / pot;
            so_far(at.hand.street(), off);
            if off <= target || pass == most {
                return Ok((duel, pass, off));
            }
        }
    }
    Err(SolveError::NoDecision)
}

impl Duel {
    pub fn new(spec: &TableSpec, at: &Place) -> Result<Duel, SolveError> {
        Self::laid_until(spec, at, Street::Draw3)
    }

    /// Only the rounds to `until`. What comes after is a leaf, and someone else has to say what it is worth ([`Self::know`]).
    pub fn laid_until(spec: &TableSpec, at: &Place, until: Street) -> Result<Duel, SolveError> {
        let found = at.live().len();
        if found != 2 {
            return Err(SolveError::PlayersLeft { found, want: 2 });
        }
        let seats = at.hand.facing().ok_or(SolveError::NoDecision)?;
        // With two players, who bet last and the exact pot tell the whole betting of a round.
        let two_way = Detail {
            pots: Pots::Exact,
            bettor: true,
            earlier_draws: 1,
        };
        let mut duel = Duel {
            buckets: at.buckets.clone(),
            spec: TableSpec {
                two_way,
                ..spec.clone()
            },
            nodes: Vec::new(),
            seats,
            skips: NEVER,
            until,
            leaves: Vec::new(),
            beyond: Vec::new(),
            ranges: seats.map(|s| at.ranges[s].iter().map(|x| x.max(TRACE)).collect()),
        };
        match duel.lay(&at.hand) {
            Way::On(_) => Ok(duel),
            Way::Over(_) | Way::Leaf(_) => Err(SolveError::NoDecision),
        }
    }

    /// Whether every line of `other` goes as here, whatever it pays: who acts, what there is to choose, and where it leads.
    #[cfg(feature = "gpu-cubecl")]
    pub fn goes_like(&self, other: &Duel) -> bool {
        let ways = |x: &Node| -> Vec<Option<usize>> {
            let to = |way: &Way| match way {
                Way::On(node) => Some(*node),
                Way::Over(_) | Way::Leaf(_) => None,
            };
            x.ways.iter().map(to).collect()
        };
        let alike = |(a, b): (&Node, &Node)| {
            let of = |x: &Node| (x.actor, x.choices, x.view.draw, x.view.left);
            of(a) == of(b) && ways(a) == ways(b)
        };
        self.nodes.len() == other.nodes.len() && self.nodes.iter().zip(&other.nodes).all(alike)
    }

    /// Both players learn once.
    pub fn pass(&self, pass: u32) {
        (0..2).for_each(|p| self.learn(p, pass));
    }

    /// Player `p` learns, which is half a pass.
    pub fn learn(&self, p: usize, pass: u32) {
        self.walk(0, p, &self.ranges[1 - p], Walk::Learn(fade(pass)));
    }

    /// What the average strategy is worth to every bucket of each player, or what each wins at `best` from the other's.
    pub fn worth(&self, best: bool) -> [Vec<f32>; 2] {
        let walk = if best { Walk::Best } else { Walk::Average };
        [0, 1].map(|p| self.walk(0, p, &self.ranges[1 - p], walk))
    }

    /// Lays out everything from `h` on.
    fn lay(&mut self, h: &Hand) -> Way {
        let Some(view) = View::of(h, &self.spec) else {
            return Way::Over(self.end(h));
        };
        if h.street().index() > self.until.index() {
            self.leaves.push(Leaf {
                hand: h.clone(),
                pot: h.pot() as f32,
                paid: self.seats.map(|s| h.contrib(s) as f32),
            });
            return Way::Leaf(self.leaves.len() - 1);
        }
        let acts = acts(h, view.draw, &self.spec);
        let choices = if view.draw { 2 } else { acts.len() };
        let empty = || vec![0.0; choices * self.buckets.len()];
        let node = self.nodes.len();
        let learned = Learned {
            regrets: empty(),
            sums: empty(),
        };
        self.nodes.push(Node {
            view,
            actor: usize::from(h.actor() == Some(self.seats[1])),
            ways: Vec::new(),
            choices,
            learned: Mutex::new(learned),
        });
        let ways = acts.into_iter().map(|a| self.lay(&after(h, a))).collect();
        self.nodes[node].ways = ways;
        Way::On(node)
    }

    fn end(&self, h: &Hand) -> End {
        let mut end = End {
            sure: self.seats.map(|s| -(h.contrib(s) as f32)),
            even: 0.0,
        };
        for (chips, who) in h.side_pots() {
            let half = chips as f32 / 2.0;
            let both = self.seats.iter().all(|s| who.contains(s));
            for (sure, s) in end.sure.iter_mut().zip(&self.seats) {
                if who.contains(s) {
                    *sure += if both { half } else { chips as f32 };
                }
            }
            if both {
                end.even += half;
            }
        }
        end
    }

    /// How often every bucket takes each choice at `node`.
    fn policy(&self, node: &Node, walk: Walk) -> Vec<f32> {
        let learned = node.known();
        let mut out: Vec<f32> = match walk {
            Walk::Learn(_) => learned.regrets.iter().map(|x| x.max(0.0)).collect(),
            _ => learned.sums.clone(),
        };
        let throws = node.view.throws(&self.buckets);
        normalise(&mut out, node.choices, self.buckets.len(), throws);
        out
    }

    /// Value of every bucket of `p` from `at` on, in net chips of the whole hand, against `range` of the other.
    fn walk(&self, at: usize, p: usize, range: &[f32], walk: Walk) -> Vec<f32> {
        let node = &self.nodes[at];
        let policy = self.policy(node, walk);
        if node.actor == p {
            self.own(node, p, range, &policy, walk)
        } else {
            self.other(node, p, range, policy, walk)
        }
    }

    /// The same down one way.
    fn down(&self, way: &Way, p: usize, range: &[f32], walk: Walk) -> Vec<f32> {
        match way {
            Way::On(node) => self.walk(*node, p, range, walk),
            Way::Leaf(leaf) => {
                let (chips, worth) = (&self.leaves[*leaf], &self.beyond[*leaf][p]);
                let met = self.buckets.clear(range);
                let net = worth.iter().map(|v| v * chips.pot - chips.paid[p]);
                net.zip(met).map(|(v, m)| v * m).collect()
            }
            Way::Over(end) => {
                let even = (end.even != 0.0).then(|| times(range, end.even));
                self.buckets
                    .settle(Some(&times(range, end.sure[p])), even.as_deref())
            }
        }
    }

    /// Where the other player acts.
    fn other(
        &self,
        node: &Node,
        p: usize,
        range: &[f32],
        mut took: Vec<f32>,
        walk: Walk,
    ) -> Vec<f32> {
        let (buckets, k) = (&*self.buckets, range.len());
        mul_each(&mut took, range);
        let mut value = vec![0f32; k];
        if node.view.draw {
            let left = node.view.left as usize;
            let drawn = each(true, (0u8..).zip(&node.ways), |(c, way)| {
                let held = buckets.sent(&took, left, c);
                if held.iter().sum::<f32>() <= self.skips {
                    return Vec::new();
                }
                let now = buckets.replaced(&held, left, c);
                let mut v = self.down(way, p, &now, walk);
                if c > 0 {
                    buckets.still_held(&mut v, &buckets.clear(&held), &buckets.clear(&now));
                }
                v
            });
            drawn.iter().for_each(|v| add_to(&mut value, v));
        } else {
            // What ends here is added up and settled together.
            let (mut sure, mut even) = (vec![0f32; k], None);
            let pay = |to: &mut Vec<f32>, part: &[f32], chips: f32| {
                to.iter_mut().zip(part).for_each(|(t, x)| *t += chips * x);
            };
            for (way, part) in node.ways.iter().zip(took.chunks(k)) {
                if part.iter().sum::<f32>() <= self.skips {
                    continue;
                }
                match way {
                    Way::On(next) => {
                        let v = self.walk(*next, p, part, walk);
                        add_to(&mut value, &v);
                    }
                    Way::Leaf(_) => unreachable!("a draw comes before what is not laid out"),
                    Way::Over(end) => {
                        pay(&mut sure, part, end.sure[p]);
                        if end.even != 0.0 {
                            pay(even.get_or_insert_with(|| vec![0.0; k]), part, end.even);
                        }
                    }
                }
            }
            if node.ways.iter().any(|w| matches!(w, Way::Over(_))) {
                let v = buckets.settle(Some(&sure), even.as_deref());
                add_to(&mut value, &v);
            }
        }
        if let Walk::Learn([.., average]) = walk {
            let mut learned = node.known();
            let sums = learned.sums.iter_mut().zip(&took);
            sums.for_each(|(s, x)| *s = *s * average + x);
        }
        value
    }

    /// The player's own decision.
    fn own(&self, node: &Node, p: usize, range: &[f32], policy: &[f32], walk: Walk) -> Vec<f32> {
        let (buckets, k) = (&*self.buckets, range.len());
        let worth = each(node.view.draw, node.ways.iter(), |way| {
            self.down(way, p, range, walk)
        });
        let mut v = if node.view.draw {
            let clear = buckets.clear(range);
            buckets.draw_choices(node.view.left as usize, &clear, worth.into_iter())
        } else {
            worth.concat()
        };
        let throws = node.view.throws(buckets);
        let value = match walk {
            Walk::Best => best(&v, k, throws),
            _ => played(policy, &v, k),
        };
        if let Walk::Learn([gains, losses, _]) = walk {
            regrets(&mut v, &value, throws);
            let mut learned = node.known();
            for (r, v) in learned.regrets.iter_mut().zip(&v) {
                *r = *r * if *r > 0.0 { gains } else { losses } + v;
            }
        }
        value
    }

    /// The spot at every leaf, with the ranges the two bring there on average, each 1 in all. Nobody else has a range. And how
    /// often the two come there, card clashes left aside.
    pub fn arrivals(&self) -> Vec<(f32, Place)> {
        let mut brought = self.bring(0, self.ranges.clone());
        brought.sort_unstable_by_key(|x| x.0);
        let spot = |(leaf, (_, mut two)): (&Leaf, (usize, [Vec<f32>; 2]))| {
            let mut ranges = vec![vec![0.0; self.buckets.len()]; leaf.hand.n()];
            let mut often = 1.0;
            for (&seat, range) in self.seats.iter().zip(&mut two) {
                // Nobody comes by a way never taken, and yet it has to be worth something.
                range.iter_mut().for_each(|x| *x = x.max(1e-30));
                let all: f32 = range.iter().sum();
                ranges[seat] = times(range, 1.0 / all);
                often *= all;
            }
            let spot = Place {
                hand: leaf.hand.clone(),
                ranges,
                buckets: self.buckets.clone(),
            };
            (often, spot)
        };
        self.leaves.iter().zip(brought).map(spot).collect()
    }

    /// What the two bring to every leaf from `at` on.
    fn bring(&self, at: usize, ranges: [Vec<f32>; 2]) -> Vec<(usize, [Vec<f32>; 2])> {
        let (node, buckets, k) = (&self.nodes[at], &*self.buckets, self.buckets.len());
        let mut took = self.policy(node, Walk::Average);
        mul_each(&mut took, &ranges[node.actor]);
        let brought = each(node.view.draw, (0..).zip(&node.ways), |(c, way)| {
            let mut next = ranges.clone();
            next[node.actor] = if node.view.draw {
                let (left, c) = (node.view.left as usize, c as u8);
                buckets.replaced(&buckets.sent(&took, left, c), left, c)
            } else {
                took[c * k..(c + 1) * k].to_vec()
            };
            match way {
                Way::On(to) => self.bring(*to, next),
                Way::Leaf(leaf) => vec![(*leaf, next)],
                Way::Over(_) => Vec::new(),
            }
        });
        brought.concat()
    }

    /// From now on the leaves are worth this, in the order of [`Self::arrivals`].
    pub fn know(&mut self, beyond: Vec<[Vec<f32>; 2]>) {
        self.beyond = beyond;
    }

    /// What each player could still win by leaving the average strategy, in chips.
    pub fn gains(&self) -> [f64; 2] {
        self.gains_by(&self.worth(false), &self.worth(true))
    }

    /// The same from what the strategy is worth to both players, and what each wins at best.
    pub fn gains_by(&self, played: &[Vec<f32>; 2], best: &[Vec<f32>; 2]) -> [f64; 2] {
        [0, 1].map(|player| {
            let sum = |v: &[f32]| {
                let all = v.iter().zip(&self.ranges[player]);
                all.map(|(v, w)| f64::from(v * w)).sum::<f64>()
            };
            (sum(&best[player]) - sum(&played[player]))
                / sum(&self.buckets.clear(&self.ranges[1 - player]))
        })
    }

    /// What the average strategy of every decision is made of.
    pub fn averages(&self) -> Vec<Vec<f32>> {
        let nodes = self.nodes.iter();
        nodes.map(|n| n.known().sums.clone()).collect()
    }

    /// The average strategy is this one again ([`Self::averages`]).
    pub fn play(&self, averages: &[Vec<f32>]) {
        for (node, sums) in self.nodes.iter().zip(averages) {
            node.known().sums.copy_from_slice(sums);
        }
    }

    pub fn strategy(&self, passes: u64) -> TableStrategy {
        let sums: Vec<(View, Vec<f64>)> = self
            .nodes
            .iter()
            .map(|n| {
                let learned = n.known();
                (n.view, learned.sums.iter().map(|&x| f64::from(x)).collect())
            })
            .collect();
        let sums = sums.iter().map(|(view, sums)| (*view, &sums[..]));
        TableStrategy::of_sums(&self.spec, &self.buckets.labels, passes, sums)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::BetAction;
    use crate::solve::hand_buckets::buckets;
    use crate::solve::table::spec::bets;
    use crate::solve::tree::Act;

    /// A spot after draw 2 with nobody having bet, where each player lacks every third bucket, not the same ones.
    fn with_gaps() -> (TableSpec, Place) {
        let spec = TableSpec::whole_hand(2, 400, 1);
        let buckets = buckets(spec.max_draw);
        let mut hand = Hand::start(spec.setup.clone()).unwrap();
        while hand.street() != Street::Draw2 {
            let bets = bets(&hand, &spec);
            let quiet = |b: &BetAction| matches!(b, BetAction::Check | BetAction::Call);
            let quiet = bets.into_iter().find(quiet);
            hand = after(&hand, quiet.map_or(Act::Draw(1), Act::Bet));
        }
        let range = |lacks: usize| -> Vec<f32> {
            let held = buckets.share.iter().enumerate();
            let held: Vec<f32> = held
                .map(|(i, &x)| if i % 3 == lacks { 0.0 } else { x })
                .collect();
            let all: f32 = held.iter().sum();
            held.iter().map(|x| x / all).collect()
        };
        let ranges = vec![range(0), range(1)];
        (
            spec,
            Place {
                hand,
                ranges,
                buckets,
            },
        )
    }

    /// A bucket the player does not hold is worth what it would win by playing well, as it may be held next time.
    #[test]
    fn buckets_nobody_holds_are_played_well_too() {
        let (spec, at) = with_gaps();
        let duel = Duel::new(&spec, &at).unwrap();
        (1..=100).for_each(|pass| duel.pass(pass));
        let (played, best) = (duel.worth(false), duel.worth(true));
        let pot = at.hand.pot() as f32;
        for p in 0..2 {
            let met = at.buckets.clear(&at.ranges[1 - p]);
            for i in 0..met.len() {
                let gap = (best[p][i] - played[p][i]) / met[i] / pot;
                assert!(
                    gap < 0.05,
                    "player {p}, bucket {i}: gives up {gap} of the pot"
                );
            }
        }
    }
}
