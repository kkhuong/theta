//! The f64 walks that measure a strategy (`Game::ev`, `exploitability`, `player_results`, node EVs; the f32 ones are
//! `fast::br_walk`), and what every measuring walk checks of suit twins (`crate::twins`,
//! results/suit_check_2026-12-24). Moved out of solver.rs on 2026-12-24, unchanged but for the check.

use std::sync::atomic::AtomicU64;

use rayon::prelude::*;

use super::{add, average, fast, fold_values, showdown_values, Game, Rake, Tables};
use crate::cards::Card;
use crate::tree::Node;
use crate::twins::left_out;

impl Game {
    /// How a measuring walk of this game runs: the average strategy or a best response, its count kept here.
    pub(super) fn measure(&self, avg: bool) -> fast::Measure<'_> {
        fast::Measure { avg, apart: &self.apart }
    }

    /// How many left-out cards the measuring walks of this game (exploitability, EVs) have valued on their own, all told: 0 while
    /// matching hands (suit twins) play alike and every left-out card is read from its twin. Read before and after a check:
    /// more after means the strategy treats matching hands differently, and the check measured it with every suit written
    /// out, which is what it gives up in the real game. Not counted yet: "trust the read" (`trust_readout`) and WHY's batched pieces.
    pub fn left_out_walks(&self) -> u64 {
        self.apart.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The suit swaps this game reads through, checked against its hands, its tree and its bunching weights
    /// (`twins::swaps`, `twins::deal`, `GameBunching::twins_alike`): what no walk could notice. Run when a game is built, before
    /// a file goes into it, and when bunching weights are set.
    pub fn verify_twins(&self) -> Result<(), String> {
        fn deals(n: &Node, check: &mut impl FnMut(&crate::tree::ChanceNode) -> Result<(), String>) -> Result<(), String> {
            match n {
                Node::Action(a) if a.board.len() < 5 => a.children.iter().try_for_each(|c| deals(c, check)),
                Node::Chance(c) => {
                    check(c)?;
                    // A river deal's subtrees deal no more cards.
                    if c.board.len() == 3 { c.children().iter().try_for_each(|c| deals(c, check)) } else { Ok(()) }
                }
                _ => Ok(()),
            }
        }
        let t = &self.t;
        let seats = [0, 1].map(|p| crate::twins::Seat { hands: &t.hands[p], weights: &t.weights[p], swaps: &t.suit_perm[p] });
        let root = &self.cfg.board;
        crate::twins::swaps(root, &t.sym, &seats)?;
        let held = t.hands.iter().flatten().fold(0u64, |m, &(a, b)| m | 1 << a | 1 << b);
        deals(&self.root, &mut |c| crate::twins::deal(&c.board, root.len(), &c.cards, &c.mirrors, &t.sym, held))?;
        match t.bunching.as_deref() {
            Some(w) => w.twins_alike(root, &t.sym, &seats),
            None => Ok(()),
        }
    }
}

/// Sum of a chance node's per-card rows (f64 walks), each card left out by the isomorphic
/// build (`mirrors`) taking its representative's row with the hands permuted, or its own (`own(i)` for the `i`-th:
/// `twins::left_out`), permuted alike.
pub(super) fn chance_rows_sum<'r>(
    g: &Tables,
    trav: usize,
    ch: &crate::tree::ChanceNode,
    rows: &'r [Vec<f64>],
    own: impl Fn(usize) -> Option<&'r Vec<f64>>,
    n: usize,
) -> Vec<f64> {
    let mut sum = rows.iter().fold(vec![0.0; n], |acc, r| add(acc, r.clone()));
    for (i, m) in ch.mirrors.iter().enumerate() {
        let perm = g.suit_perm[trav][m.pair as usize].as_ref().expect("mirror of an asymmetric range");
        let twin = own(i).unwrap_or(&rows[m.rep]);
        for (s, &q) in sum.iter_mut().zip(perm) {
            *s += twin[q as usize];
        }
    }
    sum
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Average,
    /// Max at every node of the traverser. `exploitability` uses this.
    /// The results walk's second buffer is `both_values`: the same max, except
    /// a locked node follows the average strategy.
    BestResponse,
}

