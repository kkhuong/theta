//! The bunching effect in multiway pots: the cards of the players who folded before the flop are
//! not random, so each terminal's hands and board are weighted by the folded players' chance of
//! holding none of their cards.
//!
//! The weights come from a caller's `rho(dead cards)` (theta-postflop's
//! `bunching::Bunching::rho_mask`: exact counting up to three folded players, sampled beyond;
//! theta-api builds it), so this crate keeps no dependency on the heads-up engine. Model:
//! theta-postflop's `BunchingMethod::Marginal`, per board `B` the weight `rho(B)` and per player
//! and hand `q(h) = rho(B + h) / rho(B)`; a terminal weights the opponents' reaches by `q`, and
//! the traverser's values by `rho(B) q(h)`. The interactions between the cards of different
//! live hands are left out (heads-up they move per-hand EVs by about 5 % of the bunching effect:
//! theta-postflop's README, results/bunching_2026-12-14.md). Chance nodes keep their
//! `1 / (cards left)`. Only the full-width DCFR walks (`iterate` and the readers) use it, not
//! `mccfr`.

use std::collections::HashMap;

use rayon::prelude::*;

/// Per-board weights of a game (`Game::set_bunching`).
pub struct Weights {
    pub(crate) boards: HashMap<u64, BoardWeights>,
    /// Folded players modelled (for reports).
    pub folded: usize,
}

pub(crate) struct BoardWeights {
    pub rb: f64,
    /// `[player][hand]`: `rho(B + h) / rho(B)` (0 for hands touching the board).
    pub q: Vec<Vec<f32>>,
}

impl Weights {
    /// Weights of every board from `root` (card mask) down: the root, every turn and river card.
    pub fn build(hands: &[Vec<u16>], root: u64, folded: usize, rho: &(dyn Fn(u64) -> f64 + Sync)) -> Weights {
        let cc = crate::multiway::showdown::combo_cards_table();
        let free: Vec<u8> = (0..52u8).filter(|c| root & 1 << c == 0).collect();
        let mut boards = vec![root];
        let n = root.count_ones();
        if n <= 4 {
            boards.extend(free.iter().map(|&t| root | 1 << t));
        }
        if n == 3 {
            for (i, &t) in free.iter().enumerate() {
                for &r in &free[i + 1..] {
                    boards.push(root | 1 << t | 1 << r);
                }
            }
        }
        let built: Vec<(u64, BoardWeights)> = boards
            .par_iter()
            .map(|&b| {
                let rb = rho(b);
                let mut per_combo = vec![f32::NAN; 1326];
                let q = hands
                    .iter()
                    .map(|hs| {
                        hs.iter()
                            .map(|&c| {
                                let (x, y) = cc[c as usize];
                                let m = 1u64 << x | 1 << y;
                                if m & b != 0 {
                                    return 0.0;
                                }
                                if per_combo[c as usize].is_nan() {
                                    per_combo[c as usize] = if rb > 0.0 { (rho(b | m) / rb) as f32 } else { 0.0 };
                                }
                                per_combo[c as usize]
                            })
                            .collect()
                    })
                    .collect();
                (b, BoardWeights { rb, q })
            })
            .collect();
        Weights { boards: built.into_iter().collect(), folded }
    }

    /// Bytes held.
    pub fn memory_bytes(&self) -> usize {
        self.boards.values().map(|b| b.q.iter().map(|v| v.len() * 4).sum::<usize>() + 16).sum()
    }
}

/// `term.eval` with the bunching weights of `term.board` (when set).
pub(crate) fn eval(w: Option<&Weights>, term: &crate::multiway::showdown::Terminal, kind: crate::multiway::showdown::Kind, out: &mut [f32]) {
    eval_routed(w, term, &term.route(kind), out);
}

/// `eval` with the terminal's kernel already chosen (`route` = `term.route(kind)`; the scaled reaches below do not
/// change it).
pub(crate) fn eval_routed(w: Option<&Weights>, term: &crate::multiway::showdown::Terminal, route: &crate::multiway::showdown::Route, out: &mut [f32]) {
    let Some(w) = w else {
        term.eval_routed(route, out);
        return;
    };
    let b = w.boards.get(&term.board).expect("bunching weights for every board of the game");
    let scaled: Vec<Vec<f32>> = term
        .reach
        .iter()
        .enumerate()
        .map(|(p, r)| if p == term.trav { r.to_vec() } else { r.iter().zip(&b.q[p]).map(|(&x, &q)| x * q).collect() })
        .collect();
    let refs: Vec<&[f32]> = scaled.iter().map(|v| v.as_slice()).collect();
    let t2 = crate::multiway::showdown::Terminal {
        trav: term.trav,
        hands: term.hands,
        strength: term.strength,
        n_strength: term.n_strength,
        reach: &refs,
        table: term.table,
        folded: term.folded,
        board: term.board,
        order: term.order,
    };
    t2.eval_routed(route, out);
    for (o, &q) in out.iter_mut().zip(&b.q[term.trav]) {
        *o = (*o as f64 * b.rb * q as f64) as f32;
    }
}
