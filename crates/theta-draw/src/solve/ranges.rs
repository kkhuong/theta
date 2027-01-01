//! Trains a [`Sampler`]'s strategy with whole ranges instead of one dealt pair.
//!
//! Hands are grouped into kinds: the same live cards (ranks) and the same number of cards
//! thrown by the draw offered beside standing pat. A walk carries the opponent's range over
//! kinds and returns a value for every kind of the trained player. The trained player tries
//! every bet; the opponent's action, and the trained player's draw before the last one, are
//! sampled for the whole range at once.
//!
//! Approximations beyond the sampler's own: suits and dead cards are averaged within a kind,
//! and card removal is applied to the final hands only.

use super::error::SolveError;
use super::pairs::{pick, second_choice, Deals, Grouping, Menu, Sampler, SamplerSpec};
use super::strategy::{Strategy, Trainer};
use super::tree::Node;
use crate::hands::classes::Classes;
use crate::hands::draw_value::{par_fill, Rng};
use crate::hands::{combo_index, combos};
use theta_cards::cards::Card;
use std::sync::{Arc, Mutex};

/// Factors kept of the table of card clashes. 96 follow the table seven times as closely and grade no better
/// (results/badugi_ranges_2026-12-31), so the fewer, faster ones stay.
const RANK: usize = 32;

/// A hand this unlikely is dropped from a range. Kept, its weight would shrink into numbers a processor
/// handles some thirty times slower.
const NEVER: f32 = 1e-15;

/// Groups of hands that share every row, and what the solver needs to know about them.
pub(crate) struct Kinds {
    /// Kind of each hand.
    pub of: Vec<u16>,
    /// Share of random hands in each kind.
    share: Vec<f32>,
    runs: Vec<Run>,
    /// Cards thrown by the draw beside standing pat, per draws left; 0 when there is none.
    count: [Vec<u8>; 4],
    /// Chance that hands of two kinds share no card, as `RANK` factors per kind: the sum of
    /// `left[i] * right[j]` over the factors.
    left: Vec<[f32; RANK]>,
    right: Vec<[f32; RANK]>,
    /// Per draws left, the kinds that draw leads to, for every kind.
    draws: [Vec<Vec<(u16, f32)>>; 4],
}

/// Neighbouring kinds, weakest first: either all of one showdown strength, or each alone at its own.
struct Run {
    kinds: std::ops::Range<usize>,
    tied: bool,
}

fn runs(key: &[u32]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut at = 0;
    for g in key.chunk_by(|a, b| a == b) {
        let kinds = at..at + g.len();
        at = kinds.end;
        match out.last_mut() {
            Some(r) if !r.tied && g.len() == 1 => r.kinds.end = at,
            _ => out.push(Run { kinds, tied: g.len() > 1 }),
        }
    }
    out
}

impl Kinds {
    #[cfg(test)]
    fn meet(&self, i: usize, j: usize) -> f32 {
        self.left[i].iter().zip(&self.right[j]).map(|(x, y)| x * y).sum()
    }

    pub fn len(&self) -> usize {
        self.share.len()
    }

    pub fn new(max_draw: u8) -> Kinds {
        let all = combos();
        let cl = Classes::get();
        let second: Vec<[u8; 4]> = par_fill(cl.count(), [0u8; 4], |k| {
            let i = cl.rep[k] as usize;
            [0, 1, 2, 3].map(|left| if left == 0 { 0 } else { second_choice(i, left, max_draw) })
        });
        let label = |k: usize| (all[cl.rep[k] as usize].key, second[k].map(|m| m.count_ones() as u8));
        // Weakest first, so a kind's number grows with its strength.
        let mut labels: Vec<_> = (0..cl.count()).map(label).collect();
        labels.sort_unstable();
        labels.dedup();
        let of_class: Vec<u16> = (0..cl.count()).map(|k| labels.binary_search(&label(k)).unwrap() as u16).collect();
        let of = cl.spread(&of_class);
        let n = labels.len();
        let mut size = vec![0f64; n];
        of.iter().for_each(|&k| size[k as usize] += 1.0);

        // Suit twins meet a whole kind equally often, so one hand per class is enough.
        let meets: Vec<Vec<u32>> = par_fill(cl.count(), Vec::new(), |k| {
            let m = all[cl.rep[k] as usize].mask;
            let mut c = vec![0u32; n];
            for (h, &j) in all.iter().zip(&of) {
                c[j as usize] += u32::from(h.mask & m == 0);
            }
            c
        });
        let mut meet = vec![0f64; n * n];
        for (k, c) in meets.iter().enumerate() {
            let i = of_class[k] as usize;
            for (x, &c) in meet[i * n..(i + 1) * n].iter_mut().zip(c) {
                *x += cl.size[k] as f64 * c as f64;
            }
        }
        let meet: Vec<f64> = (0..n * n).map(|x| meet[x] / (size[x / n] * size[x % n])).collect();
        let (left, right) = factor(&meet, n);

        let draws = [0usize, 1, 2, 3].map(|left| {
            if left == 0 {
                return vec![];
            }
            let rows: Vec<Vec<(u16, f32)>> = par_fill(cl.count(), Vec::new(), |k| after_draw(all[cl.rep[k] as usize].cards, second[k][left], &of, n));
            let mut dense = vec![vec![0f64; n]; n];
            for (k, r) in rows.iter().enumerate() {
                let i = of_class[k] as usize;
                for &(j, p) in r {
                    dense[i][j as usize] += p as f64 * cl.size[k] as f64 / size[i];
                }
            }
            dense.iter().map(|r| r.iter().enumerate().filter(|x| *x.1 > 0.0).map(|(j, &p)| (j as u16, p as f32)).collect()).collect()
        });
        Kinds {
            share: size.iter().map(|x| (x / all.len() as f64) as f32).collect(),
            runs: runs(&labels.iter().map(|l| l.0).collect::<Vec<_>>()),
            count: [0, 1, 2, 3].map(|left| labels.iter().map(|l| l.1[left]).collect()),
            of,
            left,
            right,
            draws,
        }
    }
}

