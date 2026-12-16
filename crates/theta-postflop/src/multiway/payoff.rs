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
    /// Subtracted from each hand player's value (chip EV: their stack behind, so values are net).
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
            let vals = match cache.get(&ck) {
                Some(v) => v.clone(),
                None => {
                    let v = self.value.value(&end)?;
                    cache.insert(ck, v.clone());
                    v
                }
            };
            for p in 0..n {
                out[code * n + p] = (vals[self.seat[p]] - self.baseline[p]) as f32;
            }
        }
        Ok(out)
    }

    /// Sum of all seats' values (plus baselines) at one end: chip EV = chips in play minus rake;
    /// ICM = prize pool (+ bounties).
    pub fn total_value(&self, key: &EndKey, strength: &[Option<u32>]) -> Result<f64, String> {
        let (end, _) = self.end_state(key, strength);
        Ok(self.value.value(&end)?.iter().sum())
    }
}
