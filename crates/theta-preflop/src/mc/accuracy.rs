//! How good the strategies of a sampled hand are: what each player could still win by playing otherwise while the others stay as they are
//! ([`McSolver::gains`]), the number the enumerated engine and the solves after the flop have as `exploitability`.
//!
//! No table of a Monte Carlo solve has that number. Its regrets come from the deals its strategies were made on: a strategy that fits those deals too well
//! looks good on them. So new deals are dealt, which the solve never saw. For one player at a time the others get hands and a board, and the tree is
//! walked with *every* hand he can hold beside them: the others take one action each by their strategies, he tries all of his. What each action of each of
//! his hands brings adds up in a table.
//!
//! **Chosen on some deals, judged on others.** The best reply to a table of sampled numbers is also a reply to its noise: what it wins there is too much
//! on average. So the deals come in [`FOLDS`] parts; the reply chosen on all parts but one is judged on that one, each part in its turn. Any reply, well or
//! badly chosen, wins at most what the best one wins, so the mean is *at least* what can be won, but for the noise of the judging, which the parts
//! show by how far they lie apart ([`Gain::error`]). The same deals give a bound from the other side: the best reply judged on the deals it was chosen on
//! ([`Gain::at_most`]). The truth is between the two.
//!
//! **What the solve learnt helps to choose.** Its regrets say which action is better from far more deals than are dealt here. They have a say in the choice,
//! by how many deals each side has, and none in the judging.
//!
//! What it does not see: play after the flop of a hand with betting there. Only the decisions of the street the hand begins on are played otherwise; later
//! ones are as the solve has them. Nor whether the values at the ends (check-down, flop values, a leaf net, ICM) are right.

use super::settled::{gain_limit_bb, AllSeats, Look};
use super::*;
use serde::{Deserialize, Serialize};
use theta_runtime::error::Error;

/// Parts of the deals. Each is judged by a reply chosen on the others.
pub const FOLDS: usize = 8;
/// Hands of his that are walked at once where he plays on after the first street: every one is looked up on each board.
const HANDS_PLAYING_ON: usize = 64;
/// Deals between two looks at the stop flag.
const LOOK_EVERY: u64 = 256;
/// The bucket of a hand plays as the strategy has it: nodelocks leave it no choice.
const AS_PLAYED: u8 = u8::MAX;

/// What one player could still win by playing otherwise on the hand's first street, in the unit of the hand's EVs. What he could win by playing otherwise on a
/// later one is not in it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gain {
    /// What a reply won that was chosen on other deals than it was judged on. Noise can put it below 0.
    pub at_least: f64,
    /// Its standard error.
    pub error: f64,
    /// What the best reply to all the deals wins on those same deals: more than the truth on average. A single value has the noise of its deals, about
    /// [`Self::error`], and can be below it.
    pub at_most: f64,
}

/// What was measured of the strategies as they are: kept with the hand, and in its file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accuracy {
    /// The deals the strategies were learnt from, and the new ones they were measured with: for each player, and fewer for one who was known sooner.
    pub learnt_from: u64,
    pub deals_each: u64,
    /// Whether the hand is played on after its first street: then the gains are not all that could be won. And the deals are far too few: with [`MOST`] of them
    /// [`Gain::at_least`] was up to 3 times too small for the worst seat and [`Gain::at_most`] up to 8 times too large
    /// (results/answer_quality_2027-01-01, `how_many_deals.tsv`).
    pub plays_on: bool,
    /// Whether a decision of the first street is held to a frequency (not hand by hand): what its player could win while he keeps to it nobody measures, and
    /// his gain here leaves it out.
    pub holds_a_frequency: bool,
    /// By player.
    pub gains: Vec<Gain>,
    /// The deals at which the hands had last doubled: how far the decisions moved is what they moved until then. None: not yet, and nobody knows.
    pub doubled_at: Option<u64>,
    pub decisions: Vec<Learnt>,
}

/// One new deal for each player measures this many the solve learnt from: at most about 5 % of its time.
const SOLVED_PER_DEAL: u64 = 1000;
/// The same with betting after the flop: a new deal shows fewer hands there, and a deal of the solve takes longer.
const SOLVED_PER_DEAL_PLAYING_ON: u64 = 60;
/// The same at most, where more new deals may tell whether the hand has settled ([`AllSeats::undecided`]).
const SOLVED_PER_DEAL_TO_DECIDE: u64 = 33;
/// A seat whose two bounds lie nearer than this share of the limit, divided by the seats, is known well enough: it is not measured again.
const KNOWN_WELL_ENOUGH: f64 = 0.1;
/// A hundred in each part: a moment, whatever the table. (5,000 find half of what can be won; after a shorter solve the bounds often prove nothing, and the
/// answer says so.)
const FEWEST: u64 = 800;
/// As many as are worth their time: they find three quarters of it (results/answer_quality_2027-01-01).
const MOST: u64 = 20_000;

