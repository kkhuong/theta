//! Equity realization at the flop: the hook through which an exact postflop model replaces
//! betting after the flop in the Monte Carlo solver (`crate::realize` computes the tables).
//!
//! The tree is built without betting after the flop (`PostflopRules::Off`), so a pot that sees a
//! flop ends in a showdown on the dealt board: every player gets its raw equity ("check-down").
//! A [`Realization`] adds to the value of such an end, per deal, what postflop play changes:
//!
//! - `delta[i][class]`: the change of player `i`'s value, as a share of the pot, that exact
//!   postflop solving gives a hand of that class against the ranges reaching the end
//!   (postflop EV minus check-down EV, divided by the pot); its range-weighted mean is `mean[i]`.
//! - The value of player `i` on a deal with classes `c` becomes
//!   `equity + pot * (mean[i] + dev[i][c_i] - 1/(k-1) * sum_{j != i} dev[j][c_j])`, with
//!   `dev = delta - mean` and `k` players in the pot. Averaged over the opponents' hands, player
//!   `i`'s hand of class `c` gains `pot * delta[i][c]`: what the postflop solve says. With chip
//!   shares the means add up to zero, and so do the players' adjustments on every deal (chips are
//!   neither made nor lost); in prize units under a tournament model they need not (two players
//!   gambling postflop hand prize money to the rest of the table: `crate::realize` leaves them
//!   as they are).
//!
//! An end without a table, or a table of zeros (realization factor 1 for every hand), keeps the
//! check-down value exactly. `pot` is the swing of the end's own values (what a player gets
//! for winning the whole pot minus losing it), so the adjustment is in the model's units.

use theta_runtime::err;
use theta_runtime::error::Error;
use super::{McSolver, NodeKind};
use crate::hands::NUM_CLASSES;

/// The adjustment of one end node.
#[derive(Clone, Debug, PartialEq)]
pub struct EndRealization {
    /// The seats in the pot, as in the end's `players`.
    pub players: Vec<usize>,
    /// `delta[i][class]`: postflop minus check-down value of player `players[i]`'s hand class,
    /// in shares of the pot.
    pub delta: Vec<Vec<f64>>,
    /// `mean[i]`: the mean of `delta[i]` over the range reaching the end; they sum to 0 for chip
    /// shares (prize units need not).
    pub mean: Vec<f64>,
}

/// The adjustments of every end that sees a flop, by node index.
#[derive(Clone, Debug, Default)]
pub struct Realization {
    /// For each node of the tree: an index into `tables`, or `u32::MAX`.
    slot: Vec<u32>,
    /// `(players, pot swing, base[i] = pot * mean[i], dev[i * 169 + class] = pot * (delta - mean))`.
    tables: Vec<Table>,
}

#[derive(Clone, Debug)]
struct Table {
    players: Vec<usize>,
    base: Vec<f64>,
    dev: Vec<f64>,
}

impl Realization {
    /// Adjustments for the ends of `solver`'s tree. Every `(node, table)` must name an end with
    /// the same players in the same order.
    pub fn new(solver: &McSolver, ends: &[(usize, EndRealization)]) -> Result<Self, Error> {
        let mut slot = vec![u32::MAX; solver.nodes.len()];
        let mut tables = Vec::with_capacity(ends.len());
        for (index, realized) in ends {
            let Some(NodeKind::End(end)) = solver.nodes.get(*index).map(|node| &node.kind) else {
                return Err(err!("node {index} is not an end"));
            };
            if end.own.players != realized.players || realized.delta.len() != realized.players.len() || realized.mean.len() != realized.players.len() {
                return Err(err!("the realization of node {index} has other players than the end"));
            }
            if realized.delta.iter().any(|row| row.len() != NUM_CLASSES) {
                return Err(err!("the realization of node {index} needs {NUM_CLASSES} classes per player"));
            }
            let pot = swing(end);
            let base: Vec<f64> = realized.mean.iter().map(|mean| pot * mean).collect();
            let mut dev = Vec::with_capacity(realized.players.len() * NUM_CLASSES);
            for (row, mean) in realized.delta.iter().zip(&realized.mean) {
                dev.extend(row.iter().map(|share| pot * (share - mean)));
            }
            slot[*index] = tables.len() as u32;
            tables.push(Table { players: realized.players.clone(), base, dev });
        }
        Ok(Realization { slot, tables })
    }

