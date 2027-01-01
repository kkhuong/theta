//! A finished strategy, and playing it.

use super::super::blueprint::{in_order, Blueprint};
use super::super::error::SolveError;
use super::super::hand_buckets::{BadugiHandBuckets, Labels};
use super::super::tree::Act;
use super::spec::{bets, TableSpec};
use super::view::View;
use crate::hands::combo_index;
use crate::hands::draw_value::Rng;
use crate::rules::{BetAction, Hand, Phase};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};
use theta_cards::cards::Card;

/// A chance of 1, in one byte. [`UNSEEN`]: no hand of the bucket came here.
const ONE: f32 = 254.0;
const UNSEEN: u8 = 255;

/// The chances of every view: in memory, or in the file they came from.
pub(super) enum Chances {
    Held(HashMap<View, Vec<u8>>),
    /// Read when asked for: where each view's bytes start, and how many they are. A strategy of six players is near a
    /// gigabyte, of which a person looks at a few pages.
    Filed {
        file: Mutex<std::fs::File>,
        at: HashMap<View, (u64, usize)>,
    },
}

impl Chances {
    /// None where training never was. An error is the file's.
    pub fn get(&self, view: &View) -> std::io::Result<Option<Cow<'_, [u8]>>> {
        match self {
            Chances::Held(rows) => Ok(rows.get(view).map(|r| Cow::Borrowed(&r[..]))),
            Chances::Filed { file, at } => {
                let Some(&(start, n)) = at.get(view) else {
                    return Ok(None);
                };
                let mut row = vec![0u8; n];
                let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
                file.seek(SeekFrom::Start(start))?;
                file.read_exact(&mut row)?;
                Ok(Some(Cow::Owned(row)))
            }
        }
    }
}

/// A finished strategy for a table.
pub struct TableStrategy {
    pub(super) rows: Chances,
    pub(in crate::solve) labels: Arc<Labels>,
    pub(in crate::solve) spec: TableSpec,
    pub(super) passes: u64,
}

impl TableStrategy {
    /// From the weights of every view's choices, in any scale: one list of buckets per choice.
    pub(super) fn of_sums<'a>(
        spec: &TableSpec,
        labels: &Arc<Labels>,
        passes: u64,
        sums: impl Iterator<Item = (View, &'a [f64])>,
    ) -> Self {
        let k = labels.len();
        let rows = sums.map(|(view, sums)| {
            let mut total = vec![0f64; k];
            for choice in sums.chunks(k) {
                total.iter_mut().zip(choice).for_each(|(t, x)| *t += x);
            }
            let chance = |(x, sum): (usize, &f64)| match total[x % k] {
                t if t > 0.0 => (f64::from(ONE) * sum / t).round() as u8,
                _ => UNSEEN,
            };
            (view, sums.iter().enumerate().map(chance).collect())
        });
        Self {
            rows: Chances::Held(rows.collect()),
            labels: labels.clone(),
            spec: spec.clone(),
            passes,
        }
    }

    /// The hand it is of.
    pub fn spec(&self) -> &TableSpec {
        &self.spec
    }

    /// Groups of hands that share a strategy.
    pub fn hand_groups(&self) -> usize {
        self.labels.len()
    }

    /// Tells one way to group hands from another.
    pub fn buckets_print(&self) -> u64 {
        self.labels.print()
    }

    pub fn passes(&self) -> u64 {
        self.passes
    }

    /// What every bucket does at `h`, one row of buckets per action. None where training never was.
    pub(in crate::solve) fn rows_at(
        &self,
        h: &Hand,
        buckets: &BadugiHandBuckets,
    ) -> Result<Option<At>, SolveError> {
        let Some(view) = View::of(h, &self.spec) else {
            return Ok(None);
        };
        let row = self.rows.get(&view).map_err(|_| SolveError::StrategyFile)?;
        let n = if view.draw {
            2
        } else {
            bets(h, &self.spec).len()
        };
        Ok(row.map(|r| At {
            chances: self.scaled(Some(&r), &view, n, buckets),
            seen: r[..buckets.len()].iter().map(|&x| x != UNSEEN).collect(),
        }))
    }

    /// One row of buckets per action, each scaled to 1.
    pub(super) fn rows_of(&self, view: &View, n: usize, buckets: &BadugiHandBuckets) -> Vec<f32> {
        self.scaled(
            self.rows.get(view).ok().flatten().as_deref(),
            view,
            n,
            buckets,
        )
    }