/// How much time a measure may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Care {
    /// A few % of the solve's time.
    Quick,
    /// More new deals where they may tell whether the hand has settled.
    UntilDecided,
}

/// What one part of the deals gave: the values summed by place, and the weight they came with.
type Part = (Vec<f64>, f64);

/// What `work` gives for each part of the deals, in their order, on so many threads.
fn of_each_fold<T: Send>(threads: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let of_a_thread = || {
        let folds = std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&fold| fold < FOLDS));
        folds.map(|fold| (fold, work(fold))).collect::<Vec<_>>()
    };
    let mut done: Vec<(usize, T)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads.clamp(1, FOLDS)).map(|_| scope.spawn(of_a_thread)).collect();
        handles.into_iter().flat_map(|handle| handle.join().expect("worker panicked")).collect()
    });
    done.sort_by_key(|(fold, _)| *fold);
    done.into_iter().map(|(_, given)| given).collect()
}

/// The decisions of one player on the hand's first street, and where each keeps its numbers.
struct Own {
    decisions: Vec<OwnDecision>,
    /// By node: the decision's place in the list.
    of_node: Vec<u32>,
    /// Numbers in a table.
    len: usize,
}

struct OwnDecision {
    node: usize,
    /// First number of its table: `at + bucket * actions + action`.
    at: usize,
    actions: usize,
    buckets: usize,
    /// His next decisions after each action.
    next: Vec<Vec<usize>>,
}

/// One of his hands: its bucket on the first street, and its strength on the board of the deal.
struct Hand {
    combo: usize,
    bucket: u32,
    strength: i16,
}

/// The strength of seven cards, doubled, so that there is a number between any two.
fn doubled(cards: u64) -> i16 {
    2 * evaluate(cards)
}

/// What a walk of one deal reads and writes.
struct Walk<'a> {
    player: usize,
    own: &'a Own,
    /// By node: the strategies of the first street, `bucket * actions + action`.
    plays: &'a [Vec<f64>],
    rng: Rng,
    deal: Deal,
    hands: Vec<Hand>,
    /// The buckets of his hands on the later streets, looked up when a decision of his first asks.
    later: [Option<Vec<usize>>; 4],
    sums: Vec<f64>,
    values: Vec<f64>,
}

impl McSolver {
    /// Measures the strategies as they are ([`Self::accuracy`]); none where nothing is learnt yet or a number is none. An error when it was stopped.
    pub fn measure(&mut self, threads: usize, care: Care) -> Result<(), Error> {
        let learnt = self.learnt_from();
        self.accuracy = None;
        if learnt > 0 {
            let solved_per_deal = if self.plays_on() { SOLVED_PER_DEAL_PLAYING_ON } else { SOLVED_PER_DEAL };
            let deals_each = (learnt / solved_per_deal).clamp(FEWEST, MOST);
            let seed = Self::seed_after(self.seed, self.updates_for_a_file(), SeedOf::Measure);
            let gains = self.gains(deals_each, threads, seed)?;
            let mut accuracy = Accuracy { learnt_from: learnt, deals_each, plays_on: self.plays_on(), holds_a_frequency: self.holds_a_frequency(), gains, doubled_at: self.doubled_at(), decisions: self.learnt() };
            if care == Care::UntilDecided {
                self.measure_until_decided(&mut accuracy, threads, seed)?;
            }
            let whole = accuracy.gains.iter().all(|gain| [gain.at_least, gain.error, gain.at_most].iter().all(|number| number.is_finite()));
            self.accuracy = whole.then_some(accuracy);
        }
        Ok(())
    }

    /// More and more new deals while the limit of the gain lies between the two bounds. Most of a large table's measuring is here, so a hand whose play still
    /// moves is spared it, and one with too few hands to settle: neither has settled whatever its gain.
    fn measure_until_decided(&self, accuracy: &mut Accuracy, threads: usize, seed: u64) -> Result<(), Error> {
        let big_blind = self.big_blind_value()?;
        let look = Look::of(accuracy, big_blind);
        if !look.stands_still() || !look.enough_deals() {
            return Ok(());
        }
        let limit_bb = gain_limit_bb(accuracy.plays_on);
        let near_enough = KNOWN_WELL_ENOUGH * limit_bb * big_blind / accuracy.gains.len() as f64;
        let most = accuracy.learnt_from / SOLVED_PER_DEAL_TO_DECIDE;
        loop {
            let all_seats = AllSeats::of(&accuracy.gains, big_blind);
            if accuracy.deals_each >= most || !all_seats.undecided(limit_bb) {
                return Ok(());
            }
            accuracy.deals_each = (accuracy.deals_each * all_seats.times_the_deals(limit_bb)).min(most);
            let open = |gain: &Gain| gain.at_most - gain.at_least > near_enough;
            let seats: Vec<usize> = (0..accuracy.gains.len()).filter(|&seat| open(&accuracy.gains[seat])).collect();
            for (&seat, gain) in seats.iter().zip(self.gains_of(&seats, accuracy.deals_each, threads, seed)?) {
                accuracy.gains[seat] = gain;
            }
        }
    }

