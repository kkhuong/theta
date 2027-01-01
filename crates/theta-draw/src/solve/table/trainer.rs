//! Counterfactual regret minimisation over whole ranges, sampled, for any number of players.

use super::super::error::SolveError;
use super::super::hand_buckets::{buckets, buckets_with, BadugiHandBuckets, Met, NEVER};
use super::super::pairs::Mix;
use super::super::ranges::{sample, times};
use super::super::tree::{skip_to, Act};
use super::spec::{after, bets, TableSpec, MAX_DRAW};
use super::strategy::{normalise, TableStrategy};
use super::view::{place, View};
use crate::hands::draw_value::Rng;
use crate::rules::{side_pots, BetAction, Hand, Street};
use crate::MAX_PLAYERS;
use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// How often, at least, each number of cards is tried when the trained player's own draw is sampled.
const DRAW_FLOOR: f32 = 0.3;
/// The chance that two random hands share no card: what a chip is worth, roughly, when one more range is dealt in.
const APART: f32 = 0.7187;

/// A running estimate and how often it was corrected. Kept in two bytes a number: any guess leaves the mean right,
/// and there are as many of them as of everything else together.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Guess {
    /// What the largest number stands for.
    pub scale: f32,
    pub value: Vec<i16>,
    pub seen: u32,
}

impl Guess {
    fn unit(&self) -> f32 {
        self.scale / f32::from(i16::MAX)
    }

    /// Move towards `new`. The strategy changes, so old values fade.
    fn learn(&mut self, new: &[f32]) {
        self.seen += 1;
        let rate = 1.0 / (self.seen as f32).min(10.0);
        let unit = self.unit();
        let old = self
            .value
            .iter()
            .map(|&x| f32::from(x) * unit)
            .chain(std::iter::repeat(0.0));
        let next: Vec<f32> = new
            .iter()
            .zip(old)
            .map(|(n, o)| o + rate * (n - o))
            .collect();
        self.scale = next.iter().fold(0.0, |m, x| x.abs().max(m));
        let to = if self.scale > 0.0 {
            f32::from(i16::MAX) / self.scale
        } else {
            0.0
        };
        self.value = next.iter().map(|x| (x * to) as i16).collect();
    }
}

/// What is known of one view.
#[derive(Clone, Default)]
pub(super) struct Row {
    pub(super) regrets: Vec<f32>,
    /// In twice the digits: after some ten million passes a single one is too small a part of them for an `f32`.
    pub(super) sums: Vec<f64>,
    /// What being here was lately worth to the player at each place of the view, in chips won from here on.
    pub(super) guess: [Guess; MAX_PLAYERS],
}

#[derive(Clone, Copy)]
pub(super) enum To {
    Regrets,
    Sums,
    Guess(usize),
}

/// What one walk learns about a view.
pub(super) struct Update {
    pub view: View,
    pub to: To,
    pub add: Vec<f32>,
}

/// An opponent's range, with what every bucket makes of it. Much of a walk asks that again and again.
pub(super) struct OpponentRange {
    pub weight: Vec<f32>,
    clear: OnceLock<Vec<f32>>,
    met: OnceLock<Met>,
}

impl OpponentRange {
    pub fn new(weight: Vec<f32>) -> Arc<OpponentRange> {
        Arc::new(OpponentRange {
            weight,
            clear: OnceLock::new(),
            met: OnceLock::new(),
        })
    }

    /// For each bucket, the weight that shares no card with it.
    pub fn clear(&self, buckets: &BadugiHandBuckets) -> &[f32] {
        self.met.get().map_or_else(
            || self.clear.get_or_init(|| buckets.clear(&self.weight)),
            |m| &m.all,
        )
    }

    fn met(&self, buckets: &BadugiHandBuckets) -> &Met {
        self.met.get_or_init(|| buckets.against(&self.weight))
    }
}

/// The ranges at a point of a walk. Each opponent's weighs 1 in all.
#[derive(Clone)]
pub(super) struct Ranges {
    pub seats: [Option<Arc<OpponentRange>>; MAX_PLAYERS],
    /// For each bucket, the chance that it shares no card with the players who folded.
    pub clear: Arc<Vec<f32>>,
}

