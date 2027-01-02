//! A finished strategy, and playing it.

use super::super::blueprint::{in_order, Blueprint};
use super::super::bucket_rows::normalise;
use super::super::error::SolveError;
use super::super::hand_buckets::{BadugiHandBuckets, Labels};
use super::super::tree::Act;
use super::spec::{bets, TableSpec};
use super::view::View;
use crate::hands::combo_index;
use crate::hands::draw_value::Rng;
use crate::rules::{BetAction, Hand, Phase, RuleError};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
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
    /// Set once the file failed while it was played by.
    pub(super) unread: AtomicBool,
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
            unread: AtomicBool::new(false),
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

    /// What is kept of a decision. None where training never was, and where the file fails: see [`Self::still_read`].
    fn row(&self, view: &View) -> Option<Cow<'_, [u8]>> {
        self.rows.get(view).unwrap_or_else(|_| {
            self.unread.store(true, Relaxed);
            None
        })
    }

    /// An error once the strategy's file could not be read while it was played by: what was played since may be no answer of it.
    pub fn still_read(&self) -> Result<(), SolveError> {
        if self.unread.load(Relaxed) {
            return Err(SolveError::StrategyFile);
        }
        Ok(())
    }

    /// The bets this strategy knows at `hand`, in the order of its choices: fewer than the rules may allow.
    pub fn bets(&self, hand: &Hand) -> Vec<BetAction> {
        bets(hand, &self.spec)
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
        let row = self.row(&view);
        self.still_read()?;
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
        self.scaled(self.row(view).as_deref(), view, n, buckets)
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
        normalise(&mut out, n, k, view.throws(buckets));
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
        let row = self.row(&view)?;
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

/// What `player` does as the one to act in `hand`. None where it has no answer.
pub fn choice_of(player: &dyn Player, hand: &Hand, rng: &mut Rng) -> Option<Act> {
    let point = rng.unit();
    let chances = player.chances(hand, hand.hole(hand.actor()?))?;
    let mut acc = 0.0;
    let one = chances.iter().find(|choice| {
        acc += choice.1;
        point < acc
    });
    one.or(chances.last()).map(|choice| choice.0)
}

/// What is done where nobody has an answer: nothing thrown, no chip more than must be.
pub fn passive(hand: &Hand) -> Act {
    if hand.phase() == Phase::Drawing {
        Act::Draw(0)
    } else if hand.legal_bets().contains(&BetAction::Check) {
        Act::Bet(BetAction::Check)
    } else {
        Act::Bet(BetAction::Call)
    }
}

/// `hand` after `act`, whose draw is a mask over the cards of the player to act.
pub fn act_on(hand: &mut Hand, act: Act) -> Result<(), RuleError> {
    match act {
        Act::Bet(bet) => hand.bet(bet),
        Act::Draw(mask) => hand.draw(mask),
    }
}

/// Net chips of each seat once `hand` is played to its end, and how many decisions nobody had an answer to. Those are played
/// passively, without a draw.
pub fn play(hand: &Hand, players: &[&dyn Player], rng: &mut Rng) -> (Vec<f64>, u32) {
    let mut hand = hand.clone();
    let mut lost = 0;
    while let Some(seat) = hand.actor() {
        let act = choice_of(players[seat], &hand, rng).unwrap_or_else(|| {
            lost += 1;
            passive(&hand)
        });
        act_on(&mut hand, act).expect("an action the rules offer");
    }
    (
        (0..hand.n())
            .map(|seat| hand.payouts()[seat] as f64 - hand.contrib(seat) as f64)
            .collect(),
        lost,
    )
}