    /// What each player could still win by playing otherwise on the hand's first street, from `deals` new deals for each.
    /// The result depends on `seed` and `deals`, not on `threads`. An error when it was stopped.
    pub fn gains(&self, deals: u64, threads: usize, seed: u64) -> Result<Vec<Gain>, Error> {
        let everybody: Vec<usize> = (0..self.setup.players()).collect();
        self.gains_of(&everybody, deals, threads, seed)
    }

    /// [`Self::gains`] of some of the players.
    fn gains_of(&self, players: &[usize], deals: u64, threads: usize, seed: u64) -> Result<Vec<Gain>, Error> {
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        let plays: Vec<Vec<f64>> = self
            .nodes
            .iter()
            .map(|node| match node.decision() {
                Some(decision) if decision.street == street => (0..decision.buckets())
                    .flat_map(|bucket| decision.average(bucket))
                    .collect(),
                _ => Vec::new(),
            })
            .collect();
        players
            .iter()
            .map(|&player| self.gain_of(player, street, &plays, deals, threads, seed))
            .collect()
    }

    fn gain_of(
        &self,
        player: usize,
        street: usize,
        plays: &[Vec<f64>],
        deals: u64,
        threads: usize,
        seed: u64,
    ) -> Result<Gain, Error> {
        let own = self.own_decisions(player, street);
        if own.decisions.is_empty() {
            return Ok(Gain {
                at_least: 0.0,
                error: 0.0,
                at_most: 0.0,
            });
        }
        let each = deals.div_ceil(FOLDS as u64).max(1);
        let stop = crate::interrupt::flag();
        let parts = of_each_fold(threads, |fold| {
            let rng = Rng::for_worker(seed, (player * FOLDS + fold) as u64);
            self.deal_out(player, &own, plays, each, rng, stop.as_deref())
        });
        let parts: Vec<Part> = parts
            .into_iter()
            .collect::<Option<_>>()
            .ok_or_else(|| {
                theta_runtime::fault::said::stopped().error(crate::interrupt::STOPPED)
            })?;
        let mut all = vec![0.0; own.len];
        for (sums, _) in &parts {
            all.iter_mut()
                .zip(sums)
                .for_each(|(total, sum)| *total += sum);
        }
        let weight: f64 = parts.iter().map(|part| part.1).sum();
        let learnt = self.by_the_regrets(&own, weight / (each * FOLDS as u64) as f64);

        let won = |reply: &[Vec<u8>], sums: &[f64], weight: f64| {
            (self.value(&own, plays, sums, Some(reply)) - self.value(&own, plays, sums, None))
                / weight
        };
        let judged = of_each_fold(threads, |fold| {
            let (sums, weight) = &parts[fold];
            let others: Vec<f64> = (0..own.len).map(|i| all[i] - sums[i] + learnt[i]).collect();
            won(&self.best_reply(&own, plays, &others), sums, *weight)
        });
        let mean = judged.iter().sum::<f64>() / FOLDS as f64;
        let variance =
            judged.iter().map(|gain| (gain - mean).powi(2)).sum::<f64>() / (FOLDS - 1) as f64;
        Ok(Gain {
            at_least: mean,
            error: (variance / FOLDS as f64).sqrt(),
            at_most: won(&self.best_reply(&own, plays, &all), &all, weight),
        })
    }

    fn holds_a_frequency(&self) -> bool {
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        let mut decisions = self.nodes.iter().filter_map(Node::decision);
        decisions.any(|decision| decision.street == street && decision.own.store.target.is_some())
    }

    /// Whether there is betting on a street after the first.
    fn plays_on(&self) -> bool {
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        self.nodes
            .iter()
            .filter_map(Node::decision)
            .any(|decision| decision.street > street)
    }

