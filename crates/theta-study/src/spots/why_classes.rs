//! What an action gains over another, averaged over the hands of each class ("AKs"): the cells of the app's Insights and Fold views. (By kind of
//! hand: `theta_postflop::exploit::why_by_kind`, the `lines` of `postflop_why`.) An EV, so the gain and its parts too, is averaged by how often
//! each hand is dealt there (its reach x the other player's combos it leaves); how often an action is taken, by the reach alone.

use super::exploit::r5;
use crate::named::Named;
use serde::Serialize;
use std::collections::BTreeMap;
use theta_postflop::exploit::{NP, WHY_PARTS};
use theta_postflop::solver::why::WhySplit;
use theta_preflop::hands;

/// A hand of the split that counts.
pub(super) struct Row<'a> {
    /// Its place in the split.
    pub at: usize,
    pub class: &'a str,
    /// How often it is dealt there.
    pub dealt: f64,
    /// What it is, and what the action is with it ("Top pair", "value bet").
    pub kind: &'static str,
    pub bet: &'static str,
}

/// The hands of a class as one.
#[derive(Serialize)]
pub(crate) struct ClassAverage {
    combos: Option<f64>,
    /// How often they take the action, and the one it is compared with.
    frequency: Option<f64>,
    base_frequency: Option<f64>,
    gain: Option<f64>,
    parts: Named<Option<f64>>,
    /// What its hands are and what the action is with them, the most common first.
    kinds: Vec<&'static str>,
    bets: Vec<&'static str>,
}

/// The sums an average is made of.
#[derive(Default)]
struct Sums {
    reach: f64,
    taken: f64,
    base_taken: f64,
    dealt: f64,
    gain: f64,
    parts: [f64; NP],
    /// Reach by kind of hand and by kind of bet.
    kinds: Vec<(&'static str, f64)>,
    bets: Vec<(&'static str, f64)>,
}

impl Sums {
    fn add(&mut self, view: &WhySplit, row: &Row) {
        let reach = view.reach[row.at];
        self.reach += reach;
        self.taken += reach * view.freq[row.at];
        self.base_taken += reach * view.base_freq[row.at];
        self.dealt += row.dealt;
        self.gain += row.dealt * view.gain[row.at];
        for (sum, part) in self.parts.iter_mut().zip(view.parts[row.at]) {
            *sum += row.dealt * part;
        }
        count(&mut self.kinds, row.kind, reach);
        count(&mut self.bets, row.bet, reach);
    }

    fn average(self) -> ClassAverage {
        let of_range = |sum: f64| r5(sum / self.reach);
        let of_deals = |sum: f64| r5(sum / self.dealt);
        ClassAverage {
            combos: r5(self.reach),
            frequency: of_range(self.taken),
            base_frequency: of_range(self.base_taken),
            gain: of_deals(self.gain),
            parts: WHY_PARTS
                .into_iter()
                .zip(self.parts.map(of_deals))
                .collect(),
            kinds: most_common_first(self.kinds),
            bets: most_common_first(self.bets),
        }
    }
}

fn count(words: &mut Vec<(&'static str, f64)>, word: &'static str, reach: f64) {
    match words.iter_mut().find(|(had, _)| *had == word) {
        Some((_, sum)) => *sum += reach,
        None => words.push((word, reach)),
    }
}

fn most_common_first(mut words: Vec<(&'static str, f64)>) -> Vec<&'static str> {
    words.sort_by(|x, y| y.1.total_cmp(&x.1));
    words.into_iter().map(|(word, _)| word).collect()
}

/// Every class that has hands there, in the order of the classes.
pub(super) fn by_class(view: &WhySplit, rows: &[Row]) -> Named<ClassAverage> {
    let mut found: BTreeMap<usize, (&str, Sums)> = BTreeMap::new();
    for row in rows {
        let Some(class) = hands::class_index(row.class) else {
            continue;
        };
        found
            .entry(class)
            .or_insert_with(|| (row.class, Sums::default()))
            .1
            .add(view, row);
    }
    found
        .into_values()
        .map(|(class, sums)| (class, sums.average()))
        .collect()
}