/// Values of player `trav` against the opponent's average strategy.
///
/// At `trav`'s own nodes, `Average` follows the average strategy and
/// `BestResponse` takes the best action. `par` fans chance nodes. `fan` fans
/// action children; `ev` leaves it off so those sums stay in the serial order.
/// `apart` counts the left-out cards walked on their own (`twins::left_out`).
#[allow(clippy::too_many_arguments)]
pub(super) fn values(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    mode: Mode,
    rake: Rake,
    par: bool,
    fan: bool,
    apart: &AtomicU64,
) -> Vec<f64> {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            fold_values(g, trav, reach_o, u)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => showdown_values(
            g,
            table,
            trav,
            reach_o,
            *pot - rake.taken(*pot, *invested),
            invested[trav],
        ),
        Node::Chance(ch) => {
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |child: &Node, c: Card, reach_o: &[f32]| {
                let mut ro = reach_o.to_vec();
                for &h in &g.card_hands[1 - trav][c as usize] {
                    ro[h as usize] = 0.0;
                }
                let mut v = values(g, child, trav, &ro, mode, rake, child_par, fan, apart);
                for &h in &g.card_hands[trav][c as usize] {
                    v[h as usize] = 0.0;
                }
                v
            };
            // Each card's values in card order (shared river subtrees as instances, `crate::rivers`), summed in
            // that order.
            let k = ch.cards.len();
            let row = |i: usize, reach_o: &[f32]| ch.child(i).with(|x| one(x, ch.cards[i], reach_o));
            let rows: Vec<Vec<f64>> = if par || !ch.mirrors.is_empty() {
                (0..k).into_par_iter().map(|i| row(i, reach_o)).collect()
            } else {
                (0..k).map(|i| row(i, reach_o)).collect()
            };
            if !ch.mirrors.is_empty() {
                let own = left_out(&[reach_o], |_, q| fast::opponent_swap(g, trav, q), ch.mirrors.iter().copied(), apart, |m, r| row(m.rep, &r[0]));
                return chance_rows_sum(g, trav, ch, &rows, |i| own.row(i), n).into_iter().map(|x| x * ch.weight).collect();
            }
            rows.into_iter().fold(vec![0.0; n], add).into_iter().map(|x| x * ch.weight).collect()
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let avg = average(&a.sums(), n_act, n);
            let split = fan && a.children.len() > 1;
            if p == trav {
                let vals: Vec<Vec<f64>> = if split {
                    a.children
                        .par_iter()
                        .map(|c| values(g, c, trav, reach_o, mode, rake, par, fan, apart))
                        .collect()
                } else {
                    a.children
                        .iter()
                        .map(|c| values(g, c, trav, reach_o, mode, rake, par, fan, apart))
                        .collect()
                };
                // Collecting in child order keeps the mix in the serial order.
                let mix = mode == Mode::Average;
                let mut v = vec![if mix { 0.0 } else { f64::NEG_INFINITY }; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        if mix {
                            v[h] += avg[i * n + h] as f64 * va[h];
                        } else {
                            v[h] = theta_runtime::gains::max64(v[h], va[h]);
                        }
                    }
                }
                // A best response cannot deviate where the strategy is locked (as the fast walk, `fast::br_walk`):
                // the locked hands play their nodelocked rows. Until 2026-12-22 they took the best action here, so
                // `exploitability` (and `install_exploitative`'s values) disagreed with `exploitability_fast`.
                // Pio's locks first (until 2026-12-26 they took the best action): their hands play the average.
                if let (false, Some(held)) = (mix, a.plays_its_rows()) {
                    for h in (0..n).filter(|&h| held(h)) {
                        v[h] = (0..vals.len()).map(|i| avg[i * n + h] as f64 * vals[i][h]).sum();
                    }
                }
                if let (false, Some(l)) = (mix, a.strategy_lock()) {
                    for h in (0..n).filter(|&h| l.mask[h]) {
                        v[h] = (0..vals.len()).map(|i| l.strategy[i * n + h] as f64 * vals[i][h]).sum();
                    }
                }
                v
            } else {
                let nt = g.hands[trav].len();
                let parts: Vec<Vec<f64>> = if split {
                    a.children
                        .par_iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            values(g, c, trav, &r, mode, rake, par, fan, apart)
                        })
                        .collect()
                } else {
                    a.children
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            values(g, c, trav, &r, mode, rake, par, fan, apart)
                        })
                        .collect()
                };
                parts.into_iter().fold(vec![0.0; nt], add)
            }
        }
    }
}

/// Average EV and lock-aware MES of `trav` in one traversal.
///
/// The average component matches `values` in `Mode::Average`. MES takes the
/// max at an unlocked node of `trav` and the average strategy at a locked one;
/// a hand of Theta's own nodelock (`strategy_lock`) plays its locked row.
/// `par` fans chance nodes the same way, and action children when it is set.
pub fn both_values(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    rake: Rake,
    par: bool,
) -> (Vec<f64>, Vec<f64>) {
    both_values_counted(g, node, trav, reach_o, rake, par, &AtomicU64::new(0))
}

