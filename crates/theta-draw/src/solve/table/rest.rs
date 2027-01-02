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
use crate::solve::stop::go_on;
use std::sync::Arc;
use theta_runtime::control::{self, Control};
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
    /// Told to stop, a walk comes to an end at once, and what it says means nothing.
    stop: Option<Control>,
}

impl Place {
    pub fn live(&self) -> Vec<usize> {
        (0..self.hand.n())
            .filter(|&s| !self.hand.folded(s))
            .collect()
    }

    /// Whether what follows can be counted to its end while somebody waits: two players, and a round of draws fewer than all.
    pub fn priced(&self) -> bool {
        self.live().len() == 2
            && self.hand.street() != Street::PreDraw
            && self.hand.actor().is_some()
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
                stop: control::current(),
            };
            let v = side.walk(&at.hand, &r);
            let sum = v.iter().zip(&at.ranges[p]).map(|(v, w)| f64::from(v * w));
            sum.sum::<f64>()
        };
        let met: f64 = apart.iter().map(|&x| f64::from(x)).sum();
        (of(Play::PerfectAgainst(strategy, until)) - of(Play::All(strategy))) / met
    };
    let all = live.iter().map(gain).collect();
    go_on()?;
    strategy.still_read()?;
    Ok(all)
}

/// What each choice of the player to act at `at` wins every bucket from here on, in chips and on average, when everyone plays
/// by `strategy` afterwards: folding is 0, and chips put in before are gone. A row of buckets per bet, or for standing pat
/// and for drawing. Not a number for a bucket no opponent's hand leaves room for.
pub(in crate::solve) fn choices_worth(
    strategy: &TableStrategy,
    at: &Place,
) -> Result<Vec<f32>, SolveError> {
    let game = TableTrainer::with(strategy.spec().clone(), at.buckets.clone())?;
    let p = at.hand.actor().ok_or(SolveError::NotADecision)?;
    let (view, _) = game.decision(&at.hand, p).ok_or(SolveError::NotADecision)?;
    let (r, paid) = (at.against(p), at.hand.contrib(p) as f32);
    let side = Side {
        game: &game,
        play: Play::All(strategy),
        player: p,
        stop: control::current(),
    };
    let acts = acts(&at.hand, view.draw, game.spec());
    let mut worth = side.choices(&at.hand, &r, &view, &acts);
    go_on()?;
    strategy.still_read()?;
    let met = r.apart(&at.buckets);
    for row in worth.chunks_mut(met.len()) {
        row.iter_mut().zip(&met).for_each(|(v, &m)| {
            *v = if m > 0.0 { *v / m + paid } else { f32::NAN };
        });
    }
    Ok(worth)
}

impl Side<'_> {
    /// Value of every bucket of the player, in net chips of the whole hand, per unit of the opponents' ranges.
    fn walk(&self, h: &Hand, r: &Ranges) -> Vec<f32> {
        let buckets = &*self.game.buckets;
        let (p, k) = (self.player, buckets.len());
        if self.stop.as_ref().is_some_and(Control::is_cancelled) {
            return vec![0.0; k];
        }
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

    /// What each of the player's own choices is worth.
    fn choices(&self, h: &Hand, r: &Ranges, view: &View, acts: &[Act]) -> Vec<f32> {
        let worth = each(view.draw, acts.iter(), |&act| self.walk(&after(h, act), r));
        if !view.draw {
            return worth.concat();
        }
        let buckets = &*self.game.buckets;
        let clear = r.apart(buckets);
        buckets.draw_choices(view.left as usize, &clear, worth.into_iter())
    }

    /// The player's own decision.
    fn own(&self, h: &Hand, r: &Ranges, view: &View, acts: &[Act], sig: &[f32]) -> Vec<f32> {
        let buckets = &*self.game.buckets;
        let (k, v) = (buckets.len(), self.choices(h, r, view, acts));
        match self.play {
            Play::PerfectAgainst(_, until) if h.street().index() <= until.index() => {
                best(&v, k, view.throws(buckets))
            }
            _ => played(sig, &v, k),
        }
    }
}
