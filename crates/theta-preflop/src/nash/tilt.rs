//! What the players who folded do to the decisions after them: the bunching effect on how often an action is taken.
//!
//! The value of a decision for anybody but its actor is `sum_c P(c) EV(c)`. The plain tables give `P(c | h)`, how often the
//! actor takes action `c` when the other player holds class `h`, from hands dealt with only the live hands known. But the
//! players who folded before the decision did not fold random hands, so the actor holds strong classes more often than that:
//! by `s(x) = prod_j P(j folds | x dead) / P(j folds)` for class `x` ([`FolderModel::single`], exact for each folder; the
//! folders independent of each other). An action the actor takes with the classes `R_c` (their reach times the action's
//! frequency) is then taken
//!
//! ```text
//! tilt_c(h) = sum_x R_c(x) s(x) co(h, x) / sum_x R_c(x) co(h, x)
//! ```
//!
//! times as often, relative to the decision's other actions, `co(h, x)` how often `h` and `x` are dealt together. All actions
//! of a decision, the fold too, are weighed under the same folders: those who folded before it. Shares are divided by their
//! sum, so they add up whatever the tables, and with two ranges in the pot that sum is the plain one times the same ratio
//! of the actor's whole range: the shares are `sum_x R_c s co / sum_x R s co`, no approximation beyond `s`. With three
//! ranges in the pot the plain weights know all three and the tilt adds the folders' effect on the actor's.
//!
//! The end nodes' weights stay the plain ones ([`EndBunch`]), so HRC's check that children do not outweigh their node is as
//! strict as without the bunching effect. No folder before a decision: no tilt, the plain numbers to the last bit.
//!
//! Until 2026-12-24 the showdowns' weights carried the conditioning and the folds beside them did not: the last player folded
//! too seldom (`results/preflop_fold_bias_2026-12-24`).

use super::folded::on_threads;
use super::*;
use crate::bunching::FolderModel;

/// The tilt of one decision's actions, and what it was computed from.
#[derive(Debug, Clone)]
pub(super) struct Tilt {
    /// `s(x)`: how much more often the players who folded leave class `x` in the deck.
    pub(super) single: Arc<Hands>,
    /// `R_c(x)`: the actor's reach times the action's frequency, per action.
    ranges: Vec<Hands>,
    /// `tilt_c(h)`, per action and class of another player.
    class: Vec<Hands>,
    /// The same over all hands, for the players whose cards are not known to matter.
    share: Vec<f64>,
}

impl Tilt {
    fn new(single: Arc<Hands>, ranges: Vec<Hands>, compat: Compat) -> Self {
        let (results, p) = (two_way(compat), prior());
        let ratio = |with: f64, plain: f64| if plain > EPS { with / plain } else { 1.0 };
        let mut class = Vec::with_capacity(ranges.len());
        let mut share = Vec::with_capacity(ranges.len());
        for range in &ranges {
            let (mut with, mut plain) = (vec![0.0; N], vec![0.0; N]);
            let (mut all_with, mut all) = (0.0, 0.0);
            for x in (0..N).filter(|&x| range[x] > 0.0) {
                let (r, s) = (range[x], range[x] * single[x]);
                for ((w, q), o) in with
                    .iter_mut()
                    .zip(&mut plain)
                    .zip(results[x * N * 3..(x + 1) * N * 3].as_chunks::<3>().0)
                {
                    let co = o[0] + o[1] + o[2];
                    *w += s * co;
                    *q += r * co;
                }
                all_with += s * p[x];
                all += r * p[x];
            }
            class.push(
                with.iter()
                    .zip(&plain)
                    .map(|(&w, &q)| ratio(w, q))
                    .collect(),
            );
            share.push(ratio(all_with, all));
        }
        Tilt {
            single,
            ranges,
            class,
            share,
        }
    }

    /// Whether the folders or the actor's ranges moved since this was computed (as for the showdowns' tables).
    pub(super) fn moved(&self, single: &[f64], ranges: &[Hands]) -> bool {
        let far = |a: &[f64], b: &[f64]| {
            a.iter()
                .zip(b)
                .any(|(x, y)| (x - y).abs() > BUNCHING_REFRESH)
        };
        far(&self.single, single) || self.ranges.iter().zip(ranges).any(|(a, b)| far(a, b))
    }

