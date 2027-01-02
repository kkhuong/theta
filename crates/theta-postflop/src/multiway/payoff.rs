//! Terminal payoffs: side pots, rake, and the hand-end valuation (chip EV, ICM, MTT ICM, FGS, knockout and
//! progressive bounties), which the caller passes in as an [`EndValue`] (theta-api wraps theta-preflop's
//! `Valuation::end`; the postflop engine does not depend on the preflop engine, docs/ARCHITECTURE.md).
//!
//! Each terminal is a pair (postflop investment per player, who folded). For every weak order of the
//! players still in (who beats whom, ties included) the pots are distributed exactly as theta-preflop's
//! `betting::end_state` does: the uncalled part of the largest investment goes back
//! first, side pots are built from the amounts invested, each pot is raked separately with the per-hand
//! cap shared between them (so the total rake is fraction x the contested pot, at most the cap, up to
//! rounding), and what a pot does not divide into goes a unit each to the tied winners, the first to act first
//! (`theta_cards::pots::chop`). A pot that reached
//! the flop is always raked, uncontested or not ("no flop no drop" never applies postflop).
//! Pots made before the board are layers of the same kind where a player has no chips behind: [`Before`].
//! The resulting [`HandEnd`] (final stacks of the whole table and who busted whom) is valued once per
//! distinct state by the [`EndValue`].

use theta_runtime::error::Error;
use theta_runtime::err;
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
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error>;
    /// Chip EV (the separable showdown evaluators apply).
    fn chip_ev(&self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RakeRule {
    pub fraction: f64,
    /// Cap per hand, units.
    pub cap: i64,
}

/// The starting pot in layers, for a pot with a player who was all-in before the board: a layer above what this player put in is not theirs to win.
/// The one place that makes them; empty where everybody can win the whole pot (nobody all-in, or everybody put in the same). Bets after the board go on
/// from here ([`PayoffModel::end_state`]): a pot is made of what each put in over the whole hand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Before {
    /// By player: chips put in that others had to match.
    put: Vec<i64>,
    /// The same of who folded, as far as it is known.
    folded: Vec<i64>,
    /// By player: the level up to which they can win, and from which their bets after the board count on. An all-in player's is what they put in, the
    /// others' is the highest there is.
    level: Vec<i64>,
}

impl Before {
    /// `put_in` and `behind`: by player, what each put into `pot` before the board that others had to match, and has left; `folded`: the same of each
    /// player who folded. What else is in the pot (an ante the big blind paid for the table, calls of a folded player nobody told of) is the main pot's.
    pub fn of(put_in: &[i64], folded: &[i64], behind: &[i64], pot: i64) -> Result<Before, Error> {
        let n = behind.len();
        if put_in.len() != n {
            return Err(err!("what {} players put in before the board, for {n} players", put_in.len()));
        }
        let top = put_in.iter().copied().max().unwrap_or(0);
        let level: Vec<i64> = put_in.iter().zip(behind).map(|(&x, &b)| if b == 0 { x } else { top }).collect();
        if level.iter().all(|&l| l == top) {
            return Ok(Before::default());
        }
        if put_in.iter().chain(folded).any(|&x| x < 0) {
            return Err("what a player put in before the board can't be negative".into());
        }
        let before = Before { put: put_in.to_vec(), folded: folded.iter().map(|&x| x.min(top)).collect(), level };
        let left = before.main(pot);
        let lowest = before.level.iter().copied().min().unwrap_or(0);
        if left < -Before::slack(pot, n) || left + (0..n).map(|p| before.within(p, 0, 0, lowest)).sum::<i64>() + before.of_folded(0, lowest).0 < 0 {
            return Err(err!("the players put in more before the board than is in the pot: {} and {pot}, in parts of a chip", pot - left));
        }
        Ok(before)
    }

    /// How far what `n` players typed may be from the pot: 6.67 three times in a pot of 20.
    pub fn slack(pot: i64, n: usize) -> i64 {
        (pot / 100).max(n as i64)
    }

    fn level(&self, p: usize) -> i64 {
        self.level.get(p).copied().unwrap_or(0)
    }

    /// The chips of the pot that are in no layer: the main pot's.
    fn main(&self, pot: i64) -> i64 {
        pot - self.put.iter().chain(&self.folded).sum::<i64>()
    }