/// The closest product of two thin tables to the symmetric `n` by `n` table `m`.
fn factor(m: &[f64], n: usize) -> (Vec<[f32; RANK]>, Vec<[f32; RANK]>) {
    let times = |q: &[[f64; RANK]]| -> Vec<[f64; RANK]> {
        par_fill(n, [0f64; RANK], |i| {
            let mut out = [0f64; RANK];
            for (x, row) in m[i * n..(i + 1) * n].iter().zip(q) {
                out.iter_mut().zip(row).for_each(|(o, y)| *o += x * y);
            }
            out
        })
    };
    let mut rng = Rng::new(1);
    let mut q: Vec<[f64; RANK]> = (0..n).map(|_| [0; RANK].map(|_| rng.unit() - 0.5)).collect();
    for _ in 0..30 {
        // Repeated multiplication turns the columns towards the directions that matter most.
        q = times(&q);
        for c in 0..RANK {
            for _ in 0..2 {
                for b in 0..c {
                    let d: f64 = q.iter().map(|r| r[b] * r[c]).sum();
                    q.iter_mut().for_each(|r| r[c] -= d * r[b]);
                }
            }
            let len = q.iter().map(|r| r[c] * r[c]).sum::<f64>().sqrt().max(1e-300);
            q.iter_mut().for_each(|r| r[c] /= len);
        }
    }
    let single = |v: &[[f64; RANK]]| v.iter().map(|r| r.map(|x| x as f32)).collect();
    (single(&times(&q)), single(&q))
}

/// Chance of each kind after throwing `mask` from `hole`, every replacement counted.
fn after_draw(hole: [Card; 4], mask: u8, of: &[u16], n: usize) -> Vec<(u16, f32)> {
    let slots: Vec<usize> = (0..4).filter(|i| mask & (1 << i) != 0).collect();
    let live: Vec<Card> = (0..52).filter(|c| !hole.contains(c)).collect();
    let mut hits = vec![0u32; n];
    fn fill(x: &mut [Card; 4], slots: &[usize], live: &[Card], hit: &mut impl FnMut([Card; 4])) {
        let Some((&s, rest)) = slots.split_first() else { return hit(*x) };
        for (i, &c) in live.iter().enumerate() {
            x[s] = c;
            fill(x, rest, &live[i + 1..], hit);
        }
    }
    let mut total = 0u32;
    fill(&mut hole.clone(), &slots, &live, &mut |x| {
        hits[of[combo_index(x)] as usize] += 1;
        total += 1;
    });
    hits.iter().enumerate().filter(|x| *x.1 > 0).map(|(j, &c)| (j as u16, c as f32 / total as f32)).collect()
}

enum End {
    Fixed(f32),
    Shown(f32),
}

/// Regrets then strategy sums of one decision, one row of kinds per action.
type Rows = Vec<f32>;

/// What one walk learns about a node.
struct Update {
    node: u32,
    to: To,
    add: Vec<f32>,
}

#[derive(Clone, Copy)]
enum To {
    Regrets,
    Sums,
    /// What the node is worth to this player, per unit of the opponent's range.
    Guess(usize),
}

/// A running estimate and how often it was corrected.
#[derive(Clone, Default)]
pub(super) struct Guess {
    pub(super) value: Vec<f32>,
    pub(super) seen: u32,
}

/// A solve over ranges. [`Trainer::strategy`] hands its strategy to an ordinary [`Sampler`].
pub struct RangeTrainer {
    pub(super) s: Sampler,
    pub(super) kinds: Arc<Kinds>,
    pub(super) rows: Vec<Rows>,
    /// Per node, what it was lately worth to each player. A sampled branch only corrects this, so that
    /// a rare branch does not swing every value when its turn comes. Any guess leaves the mean right.
    pub(super) guess: Vec<[Guess; 2]>,
    pub(super) iters: u64,
}

impl RangeTrainer {
    pub fn new(mut spec: SamplerSpec) -> Result<Self, SolveError> {
        if !matches!(spec.deals, Deals::Random) || spec.deck.len() != 52 || spec.menu != Menu::Two || !spec.tie_twins {
            return Err(SolveError::RangeTrainingNeeds);
        }
        let kinds = kinds(spec.max_draw);
        spec.cuts.groups = Grouping::Kinds;
        let mut s = Sampler::new(spec)?;
        s.g.tree.grow_all()?;
        let rows = vec![Vec::new(); s.g.tree.nodes.len()];
        let guess = vec![Default::default(); rows.len()];
        Ok(Self { s, kinds, rows, guess, iters: 0 })
    }

    fn actions(&self, node: usize) -> usize {
        match &self.s.g.tree.nodes[node] {
            Node::Decide { bets, .. } if bets.is_empty() => 2,
            Node::Decide { bets, .. } => bets.len(),
            Node::End(_) => 0,
        }
    }

    /// Strategy of every kind, one row per action. At a draw action 0 stands pat and action 1 is the
    /// kind's draw, if it has one.
    fn policy(&self, node: usize) -> Vec<f32> {
        let (n, k) = (self.actions(node), self.kinds.len());
        let draw = self.draw_left(node);
        let mut out = vec![0f32; n * k];
        let r = &self.rows[node];
        if !r.is_empty() {
            for (o, &x) in out.iter_mut().zip(&r[..n * k]) {
                *o = x.max(0.0);
            }
        }
        let mut sum = vec![0f32; k];
        for a in 0..n {
            sum.iter_mut().zip(&out[a * k..]).for_each(|(s, x)| *s += x);
        }
        for i in 0..k {
            let choices = if draw.is_some_and(|l| self.kinds.count[l][i] == 0) { 1 } else { n };
            for a in 0..n {
                let x = &mut out[a * k + i];
                *x = if sum[i] > 0.0 { *x / sum[i] } else if a < choices { 1.0 / choices as f32 } else { 0.0 };
            }
        }
        out
    }

    /// Draws left at a draw decision.
    fn draw_left(&self, node: usize) -> Option<usize> {
        match &self.s.g.tree.nodes[node] {
            Node::Decide { bets, .. } if bets.is_empty() => Some(self.s.g.tree.shapes[node].left as usize),
            _ => None,
        }
    }

    fn child(&self, node: usize, c: usize) -> usize {
        match &self.s.g.tree.nodes[node] {
            Node::Decide { children, .. } => children[c].expect("tree grown"),
            Node::End(_) => unreachable!(),
        }
    }