/// `both_values`, counting in `apart` the left-out cards walked on their own (`twins::left_out`).
pub(super) fn both_values_counted(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    rake: Rake,
    par: bool,
    apart: &AtomicU64,
) -> (Vec<f64>, Vec<f64>) {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        let z = vec![0.0; g.hands[trav].len()];
        return (z.clone(), z);
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            let v = fold_values(g, trav, reach_o, u);
            (v.clone(), v)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let v = showdown_values(
                g,
                table,
                trav,
                reach_o,
                *pot - rake.taken(*pot, *invested),
                invested[trav],
            );
            (v.clone(), v)
        }
        Node::Chance(ch) => {
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |child: &Node, c: Card, reach_o: &[f32]| {
                let mut ro = reach_o.to_vec();
                for &h in &g.card_hands[1 - trav][c as usize] {
                    ro[h as usize] = 0.0;
                }
                let (mut ev, mut mes) = both_values_counted(g, child, trav, &ro, rake, child_par, apart);
                for &h in &g.card_hands[trav][c as usize] {
                    ev[h as usize] = 0.0;
                    mes[h as usize] = 0.0;
                }
                (ev, mes)
            };
            // Each card's values in card order (shared river subtrees as instances, `crate::rivers`).
            let k = ch.cards.len();
            let row = |i: usize, reach_o: &[f32]| ch.child(i).with(|x| one(x, ch.cards[i], reach_o));
            if !ch.mirrors.is_empty() {
                let (evs, mess): (Vec<Vec<f64>>, Vec<Vec<f64>>) = (0..k).into_par_iter().map(|i| row(i, reach_o)).unzip();
                let own = left_out(&[reach_o], |_, q| fast::opponent_swap(g, trav, q), ch.mirrors.iter().copied(), apart, |m, r| row(m.rep, &r[0]));
                let ev = chance_rows_sum(g, trav, ch, &evs, |i| own.row(i).map(|r| &r.0), n);
                let mes = chance_rows_sum(g, trav, ch, &mess, |i| own.row(i).map(|r| &r.1), n);
                return (
                    ev.into_iter().map(|x| x * ch.weight).collect(),
                    mes.into_iter().map(|x| x * ch.weight).collect(),
                );
            }
            let rows: Vec<(Vec<f64>, Vec<f64>)> = if par {
                (0..k).into_par_iter().map(|i| row(i, reach_o)).collect()
            } else {
                (0..k).map(|i| row(i, reach_o)).collect()
            };
            let (ev, mes) = rows.into_iter().fold((vec![0.0; n], vec![0.0; n]), |acc, (e, m)| (add(acc.0, e), add(acc.1, m)));
            (
                ev.into_iter().map(|x| x * ch.weight).collect(),
                mes.into_iter().map(|x| x * ch.weight).collect(),
            )
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let avg = average(&a.sums(), n_act, n);
            let split = par && a.children.len() > 1;
            if p == trav {
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if split {
                    a.children
                        .par_iter()
                        .map(|c| both_values_counted(g, c, trav, reach_o, rake, par, apart))
                        .collect()
                } else {
                    a.children
                        .iter()
                        .map(|c| both_values_counted(g, c, trav, reach_o, rake, par, apart))
                        .collect()
                };
                let mut ev = vec![0.0; n];
                let mut mes = vec![if a.locked { 0.0 } else { f64::NEG_INFINITY }; n];
                for (i, (ce, cm)) in parts.iter().enumerate() {
                    for h in 0..n {
                        let s = avg[i * n + h] as f64;
                        ev[h] += s * ce[h];
                        if a.locked {
                            mes[h] += s * cm[h];
                        } else {
                            mes[h] = theta_runtime::gains::max64(mes[h], cm[h]);
                        }
                    }
                }
                // Theta's own nodelock: its hands play their rows, as in `values` (until 2026-12-25 they took the best action here, and Pio's
                // `calc_results` said 214.6 chips where 5.6 were to be won). Pio's locks (`locked` above, frozen hands) stay as Pio shows them.
                if let (false, Some(l)) = (a.locked, a.strategy_lock()) {
                    for h in (0..n).filter(|&h| l.mask[h]) {
                        mes[h] = (0..parts.len()).map(|i| l.strategy[i * n + h] as f64 * parts[i].1[h]).sum();
                    }
                }
                (ev, mes)
            } else {
                let nt = g.hands[trav].len();
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if split {
                    a.children
                        .par_iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            both_values_counted(g, c, trav, &r, rake, par, apart)
                        })
                        .collect()
                } else {
                    a.children
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            both_values_counted(g, c, trav, &r, rake, par, apart)
                        })
                        .collect()
                };
                let mut ev = vec![0.0; nt];
                let mut mes = vec![0.0; nt];
                for (ce, cm) in parts {
                    for h in 0..nt {
                        ev[h] += ce[h];
                        mes[h] += cm[h];
                    }
                }
                (ev, mes)
            }
        }
    }
}
