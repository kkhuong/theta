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

use super::*;
use crate::hands::class_weight;

/// Parts of the deals. Each is judged by a reply chosen on the others.
pub const FOLDS: usize = 8;
/// Deals between two looks at the stop flag.
const LOOK_EVERY: u64 = 256;
/// The bucket of a hand plays as the strategy has it: nodelocks leave it no choice.
const AS_PLAYED: u8 = u8::MAX;

/// What one player could still win by playing otherwise, in the unit of the hand's EVs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gain {
    /// What a reply won that was chosen on other deals than it was judged on. Noise can put it below 0.
    pub at_least: f64,
    /// Its standard error.
    pub error: f64,
    /// What the best reply to all the deals wins on those same deals.
    pub at_most: f64,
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

/// One of his hands: the cards, its bucket on the first street, and its strength on the board of the deal.
struct Hand {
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
    sums: Vec<f64>,
    values: Vec<f64>,
}

impl McSolver {
    /// What each player could still win by playing otherwise on the hand's first street, from `deals` new deals for each.
    /// The result depends on `seed` and `deals`, not on `threads`. An error when it was stopped.
    pub fn gains(&self, deals: u64, threads: usize, seed: u64) -> Result<Vec<Gain>, String> {
        let street = self.nodes[0].decision().map_or(0, |d| d.street);
        let plays: Vec<Vec<f64>> = self.nodes.iter().map(|n| match n.decision() {
            Some(d) if d.street == street => (0..d.buckets()).flat_map(|b| d.average(b)).collect(),
            _ => Vec::new(),
        }).collect();
        (0..self.setup.players()).map(|player| self.gain_of(player, street, &plays, deals, threads, seed)).collect()
    }

