//! What an action gains over another, averaged over the hands of a class ("AKs") or of a kind ("Top pair"): the rows of the app's Fold view.
//! An EV, so the gain and its parts too, is averaged by how often each hand is dealt there (its reach x the other player's combos it leaves);
//! how often an action is taken, by the reach alone.

use super::exploit::r5;
use crate::named::Named;
use serde::Serialize;
use theta_postflop::exploit::{NP, WHY_PARTS};
use theta_postflop::solver::why::WhySplit;

/// Both views of `postflop_why`'s hands.
#[derive(Serialize)]
pub(crate) struct Averages {
    pub classes: Named<Average>,
    /// The strongest first, as `lines`.
    pub kinds: Named<Average>,
}

/// Some hands as one.
#[derive(Serialize)]
pub(crate) struct Average {
    combos: Option<f64>,
    /// How often they take the action, and the one it is compared with.
    frequency: Option<f64>,
    base_frequency: Option<f64>,
    gain: Option<f64>,
    parts: Named<Option<f64>>,
}

/// The sums an average is made of.
#[derive(Clone, Default)]
struct Sums {
    reach: f64,
    taken: f64,
    base_taken: f64,
    dealt: f64,
    gain: f64,
    parts: [f64; NP],
}

impl Sums {
    fn average(&self) -> Average {
        let of_range = |sum: f64| r5(sum / self.reach);
        let of_deals = |sum: f64| r5(sum / self.dealt);
        Average {
            combos: r5(self.reach),
            frequency: of_range(self.taken),
            base_frequency: of_range(self.base_taken),
            gain: of_deals(self.gain),
            parts: WHY_PARTS
                .into_iter()
                .zip(self.parts.map(of_deals))
                .collect(),
        }
    }
}

/// The hands of a split that count, each with how often it is dealt (`theta_postflop::exploit::why_by_kind`).
pub(super) struct Split<'a> {
    pub view: &'a WhySplit,
    pub hands: &'a [usize],
    /// Where each of the view's hands is among the 1326, and how often each of those is dealt.
    pub index: &'a [usize],
    pub dealt: &'a [f64],
}

impl Split<'_> {
    /// Averages by the group of each hand of the 1326, the groups in the order of `groups`; one without hands is left out.
    pub(super) fn by<'g>(
        &self,
        groups: impl Iterator<Item = &'g str>,
        group_of: impl Fn(usize) -> &'g str,
    ) -> Named<Average> {
        let mut found: Vec<(&str, Sums)> = groups.map(|group| (group, Sums::default())).collect();
        for &h in self.hands {
            let (hand, view) = (self.index[h], self.view);
            let group = group_of(hand);
            let Some((_, sums)) = found.iter_mut().find(|(name, _)| *name == group) else {
                continue;
            };
            let (reach, dealt) = (view.reach[h], self.dealt[hand]);
            sums.reach += reach;
            sums.taken += reach * view.freq[h];
            sums.base_taken += reach * view.base_freq[h];
            sums.dealt += dealt;
            sums.gain += dealt * view.gain[h];
            for (sum, part) in sums.parts.iter_mut().zip(view.parts[h]) {
                *sum += dealt * part;
            }
        }
        found
            .into_iter()
            .filter(|(_, sums)| sums.reach > 0.0)
            .map(|(group, sums)| (group, sums.average()))
            .collect()
    }
}
