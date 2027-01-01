//! The rest of a hand, from any point of it on and with any ranges, played out whole: no line is sampled and none
//! merged. So a strategy is graded there ([`loss`]). Hands count as their buckets, and a draw has the two choices of the
//! training.

use super::super::error::SolveError;
use super::super::hand_buckets::{BadugiHandBuckets, NEVER};
use super::super::tree::Act;
use super::spec::{after, bets};
use super::strategy::TableStrategy;
use super::trainer::{mul, OpponentRange, Ranges, TableTrainer};
use super::view::View;
use crate::rules::{Hand, Street};
use std::sync::Arc;
use theta_runtime::resources::threads;

/// A point of a hand, and the range of every seat there, by bucket.
#[derive(Clone)]
pub(in crate::solve) struct Place {
    pub hand: Hand,
    pub ranges: Vec<Vec<f32>>,
    pub buckets: Arc<BadugiHandBuckets>,
}

/// Who plays how in a walk of the rest.
#[derive(Clone, Copy)]
enum Play<'a> {
    /// Everyone by this strategy.
    All(&'a TableStrategy),
    /// The player as well as can be until this round is over and by this strategy after it, the others by it always.
    PerfectAgainst(&'a TableStrategy, Street),
}

struct Side<'a> {
    game: &'a TableTrainer,
    play: Play<'a>,
    player: usize,
}

impl Place {
    fn live(&self) -> Vec<usize> {
        (0..self.hand.n())
            .filter(|&s| !self.hand.folded(s))
            .collect()
    }

    /// What `p` holds its hands against.
    fn against(&self, p: usize) -> Ranges {
        let live = |s: usize| s < self.hand.n() && s != p && !self.hand.folded(s);
        Ranges {
            seats: std::array::from_fn(|s| {
                live(s).then(|| OpponentRange::new(self.ranges[s].clone()))
            }),
            clear: Arc::new(vec![1.0; self.buckets.len()]),
        }
    }
}

/// What a perfect opponent wins on average from `strategy` by leaving it from `at` on until the round `until` is over,
/// its draw included: the mean of the players still in, in chips.
pub(in crate::solve) fn loss(
    strategy: &TableStrategy,
    at: &Place,
    until: Street,
) -> Result<f64, SolveError> {
    let game = TableTrainer::with(strategy.spec().clone(), at.buckets.clone())?;
    let live = at.live();
    let gain = |&p: &usize| {
        let r = at.against(p);
        let mut apart = at.ranges[p].clone();
        r.seats
            .iter()
            .flatten()
            .for_each(|x| mul(&mut apart, x.clear(&at.buckets)));
        let of = |play| {
            let side = Side {
                game: &game,
                play,
                player: p,
            };
            let v = side.walk(&at.hand, &r);
            let sum = v.iter().zip(&at.ranges[p]).map(|(v, w)| f64::from(v * w));
            sum.sum::<f64>()
        };
        let met: f64 = apart.iter().map(|&x| f64::from(x)).sum();
        (of(Play::PerfectAgainst(strategy, until)) - of(Play::All(strategy))) / met
    };
    Ok(live.iter().map(gain).sum::<f64>() / live.len() as f64)
}