    /// Player `p`'s chips between two levels, who put in `after` after the board.
    fn within(&self, p: usize, after: i64, from: i64, to: i64) -> i64 {
        let (put, level) = (self.put.get(p).copied().unwrap_or(0), self.level(p));
        (put.min(to) - from).max(0) + ((level + after).min(to) - level.max(from)).max(0)
    }

    /// The same of all who folded before the board, and how many of them have any there.
    fn of_folded(&self, from: i64, to: i64) -> (i64, usize) {
        self.folded.iter().map(|&x| x.min(to) - from).filter(|&x| x > 0).fold((0, 0), |(sum, k), x| (sum + x, k + 1))
    }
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
    /// Who can win which part of it.
    pub before: Before,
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

/// Every order the players still in can finish in, ties included: `strength[p]` as `code_of` reads it.
fn orders(folded: &[bool]) -> Vec<Vec<Option<u32>>> {
    let active: Vec<usize> = (0..folded.len()).filter(|&p| !folded[p]).collect();
    let m = active.len();
    // Every assignment of ranks 0..m-1 (0 best) that is a weak order (uses 0..max densely).
    (0..m.pow(m as u32))
        .filter_map(|mut x| {
            let mut ranks = vec![0usize; m];
            for v in ranks.iter_mut() {
                *v = x % m;
                x /= m;
            }
            let max = *ranks.iter().max()?;
            (0..=max).all(|k| ranks.contains(&k)).then(|| {
                let mut strength = vec![None; folded.len()];
                active.iter().zip(ranks).for_each(|(&p, r)| strength[p] = Some((m - r) as u32));
                strength
            })
        })
        .collect()
}

/// Whether what a player loses by folding is settled there: at every end they lose the same for the same chips put in, whoever wins and whatever
/// the others still bet. So it is with chips, raked or not; with prizes and bounties it depends on who wins. `tables`: the ends' payoffs
/// ([`PayoffModel::table`]).
pub fn folds_are_settled(ends: &[EndKey], tables: &[Vec<f32>]) -> bool {
    let mut losses = std::collections::HashMap::new();
    ends.iter().zip(tables).all(|(end, table)| {
        let n = end.folded.len();
        let codes: Vec<usize> = orders(&end.folded).iter().map(|s| code_of(s)).collect();
        (0..n).filter(|&p| end.folded[p]).all(|p| {
            codes.iter().all(|code| {
                let loss = table[code * n + p];
                *losses.entry((p, end.invested[p])).or_insert(loss) == loss
            })
        })
    })
}

/// Code of a showdown: `strength[p]` (bigger wins) of each player still in, `None` if folded.
#[inline(always)]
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
    /// `before`: who can win which part of the pot (default: everybody all of it).
    pub fn new(value: Arc<dyn EndValue>, seat: Vec<usize>, behind: Vec<i64>, pot: i64, before: Before, rake: Option<RakeRule>, chip: i64) -> Result<PayoffModel, Error> {
        let n = seat.len();
        let mut model = PayoffModel { value, seat, behind, pot, before, rake, baseline: vec![0.0; n] };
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
            return Err(err!("player {p}'s equity is not a number"));
        }
        model.baseline = low;
        Ok(model)
    }

    /// What to add to each player's net value to report it: nothing under chip EV (its EVs are net, chips won), the
    /// baseline under every other valuation (its EVs are the player's whole equity).
    pub fn add_back(&self) -> Vec<f64> {
        if self.value.chip_ev() { vec![0.0; self.baseline.len()] } else { self.baseline.clone() }
    }

    /// `end` with the part of the biggest investment that nobody called taken back. Two ends that differ only in that pay the same.
    pub fn without_uncalled(&self, end: &EndKey) -> EndKey {
        // (Counted on from the level of the starting pot that each can win.)
        let put_in = |p: usize| self.before.level(p) + end.invested[p];
        let mut end = end.clone();
        let Some(top) = (0..end.invested.len()).max_by_key(|&p| put_in(p)) else { return end };
        let second = (0..end.invested.len()).filter(|&p| p != top).map(put_in).max().unwrap_or(0);
        // (Only what was bet after the board: chips of before are in the pot.)
        let back = (put_in(top) - second).min(end.invested[top]);
        end.invested[top] -= back.max(0);
        end
    }

    /// Pots of one end: final stacks of every seat and who busted whom.
    pub fn end_state(&self, key: &EndKey, strength: &[Option<u32>]) -> (HandEnd, i64) {
        let key = &self.without_uncalled(key);
        let seats = self.behind.len();
        // Counted on from the level of the starting pot that each can win.
        let mut invested = vec![0i64; seats];
        let mut player = vec![None; seats];
        let mut unfolded = vec![];
        let mut start_stacks = self.behind.clone();
        let mut ranks = vec![];
        for (p, &s) in self.seat.iter().enumerate() {
            invested[s] = self.before.level(p) + key.invested[p];
            player[s] = Some(p);
            start_stacks[s] -= key.invested[p];
            if !key.folded[p] {
                unfolded.push(s);
                ranks.push(strength[p].unwrap_or(0) as i64);
            }
        }
        // A seat's chips between two levels.
        let within = |s: usize, invested: &[i64], from: i64, to: i64| player[s].map_or(0, |p| self.before.within(p, invested[s] - self.before.level(p), from, to));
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
            let mut pot = if i == 0 { self.before.main(self.pot) } else { 0 };
            let (of_folded, mut contributors) = self.before.of_folded(level, order[i].invested);
            pot += of_folded;
            for p in 0..seats {
                if (i == 0 && self.seat.contains(&p)) || invested[p] - level > 0 {
                    pot += within(p, &invested, level, order[i].invested);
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
            // (The players are in the order they act.)
            let mut in_order = winners.clone();
            in_order.sort_by_key(|&s| player[s]);
            in_order.iter().zip(theta_cards::pots::chop(pot, ties)).for_each(|(&s, share)| stacks[s] += share);
        }
        for p in 0..seats {
            if invested[p] > level {
                stacks[p] += within(p, &invested, level, i64::MAX);
            }
        }
        for list in busted_by.iter_mut().flatten() {
            list.sort_unstable();
        }
        (HandEnd { stacks, split, busted_by, contestants: unfolded.len() }, raked)
    }

    /// Value of each hand player (minus baseline) for every weak-order code: `[code * n + player]`.
    /// Codes that cannot occur hold 0.
    pub fn table(&self, key: &EndKey, cache: &mut std::collections::HashMap<Vec<i64>, Vec<f64>>) -> Result<Vec<f32>, Error> {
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
    fn each_order(&self, key: &EndKey, cache: &mut std::collections::HashMap<Vec<i64>, Vec<f64>>, f: &mut dyn FnMut(usize, &[f64])) -> Result<(), Error> {
        for strength in orders(&key.folded) {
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
    pub fn total_value(&self, key: &EndKey, strength: &[Option<u32>]) -> Result<f64, Error> {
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
        fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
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
        let model = PayoffModel { value: Arc::new(Contestants), seat: vec![0, 1, 2], behind: vec![500, 1000, 1000], pot: 300, before: Default::default(), rake, baseline: vec![0.0; 3] };
        let (end, _) = model.end_state(&EndKey { invested: vec![500, 900, 900], folded: vec![false; 3] }, &[Some(3), Some(2), Some(1)]);
        assert_eq!(end.stacks, [1620, 880, 100]);
    }

    /// The final stacks, who is out and the rake with `put_in` before the board, everybody ranked by `hands` (0: folded).
    fn ends(put_in: &[i64], behind: &[i64], pot: i64, rake: Option<RakeRule>, after: &[i64], hands: &[u32]) -> (Vec<i64>, Vec<Option<Vec<usize>>>, i64) {
        let n = behind.len();
        let before = Before::of(put_in, &[], behind, pot).unwrap();
        let model = PayoffModel { value: Arc::new(Contestants), seat: (0..n).collect(), behind: behind.to_vec(), pot, before, rake, baseline: vec![0.0; n] };
        let strength: Vec<Option<u32>> = hands.iter().map(|&h| (h > 0).then_some(h)).collect();
        let (end, raked) = model.end_state(&EndKey { invested: after.to_vec(), folded: hands.iter().map(|&h| h == 0).collect() }, &strength);
        assert_eq!(end.stacks.iter().sum::<i64>() + raked, behind.iter().sum::<i64>() + pot, "chips are lost or made");
        (end.stacks, end.busted_by, raked)
    }

    /// A player all-in before the board wins of each other player what they put in at most, whatever is bet after it (2026-12-29: the whole pot).
    #[test]
    fn a_side_pot_made_before_the_board_is_the_others() {
        let three = |hands: [u32; 3], after: [i64; 3]| ends(&[12, 6, 12], &[50, 0, 50], 30, None, &after, &hands).0;
        // B's hand is the best: the main pot, and the side pot of 12 to the better of A and C, or half each.
        assert_eq!(three([2, 3, 1], [0; 3]), [62, 18, 50]);
        assert_eq!(three([1, 3, 1], [0; 3]), [56, 18, 56]);
        assert_eq!(three([3, 2, 1], [0; 3]), [80, 0, 50]);
        assert_eq!(three([3, 3, 1], [0; 3]), [71, 9, 50]);
        // A bet that is called is in the side pot, one that is not goes back: C folds, and A has the side pot whatever B holds.
        assert_eq!(three([2, 3, 1], [20, 0, 20]), [82, 18, 30]);
        assert_eq!(three([1, 3, 0], [20, 0, 0]), [62, 18, 50]);
        assert_eq!(three([3, 1, 0], [20, 0, 0]), [80, 0, 50]);
    }

    /// Two short players all-in with different amounts, dead chips, a player all-in after the board, and who busts whom: who wins the pot with the last chips.
    #[test]
    fn two_short_players_make_three_pots() {
        // Main 4 x 4 + 5 dead = 21, then 3 x 6 = 18 (B, C, D), then 2 x 5 = 10 (C, D), and 2 x 8 after the board.
        let four = |hands: [u32; 4], after: [i64; 4]| ends(&[4, 10, 15, 15], &[0, 0, 8, 90], 49, None, &after, &hands);
        assert_eq!(four([4, 3, 2, 1], [0; 4]), (vec![21, 18, 18, 90], vec![None; 4], 0));
        assert_eq!(four([4, 3, 2, 1], [0, 0, 8, 8]).0, [21, 18, 26, 82]);
        assert_eq!(four([1, 2, 3, 4], [0, 0, 8, 20]), (vec![0, 0, 0, 147], vec![Some(vec![3]), Some(vec![3]), Some(vec![3]), None], 0));
        assert_eq!(four([2, 4, 1, 3], [0, 0, 8, 8]), (vec![0, 39, 0, 108], vec![Some(vec![1]), None, Some(vec![3]), None], 0));
        assert_eq!(four([1, 2, 0, 3], [0; 4]).0, [0, 0, 8, 139]);
    }

    /// Chips that nobody told of are in the main pot (the ante the big blind paid); a folded player's above a short one's are not; equal amounts, or
    /// nobody all-in, are one pot; what cannot be is refused.
    #[test]
    fn dead_chips_are_in_the_main_pot() {
        // (6 x 3 and 2 dead.)
        assert_eq!(ends(&[12, 6, 12], &[50, 0, 50], 32, None, &[0; 3], &[2, 3, 1]).0, [62, 20, 50]);
        // All-in for 1 with an ante of 5 in the pot: 3 and 5.
        assert_eq!(ends(&[5, 1, 5], &[50, 0, 50], 16, None, &[0; 3], &[2, 3, 1]).0, [58, 8, 50]);
        // A folded blind of 5: 1 of it is the short player's to win.
        let before = Before::of(&[10, 1, 10], &[5], &[50, 0, 50], 26).unwrap();
        let model = PayoffModel { value: Arc::new(Contestants), seat: vec![0, 1, 2], behind: vec![50, 0, 50], pot: 26, before, rake: None, baseline: vec![0.0; 3] };
        let (end, _) = model.end_state(&EndKey { invested: vec![0; 3], folded: vec![false; 3] }, &[Some(2), Some(3), Some(1)]);
        assert_eq!(end.stacks, [72, 4, 50]);
        for (put_in, behind) in [([12, 6, 12], [50, 1, 50]), ([10, 10, 10], [50, 0, 50]), ([5, 10, 10], [50, 0, 50])] {
            assert_eq!(Before::of(&put_in, &[], &behind, 31).unwrap(), Before::default(), "{put_in:?} {behind:?}");
        }
        assert!(Before::of(&[12, 6, 12], &[], &[50, 0, 50], 20).unwrap_err().to_string().contains("more before the board"));
        assert!(Before::of(&[-1, 6, 12], &[], &[50, 0, 50], 20).is_err());
    }

    /// B is all-in before the board, C on the flop, D on the river, A covers: a main pot and three side pots, each with its own players.
    #[test]
    fn all_ins_before_and_after_the_board_stack() {
        let hand = |hands: [u32; 4]| ends(&[10, 4, 10, 10], &[90, 0, 5, 30], 36, None, &[40, 0, 5, 30], &hands).0;
        // 4 x 4 + 2 dead = 18; 3 x 6 + 3 x 5 = 33; 2 x 25 = 50; A's last 10 go back.
        assert_eq!(hand([1, 4, 3, 2]), [60, 18, 33, 50]);
        assert_eq!(hand([1, 2, 4, 3]), [60, 0, 51, 50]);
        assert_eq!(hand([4, 3, 2, 1]), [161, 0, 0, 0]);
        // A bets all-in and C and D fold: the side pot is A's, B shows down for the main pot.
        assert_eq!(ends(&[10, 4, 10, 10], &[90, 0, 5, 30], 36, None, &[90, 0, 0, 0], &[1, 4, 0, 0]).0, [108, 18, 5, 30]);
        // Short and middle tie for the main pot, middle and big play the next one.
        assert_eq!(hand([1, 3, 3, 2]), [60, 9, 42, 50]);
    }

    /// Every pot is raked, the main pot first, up to the hand's cap.
    #[test]
    fn side_pots_made_before_the_board_are_raked_as_the_others() {
        let raked = |cap: i64, hands: [u32; 3]| ends(&[1200, 600, 1200], &[5000, 0, 5000], 3000, Some(RakeRule { fraction: 0.1, cap }), &[0; 3], &hands);
        assert_eq!(raked(10_000, [2, 3, 1]).0, [6080, 1620, 5000]);
        assert_eq!(raked(200, [2, 3, 1]).0, [6180, 1620, 5000]);
        assert_eq!(raked(10_000, [2, 3, 0]).2, 300);
    }

    /// Every way of who put in what, who is all-in and who beats whom, for 2 to 6 players, against each chip handed out by itself: to the best hand of those
    /// who can win it.
    #[test]
    fn pots_before_the_board_are_paid_chip_by_chip() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut roll = |k: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 20) % k
        };
        let mut layered = 0;
        for _ in 0..20_000 {
            let n = 2 + roll(5) as usize;
            // (Multiples of 60: any split is whole.)
            let put: Vec<i64> = (0..n).map(|_| 60 * roll(5) as i64).collect();
            let behind: Vec<i64> = (0..n).map(|_| 60 * [0, 2, 4][roll(3) as usize]).collect();
            let bet = 60 * roll(6) as i64;
            let after: Vec<i64> = behind.iter().map(|&b| b.min(bet)).collect();
            let pot = put.iter().sum::<i64>() + 60 * roll(3) as i64;
            let hands: Vec<u32> = (0..n).map(|_| 1 + roll(4) as u32).collect();
            let top = put.iter().copied().max().unwrap();
            let all_in = behind.contains(&0);
            let mut want: Vec<i64> = (0..n).map(|p| behind[p] - after[p]).collect();
            let mut give = |chips: i64, can: &dyn Fn(usize) -> bool| {
                let best = (0..n).filter(|&p| can(p)).map(|p| hands[p]).max().unwrap();
                let winners: Vec<usize> = (0..n).filter(|&p| can(p) && hands[p] == best).collect();
                winners.iter().for_each(|&w| want[w] += chips / winners.len() as i64);
            };
            let mut left = pot;
            for level in (0..top).step_by(60) {
                let can = |p: usize| behind[p] > 0 || put[p] > level;
                for _ in put.iter().filter(|&&x| x > level) {
                    left -= 60;
                    if all_in { give(60, &can) } else { give(60, &|_| true) }
                }
            }
            give(left, &|_| true);
            for level in (0..bet).step_by(60) {
                (0..n).filter(|&p| after[p] > level).for_each(|_| give(60, &|p| after[p] > level));
            }
            let (got, _, _) = ends(&put, &behind, pot, None, &after, &hands);
            assert_eq!(got, want, "put in {put:?} of {pot}, behind {behind:?}, after {after:?}, hands {hands:?}");
            layered += (Before::of(&put, &[], &behind, pot).unwrap() != Before::default()) as u32;
        }
        assert!(layered > 5_000, "{layered}");
    }

    /// A fold and a showdown that end in the same stacks are two ends to the valuation (FGS follows three-way pots
    /// up only to `depth_3way`): the value cache shared by a game's terminals keeps them apart. Until 2026-12-22 the
    /// second terminal got the first one's values.
    #[test]
    fn a_fold_and_a_showdown_with_the_same_stacks_are_valued_apart() {
        let model = PayoffModel { value: Arc::new(Contestants), seat: vec![0, 1, 2], behind: vec![1000; 3], pot: 300, before: Default::default(), rake: None, baseline: vec![0.0; 3] };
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