impl Ranges {
    /// After `seat` acted and has `range` left. What it folded is out of the deck.
    pub fn with(
        &self,
        seat: usize,
        range: Vec<f32>,
        folded: bool,
        buckets: &BadugiHandBuckets,
    ) -> Ranges {
        let mut next = self.clone();
        if folded {
            let mut clear = buckets.clear(&range);
            mul(&mut clear, &self.clear);
            next.clear = Arc::new(clear);
            next.seats[seat] = None;
        } else {
            next.seats[seat] = Some(OpponentRange::new(range));
        }
        next
    }
}

/// What is known of every view, in parts that threads can write side by side.
pub(super) struct Rows(Vec<HashMap<View, Row>>);

const PARTS: usize = 64;

impl Rows {
    fn new() -> Self {
        Rows((0..PARTS).map(|_| HashMap::new()).collect())
    }

    fn part(view: &View) -> usize {
        (BuildHasherDefault::<Mix>::default().hash_one(view) >> 32) as usize % PARTS
    }

    pub fn get(&self, view: &View) -> Option<&Row> {
        self.0[Self::part(view)].get(view)
    }

    pub fn insert(&mut self, view: View, row: Row) {
        self.0[Self::part(&view)].insert(view, row);
    }

    pub fn len(&self) -> usize {
        self.0.iter().map(HashMap::len).sum()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&View, &Row)> {
        self.0.iter().flatten()
    }
}

/// What a walk learned, and how much it counts.
type Learned = (f32, Vec<Update>);

pub struct TableTrainer {
    pub(super) spec: TableSpec,
    pub(super) buckets: Arc<BadugiHandBuckets>,
    start: Hand,
    pub(super) rows: Rows,
    /// When set, only this seat learns, against a strategy that stays as it is.
    pub(super) against: Option<(usize, Arc<TableStrategy>)>,
    pub(super) rng: Rng,
    pub(super) iters: u64,
    /// A responder learns from this round on and plays the strategy itself before.
    from: Street,
}

impl TableTrainer {
    pub fn new(spec: TableSpec) -> Result<Self, SolveError> {
        if spec.max_draw as usize > MAX_DRAW {
            return Err(SolveError::DrawLimit(spec.max_draw));
        }
        let buckets = buckets(spec.max_draw);
        Self::with(spec, buckets)
    }

    pub(super) fn with(
        spec: TableSpec,
        buckets: Arc<BadugiHandBuckets>,
    ) -> Result<Self, SolveError> {
        let mut start = Hand::start(spec.setup.clone())?;
        skip_to(&mut start, spec.draws)?;
        if start.actor().is_none() {
            return Err(SolveError::NoDecision);
        }
        Ok(Self {
            buckets,
            start,
            rows: Rows::new(),
            against: None,
            rng: Rng::new(spec.seed),
            iters: 0,
            from: Street::PreDraw,
            spec,
        })
    }

    /// Trains `seat` alone against `strategy`, which the others play. What it then wins over `strategy` in that
    /// seat is at least how far `strategy` is from unbeatable there.
    pub fn responder(
        strategy: Arc<TableStrategy>,
        seat: usize,
        seed: u64,
    ) -> Result<Self, SolveError> {
        let mut t = Self::with(
            TableSpec {
                seed,
                ..strategy.spec.clone()
            },
            buckets_with(&strategy.labels),
        )?;
        t.against = Some((seat, strategy));
        Ok(t)
    }

    /// Has a responder play the strategy itself before `street`: what it then wins is lost from there on.
    pub fn respond_from(&mut self, street: Street) {
        self.from = street;
    }

    pub fn passes(&self) -> u64 {
        self.iters
    }

    pub fn spec(&self) -> &TableSpec {
        &self.spec
    }

    /// Groups of hands that share a strategy.
    pub fn hand_groups(&self) -> usize {
        self.buckets.len()
    }

    /// Views that training has reached.
    pub fn views(&self) -> usize {
        self.rows.len()
    }