    /// Ends that have an adjustment.
    pub fn len(&self) -> usize {
        self.tables.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// What postflop play adds to `player`'s value at end `index` when the players hold the
    /// hand classes `classes` (by seat).
    #[inline]
    pub fn adjust(&self, index: usize, player: usize, classes: &[usize]) -> f64 {
        let slot = match self.slot.get(index) {
            Some(&found) if found != u32::MAX => found as usize,
            _ => return 0.0,
        };
        let table = &self.tables[slot];
        let Some(me) = table.players.iter().position(|&seat| seat == player) else { return 0.0 };
        let players = table.players.len();
        let mut others = 0.0;
        for (j, &seat) in table.players.iter().enumerate() {
            if j != me {
                others += table.dev[j * NUM_CLASSES + classes[seat]];
            }
        }
        table.base[me] + table.dev[me * NUM_CLASSES + classes[player]] - others / (players - 1) as f64
    }
}

/// What winning the whole pot is worth over losing it at `end`, for its first player.
pub fn swing(end: &super::End) -> f64 {
    let p = end.own.players[0];
    let values = (0..end.outcome_count()).map(|o| end.equity(o)[p]);
    let (lo, hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), value| (lo.min(value), hi.max(value)));
    hi - lo
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::HandSetup;
    use crate::hands::combos;
    use crate::mc::{Rng, Sampling};
    use crate::nash::EquityModel;
    use crate::tree::TreeRules;

    fn solver() -> McSolver {
        // Four players at 20bb, HRC's general raise / call tree, no betting after the flop.
        let setup = HandSetup::new(vec![200_000, 200_000, 200_000, 200_000], 10_000, 5_000, 1_250);
        let rules = TreeRules::General(Default::default());
        McSolver::new(setup, EquityModel::ChipEv { rake: None }, 4, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap()
    }

    /// Every end with two or more players, with the tables `table(players)` gives.
    fn tables(s: &McSolver, mut table: impl FnMut(&[usize]) -> EndRealization) -> Vec<(usize, EndRealization)> {
        s.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| match &n.kind {
                NodeKind::End(e) if e.own.players.len() > 1 => Some((i, table(&e.own.players))),
                _ => None,
            })
            .collect()
    }

    fn bits(s: &McSolver) -> Vec<u64> {
        let mut out: Vec<u64> = s.ev_sum().iter().map(|v| v.to_bits()).collect();
        for n in &s.nodes {
            if let NodeKind::Decision(d) = &n.kind {
                out.extend(d.values().iter().map(|v| v.to_bits()));
            }
        }
        out
    }

    /// R = 1 for every hand (tables of zeros) is the check-down model, to the bit.
    #[test]
    fn zero_tables_reproduce_the_check_down() {
        let mut plain = solver();
        plain.run(30_000);
        let mut zero = solver();
        let ends = tables(&zero, |p| EndRealization {
            players: p.to_vec(),
            delta: vec![vec![0.0; NUM_CLASSES]; p.len()],
            mean: vec![0.0; p.len()],
        });
        assert!(ends.len() > 10);
        let r = Realization::new(&zero, &ends).unwrap();
        assert_eq!(r.len(), ends.len());
        zero.set_realization(Some(std::sync::Arc::new(r)));
        zero.run(30_000);
        assert_eq!(bits(&plain), bits(&zero));
    }

    /// The adjustments of a deal add up to zero, and averaged over the opponents' hands a class
    /// gains `pot * delta`.
    #[test]
    fn adjustments_are_zero_sum_and_give_each_class_its_delta() {
        let s = solver();
        let share: Vec<f64> = (0..NUM_CLASSES).map(|c| combos().class_combos[c].len() as f64 / 1326.0).collect();
        let mean_of = |d: &[f64]| d.iter().zip(&share).map(|(x, w)| x * w).sum::<f64>();
        let mut rng = Rng::new([5, 6, 7, 8]);
        let ends = tables(&s, |p| {
            let mut delta: Vec<Vec<f64>> =
                p.iter().map(|_| (0..NUM_CLASSES).map(|_| rng.next_double() * 0.4 - 0.2).collect()).collect();
            // Means that add up to zero, as postflop chips only move between the players.
            let total: f64 = delta.iter().map(|d| mean_of(d)).sum();
            for x in delta.last_mut().unwrap() {
                *x -= total;
            }
            let mean = delta.iter().map(|d| mean_of(d)).collect();
            EndRealization { players: p.to_vec(), delta, mean }
        });
        let r = Realization::new(&s, &ends).unwrap();
        for (index, table) in &ends {
            let NodeKind::End(end) = &s.nodes[*index].kind else { unreachable!() };
            let pot = swing(end);
            let k = table.players.len();
            let mut classes = vec![0usize; 4];
            for trial in 0..50 {
                for c in classes.iter_mut() {
                    *c = (trial * 37 + *c * 11 + 5) % NUM_CLASSES;
                }
                let sum: f64 = (0..4).map(|p| r.adjust(*index, p, &classes)).sum();
                assert!(sum.abs() < 1e-9 * pot, "zero-sum at {index}: {sum}");
            }
            if k == 2 {
                let (me, other) = (table.players[0], table.players[1]);
                for c in [0, 50, 168] {
                    let mut expected = 0.0;
                    for o in 0..NUM_CLASSES {
                        classes[me] = c;
                        classes[other] = o;
                        expected += share[o] * r.adjust(*index, me, &classes);
                    }
                    assert!((expected - pot * table.delta[0][c]).abs() < 1e-9 * pot);
                }
            }
        }
    }
}
