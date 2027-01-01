//! The rest of a hand, from any point of it on and with any ranges, played out whole: no line is sampled and none
//! merged. So a strategy is graded there ([`loss`]) and a better one found ([`solve`]). Hands count as their kinds,
//! and a draw has the two choices of the training.

use super::super::error::SolveError;
use super::super::kinds::{Kinds, NEVER};
use super::super::tree::Act;
use super::spec::{after, bets, Detail, Pots, TableSpec};
use super::strategy::TableStrategy;
use super::trainer::{mul, OpponentRange, Ranges, Row, TableTrainer, To, Update};
use super::view::View;
use crate::rules::Hand;
use std::rc::Rc;
use std::sync::Arc;

/// A point of a hand, and the range of every seat there, by kind.
#[derive(Clone)]
pub(in crate::solve) struct Place {
    pub hand: Hand,
    pub ranges: Vec<Vec<f32>>,
    pub kinds: Arc<Kinds>,
}

/// Who plays how in a walk of the rest.
#[derive(Clone, Copy)]
enum Play<'a> {
    /// Everyone by this strategy.
    All(&'a TableStrategy),
    /// The player as well as can be, the others by this strategy.
    PerfectAgainst(&'a TableStrategy),
    /// Everyone as the training now stands, and the player learns.
    Learn,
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
            clear: Rc::new(vec![1.0; self.kinds.len()]),
        }
    }
}

/// What a perfect opponent wins on average from `strategy` by leaving it from `at` on: the mean of the players still
/// in, in chips.
pub(in crate::solve) fn loss(strategy: &TableStrategy, at: &Place) -> Result<f64, SolveError> {
    let game = TableTrainer::with(strategy.spec().clone(), at.kinds.clone())?;
    let live = at.live();
    let gain = |&p: &usize| {
        let r = at.against(p);
        let mut apart = at.ranges[p].clone();
        r.seats
            .iter()
            .flatten()
            .for_each(|x| mul(&mut apart, x.clear(&at.kinds)));
        let of = |play| {
            let side = Side {
                game: &game,
                play,
                player: p,
            };
            let v = side.walk(&at.hand, &r, &mut Vec::new());
            let sum = v.iter().zip(&at.ranges[p]).map(|(v, w)| f64::from(v * w));
            sum.sum::<f64>()
        };
        let met: f64 = apart.iter().map(|&x| f64::from(x)).sum();
        (of(Play::PerfectAgainst(strategy)) - of(Play::All(strategy))) / met
    };
    Ok(live.iter().map(gain).sum::<f64>() / live.len() as f64)
}

/// A strategy for the rest of the hand between two players, of whom a perfect opponent wins no more than `target` of
/// the pot, and what it still wins. At most `most` passes.
pub(in crate::solve) fn solve(
    spec: &TableSpec,
    at: &Place,
    target: f64,
    most: u64,
) -> Result<(TableStrategy, f64), SolveError> {
    const LOOK: u64 = 25;
    if at.live().len() != 2 {
        return Err(SolveError::PlayersLeft {
            found: at.live().len(),
            want: 2,
        });
    }
    // With two players, who bet last and the exact pot tell the whole betting of a round.
    let two_way = Detail {
        pots: Pots::Exact,
        bettor: true,
        earlier_draws: 1,
    };
    let spec = TableSpec {
        two_way,
        ..spec.clone()
    };
    let mut game = TableTrainer::with(spec, at.kinds.clone())?;
    loop {
        for _ in 0..LOOK {
            game.iters += 1;
            // The players learn in turn, and early mistakes fade (discounted CFR with 1.5, 0.5, 2).
            let t = game.iters as f32;
            let gains = t.powf(1.5) / (t.powf(1.5) + 1.0);
            let fade = [gains, 0.5, (t / (t + 1.0)).powi(2)];
            for player in at.live() {
                let mut learned = Vec::new();
                let side = Side {
                    game: &game,
                    play: Play::Learn,
                    player,
                };
                side.walk(&at.hand, &at.against(player), &mut learned);
                learned
                    .into_iter()
                    .for_each(|u| learn(game.rows.row(u.view), u, fade));
            }
        }
        let found = game.strategy();
        let off = loss(&found, at)? / f64::from(at.hand.pot());
        if off <= target || game.iters >= most {
            return Ok((found, off));
        }
    }
}

