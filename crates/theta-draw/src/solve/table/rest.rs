//! The rest of a hand, from any point of it on and with any ranges, played out whole: no line is sampled and none
//! merged. So a strategy is graded there ([`loss`]). Hands count as their buckets, and a draw has the two choices of the
//! training.

use super::super::bucket_rows::{add_to, best, mul_each, played};
use super::super::error::SolveError;
use super::super::hand_buckets::{BadugiHandBuckets, NEVER};
use super::super::side_by_side::each;
use super::super::tree::Act;
use super::spec::{acts, after};
use super::strategy::TableStrategy;
use super::trainer::{OpponentRange, Ranges, TableTrainer};
use super::view::View;
use crate::rules::{Hand, Street};
use std::sync::Arc;
use theta_runtime::gains::Rule;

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
    pub fn live(&self) -> Vec<usize> {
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
    Ok(Rule::Average.of(&gains(strategy, at, until)?))
}

/// The same of each player still in.
pub(in crate::solve) fn gains(
    strategy: &TableStrategy,
    at: &Place,
    until: Street,
) -> Result<Vec<f64>, SolveError> {
    let game = TableTrainer::with(strategy.spec().clone(), at.buckets.clone())?;
    let live = at.live();
    let gain = |&p: &usize| {
        let r = at.against(p);
        let mut apart = at.ranges[p].clone();
        r.still_apart(&mut apart, &at.buckets);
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
    Ok(live.iter().map(gain).collect())
}

impl Side<'_> {
    /// Value of every bucket of the player, in net chips of the whole hand, per unit of the opponents' ranges.
    fn walk(&self, h: &Hand, r: &Ranges) -> Vec<f32> {
        let buckets = &*self.game.buckets;
        let (p, k) = (self.player, buckets.len());
        let Some((view, actor)) = self.game.decision(h, p) else {
            return self.game.settle(h, p, r);
        };
        let acts = acts(h, view.draw, self.game.spec());
        let n = if view.draw { 2 } else { acts.len() };
        let sig = match self.play {
            Play::All(s) | Play::PerfectAgainst(s, _) => s.rows_of(&view, n, buckets),
        };
        if actor == p {
            return self.own(h, r, &view, &acts, &sig);
        }
        let range = r.seats[actor].as_ref().expect("the actor has a range");
        let mut took = sig;
        mul_each(&mut took, &range.weight);
        let branch = |(a, &act): (usize, &Act)| {
            let left = view.left as usize;
            let part = buckets.part(&took, left, a, act);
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
        for v in each(view.draw, acts.iter().enumerate(), branch) {
            add_to(&mut value, &v);
        }
        value
    }

    /// The player's own decision.
    fn own(&self, h: &Hand, r: &Ranges, view: &View, acts: &[Act], sig: &[f32]) -> Vec<f32> {
        let buckets = &*self.game.buckets;
        let k = buckets.len();
        let worth = each(view.draw, acts.iter(), |&act| self.walk(&after(h, act), r));
        let v = if view.draw {
            let clear = r.apart(buckets);
            buckets.draw_choices(view.left as usize, &clear, worth.into_iter())
        } else {
            worth.concat()
        };
        match self.play {
            Play::PerfectAgainst(_, until) if h.street().index() <= until.index() => {
                best(&v, k, view.throws(buckets))
            }
            _ => played(sig, &v, k),
        }
    }
}