    /// The strategy of a view, one row of buckets per action.
    fn policy(&self, view: &View, n: usize) -> Vec<f32> {
        let k = self.buckets.len();
        let count = view.draw.then(|| &self.buckets.count[view.left as usize]);
        let mut out = match self.rows.get(view) {
            Some(r) if !r.regrets.is_empty() => r.regrets.iter().map(|x| x.max(0.0)).collect(),
            _ => vec![0f32; n * k],
        };
        normalise(&mut out, n, k, count.map(|c| &c[..]));
        out
    }

    /// Chips from here on, for every bucket of the player at place `p` of the view, per unit of the opponents' ranges. None until someone came by.
    fn guess(&self, view: &View, p: usize) -> Option<&Guess> {
        self.rows
            .get(view)
            .map(|r| &r.guess[p])
            .filter(|g| g.seen > 0)
    }

    /// What the chips `p` has put in so far weigh in a value: guesses leave them out, so that pots of different
    /// histories can share one.
    fn paid(&self, h: &Hand, p: usize) -> f32 {
        h.contrib(p) as f32 * APART.powi(h.n() as i32 - 1)
    }

    /// For every bucket of `p`: the chips it nets once `h` is over, or `p` is out of it.
    pub(super) fn settle(&self, h: &Hand, p: usize, r: &Ranges) -> Vec<f32> {
        let paid = h.contrib(p) as f32;
        let others = || {
            r.seats
                .iter()
                .enumerate()
                .filter_map(|(s, x)| Some((s, x.as_ref()?)))
        };
        if h.folded(p) || others().next().is_none() {
            let net = if h.folded(p) {
                -paid
            } else {
                h.pot() as f32 - paid
            };
            let mut out = times(&r.clear, net);
            others().for_each(|(_, x)| mul(&mut out, x.clear(&self.buckets)));
            return out;
        }
        let met: Vec<(usize, &Met)> = others().map(|(s, x)| (s, x.met(&self.buckets))).collect();
        let mut out = vec![-paid; self.buckets.len()];
        met.iter().for_each(|(_, m)| mul(&mut out, &m.all));
        let (contrib, folded): (Vec<u32>, Vec<bool>) =
            (0..h.n()).map(|s| (h.contrib(s), h.folded(s))).unzip();
        for (chips, who) in side_pots(&contrib, &folded)
            .into_iter()
            .filter(|x| x.1.contains(&p))
        {
            // `ties[j]`: for each bucket, the chance to beat everyone in the pot but `j` who tie.
            let mut ties = vec![vec![1f32; self.buckets.len()]];
            for (s, m) in &met {
                if !who.contains(s) {
                    ties.iter_mut().for_each(|t| mul(t, &m.all));
                    continue;
                }
                ties.push(vec![0f32; self.buckets.len()]);
                for j in (0..ties.len()).rev() {
                    mul(&mut ties[j], &m.win);
                    if let Some([less, t]) = j.checked_sub(1).and_then(|i| ties.get_mut(i..=j)) {
                        t.iter_mut()
                            .zip(less)
                            .zip(&m.tie)
                            .for_each(|((t, l), x)| *t += *l * x);
                    }
                }
            }
            for (j, t) in ties.iter().enumerate() {
                let share = chips as f32 / (j + 1) as f32;
                out.iter_mut().zip(t).for_each(|(o, t)| *o += share * t);
            }
        }
        mul(&mut out, &r.clear);
        out
    }

    /// Note what `h` was worth to every bucket of `p`.
    fn learn(&self, h: &Hand, p: usize, v: &[f32], out: &mut Vec<Update>) {
        if let Some(view) = View::of(h, &self.spec) {
            let paid = self.paid(h, p);
            let place = place(h, &self.spec, p);
            out.push(Update {
                view,
                to: To::Guess(place),
                add: v.iter().map(|x| x + paid).collect(),
            });
        }
    }

    /// Add `m` times the guessed worth of `h` to `v`.
    fn add_guess(&self, v: &mut [f32], h: &Hand, p: usize, m: f32) {
        let Some(g) = View::of(h, &self.spec).and_then(|w| self.guess(&w, place(h, &self.spec, p)))
        else {
            return;
        };
        let paid = self.paid(h, p);
        let unit = g.unit();
        v.iter_mut()
            .zip(&g.value)
            .for_each(|(v, &g)| *v += m * (f32::from(g) * unit - paid));
    }