    /// The part of a range that throws `count` cards, after the replacements.
    fn drawn(&self, r: &[f32], sig: &[f32], left: usize, count: u8) -> Vec<f32> {
        let k = self.kinds.len();
        if count == 0 {
            return r.iter().zip(sig).map(|(r, s)| r * s).collect();
        }
        let mut out = vec![0f32; k];
        for i in 0..k {
            let w = r[i] * sig[k + i];
            if w > 0.0 && self.kinds.count[left][i] == count {
                for &(j, p) in &self.kinds.draws[left][i] {
                    out[j as usize] += w * p;
                }
            }
        }
        out
    }

    /// For every kind: what it nets against the part `fixed` of a range, whose chips change hands without a
    /// showdown, plus what it nets from the part `shown`, each already times the chips won.
    fn settle(&self, fixed: Option<&[f32]>, shown: Option<&[f32]>) -> Vec<f32> {
        let kd = &self.kinds;
        let mut out = vec![0f32; kd.len()];
        let base = fixed.map_or([0f32; RANK], |r| total(r, &kd.right));
        let Some(shown) = shown else {
            against_all(&base, &kd.left, &mut out);
            return out;
        };
        // Weaker kinds come first: start by losing to everything, and win each strength once passed.
        let mut w = total(shown, &kd.right);
        w.iter_mut().zip(&base).for_each(|(w, b)| *w = b - *w);
        for run in &kd.runs {
            let at = run.kinds.clone();
            if run.tied {
                let gain = total(&shown[at.clone()], &kd.right[at.clone()]);
                w.iter_mut().zip(&gain).for_each(|(w, g)| *w += g);
                against_all(&w, &kd.left[at.clone()], &mut out[at]);
                w.iter_mut().zip(&gain).for_each(|(w, g)| *w += g);
            } else {
                sweep(&mut w, &shown[at.clone()], &kd.right[at.clone()], &kd.left[at.clone()], &mut out[at]);
            }
        }
        out
    }

    /// How the hand ends at `node`: chips to `p` without a showdown, or chips to the winner.
    fn over(&self, node: usize, p: usize) -> Option<End> {
        let Node::End(pay) = &self.s.g.tree.nodes[node] else { return None };
        let sign = if p == 0 { 1.0 } else { -1.0 };
        Some(if pay[0] == pay[2] { End::Fixed(sign * pay[0] as f32) } else { End::Shown(pay[2] as f32) })
    }

    /// Add `m` times the guess for `node` to `v`.
    fn add_guess(&self, v: &mut [f32], node: usize, p: usize, m: f32) {
        v.iter_mut().zip(&self.guess[node][p].value).for_each(|(v, g)| *v += m * g);
    }

    fn learn(&self, node: usize, p: usize, v: &[f32], weight: f32, out: &mut Vec<Update>) {
        if weight > NEVER && self.over(node, p).is_none() {
            out.push(Update { node: node as u32, to: To::Guess(p), add: times(v, 1.0 / weight) });
        }
    }

    /// Value of every kind of `p` against the range `opp`, in chips times the range's weight.
    fn walk(&self, node: usize, p: usize, opp: &[f32], rng: &mut Rng, out: &mut Vec<Update>) -> Vec<f32> {
        match self.over(node, p) {
            Some(End::Fixed(x)) => return self.settle(Some(&times(opp, x)), None),
            Some(End::Shown(x)) => return self.settle(None, Some(&times(opp, x))),
            None => {}
        }
        let k = self.kinds.len();
        let n = self.actions(node);
        let sig = self.policy(node);
        let draw = self.draw_left(node);
        let most = self.s.g.spec.max_draw.min(3) as usize;
        if self.s.g.actor(node) != p {
            let mut add = sig.clone();
            for a in 0..n {
                add[a * k..(a + 1) * k].iter_mut().zip(opp).for_each(|(x, r)| *x *= r);
            }
            // How much of the range takes each action.
            let mut mass = [0f32; 5];
            if let Some(left) = draw {
                mass[0] = add[..k].iter().sum();
                for i in 0..k {
                    mass[self.kinds.count[left][i] as usize] += add[k + i];
                }
            } else {
                for a in 0..n {
                    mass[a] = add[a * k..(a + 1) * k].iter().sum();
                }
            }
            out.push(Update { node: node as u32, to: To::Sums, add });
            // Answers that end the hand are added up. The others are followed as often as they happen.
            let mut ended = None;
            if draw.is_none() {
                let (mut fixed, mut shown, mut stop) = (None, None, 0.0);
                for a in 0..n {
                    let part = |x| Some(opp.iter().zip(&sig[a * k..]).map(|(r, s)| if r * s > NEVER { r * s * x } else { 0.0 }).collect::<Vec<f32>>());
                    match self.over(self.child(node, a), p) {
                        Some(End::Fixed(x)) => fixed = part(x),
                        Some(End::Shown(x)) => shown = part(x),
                        None => continue,
                    }
                    stop += std::mem::take(&mut mass[a]);
                }
                if fixed.is_some() || shown.is_some() {
                    let v = self.settle(fixed.as_deref(), shown.as_deref());
                    mass[n] = stop;
                    ended = Some(v);
                }
            }
            let (c, q) = sample(rng, &mass, 0.0);
            // The guessed worth of every answer that goes on, before the sampled one corrects it.
            let mut base = ended.unwrap_or_else(|| vec![0f32; k]);
            let stops = draw.is_none() && c == n;
            let on = if draw.is_some() { most + 1 } else { n };
            for a in (0..on).filter(|&a| mass[a] > 0.0) {
                let m = mass[a] - if !stops && a == c { mass[a] / q } else { 0.0 };
                self.add_guess(&mut base, self.child(node, a), p, m);
            }
            if stops {
                return base;
            }
            let mut r = match draw {
                Some(left) => self.drawn(opp, &sig, left, c as u8),
                None => opp.iter().zip(&sig[c * k..]).map(|(r, s)| r * s).collect(),
            };
            r.iter_mut().for_each(|x| *x = if *x > NEVER { *x / q } else { 0.0 });
            let v = self.walk(self.child(node, c), p, &r, rng, out);
            self.learn(self.child(node, c), p, &v, mass[c] / q, out);
            base.iter_mut().zip(&v).for_each(|(b, v)| *b += v);
            return base;
        }
        let mut v = vec![0f32; n * k];
        if let Some(left) = draw {
            let counts = &self.kinds.count[left];
            let sampled = self.s.g.spec.cuts.sample_draws_from;
            let mut only = None;
            if sampled > 0 && left >= sampled as usize {
                // One number of cards for the whole range, as often as the range would pick it.
                let mut mass = [0f32; 5];
                for i in 0..k {
                    mass[0] += self.kinds.share[i] * sig[i];
                    mass[counts[i] as usize] += self.kinds.share[i] * sig[k + i];
                }
                only = Some(sample(rng, &mass[..most + 1], 0.3));
            }
            let weight: f32 = if only.is_some() { opp.iter().sum() } else { 0.0 };
            for c in 0..=most {
                let child = self.child(node, c);
                let w = match only {
                    None => self.walk(child, p, opp, rng, out),
                    Some((o, q)) => {
                        let hit = o == c;
                        let mut w = vec![0f32; k];
                        self.add_guess(&mut w, child, p, if hit { weight - weight / q } else { weight });
                        if hit {
                            let got = self.walk(child, p, opp, rng, out);
                            self.learn(child, p, &got, weight, out);
                            w.iter_mut().zip(&got).for_each(|(w, g)| *w += g / q);
                        }
                        w
                    }
                };
                if c == 0 {
                    v[..k].iter_mut().zip(&w).for_each(|(v, w)| *v = *w);
                    continue;
                }
                for i in (0..k).filter(|&i| counts[i] as usize == c) {
                    v[k + i] = self.kinds.draws[left][i].iter().map(|&(j, p)| p * w[j as usize]).sum::<f32>();
                }
            }
        } else {
            for a in 0..n {
                let w = self.walk(self.child(node, a), p, opp, rng, out);
                v[a * k..(a + 1) * k].copy_from_slice(&w);
            }
        }
        let mut ev = vec![0f32; k];
        for a in 0..n {
            for i in 0..k {
                ev[i] += sig[a * k + i] * v[a * k + i];
            }
        }
        for a in 0..n {
            for i in 0..k {
                v[a * k + i] -= ev[i];
            }
        }
        if let Some(left) = draw {
            (0..k).filter(|&i| self.kinds.count[left][i] == 0).for_each(|i| v[k + i] = 0.0);
        }
        out.push(Update { node: node as u32, to: To::Regrets, add: v });
        ev
    }

