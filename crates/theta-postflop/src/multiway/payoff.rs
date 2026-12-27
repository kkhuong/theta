//! Terminal payoffs: side pots, rake, and the hand-end valuation (chip EV, ICM, MTT ICM, FGS, knockout and
//! progressive bounties), which the caller passes in as an [`EndValue`] (theta-api wraps theta-preflop's
//! `Valuation::end`; the postflop engine does not depend on the preflop engine, docs/ARCHITECTURE.md).
//!
//! Each terminal is a pair (postflop investment per player, who folded). For every weak order of the
//! players still in (who beats whom, ties included) the pots are distributed exactly as theta-preflop's
//! `betting::end_state` does outside HRC mode: the uncalled part of the largest investment goes back
//! first, side pots are built from the amounts invested, each pot is raked separately with the per-hand
//! cap shared between them (so the total rake is fraction x the contested pot, at most the cap, up to
//! rounding), and an odd chip goes to the tied winner with the smallest investment. A pot that reached
//! the flop is always raked, uncontested or not ("no flop no drop" never applies postflop).
//! The resulting [`HandEnd`] (final stacks of the whole table and who busted whom) is valued once per
//! distinct state by the [`EndValue`].

use crate::multiway::tree::EndKey;
use std::sync::Arc;

/// The end of a hand, as theta-preflop's `betting::EndState` (same fields, same meaning).
#[derive(Clone, Debug)]
pub struct HandEnd {
    /// Final stack of every seat of the table.
    pub stacks: Vec<i64>,
    /// Whether any pot was split between tied hands.
    pub split: bool,
    /// For each seat that busted, the seats that won its last chips.
    pub busted_by: Vec<Option<Vec<usize>>>,
    /// Number of players who had not folded.
    pub contestants: usize,
}