    /// Value of every bucket of `p`, in net chips of the whole hand.
    fn walk(
        &self,
        h: &Hand,
        p: usize,
        r: &Ranges,
        rng: &mut Rng,
        out: &mut Vec<Update>,
    ) -> Vec<f32> {
        let Some(view) = View::of(h, &self.spec).filter(|_| !h.folded(p)) else {
            return self.settle(h, p, r);
        };
        let actor = h.actor().expect("a view has an actor");
        let bets = bets(h, &self.spec);
        if actor == p {
            self.own(h, view, &bets, p, r, rng, out)
        } else {
            self.other(h, view, &bets, actor, p, r, rng, out)
        }
    }

    /// An opponent's decision: answers that end the hand are added up, one of the others is followed.
    #[allow(clippy::too_many_arguments)]
    fn other(
        &self,
        h: &Hand,
        view: View,
        bets: &[BetAction],
        actor: usize,
        p: usize,
        r: &Ranges,
        rng: &mut Rng,
        out: &mut Vec<Update>,
    ) -> Vec<f32> {
        let k = self.buckets.len();
        let n = if view.draw { 2 } else { bets.len() };
        let range = r.seats[actor].clone().expect("the actor has a range");
        let mut took = match &self.against {
            Some((_, s)) => s.rows_of(&view, n, &self.buckets),
            None => self.policy(&view, n),
        };
        for a in 0..n {
            took[a * k..(a + 1) * k]
                .iter_mut()
                .zip(&range.weight)
                .for_each(|(x, r)| *x *= r);
        }
        // The next hand and the part of the range that goes there, for each bet or number of cards.
        let parts: Vec<(Hand, Vec<f32>)> = if view.draw {
            (0..=self.spec.max_draw)
                .map(|c| (after(h, Act::Draw(c)), c))
                .map(|(x, c)| (x, self.buckets.sent(&took, view.left as usize, c)))
                .collect()
        } else {
            bets.iter()
                .enumerate()
                .map(|(a, &b)| (after(h, Act::Bet(b)), took[a * k..(a + 1) * k].to_vec()))
                .collect()
        };
        if self.against.is_none() {
            out.push(Update {
                view,
                to: To::Sums,
                add: took,
            });
        }
        let to = |x: &Hand, part: Vec<f32>| r.with(actor, part, x.folded(actor), &self.buckets);
        let mut mass: Vec<f32> = parts.iter().map(|x| x.1.iter().sum()).collect();
        let mut base = vec![0f32; k];
        let mut stop = 0.0;
        for (a, ((x, part), m)) in parts
            .iter()
            .zip(&mut mass)
            .enumerate()
            .filter(|x| *x.1 .1 > NEVER)
        {
            if x.actor().is_none() {
                // With everyone all in, the last draw ends the hand.
                let next = to(
                    x,
                    if view.draw {
                        self.buckets.replaced(part, view.left as usize, a as u8)
                    } else {
                        part.to_vec()
                    },
                );
                let mut v = self.settle(x, p, &next);
                if view.draw && a > 0 {
                    self.buckets.still_held(
                        &mut v,
                        &self.buckets.clear(part),
                        next.seats[actor]
                            .as_ref()
                            .expect("still in")
                            .clear(&self.buckets),
                    );
                }
                v.iter().zip(&mut base).for_each(|(v, b)| *b += v);
                stop += std::mem::take(m);
            }
        }
        mass.push(stop);
        let (c, _) = sample(rng, &mass, 0.0);
        for (a, (x, _)) in parts.iter().enumerate().filter(|x| mass[x.0] > NEVER) {
            self.add_guess(
                &mut base,
                x,
                p,
                mass[a]
                    - if a == c {
                        mass.iter().sum::<f32>()
                    } else {
                        0.0
                    },
            );
        }
        let Some((x, part)) = parts.into_iter().nth(c) else {
            return base;
        };
        let m = mass[c];
        let part = part
            .iter()
            .map(|x| if *x > NEVER { x / m } else { 0.0 })
            .collect::<Vec<_>>();
        let v = if view.draw && c > 0 {
            let next = to(
                &x,
                self.buckets.replaced(&part, view.left as usize, c as u8),
            );
            let mut v = self.walk(&x, p, &next, rng, out);
            self.buckets.still_held(
                &mut v,
                &self.buckets.clear(&part),
                next.seats[actor]
                    .as_ref()
                    .expect("still in")
                    .clear(&self.buckets),
            );
            v
        } else {
            self.walk(&x, p, &to(&x, part), rng, out)
        };
        self.learn(&x, p, &v, out);
        let all: f32 = mass.iter().sum();
        base.iter_mut().zip(&v).for_each(|(b, v)| *b += all * v);
        base
    }