    fn scaled(
        &self,
        row: Option<&[u8]>,
        view: &View,
        n: usize,
        buckets: &BadugiHandBuckets,
    ) -> Vec<f32> {
        let k = buckets.len();
        let mut out = match row {
            Some(r) => r
                .iter()
                .map(|&x| if x == UNSEEN { 0.0 } else { x as f32 })
                .collect(),
            None => vec![0f32; n * k],
        };
        normalise(
            &mut out,
            n,
            k,
            view.draw.then(|| &buckets.count[view.left as usize][..]),
        );
        out
    }
}

/// What every bucket does at a decision, and whether training ever brought it there.
pub(in crate::solve) struct At {
    /// One row of buckets per action.
    pub chances: Vec<f32>,
    pub seen: Vec<bool>,
}

/// Someone who can be asked what to do at a table.
pub trait Player {
    /// The chance of each action of the player to act, holding `hole`. Draws are masks over `hole`. None: the
    /// strategy does not know the spot.
    fn chances(&self, h: &Hand, hole: [Card; 4]) -> Option<Vec<(Act, f64)>>;
}

impl Player for TableStrategy {
    fn chances(&self, h: &Hand, hole: [Card; 4]) -> Option<Vec<(Act, f64)>> {
        let view = View::of(h, &self.spec)?;
        let row = self.rows.get(&view).ok()??;
        let i = combo_index(hole);
        let (bucket, k) = (
            self.labels.of[i] as usize,
            row.len()
                / if view.draw {
                    2
                } else {
                    bets(h, &self.spec).len()
                },
        );
        let acts: Vec<Act> = if view.draw {
            vec![
                Act::Draw(0),
                Act::Draw(self.labels.draw(i, view.left as usize)),
            ]
        } else {
            bets(h, &self.spec).into_iter().map(Act::Bet).collect()
        };
        let p: Vec<f64> = (0..acts.len())
            .map(|a| row[a * k + bucket])
            .take_while(|&x| x != UNSEEN)
            .map(f64::from)
            .collect();
        let sum: f64 = p.iter().sum();
        (p.len() == acts.len() && sum > 0.0).then(|| {
            acts.into_iter()
                .zip(p)
                .map(|(a, p)| (in_order(hole, a), p / sum))
                .collect()
        })
    }
}

impl Player for Blueprint {
    fn chances(&self, h: &Hand, hole: [Card; 4]) -> Option<Vec<(Act, f64)>> {
        self.strategy(self.find(h)?, hole)
    }
}

/// Net chips of each seat after one dealt hand, and how many decisions nobody had an answer to. Those are played
/// passively, without a draw.
pub fn play(start: &Hand, players: &[&dyn Player], rng: &mut Rng) -> (Vec<f64>, u32) {
    let mut h = start.clone();
    let mut lost = 0;
    while let Some(s) = h.actor() {
        let hole = h.hole(s);
        let u = rng.unit();
        let act = match players[s].chances(&h, hole) {
            Some(c) => {
                let mut acc = 0.0;
                c.iter()
                    .find(|x| {
                        acc += x.1;
                        u < acc
                    })
                    .or(c.last())
                    .expect("a choice")
                    .0
            }
            None => {
                lost += 1;
                if h.phase() == Phase::Drawing {
                    Act::Draw(0)
                } else if h.legal_bets().contains(&BetAction::Check) {
                    Act::Bet(BetAction::Check)
                } else {
                    Act::Bet(BetAction::Call)
                }
            }
        };
        match act {
            Act::Bet(b) => h.bet(b),
            Act::Draw(m) => h.draw(m),
        }
        .expect("an action the rules offer");
    }
    (
        (0..h.n())
            .map(|s| h.payouts()[s] as f64 - h.contrib(s) as f64)
            .collect(),
        lost,
    )
}

/// Scale each bucket's weights to a strategy; where there are none, every choice alike. At a draw, `count` says which
/// buckets have a draw to choose.
pub(super) fn normalise(out: &mut [f32], n: usize, k: usize, count: Option<&[u8]>) {
    let mut sum = vec![0f32; k];
    for a in 0..n {
        sum.iter_mut().zip(&out[a * k..]).for_each(|(s, x)| *s += x);
    }
    for i in 0..k {
        let choices = if count.is_some_and(|c| c[i] == 0) {
            1
        } else {
            n
        };
        for a in 0..n {
            let x = &mut out[a * k + i];
            *x = if sum[i] > 0.0 {
                *x / sum[i]
            } else if a < choices {
                1.0 / choices as f32
            } else {
                0.0
            };
        }
    }
}