    /// Run `times` iterations, `batch` at a time. Walks of a batch read the same table, and their updates
    /// are added in order, so the result depends on `batch` and not on `threads`.
    pub fn iterate(&mut self, times: u64, batch: usize, threads: usize) {
        let mut done = 0;
        while done < times {
            let b = (batch.max(1) as u64).min(times - done) as usize;
            let seeds: Vec<u64> = (0..b).map(|_| self.s.rng.next()).collect();
            let one = |j: usize| {
                let mut out = Vec::new();
                let mut rng = Rng::new(seeds[j]);
                for p in 0..2 {
                    self.walk(0, p, &self.kinds.share, &mut rng, &mut out);
                }
                out
            };
            let next = std::sync::atomic::AtomicUsize::new(0);
            let mut got: Vec<(usize, Vec<Update>)> = std::thread::scope(|sc| {
                let hs: Vec<_> = (0..threads.clamp(1, b))
                    .map(|_| {
                        sc.spawn(|| {
                            let mut mine = Vec::new();
                            loop {
                                let j = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                if j >= b {
                                    return mine;
                                }
                                mine.push((j, one(j)));
                            }
                        })
                    })
                    .collect();
                hs.into_iter().flat_map(|h| h.join().expect("range trainer thread")).collect()
            });
            got.sort_unstable_by_key(|x| x.0);
            for (j, updates) in got {
                let w = (self.iters + j as u64 + 1) as f32;
                for u in updates {
                    if let To::Guess(p) = u.to {
                        let g = &mut self.guess[u.node as usize][p];
                        g.value.resize(u.add.len(), 0.0);
                        g.seen += 1;
                        // The strategy moves, so old values fade.
                        let rate = (1.0 / g.seen as f32).max(0.1);
                        g.value.iter_mut().zip(&u.add).for_each(|(g, x)| *g += rate * (x - *g));
                        continue;
                    }
                    let row = &mut self.rows[u.node as usize];
                    if row.is_empty() {
                        row.resize(2 * u.add.len(), 0.0);
                    }
                    let at = if matches!(u.to, To::Sums) { u.add.len() } else { 0 };
                    row[at..at + u.add.len()].iter_mut().zip(&u.add).for_each(|(x, y)| *x += w * y);
                }
            }
            self.iters += b as u64;
            done += b as u64;
        }
    }

    /// The average strategy as an ordinary [`Sampler`], for matches and grading.
    #[cfg(test)]
    pub fn finish(&self) -> Result<Sampler, SolveError> {
        let k = self.kinds.len();
        let mut s = Sampler::new(self.s.g.spec.clone())?;
        s.g.tree.grow_all()?;
        s.iters = self.iters;
        for (node, rows) in self.rows.iter().enumerate().filter(|x| !x.1.is_empty()) {
            let n = self.actions(node);
            let draw = self.draw_left(node);
            let sums = &rows[n * k..];
            for i in 0..k {
                let (n, offered) = match draw.map(|l| self.kinds.count[l][i]) {
                    None => (n, 0),
                    Some(0) => (1, 1),
                    Some(c) => (2, 1 | 1 << c),
                };
                if (0..n).any(|a| sums[a * k + i] > 0.0) {
                    let row = s.t.row((node as u32, i as u32 * 32 + offered, 0), n);
                    (0..n).for_each(|a| row[n + a] = sums[a * k + i]);
                }
            }
        }
        Ok(s)
    }
}

/// Walks that read the same tables before their updates are added: as many as a small computer has cores.
const BATCH: u64 = 4;

impl Trainer for RangeTrainer {
    fn train(&mut self, passes: u64, threads: usize) -> Result<(), SolveError> {
        self.iterate(passes, BATCH as usize, threads);
        Ok(())
    }

    fn passes(&self) -> u64 {
        self.iters
    }

    fn strategy(self: Box<Self>) -> Strategy {
        let mut s = Strategy::empty(self.s.g.clone(), self.kinds.len());
        self.write(&mut s);
        s
    }
}