    /// The trained player's decision: every bet, and every draw or a sampled one.
    #[allow(clippy::too_many_arguments)]
    fn own(
        &self,
        h: &Hand,
        view: View,
        bets: &[BetAction],
        p: usize,
        r: &Ranges,
        rng: &mut Rng,
        out: &mut Vec<Update>,
    ) -> Vec<f32> {
        let k = self.buckets.len();
        let n = if view.draw { 2 } else { bets.len() };
        // Before its round a responder plays what the others know it to play, and learns nothing.
        let fixed = self
            .against
            .as_ref()
            .filter(|_| h.street().index() < self.from.index());
        let sig = match fixed {
            Some((_, s)) => s.rows_of(&view, n, &self.buckets),
            None => self.policy(&view, n),
        };
        let mut v = vec![0f32; n * k];
        if view.draw {
            let left = view.left as usize;
            let counts = &self.buckets.count[left];
            // For each bucket, the chance to share no card with anyone.
            let mut clear = r.clear.to_vec();
            r.seats
                .iter()
                .flatten()
                .for_each(|x| mul(&mut clear, x.clear(&self.buckets)));
            let only = (self.spec.sample_draws_from > 0
                && view.left >= self.spec.sample_draws_from)
                .then(|| {
                    let mut mass = [0f32; MAX_DRAW + 1];
                    for i in 0..k {
                        mass[0] += self.buckets.share[i] * sig[i];
                        mass[counts[i] as usize] += self.buckets.share[i] * sig[k + i];
                    }
                    sample(rng, &mass[..=self.spec.max_draw as usize], DRAW_FLOOR)
                });
            for c in 0..=self.spec.max_draw {
                let x = after(h, Act::Draw(c));
                let w = match only {
                    None => self.walk(&x, p, r, rng, out),
                    Some((o, q)) => {
                        let hit = o == c as usize;
                        let mut w = vec![0f32; k];
                        self.add_guess(&mut w, &x, p, if hit { 1.0 - 1.0 / q } else { 1.0 });
                        if hit {
                            let got = self.walk(&x, p, r, rng, out);
                            self.learn(&x, p, &got, out);
                            w.iter_mut().zip(&got).for_each(|(w, g)| *w += g / q);
                        }
                        w
                    }
                };
                if c == 0 {
                    v[..k].copy_from_slice(&w);
                    continue;
                }
                self.buckets.before_draw(&mut v[k..], left, c, &w, &clear);
            }
        } else {
            for (a, &b) in bets.iter().enumerate() {
                v[a * k..(a + 1) * k].copy_from_slice(&self.walk(
                    &after(h, Act::Bet(b)),
                    p,
                    r,
                    rng,
                    out,
                ));
            }
        }
        let mut ev = vec![0f32; k];
        for a in 0..n {
            for ((e, s), v) in ev.iter_mut().zip(&sig[a * k..]).zip(&v[a * k..]) {
                *e += s * v;
            }
        }
        for a in 0..n {
            v[a * k..(a + 1) * k]
                .iter_mut()
                .zip(&ev)
                .for_each(|(v, e)| *v -= e);
        }
        if view.draw {
            (0..k)
                .filter(|&i| self.buckets.count[view.left as usize][i] == 0)
                .for_each(|i| v[k + i] = 0.0);
        }
        if fixed.is_some() {
            return ev;
        }
        out.push(Update {
            view,
            to: To::Regrets,
            add: v,
        });
        if self.against.is_some() {
            out.push(Update {
                view,
                to: To::Sums,
                add: sig,
            });
        }
        ev
    }