    /// The tilt of a decision with `n` actions, onto a tape or from it ([`super::state`]): what it was made from.
    pub(super) fn state(of: &mut Option<Arc<Tilt>>, t: &mut dyn state::Tape, n: usize, compat: Compat) -> Result<(), String> {
        let mut there = u64::from(of.is_some());
        t.word(&mut there)?;
        if there == 0 {
            *of = None;
            return Ok(());
        }
        let (was, mut single, mut ranges) = match of {
            Some(o) => (true, o.single.to_vec(), o.ranges.clone()),
            None => (false, vec![0.0; N], vec![vec![0.0; N]; n]),
        };
        t.floats(&mut single)?;
        ranges.iter_mut().try_for_each(|r| t.floats(r))?;
        if !was {
            *of = Some(Arc::new(Tilt::new(Arc::new(single), ranges, compat)));
        }
        Ok(())
    }

    pub(super) fn bytes(&self) -> usize {
        (1 + 2 * self.ranges.len()) * N * 8 + self.share.len() * 8
    }

    /// The tilt of each action for class `h`: one number for all classes where no child knows the player's cards.
    fn of(&self, by_class: bool, action: usize, h: usize) -> f64 {
        if by_class {
            self.class[action][h]
        } else {
            self.share[action]
        }
    }

    /// Each action's own plain weight and its tilted one, from the children's: a first child that stands for the rest has the
    /// others' weights in its own. The one place where shares are formed.
    fn weighed(
        &self,
        rest_first: bool,
        weight: impl Fn(usize) -> f64,
        tilt: impl Fn(usize) -> f64,
    ) -> impl Iterator<Item = (f64, f64)> {
        let kept = move |i: usize| Some(weight(i)).filter(|&w| w > EPS).unwrap_or(0.0);
        let n = self.share.len();
        let others = if rest_first {
            (1..n).map(&kept).sum()
        } else {
            0.0
        };
        (0..n).map(move |i| {
            let own = if i == 0 {
                (kept(0) - others).max(0.0)
            } else {
                kept(i)
            };
            (own, own * tilt(i))
        })
    }

    /// The value of a decision from its children's `(weight, value)`; `None` where nothing arrives.
    fn value(
        &self,
        rest_first: bool,
        child: impl Fn(usize) -> (f64, f64),
        tilt: impl Fn(usize) -> f64,
    ) -> Option<f64> {
        let (mut sum, mut total) = (0.0, 0.0);
        for (i, (_, w)) in self.weighed(rest_first, |i| child(i).0, tilt).enumerate() {
            let ev = child(i).1;
            if w > EPS && !ev.is_nan() {
                sum += w * ev;
                total += w;
            }
        }
        (total > EPS).then(|| sum / total)
    }

    /// The values of the decision for the classes of a player who is not the actor, over the plain ones in `ev`.
    pub(super) fn classes(&self, children: &[&HandEvs], rest_first: bool, ev: &mut [f64]) {
        let by_class = children.iter().any(|c| c.kind > 2);
        for (h, ev) in ev.iter_mut().enumerate().filter(|(_, ev)| !ev.is_nan()) {
            if let Some(v) = self.value(
                rest_first,
                |i| (children[i].weight[h], children[i].ev[h]),
                |i| self.of(by_class, i, h),
            ) {
                *ev = v;
            }
        }
    }

    /// [`Self::classes`] over all hands, for any player.
    pub(super) fn total(
        &self,
        children: &[WeightedEv],
        rest_first: bool,
        plain: WeightedEv,
    ) -> WeightedEv {
        let value = self.value(
            rest_first,
            |i| (children[i].weight, children[i].ev),
            |i| self.share[i],
        );
        WeightedEv {
            ev: value.filter(|_| !plain.ev.is_nan()).unwrap_or(plain.ev),
            weight: plain.weight,
        }
    }