    fn own_decisions(&self, player: usize, street: usize) -> Own {
        let mut own = Own {
            decisions: Vec::new(),
            of_node: vec![u32::MAX; self.nodes.len()],
            len: 0,
        };
        for (node, this_node) in self.nodes.iter().enumerate() {
            if let Some(decision) = this_node
                .decision()
                .filter(|decision| decision.actor == player && decision.street == street)
            {
                own.of_node[node] = own.decisions.len() as u32;
                own.decisions.push(OwnDecision {
                    node,
                    at: own.len,
                    actions: decision.children.len(),
                    buckets: decision.buckets(),
                    next: Vec::new(),
                });
                own.len += decision.children.len() * decision.buckets();
            }
        }
        for index in 0..own.decisions.len() {
            let decision = self.nodes[own.decisions[index].node]
                .decision()
                .expect("chosen above");
            own.decisions[index].next = decision
                .children
                .iter()
                .map(|&child| self.next_own(&own, child))
                .collect();
        }
        own
    }

    /// His first decisions at and below `node`.
    fn next_own(&self, own: &Own, node: usize) -> Vec<usize> {
        let (mut found, mut stack) = (Vec::new(), vec![node]);
        while let Some(below) = stack.pop() {
            match (own.of_node[below], self.nodes[below].decision()) {
                (u32::MAX, Some(decision)) => stack.extend(&decision.children),
                (u32::MAX, None) => {}
                (place, _) => found.push(place as usize),
            }
        }
        found
    }

    /// The advantages the solve's regrets give each action, as if they had been added up over the solve's deals in a table like those here.
    /// `hands`: how many hands of his a deal has here.
    fn by_the_regrets(&self, own: &Own, hands: f64) -> Vec<f64> {
        let mut out = vec![0.0; own.len];
        for own_decision in &own.decisions {
            let store = &self.nodes[own_decision.node]
                .decision()
                .expect("one of his")
                .own.store;
            let visits = store.data[0].get();
            if visits <= 0.0 || !store.kind.weight() || store.kind == StoreKind::Target {
                continue;
            }
            for bucket in 0..own_decision.buckets {
                // (A regret is weighted by the visits so far, half of them on average. A visit has one hand, of any of the buckets; a deal here has `hands`.)
                let share = self.share_of_deals(own_decision.node, bucket);
                let base = store.regrets(bucket);
                for a in 0..own_decision.actions {
                    out[own_decision.at + bucket * own_decision.actions + a] =
                        2.0 * store.data[base + a].get() / visits * hands * share;
                }
            }
        }
        out
    }

    /// Goes through his decisions from the last to the first; `choose` gives a bucket's value there from what each action brings.
    /// Returns the sum over the first ones.
    fn fold_up(
        &self,
        own: &Own,
        sums: &[f64],
        mut choose: impl FnMut(usize, usize, &[f64]) -> f64,
    ) -> f64 {
        let mut worth: Vec<Vec<f64>> = own
            .decisions
            .iter()
            .map(|own_decision| vec![0.0; own_decision.buckets])
            .collect();
        let mut brings = Vec::new();
        for (index, own_decision) in own.decisions.iter().enumerate().rev() {
            for bucket in 0..own_decision.buckets {
                brings.clear();
                brings.extend((0..own_decision.actions).map(|a| {
                    sums[own_decision.at + bucket * own_decision.actions + a]
                        + own_decision.next[a]
                            .iter()
                            .map(|&after| worth[after][bucket])
                            .sum::<f64>()
                }));
                worth[index][bucket] = choose(index, bucket, &brings);
            }
        }
        self.next_own(own, 0)
            .into_iter()
            .map(|first| worth[first].iter().sum::<f64>())
            .sum()
    }

    /// The action of each bucket at each of his decisions that brings the most in `sums`.
    fn best_reply(&self, own: &Own, plays: &[Vec<f64>], sums: &[f64]) -> Vec<Vec<u8>> {
        let mut reply: Vec<Vec<u8>> = own
            .decisions
            .iter()
            .map(|own_decision| vec![AS_PLAYED; own_decision.buckets])
            .collect();
        self.fold_up(own, sums, |index, bucket, brings| {
            let decision = self.nodes[own.decisions[index].node]
                .decision()
                .expect("one of his");
            let free = |action: usize| {
                decision.own.locks[action].is_none() && !(action == 0 && decision.own.fold_despite_check)
            };
            let best = (0..brings.len())
                .filter(|&action| free(action))
                .max_by(|&one, &other| brings[one].total_cmp(&brings[other]));
            if let Some(best) =
                best.filter(|_| !decision.holds(bucket) && decision.own.store.target.is_none())
            {
                reply[index][bucket] = best as u8;
            }
            Self::replied(
                reply[index][bucket],
                decision,
                &plays[own.decisions[index].node][bucket * brings.len()..][..brings.len()],
                brings,
            )
        });
        reply
    }