impl RangeTrainer {
    /// The average strategy so far, into an empty one of the same game.
    pub(super) fn write(&self, s: &mut Strategy) {
        let k = self.kinds.len();
        // Any hand of a kind asks the same row.
        let mut one = vec![0u32; k];
        self.kinds.of.iter().enumerate().for_each(|(i, &kind)| one[kind as usize] = i as u32);
        for (node, rows) in self.rows.iter().enumerate().filter(|x| !x.1.is_empty()) {
            let sums = &rows[rows.len() / 2..];
            for i in 0..k {
                let h = s.g.here(node, one[i], 0);
                let mut w = [0f32; 16];
                (0..h.n).for_each(|a| w[a] = sums[a * k + i]);
                s.keep(&h, &w[..h.n]);
            }
        }
    }
}

/// The kinds for one draw limit, counted once per process.
pub(crate) fn kinds(max_draw: u8) -> Arc<Kinds> {
    static MADE: Mutex<Vec<(u8, Arc<Kinds>)>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = made.iter().find(|k| k.0 == max_draw) {
        return k.1.clone();
    }
    let k = Arc::new(Kinds::new(max_draw));
    made.push((max_draw, k.clone()));
    k
}

// The loops a walk spends its time in. Time them in a build with one codegen unit, as releases have: with more, the
// small functions in them are not inlined and a showdown takes many times as long.

/// The factors of a range.
#[inline(never)]
fn total(r: &[f32], right: &[[f32; RANK]]) -> [f32; RANK] {
    let mut t = [0f32; RANK];
    for (&w, x) in r.iter().zip(right).filter(|x| *x.0 != 0.0) {
        for f in 0..RANK {
            t[f] += w * x[f];
        }
    }
    t
}

/// The sum of products. In lanes: added one after another, the sum would use one of the processor's eight.
#[inline(always)]
fn dot(a: &[f32; RANK], b: &[f32; RANK]) -> f32 {
    let mut lanes = [0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for l in 0..8 {
            lanes[l] += a[l] * b[l];
        }
    }
    lanes.iter().sum()
}

/// Every kind against one set of factors.
#[inline(never)]
fn against_all(w: &[f32; RANK], left: &[[f32; RANK]], out: &mut [f32]) {
    out.iter_mut().zip(left).for_each(|(o, l)| *o = dot(l, w));
}

/// Kinds each alone at their strength: stop losing to one, take its own value while tied with itself, then start
/// winning against it.
#[inline(never)]
fn sweep(w: &mut [f32; RANK], shown: &[f32], right: &[[f32; RANK]], left: &[[f32; RANK]], out: &mut [f32]) {
    for (((&s, r), x), o) in shown.iter().zip(right).zip(left).zip(out) {
        let mut lanes = [0f32; 8];
        for ((w, r), x) in w.as_chunks_mut::<8>().0.iter_mut().zip(r.as_chunks::<8>().0).zip(x.as_chunks::<8>().0) {
            for l in 0..8 {
                let gain = s * r[l];
                let tie = w[l] + gain;
                lanes[l] += x[l] * tie;
                w[l] = tie + gain;
            }
        }
        *o = lanes.iter().sum();
    }
}

fn times(r: &[f32], x: f32) -> Vec<f32> {
    r.iter().map(|r| r * x).collect()
}

/// Pick an entry by weight, every non-empty one at least `floor / count` of the time, with its chance.
fn sample(rng: &mut Rng, mass: &[f32], floor: f32) -> (usize, f32) {
    let total: f32 = mass.iter().sum();
    let live = if floor > 0.0 { mass.len() } else { 0 };
    let mut q = [0f32; 16];
    for (q, &m) in q.iter_mut().zip(mass) {
        let share = if total > 0.0 { m / total } else { 1.0 / mass.len() as f32 };
        *q = (1.0 - floor) * share + if live > 0 { floor / live as f32 } else { 0.0 };
    }
    let c = pick(rng, &q[..mass.len()]);
    (c, q[c])
}

#[cfg(test)]
mod tests {
    use super::super::blueprint;
    use super::super::pairs::Policy;
    use super::super::tree::{skip_to, Act, Memory};
    use super::*;
    use crate::rules::{BetAction, Hand, Setup};
    use std::time::Instant;
    use theta_cards::badugi::parse_hand;

    fn kind(k: &Kinds, s: &str) -> usize {
        k.of[combo_index(parse_hand(s).unwrap())] as usize
    }