    /// Run `passes` passes, each training every seat once. The result does not depend on `threads`.
    pub fn train(&mut self, passes: u64, threads: usize) {
        let end = self.iters + passes;
        while self.iters < end {
            let b = self.spec.batch.max(1).min(end - self.iters) as usize;
            let learners: Vec<usize> = (0..self.start.n())
                .filter(|&p| self.against.as_ref().is_none_or(|a| a.0 == p))
                .collect();
            let seeds: Vec<u64> = (0..b * learners.len()).map(|_| self.rng.next()).collect();
            let this = &*self;
            let share = this.buckets.share.clone();
            let walk = |x: usize| -> Learned {
                let (j, p) = (x / learners.len(), learners[x % learners.len()]);
                let share = OpponentRange::new(share.clone());
                let seats = std::array::from_fn(|s| {
                    (s < this.start.n() && s != p && !this.start.folded(s)).then(|| share.clone())
                });
                let mut out = Vec::new();
                this.walk(
                    &this.start,
                    p,
                    &Ranges {
                        seats,
                        clear: Arc::new(vec![1f32; this.buckets.len()]),
                    },
                    &mut Rng::new(seeds[x]),
                    &mut out,
                );
                // Later passes know more, so they count more.
                ((this.iters + j as u64 + 1) as f32, out)
            };
            let next = AtomicUsize::new(0);
            let take = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&x| x < seeds.len());
            let mut got: Vec<(usize, Learned)> = on_threads(threads.min(seeds.len()), || {
                std::iter::from_fn(take)
                    .map(|x| (x, walk(x)))
                    .collect::<Vec<_>>()
            });
            got.sort_unstable_by_key(|x| x.0);
            // Each part of the rows is written by one thread, in the order of the walks.
            let mut by_part: Vec<Vec<(f32, Update)>> = (0..PARTS).map(|_| Vec::new()).collect();
            for (_, (w, updates)) in got {
                updates
                    .into_iter()
                    .for_each(|u| by_part[Rows::part(&u.view)].push((w, u)));
            }
            let work: Vec<_> = self
                .rows
                .0
                .iter_mut()
                .zip(by_part)
                .map(|x| Mutex::new(Some(x)))
                .collect();
            let next = AtomicUsize::new(0);
            on_threads(threads.min(PARTS), || {
                while let Some(x) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some((rows, updates)) =
                        x.lock().unwrap_or_else(|e| e.into_inner()).take()
                    {
                        updates.into_iter().for_each(|(w, u)| add(rows, u, w));
                    }
                }
                Vec::<()>::new()
            });
            self.iters += b as u64;
        }
    }

    /// The average strategy so far.
    pub fn strategy(&self) -> TableStrategy {
        let played = self.rows.iter().filter(|r| !r.1.sums.is_empty());
        let sums = played.map(|(view, row)| (*view, &row.sums[..]));
        TableStrategy::of_sums(&self.spec, &self.buckets.labels, self.iters, sums)
    }
}

pub(super) fn mul(a: &mut [f32], b: &[f32]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a *= b);
}

pub(super) fn add(rows: &mut HashMap<View, Row>, u: Update, w: f32) {
    let row = rows.entry(u.view).or_default();
    let to = match u.to {
        To::Guess(p) => return row.guess[p].learn(&u.add),
        To::Regrets => &mut row.regrets,
        To::Sums => {
            row.sums.resize(u.add.len(), 0.0);
            return row
                .sums
                .iter_mut()
                .zip(&u.add)
                .for_each(|(x, y)| *x += f64::from(w * y));
        }
    };
    to.resize(u.add.len(), 0.0);
    to.iter_mut().zip(&u.add).for_each(|(x, y)| *x += w * y);
}

/// Everything `work` gives on `threads` threads.
fn on_threads<T: Send>(threads: usize, work: impl Fn() -> Vec<T> + Sync) -> Vec<T> {
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads.max(1)).map(|_| sc.spawn(&work)).collect();
        hs.into_iter()
            .flat_map(|h| h.join().expect("table trainer thread"))
            .collect()
    })
}