/// Adds what a pass learned to what was known, which fades: by the first factor where a choice did well, by the
/// second where it did badly, and by the third in the average.
fn learn(row: &mut Row, u: Update, [gains, losses, average]: [f32; 3]) {
    match u.to {
        To::Regrets => {
            row.regrets.resize(u.add.len(), 0.0);
            for (x, y) in row.regrets.iter_mut().zip(&u.add) {
                *x = *x * if *x > 0.0 { gains } else { losses } + y;
            }
        }
        To::Sums => {
            row.sums.resize(u.add.len(), 0.0);
            for (x, y) in row.sums.iter_mut().zip(&u.add) {
                *x = *x * f64::from(average) + f64::from(*y);
            }
        }
        To::Guess(_) => {}
    }
}

impl Side<'_> {
    /// Value of every kind of the player, in net chips of the whole hand, per unit of the opponents' ranges.
    fn walk(&self, h: &Hand, r: &Ranges, out: &mut Vec<Update>) -> Vec<f32> {
        let kinds = &*self.game.kinds;
        let (p, k) = (self.player, kinds.len());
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
            Play::All(s) | Play::PerfectAgainst(s) => s.rows_of(&view, n, kinds),
            Play::Learn => self.game.policy(&view, n),
        };
        if actor == p {
            return self.own(h, r, &view, &acts, &sig, out);
        }
        let range = r.seats[actor].as_ref().expect("the actor has a range");
        let took: Vec<f32> = sig
            .iter()
            .enumerate()
            .map(|(i, s)| s * range.weight[i % k])
            .collect();
        let mut value = vec![0f32; k];
        for (a, &act) in acts.iter().enumerate() {
            let left = view.left as usize;
            let part = match act {
                Act::Draw(c) => kinds.sent(&took, left, c),
                Act::Bet(_) => took[a * k..(a + 1) * k].to_vec(),
            };
            if part.iter().sum::<f32>() <= NEVER {
                continue;
            }
            let x = after(h, act);
            let v = match act {
                Act::Draw(c) if c > 0 => {
                    let next = r.with(actor, kinds.replaced(&part, left, c), false, kinds);
                    let mut v = self.walk(&x, &next, out);
                    let now = next.seats[actor].as_ref().expect("still in");
                    kinds.still_held(&mut v, &kinds.clear(&part), now.clear(kinds));
                    v
                }
                _ => self.walk(&x, &r.with(actor, part, x.folded(actor), kinds), out),
            };
            value.iter_mut().zip(v).for_each(|(o, v)| *o += v);
        }
        if let Play::Learn = self.play {
            out.push(Update {
                view,
                to: To::Sums,
                add: took,
            });
        }
        value
    }

    /// The player's own decision.
    fn own(
        &self,
        h: &Hand,
        r: &Ranges,
        view: &View,
        acts: &[Act],
        sig: &[f32],
        out: &mut Vec<Update>,
    ) -> Vec<f32> {
        let kinds = &*self.game.kinds;
        let (k, left) = (kinds.len(), view.left as usize);
        let mut v = vec![0f32; sig.len()];
        let mut clear = Vec::new();
        for (a, &act) in acts.iter().enumerate() {
            let w = self.walk(&after(h, act), r, out);
            match act {
                Act::Draw(c) if c > 0 => {
                    if clear.is_empty() {
                        clear = r.clear.to_vec();
                        r.seats
                            .iter()
                            .flatten()
                            .for_each(|x| mul(&mut clear, x.clear(kinds)));
                    }
                    kinds.before_draw(&mut v[k..], left, c, &w, &clear);
                }
                _ => v[a * k..(a + 1) * k].copy_from_slice(&w),
            }
        }
        let can = |a: usize, i: usize| !view.draw || a == 0 || kinds.count[left][i] > 0;
        let n = sig.len() / k;
        let value: Vec<f32> = (0..k)
            .map(|i| {
                let of = (0..n).filter(|&a| can(a, i));
                match self.play {
                    Play::PerfectAgainst(_) => {
                        of.map(|a| v[a * k + i]).fold(f32::NEG_INFINITY, f32::max)
                    }
                    _ => of.map(|a| sig[a * k + i] * v[a * k + i]).sum(),
                }
            })
            .collect();
        if let Play::Learn = self.play {
            for (i, v) in v.iter_mut().enumerate() {
                *v = if can(i / k, i % k) {
                    *v - value[i % k]
                } else {
                    0.0
                };
            }
            out.push(Update {
                view: *view,
                to: To::Regrets,
                add: v,
            });
        }
        value
    }
}