    /// What `reply` (None: his strategy) brings in `sums`.
    fn value(&self, own: &Own, plays: &[Vec<f64>], sums: &[f64], reply: Option<&[Vec<u8>]>) -> f64 {
        self.fold_up(own, sums, |index, bucket, brings| {
            let node = own.decisions[index].node;
            let action = reply.map_or(AS_PLAYED, |replies| replies[index][bucket]);
            Self::replied(
                action,
                self.nodes[node].decision().expect("one of his"),
                &plays[node][bucket * brings.len()..][..brings.len()],
                brings,
            )
        })
    }

    /// The locked part of a strategy stays as it is; `action` gets the rest.
    fn replied(action: u8, decision: &Decision, plays: &[f64], brings: &[f64]) -> f64 {
        let locked = |place: usize| action == AS_PLAYED || decision.own.locks[place].is_some();
        let (mut value, mut left) = (0.0, 1.0);
        for place in (0..brings.len()).filter(|&place| locked(place)) {
            value += plays[place] * brings[place];
            left -= plays[place];
        }
        if action == AS_PLAYED {
            value
        } else {
            value + left.max(0.0) * brings[action as usize]
        }
    }

    /// Deals `deals` hands and adds up what his actions bring; with it how many hands of his were walked. None: stopped.
    fn deal_out(
        &self,
        player: usize,
        own: &Own,
        plays: &[Vec<f64>],
        deals: u64,
        rng: Rng,
        stop: Option<&std::sync::atomic::AtomicBool>,
    ) -> Option<(Vec<f64>, f64)> {
        let players = self.setup.players();
        // (A calculation that begins after the flop deals him a hand of his range, in buckets of his own.)
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        let every_hand = self.dealer.is_none() && street == 0;
        let plays_on = self.plays_on();
        let dealt_hands = if every_hand { players - 1 } else { players };
        let mut worker = Worker::new(rng.clone(), false, dealt_hands);
        let deal = Deal {
            buckets: [None, None, None, None],
            hands: vec![0; players],
            boards: [0; 4],
            strength: Vec::new(),
            runouts: None,
        };
        let mut walk = Walk {
            player,
            own,
            plays,
            rng,
            deal,
            hands: Vec::new(),
            later: Default::default(),
            sums: vec![0.0; own.len],
            values: Vec::new(),
        };
        let (table, mut weight) = (combos(), 0.0);
        for dealt in 0..deals {
            if dealt % LOOK_EVERY == 0 && stop.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return None;
            }
            walk.deal.boards = match &self.dealer {
                Some(dealer) => dealer.deal(&mut worker.rng, &mut worker.hands),
                None => Self::deal(&mut worker),
            };
            let board = walk.deal.boards[3];
            walk.deal.hands.clone_from(&worker.hands);
            walk.deal.buckets = [None, None, None, None];
            walk.later = Default::default();
            walk.hands.clear();
            if every_hand {
                walk.deal.hands.insert(player, 0);
                let used = worker
                    .hands
                    .iter()
                    .fold(board, |cards, &hand| cards | table.cards[hand]);
                let hand = |combo: usize| Hand {
                    combo,
                    bucket: table.class[combo] as u32,
                    strength: doubled(board | table.cards[combo]),
                };
                if plays_on {
                    while walk.hands.len() < HANDS_PLAYING_ON {
                        let combo = worker.rng.below(table.cards.len() as u32) as usize;
                        if table.cards[combo] & used == 0 {
                            walk.hands.push(hand(combo));
                        }
                    }
                } else {
                    walk.hands.extend(
                        (0..table.cards.len())
                            .filter(|&combo| table.cards[combo] & used == 0)
                            .map(hand),
                    );
                }
            }
            walk.deal.buckets[0] = Some(
                walk.deal
                    .hands
                    .iter()
                    .map(|&hand| table.class[hand] as usize)
                    .collect(),
            );
            if !every_hand {
                let bucket = walk.deal.bucket(&*self.abstraction, street, player) as u32;
                walk.hands.push(Hand {
                    combo: walk.deal.hands[player],
                    bucket,
                    strength: doubled(board | table.cards[walk.deal.hands[player]]),
                });
            }
            walk.deal.strength = walk
                .deal
                .hands
                .iter()
                .map(|&hand| doubled(board | table.cards[hand]))
                .collect();
            weight += walk.hands.len() as f64;
            let all: Vec<u32> = (0..walk.hands.len() as u32).collect();
            self.walk_reply(&mut walk, 0, None, &all);
        }
        Some((walk.sums, weight))
    }

    /// The tree below `index`: he takes every action on the first street, everybody else, and he later, one by the strategy. `from`: where what
    /// comes of it is added (his last decision and action; the hand's bucket is between the two). `here`: those of his hands that come here.
    fn walk_reply(
        &self,
        walk: &mut Walk,
        index: usize,
        from: Option<(usize, usize)>,
        here: &[u32],
    ) {
        let decision = match &self.nodes[index].kind {
            NodeKind::End(end) => return self.add_end(walk, index, end, from, here),
            NodeKind::Decision(decision) => decision,
        };
        let own = walk.own.of_node[index];
        if own != u32::MAX {
            for (a, &child) in decision.children.iter().enumerate() {
                self.walk_reply(walk, child, Some((own as usize, a)), here);
            }
            return;
        }
        if decision.actor == walk.player {
            return self.walk_his_later(walk, decision, from, here);
        }
        let bucket = walk
            .deal
            .bucket(&*self.abstraction, decision.street, decision.actor);
        let roll = walk.rng.next_double();
        let actions = decision.children.len();
        let action = match walk.plays[index].get(bucket * actions..(bucket + 1) * actions) {
            Some(plays) => playout::choose(plays, roll),
            None => playout::choose(&decision.average(bucket), roll),
        };
        self.walk_reply(walk, decision.children[action], from, here)
    }

    /// A decision of his on a later street: each of his hands goes on with an action of its own.
    fn walk_his_later(
        &self,
        walk: &mut Walk,
        decision: &Decision,
        from: Option<(usize, usize)>,
        here: &[u32],
    ) {
        if walk.later[decision.street].is_none() {
            let combos: Vec<usize> = walk.hands.iter().map(|hand| hand.combo).collect();
            walk.later[decision.street] = Some(match self.dealer {
                Some(_) => {
                    vec![walk
                        .deal
                        .bucket(&*self.abstraction, decision.street, decision.actor)]
                }
                None => self
                    .abstraction
                    .of(decision.street, &combos, &walk.deal.boards),
            });
        }
        let mut going: Vec<Vec<u32>> = vec![Vec::new(); decision.children.len()];
        for &hand in here {
            let bucket = walk.later[decision.street]
                .as_ref()
                .expect("looked up above")[hand as usize];
            going[playout::choose(&decision.average(bucket), walk.rng.next_double())].push(hand);
        }
        for (action, hands) in going
            .iter()
            .enumerate()
            .filter(|(_, hands)| !hands.is_empty())
        {
            self.walk_reply(walk, decision.children[action], from, hands);
        }
    }

    /// What an end brings each of his hands. (An end before his first decision is the same whatever he does.)
    fn add_end(
        &self,
        walk: &mut Walk,
        index: usize,
        end: &End,
        from: Option<(usize, usize)>,
        here: &[u32],
    ) {
        let Some((own, action)) = from else { return };
        let (player, own_decision) = (walk.player, &walk.own.decisions[own]);
        let table = &mut walk.sums[own_decision.at..];
        if !end.own.players.contains(&player) || end.own.players.len() < 2 {
            let value = end.equity(if end.own.players.len() < 2 {
                0
            } else {
                end.outcome(&walk.deal.strength)
            })[player];
            here.iter().for_each(|&hand| {
                table[walk.hands[hand as usize].bucket as usize * own_decision.actions + action] +=
                    value
            });
            return;
        }
        // His strength counts only by whom it beats: a value for every place between the others' (strengths are doubled, [`doubled`]).
        let mut others: Vec<i16> = end
            .own.players
            .iter()
            .filter(|&&seat| seat != player)
            .map(|&seat| walk.deal.strength[seat])
            .collect();
        others.sort_unstable();
        others.dedup();
        walk.values.clear();
        for place in 0..2 * others.len() + 1 {
            walk.deal.strength[player] = match place {
                0 => others[0] - 1,
                _ if place % 2 == 1 => others[place / 2],
                _ => others[place / 2 - 1] + 1,
            };
            walk.values
                .push(end.equity(end.outcome(&walk.deal.strength))[player]);
        }
        let classes = walk.deal.buckets[0].as_mut().expect("set with the deal");
        for hand in here.iter().map(|&place| &walk.hands[place as usize]) {
            let place: usize = others
                .iter()
                .map(|&other| {
                    usize::from(hand.strength >= other) + usize::from(hand.strength > other)
                })
                .sum();
            let realized = self.realization.as_ref().map_or(0.0, |realization| {
                if walk.own.decisions[own].buckets == NUM_CLASSES {
                    classes[player] = hand.bucket as usize;
                }
                realization.adjust(index, player, classes)
            });
            table[hand.bucket as usize * own_decision.actions + action] +=
                walk.values[place] + realized;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nash::{AlgorithmKind, Solver};
    use crate::tree::GeneralRules;

    const BB: i64 = 200_000;

    /// A hand of players with stacks in big blinds, solved with few deals, and its strategies in the enumerated engine, which counts every deal.
    fn both(
        stacks: &[f64],
        payouts: &[f64],
        rules: &TreeRules,
        deals: u64,
        lock: Option<(usize, usize, f64)>,
    ) -> (McSolver, Vec<f64>) {
        let setup = || {
            HandSetup::new(
                stacks.iter().map(|s| (s * BB as f64) as i64).collect(),
                BB,
                BB / 2,
                0,
            )
        };
        let model = || {
            if payouts.is_empty() {
                EquityModel::ChipEv { rake: None }
            } else {
                EquityModel::Icm {
                    payouts: payouts.to_vec(),
                    bounty: None,
                }
            }
        };
        let mut mc = McSolver::new(
            setup(),
            model(),
            3,
            rules,
            Sampling::Pruned,
            Rng::for_worker(7, 0),
        )
        .unwrap();
        if let Some((node, action, often)) = lock {
            let NodeKind::Decision(d) = &mut mc.nodes[node].kind else {
                panic!("a decision")
            };
            d.lock(action, &[often; NUM_CLASSES]).unwrap();
        }
        mc.run(deals);
        let mut exact = Solver::with_rules(
            setup(),
            model(),
            3,
            AlgorithmKind::FictitiousPlay,
            rules,
            CheckRules::app(false),
        )
        .unwrap();
        let of_path = |path: String| {
            let here = |n: &crate::nash::Node| n.decision().is_some() && n.path_string() == path;
            exact.nodes.iter().position(here).expect("the same tree")
        };
        let places: Vec<usize> = (mc.nodes.iter())
            .map(|n| n.decision().map_or(0, |_| of_path(n.path_string())))
            .collect();
        for (n, &place) in mc.nodes.iter().zip(&places) {
            if let Some(d) = n.decision() {
                let plays: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|c| d.average(c)).collect();
                let rows: Vec<Vec<f64>> = (0..d.children.len())
                    .map(|a| plays.iter().map(|p| p[a]).collect())
                    .collect();
                exact.set_strategy(place, &rows).unwrap();
            }
        }
        let gains = (0..stacks.len())
            .map(|p| exact.exploitability(p).unwrap())
            .collect();
        (mc, gains)
    }

    /// The truth is not under what the reply won on deals it was not chosen on, nor over what it won on its own, but for the noise.
    fn between(mc: &McSolver, truth: &[f64], slack: f64) {
        for (g, &t) in mc.gains(20_000, 2, 3).unwrap().iter().zip(truth) {
            let noise = 4.0 * g.error + slack;
            assert!(
                g.at_least - noise <= t && t <= g.at_most + noise,
                "{t} is not between {g:?}"
            );
            assert!(g.at_least > 0.6 * t - noise, "{g:?} says too little of {t}");
        }
    }

    #[test]
    fn heads_up_it_is_what_the_enumerated_engine_counts() {
        let raises = TreeRules::General(GeneralRules::default());
        for (stacks, payouts, rules, deals) in [
            (&[10.0, 10.0][..], &[][..], &TreeRules::PushFold, 20_000),
            (&[25.0, 25.0], &[], &raises, 30_000),
            (&[12.0, 30.0], &[70.0, 30.0], &TreeRules::PushFold, 20_000),
        ] {
            let (mc, truth) = both(stacks, payouts, rules, deals, None);
            assert!(
                truth.iter().all(|&g| g > 0.0),
                "so few deals leave something to win: {truth:?}"
            );
            between(
                &mc,
                &truth,
                0.02 * truth.iter().fold(0.0, |m: f64, &x| m.max(x)),
            );
        }
    }

    #[test]
    fn with_three_players_under_icm() {
        let (mc, truth) = both(
            &[12.0, 20.0, 15.0],
            &[50.0, 30.0, 20.0],
            &TreeRules::PushFold,
            30_000,
            None,
        );
        between(
            &mc,
            &truth,
            0.1 * truth.iter().fold(0.0, |m: f64, &x| m.max(x)),
        );
    }

    /// A player whose every action is locked can win nothing by playing otherwise; the other one wins more the worse the lock is.
    #[test]
    fn a_lock_is_kept() {
        let (mc, _) = both(
            &[10.0, 10.0],
            &[],
            &TreeRules::PushFold,
            20_000,
            Some((0, 1, 1.0)),
        );
        let gains = mc.gains(5_000, 1, 1).unwrap();
        assert!(gains[0].at_most.abs() < 1e-9, "{gains:?}");
        let (free, _) = both(&[10.0, 10.0], &[], &TreeRules::PushFold, 20_000, None);
        assert!(free.gains(5_000, 1, 1).unwrap()[0].at_most > 0.0);
    }

    #[test]
    fn measuring_changes_nothing_and_is_the_same_on_any_number_of_threads() {
        let (mut mc, _) = both(&[10.0, 10.0], &[], &TreeRules::PushFold, 20_000, None);
        let before: Vec<Vec<f64>> = mc
            .nodes
            .iter()
            .filter_map(Node::decision)
            .map(Decision::values)
            .collect();
        assert_eq!(
            mc.gains(4_000, 1, 1).unwrap(),
            mc.gains(4_000, 4, 1).unwrap()
        );
        mc.measure(2, Care::UntilDecided).unwrap();
        assert!(
            before
                == mc
                    .nodes
                    .iter()
                    .filter_map(Node::decision)
                    .map(Decision::values)
                    .collect::<Vec<_>>()
        );
        // It is of these strategies: more deals, and it is gone.
        assert_eq!(mc.accuracy.as_ref().unwrap().gains.len(), 2);
        mc.run(10);
        assert_eq!(mc.accuracy, None);
    }

    /// Fewer deals than it takes to remember anything, or none since the locks: nobody knows how far it moves.
    #[test]
    fn how_far_it_moved_is_known_only_after_enough_deals() {
        let (mut mc, _) = both(&[10.0, 10.0], &[], &TreeRules::PushFold, 5_000, None);
        assert!(mc.learnt().iter().all(|l| l.moved.is_none()));
        mc.run(40_000);
        let early = mc.learnt();
        assert!(
            early.iter().all(|l| l
                .moved
                .is_some_and(|m| m.points > 0.0 && m.ev_noise.is_some())),
            "{early:?}"
        );
        mc.run(1_000_000);
        let largest = |l: &[Learnt]| {
            l.iter()
                .map(|l| l.moved.unwrap().points)
                .fold(0.0, f64::max)
        };
        assert!(largest(&mc.learnt()) < largest(&early) / 2.0);
        mc.changed_without_deals("a lock");
        assert!(mc.learnt().iter().all(|l| l.moved.is_none()));
    }

    /// The worth of a move is what the earlier play loses by the newer EVs, counted here from the two plays themselves.
    #[test]
    fn a_move_is_worth_what_the_earlier_play_loses() {
        let remembered = super::super::settled::MIN_DEALS >> 5;
        let (mut mc, _) = both(&[10.0, 10.0], &[], &TreeRules::PushFold, remembered, None);
        let plays = |mc: &McSolver| -> Vec<Vec<f64>> {
            let first = mc.nodes[0].decision().unwrap();
            (0..first.buckets()).map(|b| first.average(b)).collect()
        };
        let earlier = plays(&mc);
        mc.run(remembered);
        let (newer, first) = (plays(&mc), mc.nodes[0].decision().unwrap());
        let (mut lost, mut hands) = (0.0, 0.0);
        for (b, (new, old)) in newer.iter().zip(&earlier).enumerate() {
            let values = first.action_values(b).unwrap();
            let ev = |play: &[f64]| play.iter().zip(&values).map(|(p, v)| p * v).sum::<f64>();
            lost += crate::hands::class_weight(b) as f64 * (ev(new) - ev(old)).max(0.0);
            hands += crate::hands::class_weight(b) as f64;
        }
        let worth = mc.learnt()[0].moved.unwrap().worth.unwrap();
        assert!(lost > 0.0 && (worth - lost / hands).abs() < 1e-3 * worth, "{worth} {}", lost / hands);
    }

    /// A short run is measured only as long as befits it, whoever asks; one that may settle, until the limit of the gain is decided.
    #[test]
    fn only_a_hand_that_may_settle_is_measured_until_its_gain_is_decided() {
        let (mut mc, _) = both(&[20.0, 20.0, 20.0], &[], &TreeRules::PushFold, 8_000_000, None);
        let measured = |mc: &mut McSolver, care| {
            mc.measure(4, care).unwrap();
            let accuracy = mc.accuracy.clone().unwrap();
            let look = Look::of(&accuracy, mc.big_blind_value().unwrap());
            assert!(look.stands_still(), "{look:?}");
            (accuracy.deals_each, look.gain.undecided(gain_limit_bb(false)))
        };
        assert_eq!(measured(&mut mc, Care::UntilDecided), (8_000, true));
        // (As if its strategies came from as many hands as the rule asks for.)
        mc.nodes[0].decision().unwrap().own.store.visits.store(super::super::settled::MIN_DEALS, Ordering::Relaxed);
        let (quick, decided) = (measured(&mut mc, Care::Quick), measured(&mut mc, Care::UntilDecided));
        assert!(quick.1 && decided.0 > quick.0 && !decided.1, "{quick:?} {decided:?}");
    }
}