    #[test]
    fn kinds_count_what_the_deck_gives() {
        let k = kinds(3);
        let n = k.len();
        assert!((k.share.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        let nuts = kind(&k, "As2h3d4c");
        assert_eq!(nuts, n - 1);
        assert!((k.share[nuts] * 270_725.0 - 24.0).abs() < 0.01);
        // Of the 24 orders of suits, 9 leave no card in common with one of them.
        // Of the 24 orders of suits, 9 share no card with a given one.
        assert!((k.meet(nuts, nuts) - 9.0 / 24.0).abs() < 0.15, "{}", k.meet(nuts, nuts));
        // A-2-3 throwing one card: 10 of 48 cards make a Badugi.
        let (kd, pat) = (kind(&k, "As2h3dKd"), kind(&k, "As2h3d4c"));
        for left in 1..4 {
            assert_eq!(k.count[left][kd], 1);
            let to = &k.draws[left][kd];
            assert!((to.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-5);
            assert!((to.iter().find(|x| x.0 as usize == pat).unwrap().1 - 1.0 / 48.0).abs() < 1e-6);
            let four: f32 = to.iter().filter(|x| theta_cards::badugi::evaluate(combos()[k.of.iter().position(|&o| o == x.0).unwrap()].cards).size == 4).map(|x| x.1).sum();
            assert!((four - 10.0 / 48.0).abs() < 1e-5);
        }
    }

    /// The factored clash table against counting every pair of hands.
    #[test]
    fn few_factors_are_enough() {
        let k = kinds(3);
        let (mut worst, mut sq, mut w) = (0f32, 0f32, 0f32);
        for i in (0..k.len()).step_by(23).chain([k.len() - 1]) {
            let mine: Vec<u64> = k.of.iter().zip(combos()).filter(|x| *x.0 as usize == i).map(|x| x.1.mask).collect();
            let (mut free, mut size) = (vec![0u32; k.len()], vec![0u32; k.len()]);
            for (&j, h) in k.of.iter().zip(combos()) {
                size[j as usize] += 1;
                // Every suit twin of a hand is in the same kind, so few of the kind's hands are needed.
                free[j as usize] += mine.iter().step_by(1 + mine.len() / 48).filter(|&&m| m & h.mask == 0).count() as u32;
            }
            let used = mine.iter().step_by(1 + mine.len() / 48).count() as f32;
            if used < mine.len() as f32 {
                continue;
            }
            for j in 0..k.len() {
                let e = k.meet(i, j) - free[j] as f32 / (size[j] as f32 * used);
                worst = worst.max(e.abs());
                sq += k.share[j] * e * e;
                w += k.share[j];
            }
        }
        eprintln!("K worst {worst} typical {}", (sq / w).sqrt());
        // Single rare pairs may be far off; what ranges meet must be close.
        assert!(worst < 0.4 && (sq / w).sqrt() < 0.025);
    }

    /// Strategies of a few spots as JSON, one row per set of live cards: OUT, SECS.
    #[test]
    #[ignore]
    fn export_spots() {
        use BetAction::*;
        let secs: u64 = std::env::var("SECS").unwrap().parse().unwrap();
        let mut tr = RangeTrainer::new(SamplerSpec::full_hand(200, 1)).unwrap();
        let t = Instant::now();
        while t.elapsed().as_secs() < secs {
            tr.iterate(4, 4, 4);
        }
        let b = blueprint::Blueprint::of(Box::new(tr));
        let all = combos();
        let mut keys: Vec<u32> = all.iter().map(|c| c.key).collect();
        keys.sort_unstable();
        keys.dedup();
        let of: Vec<usize> = all.iter().map(|c| keys.binary_search(&c.key).unwrap()).collect();
        let live = |k: usize| {
            let c = all[of.iter().position(|&o| o == k).unwrap()];
            let h = theta_cards::badugi::evaluate(c.cards);
            let mut r: Vec<u8> = (0..4).filter(|i| h.live & (1 << i) != 0).map(|i| theta_cards::badugi::ace_low(c.cards[i])).collect();
            r.sort_unstable_by(|a, b| b.cmp(a));
            r.iter().map(|&x| "A23456789TJQK".as_bytes()[x as usize - 1] as char).collect::<String>()
        };
        let (bet, draw) = (Act::Bet, Act::Draw);
        let spots: Vec<(&str, Vec<Act>)> = vec![
            ("open", vec![]),
            ("bb_raise", vec![bet(Raise)]),
            ("bb_limp", vec![bet(Call)]),
            ("bb_draw", vec![bet(Raise), bet(Call)]),
            ("btn_draw", vec![bet(Raise), bet(Call), draw(1)]),
            ("bb_bet1", vec![bet(Raise), bet(Call), draw(1), draw(1)]),
            ("btn_bet1", vec![bet(Raise), bet(Call), draw(1), draw(1), bet(Check)]),
            ("bb_last", vec![bet(Raise), bet(Call), draw(1), draw(1), bet(Check), bet(Bet), bet(Call), draw(1), draw(1), bet(Check), bet(Bet), bet(Call), draw(1), draw(0)]),
        ];
        let mut out = vec![];
        for (name, line) in spots {
            let mut node = 0;
            let mut range = [vec![1f64; all.len()], vec![1f64; all.len()]];
            for &a in &line {
                let q = b.s.g.actor(node);
                match a {
                    Act::Draw(c) => range[q] = b.advance(node, &range[q], c),
                    Act::Bet(x) => range[q].iter_mut().zip(b.bet_freq(node, x).unwrap()).for_each(|(r, f)| *r *= f),
                }
                node = b.next(node, a).unwrap();
            }
            let q = b.s.g.actor(node);
            let Node::Decide { bets, .. } = &b.s.g.tree.nodes[node] else { panic!() };
            let names: Vec<String> = if bets.is_empty() { (0..4).map(|c| format!("draw {c}")).collect() } else { bets.iter().map(|x| x.word().into()).collect() };
            let mut w = vec![0f64; keys.len()];
            let mut f = vec![vec![0f64; keys.len()]; names.len()];
            for i in 0..all.len() {
                let h = b.s.g.here(node, i as u32, 0);
                let sig = b.s.policy(&h);
                w[of[i]] += range[q][i];
                for a in 0..h.n {
                    let to = if bets.is_empty() { h.menu[a].count_ones() as usize } else { a };
                    f[to][of[i]] += range[q][i] * sig[a] as f64;
                }
            }
            let total: f64 = w.iter().sum();
            let rows: Vec<String> = f.iter().map(|f| format!("[{}]", f.iter().zip(&w).map(|(f, w)| format!("{}", if *w > 0.0 { (100.0 * f / w).round() } else { 0.0 })).collect::<Vec<_>>().join(","))).collect();
            let w: Vec<String> = w.iter().map(|w| format!("{:.2}", 1e4 * w / total)).collect();
            out.push(format!("{{\"id\":\"{name}\",\"actions\":{names:?},\"w\":[{}],\"f\":[{}]}}", w.join(","), rows.join(",")));
        }
        let hands: Vec<String> = (0..keys.len()).map(|k| format!("\"{}\"", live(k))).collect();
        std::fs::write(std::env::var("OUT").unwrap(), format!("{{\"walks\":{},\"hands\":[{}],\"spots\":[{}]}}", b.passes(), hands.join(","), out.join(",\n"))).unwrap();
    }

    /// How much an opponent trained against the strategy wins from it, and its last rounds against the exact
    /// solver. SECS of training; the same for a dealt-pair solve when PAIRS is set.
    #[test]
    #[ignore]
    fn grade() {
        let secs: u64 = std::env::var("SECS").unwrap().parse().unwrap();
        let seed = std::env::var("SEED").map_or(1, |x| x.parse().unwrap());
        let spec = SamplerSpec::full_hand(200, seed);
        let t = Instant::now();
        let s = if std::env::var("PAIRS").is_ok() {
            let mut s = Sampler::new(spec).unwrap();
            while t.elapsed().as_secs() < secs {
                s.iterate_batched(20_000, 20_000, 4).unwrap();
            }
            s
        } else {
            let mut tr = RangeTrainer::new(spec).unwrap();
            while t.elapsed().as_secs() < secs {
                tr.iterate(4, 4, 4);
            }
            eprintln!("G {} walks", tr.iters);
            tr.finish().unwrap()
        };
        let b = blueprint::Blueprint::of(Box::new(s));
        blueprint::tests::grade_last_rounds(&b);
    }

    /// One draw left: every last round against the exact solver, with lines kept apart (LINES=3) or merged, remembering nothing (0), who bet last (1), or the older draw too (2). Kept apart,
    /// nothing is forgotten but thrown cards, so what is left is the trainer's own error. Prints the mean over the
    /// last rounds, each weighted by how often play gets there.
    #[test]
    #[ignore]
    fn grade_one_draw() {
        use crate::solve::last_round::{for_hand, Hands};
        let env = |n: &str, d: u64| std::env::var(n).ok().and_then(|x| x.parse().ok()).unwrap_or(d);
        let mut spec = SamplerSpec::full_hand(100, env("SEED", 1));
        spec.draws = env("DRAWS", 1) as u8;
        spec.cuts.merge = match env("LINES", 0) {
            0 => Some(Memory::default()),
            1 => Some(Memory { bettor: true, older_draw: false }),
            2 => Some(Memory { bettor: true, older_draw: true }),
            _ => None,
        };
        let mut start = Setup::heads_up(1);
        start.stacks = vec![100; 2];
        let mut start = Hand::start(start).unwrap();
        skip_to(&mut start, spec.draws).unwrap();
        let t = Instant::now();
        let s = if env("PAIRS", 0) == 1 {
            let mut s = Sampler::new(spec).unwrap();
            while t.elapsed().as_secs() < env("SECS", 30) {
                s.iterate_batched(20_000, 20_000, 4).unwrap();
            }
            s
        } else {
            let mut tr = RangeTrainer::new(spec).unwrap();
            let t = Instant::now();
            while t.elapsed().as_secs() < env("SECS", 30) {
                tr.iterate(4, 4, 4);
            }
            eprintln!("O {} walks", tr.iters);
            tr.finish().unwrap()
        };
        let b = blueprint::Blueprint::of(Box::new(s));
        // Every hand. One per suit class would be quicker, but the representatives favour the same suits, so they
        // block each other more often than hands do, and every strategy looks worse than it is.
        let pick: Vec<usize> = (0..combos().len()).collect();
        let hands = Hands::all();
        // Every line to a last round, with both ranges and the chance that play gets there.
        let ones = vec![1.0; combos().len()];
        let mut open = vec![(0usize, start, [ones.clone(), ones], 1.0f64, String::new())];
        let mut ends = vec![];
        while let Some((node, h, range, chance, name)) = open.pop() {
            if h.actor().is_none() {
                continue;
            }
            if h.street() == crate::rules::Street::Draw3 {
                ends.push((node, h, range, chance, name));
                continue;
            }
            let q = h.actor().unwrap();
            let acts: Vec<Act> = if b.s.g.draw_node(node) { (0..4).map(Act::Draw).collect() } else { b.s.g.bets_at(node).iter().map(|&x| Act::Bet(x)).collect() };
            let before: f64 = range[q].iter().sum();
            for a in acts {
                let (mut h, mut r) = (h.clone(), range.clone());
                match a {
                    Act::Draw(c) => {
                        r[q] = b.advance_as(node, &r[q], c, 0.0, env("SAMPLES", 40) as usize);
                        h.draw((1 << c) - 1).unwrap();
                    }
                    Act::Bet(x) => {
                        r[q].iter_mut().zip(b.bet_freq(node, x).unwrap()).for_each(|(r, f)| *r *= f);
                        h.bet(x).unwrap();
                    }
                }
                let share = r[q].iter().sum::<f64>() / before;
                if share * chance > 1e-3 {
                    open.push((b.next(node, a).unwrap(), h, r, chance * share, format!("{name} {a:?}")));
                }
            }
        }
        ends.sort_by(|a, b| b.3.total_cmp(&a.3));
        let (mut sum, mut all, mut low, mut low_of, mut ends_done) = (0.0, 0.0, 0.0, 0.0, 0);
        for (node, h, range, chance, name) in ends.into_iter().take(env("SPOTS", 24) as usize) {
            let sub = [0, 1].map(|q| {
                let top = range[q].iter().copied().fold(0.0, f64::max);
                range[q].iter().map(|m| m / top).collect::<Vec<f64>>()
            });
            let mut g = for_hand(&h, hands.clone(), None, sub.clone(), Some(4)).unwrap();
            g.load_strategy(|line, _| {
                let mut at = node;
                for &a in line {
                    at = b.next(at, Act::Bet(a)).ok_or(SolveError::NoSuchLine)?;
                }
                Ok(b.s.g.bets_at(at).iter().map(|&a| (a, { let f = b.bet_freq(at, a).unwrap(); pick.iter().map(|&i| f[i]).collect() })).collect())
            })
            .unwrap();
            let e = 100.0 * g.exploitability() / g.pot();
            sum += chance * e;
            all += chance;
            if ends_done >= env("FLOORS", 0) {
                continue;
            }
            ends_done += 1;
            // The best a strategy can do that plays all hands of a kind alike: near the exact one, averaged.
            let mut x = for_hand(&h, hands.clone(), None, sub.clone(), Some(4)).unwrap();
            x.iterate(100);
            let kind: Vec<usize> = pick.iter().map(|&i| b.s.g.bucket[0][i] as usize).collect();
            let mut same = for_hand(&h, hands.clone(), None, sub.clone(), Some(4)).unwrap();
            same.load_strategy(|line, _| {
                let mut path = vec![];
                for a in line {
                    let here = x.follow(&path)?;
                    path.push(x.action_index(here, *a).ok_or(SolveError::NoSuchLine)?);
                }
                let at = x.follow(&path)?;
                let q = x.actor_at(at).unwrap();
                Ok(x.actions(at).iter().enumerate().map(|(a, &name)| {
                    let f = x.action_freq(at, a);
                    let (mut top, mut all) = (vec![0f64; 1 << 16], vec![0f64; 1 << 16]);
                    for (i, &k) in kind.iter().enumerate() {
                        top[k] += sub[q][i] * f[i] as f64;
                        all[k] += sub[q][i];
                    }
                    (name, kind.iter().zip(&f).map(|(&k, &f)| if all[k] > 0.0 { top[k] / all[k] } else { f as f64 }).collect())
                }).collect())
            })
            .unwrap();
            low += chance * 100.0 * same.exploitability() / g.pot();
            low_of += chance;
            if env("SHOW", 0) == 1 {
                eprintln!("O {:.1}% of hands, pot {}: {e:.2}% {name}", 100.0 * chance, g.pot());
            }
        }
        eprintln!("O mean {:.2}% of the pot, kinds alone cost {:.2}%, over {:.0}% of hands", sum / all, low / low_of, 100.0 * all);
    }

    /// Where one walk's time goes.
    #[test]
    #[ignore]
    fn walk_parts() {
        let mut tr = RangeTrainer::new(SamplerSpec::full_hand(200, 1)).unwrap();
        tr.iterate(200, 8, 4);
        for l in 1..4 {
            let per = |c: u8| (0..tr.kinds.len()).filter(|&i| tr.kinds.count[l][i] == c).map(|i| tr.kinds.draws[l][i].len()).fold((0, 0), |a, x| (a.0 + 1, a.1 + x));
            eprintln!("W left {l}: kinds and entries by cards drawn {:?}", [1, 2, 3].map(per));
        }
        let mut rng = Rng::new(3);
        let t = Instant::now();
        let (mut ups, mut floats) = (0, 0);
        for _ in 0..20 {
            for p in 0..2 {
                let mut out = vec![];
                tr.walk(0, p, &tr.kinds.share, &mut rng, &mut out);
                ups += out.len();
                floats += out.iter().map(|u| u.add.len()).sum::<usize>();
            }
        }
        eprintln!("W walk {:?}, {} decisions, {} numbers", t.elapsed() / 40, ups / 40, floats / 40);
        let small = |v: &[[f32; RANK]]| v.iter().flatten().filter(|x| **x != 0.0 && x.abs() < 1e-30).count();
        eprintln!("W tiny factors {} {}", small(&tr.kinds.left), small(&tr.kinds.right));
        let mut o = vec![0f32; tr.kinds.len()];
        let t = Instant::now();
        for _ in 0..1000 {
            let mut w = std::hint::black_box([0f32; RANK]);
            sweep(&mut w, &tr.kinds.share, &tr.kinds.right, &tr.kinds.left, &mut o);
            std::hint::black_box(&o);
        }
        eprintln!("W sweep {:?}", t.elapsed() / 1000);
        eprintln!("W runs {:?}", tr.kinds.runs.iter().map(|r| r.kinds.len()).collect::<Vec<_>>());
        for scale in [1e-20f32, 1e-30, 1e-38, 1e-41] {
            let tiny = times(&tr.kinds.share, scale);
            let t = Instant::now();
            for _ in 0..1000 {
                std::hint::black_box(tr.settle(None, Some(std::hint::black_box(&tiny))));
            }
            eprintln!("W showdown at {scale:e} {:?}", t.elapsed() / 1000);
        }
        let t = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(tr.settle(None, Some(std::hint::black_box(&tr.kinds.share))));
        }
        eprintln!("W one showdown {:?}", t.elapsed() / 1000);
        let t = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(tr.policy(std::hint::black_box(0)));
        }
        eprintln!("W one policy {:?}", t.elapsed() / 1000);
        let node = (0..tr.rows.len()).find(|&n| tr.draw_left(n) == Some(3)).unwrap();
        let sig = tr.policy(node);
        for c in 0..4 {
            let t = Instant::now();
            for _ in 0..1000 {
                std::hint::black_box(tr.drawn(std::hint::black_box(&tr.kinds.share), &sig, 3, c));
            }
            eprintln!("W one draw of {c} {:?}", t.elapsed() / 1000);
        }
    }

    /// What remembering more of the line wins from remembering less, after the same time: LINES as in
    /// `grade_one_draw`, SECS.
    #[test]
    #[ignore]
    fn memory_head_to_head() {
        let env = |n: &str, d: u64| std::env::var(n).ok().and_then(|x| x.parse().ok()).unwrap_or(d);
        let run = |memory: Memory, seed: u64| {
            let mut spec = SamplerSpec::whole_ranges(200, seed);
            spec.cuts.merge = Some(memory);
            let mut tr = RangeTrainer::new(spec).unwrap();
            let t = Instant::now();
            while t.elapsed().as_secs() < env("SECS", 120) {
                tr.iterate(4, 4, 4);
            }
            eprintln!("M {memory:?}: {} decisions, {} walks", tr.rows.len(), tr.iters);
            tr.finish().unwrap()
        };
        let mut less = run(Memory::default(), 1);
        let mut more = run(Memory { bettor: true, older_draw: env("LINES", 1) == 2 }, 2);
        eprintln!("M more wins {:?}", more.versus(&mut less, 300_000, 9));
    }

    /// Chips per hand against the dealt-pair sampler after the same training time. DRAWS, SECS.
    #[test]
    #[ignore]
    fn ranges_against_pairs() {
        let env = |n: &str, d: u64| std::env::var(n).ok().and_then(|x| x.parse().ok()).unwrap_or(d);
        let (draws, secs, batch, stack) = (env("DRAWS", 1) as u8, env("SECS", 60), env("BATCH", 8) as usize, env("STACK", 100) as u32);
        let threads = theta_runtime::resources::threads();
        let mut spec = SamplerSpec::full_hand(stack, 1);
        spec.draws = draws;
        let mut pairs = Sampler::new(spec.clone()).unwrap();
        let t = Instant::now();
        while t.elapsed().as_secs() < secs {
            pairs.iterate_batched(20_000, 20_000, threads).unwrap();
        }
        let t = Instant::now();
        let mut tr = RangeTrainer::new(spec).unwrap();
        eprintln!("V {} kinds, {} nodes, set up in {:?}", tr.kinds.len(), tr.rows.len(), t.elapsed());
        let t = Instant::now();
        let mut done = 0;
        for share in [4, 2, 1] {
            while t.elapsed().as_secs() < secs / share {
                tr.iterate(batch as u64, batch, threads);
            }
            let mut s = tr.finish().unwrap();
            done += 1;
            let (took, won) = (t.elapsed(), s.versus(&mut pairs, 200_000, 9));
            eprintln!("V {done}: {} walks, {took:?}; pairs {} iterations; ranges win {won:?}", tr.iters, pairs.iters);
        }
    }
}