impl Side<'_> {
    /// What `branch` gives for every action. The numbers of cards of a draw before the last are worked on side by
    /// side: each leads to a part of the rest as large as the others.
    fn each(
        &self,
        view: &View,
        acts: &[Act],
        branch: impl Fn(usize, Act) -> Vec<f32> + Sync,
    ) -> Vec<Vec<f32>> {
        let acts = acts.iter().copied().enumerate();
        if !view.draw || threads() < 2 {
            return acts.map(|(a, act)| branch(a, act)).collect();
        }
        std::thread::scope(|sc| {
            let branch = &branch;
            let running: Vec<_> = acts
                .map(|(a, act)| sc.spawn(move || branch(a, act)))
                .collect();
            let done = running
                .into_iter()
                .map(|x| x.join().expect("a grading thread"));
            done.collect()
        })
    }

    /// Value of every bucket of the player, in net chips of the whole hand, per unit of the opponents' ranges.
    fn walk(&self, h: &Hand, r: &Ranges) -> Vec<f32> {
        let buckets = &*self.game.buckets;
        let (p, k) = (self.player, buckets.len());
        let Some(view) = View::of(h, self.game.spec()).filter(|_| !h.folded(p)) else {
            return self.game.settle(h, p, r);
        };
        let actor = h.actor().expect("a view has an actor");
        let acts: Vec<Act> = if view.draw {
            (0..=self.game.spec().max_draw).map(Act::Draw).collect()
        } else {
            bets(h, self.game.spec())
                .into_iter()
                .map(Act::Bet)
                .collect()
        };
        let n = if view.draw { 2 } else { acts.len() };
        let sig = match self.play {
            Play::All(s) | Play::PerfectAgainst(s, _) => s.rows_of(&view, n, buckets),
        };
        if actor == p {
            return self.own(h, r, &view, &acts, &sig);
        }
        let range = r.seats[actor].as_ref().expect("the actor has a range");
        let took: Vec<f32> = sig
            .iter()
            .enumerate()
            .map(|(i, s)| s * range.weight[i % k])
            .collect();
        let branch = |a: usize, act: Act| {
            let left = view.left as usize;
            let part = match act {
                Act::Draw(c) => buckets.sent(&took, left, c),
                Act::Bet(_) => took[a * k..(a + 1) * k].to_vec(),
            };
            if part.iter().sum::<f32>() <= NEVER {
                return vec![0.0; k];
            }
            let x = after(h, act);
            match act {
                Act::Draw(c) if c > 0 => {
                    let next = r.with(actor, buckets.replaced(&part, left, c), false, buckets);
                    let mut v = self.walk(&x, &next);
                    let now = next.seats[actor].as_ref().expect("still in");
                    buckets.still_held(&mut v, &buckets.clear(&part), now.clear(buckets));
                    v
                }
                _ => self.walk(&x, &r.with(actor, part, x.folded(actor), buckets)),
            }
        };
        let mut value = vec![0f32; k];
        for v in self.each(&view, &acts, branch) {
            value.iter_mut().zip(v).for_each(|(o, v)| *o += v);
        }
        value
    }

    /// The player's own decision.
    fn own(&self, h: &Hand, r: &Ranges, view: &View, acts: &[Act], sig: &[f32]) -> Vec<f32> {
        let buckets = &*self.game.buckets;
        let (k, left) = (buckets.len(), view.left as usize);
        let mut v = vec![0f32; sig.len()];
        let mut clear = Vec::new();
        let worth = self.each(view, acts, |_, act| self.walk(&after(h, act), r));
        for ((a, &act), w) in acts.iter().enumerate().zip(worth) {
            match act {
                Act::Draw(c) if c > 0 => {
                    if clear.is_empty() {
                        clear = r.clear.to_vec();
                        r.seats
                            .iter()
                            .flatten()
                            .for_each(|x| mul(&mut clear, x.clear(buckets)));
                    }
                    buckets.before_draw(&mut v[k..], left, c, &w, &clear);
                }
                _ => v[a * k..(a + 1) * k].copy_from_slice(&w),
            }
        }
        let can = |a: usize, i: usize| !view.draw || a == 0 || buckets.count[left][i] > 0;
        let n = sig.len() / k;
        let value: Vec<f32> = (0..k)
            .map(|i| {
                let of = (0..n).filter(|&a| can(a, i));
                match self.play {
                    Play::PerfectAgainst(_, until) if h.street().index() <= until.index() => {
                        of.map(|a| v[a * k + i]).fold(f32::NEG_INFINITY, f32::max)
                    }
                    _ => of.map(|a| sig[a * k + i] * v[a * k + i]).sum(),
                }
            })
            .collect();
        value
    }
}
