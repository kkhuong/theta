//! What a node shows per hand, read on the solver's own walk (the one that knows the bunching weights and the payouts): EVs in the
//! payoff's units or in chips, best-response values, equities. (Moved out of solver.rs, 2026-12-24.)

use theta_runtime::error::Error;
use rayon::prelude::*;

use super::{fast, permute_in, Game, Node, PathNode};
use crate::cards::Card;

impl Game {
    /// Per-hand EV of `player` at the node `path` (`tree::find` syntax) under the average
    /// strategies, in the game's payoff units (chips, or the utility / ICM / terminal values
    /// set with `set_utility`, `set_icm`, `set_terminal_values`), and each hand's weight (its
    /// reach to the node times the opponent's compatible reach). EV is NaN where the weight's
    /// opponent part is 0. Reaches follow the average strategies (and locks) from the root.
    /// With `set_fast_isomorphism`, call `sync_isomorphic` first when `path` goes through a
    /// turn or river card. On an isomorphic build any card works (a left-out card is answered
    /// from its twin).
    pub fn node_hand_evs(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>), Error> {
        self.node_hand_values(path, player, false)
    }

    /// [`Self::node_hand_evs`], or with `best_response` each hand's best-response value against the opponent's
    /// average strategy below the node (same units and weights): a subgame's own exploitability is the
    /// weight-weighted gain of the best responses.
    pub fn node_hand_values(&self, path: &str, player: usize, best_response: bool) -> Result<(Vec<f64>, Vec<f64>), Error> {
        self.node_values_paid(path, player, best_response, false)
    }

    /// [`Self::node_hand_evs`] in chips whatever the game pays (ICM, bounties): what [`Self::node_ev_weight_at`] is without
    /// bunching, which its walk does not know.
    pub fn node_chip_evs(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>), Error> {
        self.node_values_paid(path, player, false, true)
    }

    /// Each hand's equity at `path` (its share of the pot if the rest of the board is dealt with no more betting, against the
    /// opponent's reach there) with the solve's bunching weights on every runout, and its weight (as `node_hand_evs`), in
    /// this game's hand order. NaN for a hand that meets no opponent hand. The two players' equities add up to one.
    pub fn node_equity(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>), Error> {
        let v = self.walk_path(path)?;
        let opp = &v.reach[1 - player];
        let n = self.t.hands[player].len();
        let free: Vec<Card> = (0..crate::cards::NUM_CARDS as Card).filter(|c| !v.board.contains(c)).collect();
        let mut runouts = vec![v.board.clone()];
        while runouts[0].len() < 5 {
            // Each set of cards once: a street's cards in rising order.
            let from = v.board.len();
            runouts = runouts
                .iter()
                .flat_map(|b| free.iter().filter(move |&&c| b[from..].iter().all(|&x| x < c)).map(move |&c| b.iter().copied().chain([c]).collect()))
                .collect();
        }
        let sums = |boards: &[Vec<Card>]| {
            let mut s = [vec![0.0f64; n], vec![0.0f64; n]];
            for b in boards {
                let mask = b.iter().fold(0u64, |m, &c| m | 1 << c);
                let hit = |&(x, y): &(Card, Card)| mask & (1 << x | 1 << y) != 0;
                let ro: Vec<f32> = opp.iter().zip(&self.t.hands[1 - player]).map(|(&r, h)| if hit(h) { 0.0 } else { r }).collect();
                let (mut won, mut met) = (vec![0.0f32; n], vec![0.0f32; n]);
                let table = crate::tree::showdown_of(&self.t.hands, b);
                fast::showdown_terminal(&self.t, &table, player, &ro, (0.5, -0.5, 0.5), mask, &mut won);
                fast::fold_terminal(&self.t, player, &ro, 1.0, mask, &mut met);
                for (h, cards) in self.t.hands[player].iter().enumerate() {
                    if !hit(cards) {
                        s[0][h] += won[h] as f64;
                        s[1][h] += met[h] as f64;
                    }
                }
            }
            s
        };
        // In fixed chunks added in order: the same bits on every thread count.
        let parts: Vec<[Vec<f64>; 2]> = runouts.par_chunks(32).map(sums).collect();
        let total = |k: usize, h: usize| parts.iter().map(|p| p[k][h]).sum::<f64>();
        let eq = (0..n).map(|h| if total(1, h) > 0.0 { (total(0, h) / total(1, h)).clamp(0.0, 1.0) } else { f64::NAN }).collect();
        let w = self.match_weights(player, opp, &v.board).iter().zip(&v.reach[player]).map(|(&d, &r)| d * r as f64).collect();
        Ok((eq, w))
    }

    /// [`Self::node_hand_evs`]'s EVs less the payoff table's zero, as [`Self::hand_evs_from_zero`] gives the root's.
    pub(crate) fn node_hand_evs_from_zero(&self, path: &str, player: usize) -> Result<Vec<f64>, Error> {
        Ok(self.node_values_through(path, player, false, false, |x| x)?.0)
    }

    fn node_values_paid(&self, path: &str, player: usize, best_response: bool, chips: bool) -> Result<(Vec<f64>, Vec<f64>), Error> {
        self.node_values_through(path, player, best_response, chips, |v| if chips { v } else { self.in_payoff_units(player, v) })
    }

    /// The walk of the readers above, each value through `units`.
    fn node_values_through(&self, path: &str, player: usize, best_response: bool, chips: bool, units: impl Fn(f64) -> f64) -> Result<(Vec<f64>, Vec<f64>), Error> {
        let v = self.walk_path(path)?;
        let opp = &v.reach[1 - player];
        let out = self.node_raw_values(&v, player, best_response, chips);
        // Weights in the path's frame: bunching weights are suit-symmetric.
        let m = self.match_weights(player, opp, &v.board);
        let ev = out.iter().zip(&m).map(|(&x, &d)| units(x as f64 / d)).collect();
        let w = m.iter().zip(&v.reach[player]).map(|(&d, &r)| d * r as f64).collect();
        Ok((ev, w))
    }

    /// The walk itself from the node of `v`: each hand's value summed over the opponent's reach there, less the payoff table's zero.
    pub(super) fn node_raw_values(&self, v: &PathNode<'_>, player: usize, best_response: bool, chips: bool) -> Vec<f32> {
        // The node's board in the tree's frame (bunching weights are keyed by it).
        let tree_board: Vec<Card> = v.board.iter().map(|&c| v.map[c as usize]).collect();
        let pay = if chips { self.pay_chips(&tree_board) } else { self.pay_at(&tree_board) };
        self.raw_values_from(v, v.node, player, !best_response, pay)
    }

    /// The same from `node`, which is the node of `v` or a child of it that deals no card; `avg`: `player` plays his average, not his best.
    pub(super) fn raw_values_from(&self, v: &PathNode<'_>, node: &Node, player: usize, avg: bool, pay: fast::Pay<'_>) -> Vec<f32> {
        let opp = &v.reach[1 - player];
        let mut out = vec![0.0f32; self.t.hands[player].len()];
        match &v.perm {
            None => fast::br_walk(&self.t, node, player, opp, pay, self.measure(avg), &mut out),
            Some(q) => {
                let o = permute_in(opp, &q[1 - player]);
                let mut w = vec![0.0f32; out.len()];
                fast::br_walk(&self.t, node, player, &o, pay, self.measure(avg), &mut w);
                for (h, x) in out.iter_mut().enumerate() {
                    *x = w[q[player][h] as usize];
                }
            }
        }
        out
    }
}