    /// How much more often than by the plain tables the decision goes on with `action`.
    fn factor(
        &self,
        rest_first: bool,
        action: usize,
        weight: impl Fn(usize) -> f64,
        tilt: impl Fn(usize) -> f64,
    ) -> f64 {
        let own = tilt(action);
        let (plain, with) = self
            .weighed(rest_first, weight, tilt)
            .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        if with > EPS {
            own * plain / with
        } else {
            1.0
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How often this thread brought tilts up to date.
    pub(super) static REFRESHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Solver {
    /// Computes the tilts at and below a node again where the folders before a decision or its actor's ranges moved by more
    /// than [`BUNCHING_REFRESH`] in some class. A player who put chips in and folded is no folder here: the weights of three
    /// ranges have them.
    pub(super) fn refresh_tilts(&mut self, from: usize) -> Result<(), theta_runtime::error::Error> {
        if self.bunching != Bunching::Folded {
            return Ok(());
        }
        #[cfg(test)]
        REFRESHES.with(|r| r.set(r.get() + 1));
        let mut jobs = Vec::new();
        let mut stack = vec![(from, self.walk_to(from, None))];
        while let Some((index, walk)) = stack.pop() {
            let NodeKind::Decision(d) = &self.nodes[index].kind else {
                continue;
            };
            if let Some(single) = &walk.single {
                let ranges: Vec<Hands> = d
                    .strategy
                    .iter()
                    .map(|row| product(&walk.reach[d.actor], row))
                    .collect();
                if d.tilt.as_ref().is_none_or(|t| t.moved(single, &ranges)) {
                    jobs.push((index, single.clone(), ranges));
                }
            }
            for (position, &child) in d.children.iter().enumerate() {
                if matches!(self.nodes[child].kind, NodeKind::Decision(_)) {
                    stack.push((child, walk.step(self, index, position, None)));
                }
            }
        }
        let compat = self.setup.compat;
        let done = on_threads(&jobs, |(_, single, ranges)| {
            Arc::new(Tilt::new(single.clone(), ranges.clone(), compat))
        })?;
        for ((index, ..), tilt) in jobs.iter().zip(done) {
            let NodeKind::Decision(d) = &mut self.nodes[*index].kind else {
                unreachable!()
            };
            d.tilt = Some(tilt);
        }
        Ok(())
    }

    fn walk_to(&self, index: usize, but: Option<usize>) -> Walk {
        let mut path = Vec::new();
        let mut at = index;
        while let Some((parent, position)) = self.nodes[at].parent {
            path.push((parent, position));
            at = parent;
        }
        let start = Walk {
            reach: (0..self.setup.players()).map(|_| Arc::new(vec![1.0; N])).collect(),
            single: None,
        };
        path.iter().rev().fold(start, |walk, &(parent, position)| {
            walk.step(self, parent, position, but)
        })
    }

    /// Turns the plain weights of `of`'s classes at a node into how often they get there with the bunching effect: every
    /// decision of another player tilts them, and the players who folded on the way leave the class in the deck more or less
    /// often. Over the player's range they add up to as much more or less than the plain ones as the node's weight does
    /// ([`Self::arrival`]).
    pub(super) fn arrive(&self, index: usize, of: usize, evs: &mut [&mut HandEvs]) {
        if self.bunching != Bunching::Folded {
            return;
        }
        let walk = self.walk_to(index, Some(of));
        let left = |h: usize| walk.single.as_ref().map_or(1.0, |s| s[h]);
        let range = |weight: &Hands, s: &dyn Fn(usize) -> f64| -> f64 {
            (0..N).map(|h| weight[h] * walk.reach[of][h] * s(h)).sum()
        };
        let plain: Vec<f64> = evs.iter().map(|e| range(&e.weight, &|_| 1.0)).collect();
        let mut at = index;
        while let Some((parent, position)) = self.nodes[at].parent {
            at = parent;
            let NodeKind::Decision(d) = &self.nodes[parent].kind else {
                continue;
            };
            let Some(t) = d
                .tilt
                .as_ref()
                .filter(|_| d.actor != of && !(d.rest_first && position == 0))
            else {
                continue;
            };
            let children: Vec<(Hands, u8)> = d
                .children
                .iter()
                .map(|&c| self.plain_weights(c, of))
                .collect();
            let by_class = children.iter().any(|c| c.1 > 2);
            for h in 0..N {
                let f = t.factor(
                    d.rest_first,
                    position,
                    |i| children[i].0[h],
                    |i| t.of(by_class, i, h),
                );
                evs.iter_mut().for_each(|e| e.weight[h] *= f);
            }
        }
        let now: Vec<f64> = evs.iter().map(|e| range(&e.weight, &left)).collect();
        let arrival = self.arrival(index);
        for (e, (plain, now)) in evs.iter_mut().zip(plain.into_iter().zip(now)) {
            let scale = if now > EPS {
                arrival * plain / now
            } else {
                1.0
            };
            e.weight
                .iter_mut()
                .enumerate()
                .for_each(|(h, w)| *w *= scale * left(h));
        }
    }

    /// [`Self::arrive`] over all hands, as a factor on the node's plain weight.
    pub(super) fn arrival(&self, index: usize) -> f64 {
        let (mut factor, mut at) = (1.0, index);
        while let Some((parent, position)) = self.nodes[at].parent {
            at = parent;
            let NodeKind::Decision(d) = &self.nodes[parent].kind else {
                continue;
            };
            let Some(t) = d.tilt.as_ref().filter(|_| !(d.rest_first && position == 0)) else {
                continue;
            };
            let weights: Vec<f64> = d.children.iter().map(|&c| self.plain_total(c)).collect();
            factor *= t.factor(d.rest_first, position, |i| weights[i], |i| t.share[i]);
        }
        factor
    }

    /// The plain weights of a player's classes at a node, and how informative they are ([`HandEvs`]).
    fn plain_weights(&self, index: usize, of: usize) -> (Hands, u8) {
        let node = &self.nodes[index];
        match &node.kind {
            NodeKind::End(end) => {
                let evs = end.hand_evs(of, node.local(of));
                (evs.weight, evs.kind)
            }
            NodeKind::Decision(d) if d.actor != of && d.rest_first => {
                self.plain_weights(d.children[0], of)
            }
            NodeKind::Decision(d) => {
                let children = d.children.iter().map(|&c| self.plain_weights(c, of));
                if d.actor == of {
                    return children
                        .reduce(|a, b| if b.1 > a.1 { b } else { a })
                        .expect("a decision has children");
                }
                children
                    .reduce(|a, b| (a.0.iter().zip(&b.0).map(|(x, y)| x + y).collect(), a.1))
                    .expect("a decision has children")
            }
        }
    }

    fn plain_total(&self, index: usize) -> f64 {
        match &self.nodes[index].kind {
            NodeKind::End(end) => end.weight(),
            NodeKind::Decision(d) if d.rest_first => self.plain_total(d.children[0]),
            NodeKind::Decision(d) => d.children.iter().map(|&c| self.plain_total(c)).sum(),
        }
    }
}

fn product(a: &[f64], b: &[f64]) -> Hands {
    a.iter().zip(b).map(|(x, y)| x * y).collect()
}

/// What a walk down the tree knows at a decision.
#[derive(Clone)]
struct Walk {
    /// Each player's reach: the product of their own actions' frequencies.
    reach: Vec<Arc<Hands>>,
    /// `s(x)` of the players who folded without having put chips in (`None`: nobody yet).
    single: Option<Arc<Hands>>,
}

impl Walk {
    /// Past one action; the player `but` is not counted among the folders.
    fn step(&self, s: &Solver, index: usize, position: usize, but: Option<usize>) -> Walk {
        let node = &s.nodes[index];
        let NodeKind::Decision(d) = &node.kind else {
            unreachable!("a step starts at a decision")
        };
        let range = product(&self.reach[d.actor], &d.strategy[position]);
        let mut next = self.clone();
        if s.folds_at(index, position) && !node.players.contains(&d.actor) && but != Some(d.actor) {
            let model = FolderModel::new(&range);
            let above = self.single.as_deref();
            next.single = Some(Arc::new(
                (0..N)
                    .map(|x| above.map_or(1.0, |a| a[x]) * model.single(x))
                    .collect(),
            ));
        }
        next.reach[d.actor] = Arc::new(range);
        next
    }
}