/// The value of a hand's end for every seat of the table (chips for chip EV, $ for ICM and the other models).
pub trait EndValue: Send + Sync {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String>;
    /// Chip EV (the separable showdown evaluators apply).
    fn chip_ev(&self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RakeRule {
    pub fraction: f64,
    /// Cap per hand, units.
    pub cap: i64,
}

pub struct PayoffModel {
    /// The hand-end valuation (chip EV, ICM, ...).
    pub value: Arc<dyn EndValue>,
    /// Table seat of each player in the hand (action order).
    pub seat: Vec<usize>,
    /// Chips behind at the start of the flop, every seat (units).
    pub behind: Vec<i64>,
    /// Starting pot (dead money for the postflop game), units.
    pub pot: i64,
    pub rake: Option<RakeRule>,
    /// Subtracted in f64 from each hand player's value before the f32 payoff table is made, so the solver works on
    /// what a hand wins or loses and never on whole equities ([`PayoffModel::new`] fills it in). Chip EV: their stack
    /// behind. Tournament models: their equity when they win nothing of the pot; `Game` adds it back to every EV it
    /// reports ([`PayoffModel::add_back`]). Whole equities in f32 (as until 2026-12-24) split hands that tie exactly,
    /// and a tree with suits reduced then converges on a wrong answer (results/3way_icm_baseline_2026-12-24).
    pub baseline: Vec<f64>,
}

/// Number of weak-order codes for `n` players: rank (0 = best) of each player in base 4.
pub fn codes(n: usize) -> usize {
    4usize.pow(n as u32)
}

/// Code of a showdown: `strength[p]` (bigger wins) of each player still in, `None` if folded.
#[inline]
pub fn code_of(strength: &[Option<u32>]) -> usize {
    let mut code = 0;
    let mut mul = 1;
    for (p, s) in strength.iter().enumerate() {
        if let Some(s) = s {
            // Rank = number of distinct strengths above (among players in).
            let mut above: [u32; 4] = [u32::MAX; 4];
            let mut k = 0;
            for o in strength.iter().flatten() {
                if o > s && !above[..k].contains(o) {
                    above[k] = *o;
                    k += 1;
                }
            }
            code += k * mul;
        }
        let _ = p;
        mul *= 4;
    }
    code
}

impl PayoffModel {
    /// The payoffs of a hand with each player's baseline worked out: the stack behind under chip EV (in the
    /// caller's chips: `chip` units each, [`super::tree::TreeConfig::chip`]), and under any other valuation the player's lowest value when the hand is checked down (they
    /// win nothing). One rule for every model, whatever a value holds (bounties, prizes already locked up, later hands).
    pub fn new(value: Arc<dyn EndValue>, seat: Vec<usize>, behind: Vec<i64>, pot: i64, rake: Option<RakeRule>, chip: i64) -> Result<PayoffModel, String> {
        let n = seat.len();
        let mut model = PayoffModel { value, seat, behind, pot, rake, baseline: vec![0.0; n] };
        if model.value.chip_ev() {
            model.baseline = model.seat.iter().map(|&s| model.behind[s] as f64 / chip as f64).collect();
            return Ok(model);
        }
        let mut low = vec![f64::INFINITY; n];
        let checked_down = EndKey { invested: vec![0; n], folded: vec![false; n] };
        model.each_order(&checked_down, &mut Default::default(), &mut |_, vals| {
            for (p, l) in low.iter_mut().enumerate() {
                *l = l.min(vals[model.seat[p]]);
            }
        })?;
        if let Some(p) = low.iter().position(|x| !x.is_finite()) {
            return Err(format!("player {p}'s equity is not a number"));
        }
        model.baseline = low;
        Ok(model)
    }

    /// What to add to each player's net value to report it: nothing under chip EV (its EVs are net, chips won), the
    /// baseline under every other valuation (its EVs are the player's whole equity).
    pub fn add_back(&self) -> Vec<f64> {
        if self.value.chip_ev() { vec![0.0; self.baseline.len()] } else { self.baseline.clone() }
    }

    /// Pots of one end: final stacks of every seat and who busted whom.
    pub fn end_state(&self, key: &EndKey, strength: &[Option<u32>]) -> (HandEnd, i64) {
        let seats = self.behind.len();
        let mut invested = vec![0i64; seats];
        let mut unfolded = vec![];
        let mut start_stacks = self.behind.clone();
        let mut ranks = vec![];
        for (p, &s) in self.seat.iter().enumerate() {
            invested[s] = key.invested[p];
            start_stacks[s] -= key.invested[p];
            if !key.folded[p] {
                unfolded.push(s);
                ranks.push(strength[p].unwrap_or(0) as i64);
            }
        }
        // The uncalled part of the biggest investment goes back first.
        if let Some(top) = (0..seats).max_by_key(|&p| (invested[p], std::cmp::Reverse(p))) {
            let second = (0..seats).filter(|&p| p != top).map(|p| invested[p]).max().unwrap_or(0);
            if invested[top] > second {
                start_stacks[top] += invested[top] - second;
                invested[top] = second;
            }
        }
        let final_stacks = start_stacks.clone();
        struct Entry {
            rank: i64,
            invested: i64,
            player: usize,
        }
        let mut order: Vec<Entry> = unfolded
            .iter()
            .zip(&ranks)
            .map(|(&player, &rank)| Entry { rank, invested: invested[player], player })
            .collect();
        order.sort_by(|a, b| b.rank.cmp(&a.rank).then(a.invested.cmp(&b.invested)).then(b.player.cmp(&a.player)));
        let mut position = vec![None; seats];
        for (i, e) in order.iter().enumerate() {
            position[e.player] = Some(i);
        }
        let mut stacks = final_stacks.clone();
        let mut busted_by: Vec<Option<Vec<usize>>> = vec![None; seats];
        let mut split = false;
        let mut level = 0i64;
        let mut raked = 0i64;
        for i in 0..order.len() {
            if i != 0 && order[i].invested <= level {
                continue;
            }
            let ties = 1 + order[i + 1..].iter().take_while(|e| e.rank == order[i].rank).count();
            split |= ties > 1;
            let winners: Vec<usize> = order[i..i + ties].iter().map(|e| e.player).collect();
            let mut pot = if i == 0 { self.pot } else { 0 };
            let mut contributors = 0;
            for p in 0..seats {
                if (i == 0 && self.seat.contains(&p)) || invested[p] - level > 0 {
                    pot += (invested[p] - level).min(order[i].invested - level).max(0);
                    contributors += 1;
                    let beaten = position[p].map_or(true, |q| order[q].rank < order[i].rank);
                    if final_stacks[p] == 0 && invested[p] <= order[i].invested && beaten {
                        busted_by[p] = Some(winners.clone());
                    }
                }
            }
            level = order[i].invested;
            if contributors > 1 {
                if let Some(r) = self.rake {
                    if r.fraction > 0.0 && r.cap - raked > 0 {
                        let fee = ((pot as f64 * r.fraction).round() as i64).min(r.cap - raked);
                        pot -= fee;
                        raked += fee;
                    }
                }
            }
            for &w in &winners {
                stacks[w] += pot / ties as i64;
            }
            stacks[order[i].player] += pot % ties as i64;
        }
        for p in 0..seats {
            if invested[p] > level {
                stacks[p] += invested[p] - level;
            }
        }
        for list in busted_by.iter_mut().flatten() {
            list.sort_unstable();
        }
        (HandEnd { stacks, split, busted_by, contestants: unfolded.len() }, raked)
    }

    /// Value of each hand player (minus baseline) for every weak-order code: `[code * n + player]`.
    /// Codes that cannot occur hold 0.
    pub fn table(&self, key: &EndKey, cache: &mut std::collections::HashMap<Vec<i64>, Vec<f64>>) -> Result<Vec<f32>, String> {
        let n = self.seat.len();
        let mut out = vec![0f32; codes(n) * n];
        self.each_order(key, cache, &mut |code, vals| {
            for p in 0..n {
                let (v, base) = (vals[self.seat[p]], self.baseline[p]);
                // The same equity worked out from the seats in another order differs in its last bits: no payoff.
                let net = if (v - base).abs() <= 1e-13 * base.abs() { 0.0 } else { v - base };
                out[code * n + p] = net as f32;
            }
        })?;
        Ok(out)
    }

    /// `f(code, every seat's value)` for each weak order of the players still in at `key`, in f64.
    fn each_order(&self, key: &EndKey, cache: &mut std::collections::HashMap<Vec<i64>, Vec<f64>>, f: &mut dyn FnMut(usize, &[f64])) -> Result<(), String> {
        let n = self.seat.len();
        let active: Vec<usize> = (0..n).filter(|&p| !key.folded[p]).collect();
        let m = active.len();
        // Every assignment of ranks 0..m-1 (0 best) that is a weak order (uses 0..max densely).
        let total = m.pow(m as u32);
        for a in 0..total {
            let mut r = vec![0usize; m];
            let mut x = a;
            for v in r.iter_mut() {
                *v = x % m;
                x /= m;
            }
            let max = *r.iter().max().unwrap();
            if !(0..=max).all(|k| r.contains(&k)) {
                continue;
            }
            let mut strength = vec![None; n];
            for (k, &p) in active.iter().enumerate() {
                strength[p] = Some((m - r[k]) as u32);
            }
            let code = code_of(&strength);
            let (end, _) = self.end_state(key, &strength);
            let mut ck: Vec<i64> = end.stacks.clone();
            for b in &end.busted_by {
                match b {
                    None => ck.push(-1),
                    Some(v) => {
                        ck.push(-2);
                        ck.extend(v.iter().map(|&x| x as i64));
                    }
                }
            }
            ck.push(end.split as i64);
            // The cache is shared by every terminal of a game: a fold and a showdown can end in the same stacks, and
            // the valuation may tell them apart (FGS follows up three-way pots only to `depth_3way`).
            ck.push(end.contestants as i64);
            let vals = match cache.get(&ck) {
                Some(v) => v.clone(),
                None => {
                    let v = self.value.value(&end)?;
                    cache.insert(ck, v.clone());
                    v
                }
            };
            f(code, &vals);
        }
        Ok(())
    }

    /// Sum of all seats' values (plus baselines) at one end: chip EV = chips in play minus rake;
    /// ICM = prize pool (+ bounties).
    pub fn total_value(&self, key: &EndKey, strength: &[Option<u32>]) -> Result<f64, String> {
        let (end, _) = self.end_state(key, strength);
        Ok(self.value.value(&end)?.iter().sum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valuation that pays every seat the number of players who did not fold.
    struct Contestants;
    impl EndValue for Contestants {
        fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
            Ok(vec![end.contestants as f64; end.stacks.len()])
        }
        fn chip_ev(&self) -> bool {
            false
        }
    }

    /// The rake's cap is of the hand, not of each side pot: 180 of the main pot leaves 20 for the side pot.
    #[test]
    fn a_side_pot_is_raked_up_to_what_the_cap_leaves() {
        let rake = Some(RakeRule { fraction: 0.1, cap: 200 });
        let model = PayoffModel { value: Arc::new(Contestants), seat: vec![0, 1, 2], behind: vec![500, 1000, 1000], pot: 300, rake, baseline: vec![0.0; 3] };
        let (end, _) = model.end_state(&EndKey { invested: vec![500, 900, 900], folded: vec![false; 3] }, &[Some(3), Some(2), Some(1)]);
        assert_eq!(end.stacks, [1620, 880, 100]);
    }

    /// A fold and a showdown that end in the same stacks are two ends to the valuation (FGS follows three-way pots
    /// up only to `depth_3way`): the value cache shared by a game's terminals keeps them apart. Until 2026-12-22 the
    /// second terminal got the first one's values.
    #[test]
    fn a_fold_and_a_showdown_with_the_same_stacks_are_valued_apart() {
        let model = PayoffModel { value: Arc::new(Contestants), seat: vec![0, 1, 2], behind: vec![1000; 3], pot: 300, rake: None, baseline: vec![0.0; 3] };
        // Player 0 put nothing in after the flop: folded, or checked and lost the showdown.
        let folded = EndKey { invested: vec![0, 200, 200], folded: vec![true, false, false] };
        let shown = EndKey { invested: vec![0, 200, 200], folded: vec![false, false, false] };
        let mut cache = std::collections::HashMap::new();
        let a = model.table(&folded, &mut cache).unwrap();
        let b = model.table(&shown, &mut cache).unwrap();
        // Player 1 best, player 2 second, player 0 last: the same stacks in both.
        let (fold_code, show_code) = (code_of(&[None, Some(2), Some(1)]), code_of(&[Some(0), Some(2), Some(1)]));
        assert_eq!(model.end_state(&folded, &[None, Some(2), Some(1)]).0.stacks, model.end_state(&shown, &[Some(0), Some(2), Some(1)]).0.stacks);
        assert_eq!(a[fold_code * 3], 2.0);
        assert_eq!(b[show_code * 3], 3.0, "the showdown valued as the fold");
    }
}