    fn gain_of(&self, player: usize, street: usize, plays: &[Vec<f64>], deals: u64, threads: usize, seed: u64) -> Result<Gain, String> {
        let own = self.own_decisions(player, street);
        if own.decisions.is_empty() {
            return Ok(Gain { at_least: 0.0, error: 0.0, at_most: 0.0 });
        }
        let each = deals.div_ceil(FOLDS as u64).max(1);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let stop = crate::interrupt::flag();
        let work = || {
            let mut done = Vec::new();
            loop {
                let fold = next.fetch_add(1, Ordering::Relaxed);
                if fold >= FOLDS {
                    return done;
                }
                let rng = Rng::for_worker(seed, (player * FOLDS + fold) as u64);
                done.push((fold, self.deal_out(player, &own, plays, each, rng, stop.as_deref())));
            }
        };
        let mut parts: Vec<(usize, Option<(Vec<f64>, f64)>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..threads.clamp(1, FOLDS)).map(|_| scope.spawn(work)).collect();
            handles.into_iter().flat_map(|h| h.join().expect("worker panicked")).collect()
        });
        parts.sort_by_key(|p| p.0);
        let parts: Vec<(Vec<f64>, f64)> = parts.into_iter().map(|p| p.1).collect::<Option<_>>().ok_or(crate::interrupt::STOPPED)?;
        let mut all = vec![0.0; own.len];
        for (sums, _) in &parts {
            all.iter_mut().zip(sums).for_each(|(a, s)| *a += s);
        }
        let weight: f64 = parts.iter().map(|p| p.1).sum();
        let learnt = self.learnt(&own, weight / (each * FOLDS as u64) as f64);

        let won = |reply: &[Vec<u8>], sums: &[f64], weight: f64| (self.value(&own, plays, sums, Some(reply)) - self.value(&own, plays, sums, None)) / weight;
        let judged: Vec<f64> = parts.iter().map(|(sums, weight)| {
            let others: Vec<f64> = (0..own.len).map(|i| all[i] - sums[i] + learnt[i]).collect();
            won(&self.best_reply(&own, plays, &others), sums, *weight)
        }).collect();
        let mean = judged.iter().sum::<f64>() / FOLDS as f64;
        let variance = judged.iter().map(|g| (g - mean).powi(2)).sum::<f64>() / (FOLDS - 1) as f64;
        Ok(Gain { at_least: mean, error: (variance / FOLDS as f64).sqrt(), at_most: won(&self.best_reply(&own, plays, &all), &all, weight) })
    }

    fn own_decisions(&self, player: usize, street: usize) -> Own {
        let mut own = Own { decisions: Vec::new(), of_node: vec![u32::MAX; self.nodes.len()], len: 0 };
        for (node, n) in self.nodes.iter().enumerate() {
            if let Some(d) = n.decision().filter(|d| d.actor == player && d.street == street) {
                own.of_node[node] = own.decisions.len() as u32;
                own.decisions.push(OwnDecision { node, at: own.len, actions: d.children.len(), buckets: d.buckets(), next: Vec::new() });
                own.len += d.children.len() * d.buckets();
            }
        }
        for i in 0..own.decisions.len() {
            let d = self.nodes[own.decisions[i].node].decision().expect("chosen above");
            own.decisions[i].next = d.children.iter().map(|&c| self.next_own(&own, c)).collect();
        }
        own
    }

    /// His first decisions at and below `node`.
    fn next_own(&self, own: &Own, node: usize) -> Vec<usize> {
        let (mut found, mut stack) = (Vec::new(), vec![node]);
        while let Some(i) = stack.pop() {
            match (own.of_node[i], self.nodes[i].decision()) {
                (u32::MAX, Some(d)) => stack.extend(&d.children),
                (u32::MAX, None) => {}
                (place, _) => found.push(place as usize),
            }
        }
        found
    }

    /// The advantages the solve's regrets give each action, as if they had been added up over the solve's deals in a table like those here.
    /// `hands`: how many hands of his a deal has here.
    fn learnt(&self, own: &Own, hands: f64) -> Vec<f64> {
        let mut out = vec![0.0; own.len];
        for d in &own.decisions {
            let store = &self.nodes[d.node].decision().expect("one of his").store;
            let visits = store.data[0].get();
            if visits <= 0.0 || !store.kind.weight() || store.kind == StoreKind::Target {
                continue;
            }
            for bucket in 0..d.buckets {
                // (A regret is weighted by the visits so far, half of them on average. A visit has one hand, of any of the buckets; a deal here has `hands`.)
                let share = if self.buckets_are_classes(0) { class_weight(bucket) as f64 / 1326.0 } else { 1.0 / d.buckets as f64 };
                let base = store.regrets(bucket);
                for a in 0..d.actions {
                    out[d.at + bucket * d.actions + a] = 2.0 * store.data[base + a].get() / visits * hands * share;
                }
            }
        }
        out
    }

    /// Goes through his decisions from the last to the first; `choose` gives a bucket's value there from what each action brings.
    /// Returns the sum over the first ones.
    fn fold_up(&self, own: &Own, sums: &[f64], mut choose: impl FnMut(usize, usize, &[f64]) -> f64) -> f64 {
        let mut worth: Vec<Vec<f64>> = own.decisions.iter().map(|d| vec![0.0; d.buckets]).collect();
        let mut brings = Vec::new();
        for (i, d) in own.decisions.iter().enumerate().rev() {
            for bucket in 0..d.buckets {
                brings.clear();
                brings.extend((0..d.actions).map(|a| sums[d.at + bucket * d.actions + a] + d.next[a].iter().map(|&j| worth[j][bucket]).sum::<f64>()));
                worth[i][bucket] = choose(i, bucket, &brings);
            }
        }
        self.next_own(own, 0).into_iter().map(|i| worth[i].iter().sum::<f64>()).sum()
    }

    /// The action of each bucket at each of his decisions that brings the most in `sums`.
    fn best_reply(&self, own: &Own, plays: &[Vec<f64>], sums: &[f64]) -> Vec<Vec<u8>> {
        let mut reply: Vec<Vec<u8>> = own.decisions.iter().map(|d| vec![AS_PLAYED; d.buckets]).collect();
        self.fold_up(own, sums, |i, bucket, brings| {
            let d = self.nodes[own.decisions[i].node].decision().expect("one of his");
            let free = |a: usize| d.locks[a].is_none() && !(a == 0 && d.fold_despite_check);
            let best = (0..brings.len()).filter(|&a| free(a)).max_by(|&a, &b| brings[a].total_cmp(&brings[b]));
            if let Some(best) = best.filter(|_| !d.holds(bucket) && d.store.target.is_none()) {
                reply[i][bucket] = best as u8;
            }
            Self::replied(reply[i][bucket], d, &plays[own.decisions[i].node][bucket * brings.len()..][..brings.len()], brings)
        });
        reply
    }

    /// What `reply` (None: his strategy) brings in `sums`.
    fn value(&self, own: &Own, plays: &[Vec<f64>], sums: &[f64], reply: Option<&[Vec<u8>]>) -> f64 {
        self.fold_up(own, sums, |i, bucket, brings| {
            let node = own.decisions[i].node;
            let action = reply.map_or(AS_PLAYED, |r| r[i][bucket]);
            Self::replied(action, self.nodes[node].decision().expect("one of his"), &plays[node][bucket * brings.len()..][..brings.len()], brings)
        })
    }

    /// The locked part of a strategy stays as it is; `action` gets the rest.
    fn replied(action: u8, d: &Decision, plays: &[f64], brings: &[f64]) -> f64 {
        let locked = |a: usize| action == AS_PLAYED || d.locks[a].is_some();
        let (mut value, mut left) = (0.0, 1.0);
        for a in (0..brings.len()).filter(|&a| locked(a)) {
            value += plays[a] * brings[a];
            left -= plays[a];
        }
        if action == AS_PLAYED { value } else { value + left.max(0.0) * brings[action as usize] }
    }

    /// Deals `deals` hands and adds up what his actions bring; with it how many hands of his were walked. None: stopped.
    fn deal_out(&self, player: usize, own: &Own, plays: &[Vec<f64>], deals: u64, rng: Rng, stop: Option<&std::sync::atomic::AtomicBool>) -> Option<(Vec<f64>, f64)> {
        let n = self.setup.players();
        // All his hands at once, unless a later decision asks for the bucket of one.
        let street = self.nodes[0].decision().map_or(0, |d| d.street);
        let every_hand = self.dealer.is_none() && street == 0 && self.nodes.iter().filter_map(Node::decision).all(|d| d.street == 0);
        let mut worker = Worker { rng: rng.clone(), shared: false, buffer: Vec::new(), hands: vec![0; if every_hand { n - 1 } else { n }], runouts: None, spare: None };
        let deal = Deal { buckets: [None, None, None, None], hands: vec![0; n], boards: [0; 4], strength: Vec::new(), runouts: None };
        let mut walk = Walk { player, own, plays, rng, deal, hands: Vec::new(), sums: vec![0.0; own.len], values: Vec::new() };
        let (table, mut weight) = (combos(), 0.0);
        for i in 0..deals {
            if i % LOOK_EVERY == 0 && stop.is_some_and(|s| s.load(Ordering::Relaxed)) {
                return None;
            }
            walk.deal.boards = match &self.dealer {
                Some(dealer) => dealer.deal(&mut worker.rng, &mut worker.hands),
                None => Self::deal(&mut worker),
            };
            let board = walk.deal.boards[3];
            walk.deal.hands.clone_from(&worker.hands);
            walk.deal.buckets = [None, None, None, None];
            walk.hands.clear();
            if every_hand {
                walk.deal.hands.insert(player, 0);
                let used = worker.hands.iter().fold(board, |u, &h| u | table.cards[h]);
                walk.hands.extend((0..table.cards.len()).filter(|&c| table.cards[c] & used == 0).map(|c| Hand {
                    bucket: table.class[c] as u32,
                    strength: doubled(board | table.cards[c]),
                }));
            }
            walk.deal.buckets[0] = Some(walk.deal.hands.iter().map(|&h| table.class[h] as usize).collect());
            if !every_hand {
                let bucket = walk.deal.bucket(&*self.abstraction, street, player) as u32;
                walk.hands.push(Hand { bucket, strength: doubled(board | table.cards[walk.deal.hands[player]]) });
            }
            walk.deal.strength = walk.deal.hands.iter().map(|&h| doubled(board | table.cards[h])).collect();
            weight += walk.hands.len() as f64;
            self.walk_reply(&mut walk, 0, None);
        }
        Some((walk.sums, weight))
    }

    /// The tree below `index`: he takes every action on the first street, everybody else, and he later, one by the strategy. `from`: where what
    /// comes of it is added (his last decision and action; the hand's bucket is between the two).
    fn walk_reply(&self, walk: &mut Walk, index: usize, from: Option<(usize, usize)>) {
        let d = match &self.nodes[index].kind {
            NodeKind::End(end) => return self.add_end(walk, index, end, from),
            NodeKind::Decision(d) => d,
        };
        let own = walk.own.of_node[index];
        if own != u32::MAX {
            for (a, &child) in d.children.iter().enumerate() {
                self.walk_reply(walk, child, Some((own as usize, a)));
            }
            return;
        }
        let bucket = walk.deal.bucket(&*self.abstraction, d.street, d.actor);
        let r = walk.rng.next_double();
        let n = d.children.len();
        let action = match walk.plays[index].get(bucket * n..(bucket + 1) * n) {
            Some(plays) => playout::choose(plays, r),
            None => playout::choose(&d.average(bucket), r),
        };
        self.walk_reply(walk, d.children[action], from)
    }

    /// What an end brings each of his hands. (An end before his first decision is the same whatever he does.)
    fn add_end(&self, walk: &mut Walk, index: usize, end: &End, from: Option<(usize, usize)>) {
        let Some((own, action)) = from else { return };
        let (player, d) = (walk.player, &walk.own.decisions[own]);
        let table = &mut walk.sums[d.at..];
        if !end.players.contains(&player) || end.players.len() < 2 {
            let value = end.equity(if end.players.len() < 2 { 0 } else { end.outcome(&walk.deal.strength) })[player];
            walk.hands.iter().for_each(|h| table[h.bucket as usize * d.actions + action] += value);
            return;
        }
        // His strength counts only by whom it beats: a value for every place between the others' (strengths are doubled, [`doubled`]).
        let mut others: Vec<i16> = end.players.iter().filter(|&&p| p != player).map(|&p| walk.deal.strength[p]).collect();
        others.sort_unstable();
        others.dedup();
        walk.values.clear();
        for place in 0..2 * others.len() + 1 {
            walk.deal.strength[player] = match place {
                0 => others[0] - 1,
                _ if place % 2 == 1 => others[place / 2],
                _ => others[place / 2 - 1] + 1,
            };
            walk.values.push(end.equity(end.outcome(&walk.deal.strength))[player]);
        }
        let classes = walk.deal.buckets[0].as_mut().expect("set with the deal");
        for h in &walk.hands {
            let place: usize = others.iter().map(|&o| usize::from(h.strength >= o) + usize::from(h.strength > o)).sum();
            let realized = self.realization.as_ref().map_or(0.0, |r| {
                if walk.own.decisions[own].buckets == NUM_CLASSES {
                    classes[player] = h.bucket as usize;
                }
                r.adjust(index, player, classes)
            });
            table[h.bucket as usize * d.actions + action] += walk.values[place] + realized;
        }
    }
}
