//! What a decision has learnt, as one thing: kept and put back, or counted for less.

use super::{Cell, Decision, McSolver, NodeKind, Store, Target};
use std::sync::atomic::{AtomicU64, Ordering};

/// What a decision knew at some moment. (Not its nodelocks: dealing does not change them.)
struct Learnt {
    node: usize,
    store: Store,
    warm_up: u32,
    warm_values: Box<[f64]>,
}

/// What a part of the tree knew before deals that may have to be taken back.
pub(super) struct LearntBelow(Vec<Learnt>);

impl Cell {
    fn copy(&self) -> Self {
        let copy = Cell::new();
        copy.set(self.get());
        copy
    }
}

fn copies(cells: &[Cell]) -> Vec<Cell> {
    cells.iter().map(Cell::copy).collect()
}

impl Target {
    fn copy(&self) -> Self {
        Target {
            wanted: self.wanted.clone(),
            low: self.low.copy(),
            high: self.high.copy(),
            edge: copies(&self.edge),
            edge_played: copies(&self.edge_played),
            origin: self.origin,
        }
    }
}

impl Store {
    fn copy(&self) -> Self {
        Store {
            actions: self.actions,
            kind: self.kind,
            data: copies(&self.data),
            visits: AtomicU64::new(self.visits.load(Ordering::Relaxed)),
            written: copies(&self.written),
            target: self.target.as_ref().map(Target::copy),
        }
    }
}

impl Decision {
    /// Counts all updates so far as `most`, where there were more: what was learnt stays as it is, but counts no more than that beside what comes.
    /// (The sums grow with the square of the count: an update counts as often as there were updates before it.)
    pub(super) fn count_at_most(&mut self, most: u64) {
        let updates = self.own.store.visits.load(Ordering::Relaxed);
        // (What a frequency lock keeps are no such sums.)
        if updates <= most || self.own.store.target.is_some() {
            return;
        }
        let share = most as f64 / updates as f64;
        let sums = self.own.store.data[1..].iter().chain(&self.own.store.written);
        sums.for_each(|cell| cell.set(cell.get() * share * share));
        self.own.warm_values
            .iter_mut()
            .for_each(|value| *value *= share * share);
        self.own.warm_up = (f64::from(self.own.warm_up) * share) as u32;
        self.own.store.data[0].set(most as f64);
        self.own.store.visits.store(most, Ordering::Relaxed);
    }
}

impl McSolver {
    /// What decision `top` and every decision below it know now.
    pub(super) fn learnt_below(&self, top: usize) -> LearntBelow {
        let (mut learnt, mut open) = (Vec::new(), vec![top]);
        while let Some(node) = open.pop() {
            let Some(decision) = self.nodes[node].decision() else {
                continue;
            };
            open.extend(&decision.children);
            learnt.push(Learnt {
                node,
                store: decision.own.store.copy(),
                warm_up: decision.own.warm_up,
                warm_values: decision.own.warm_values.clone(),
            });
        }
        LearntBelow(learnt)
    }

    /// Takes back what was learnt since, to the last bit.
    pub(super) fn put_back(&mut self, before: LearntBelow) {
        for learnt in before.0 {
            if let NodeKind::Decision(decision) = &mut self.nodes[learnt.node].kind {
                decision.own.store = learnt.store;
                decision.own.warm_up = learnt.warm_up;
                decision.own.warm_values = learnt.warm_values;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::betting::HandSetup;
    use crate::mc::{McSolver, NodeKind, Rng, Sampling};
    use crate::nash::EquityModel;
    use crate::tree::TreeRules;

    /// Counting for less changes how much new deals move a decision, not what it says.
    #[test]
    fn what_was_learnt_stays_when_it_counts_less() {
        let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
        let mut hand = McSolver::new(
            setup,
            EquityModel::ChipEv { rake: None },
            2,
            &TreeRules::PushFold,
            Sampling::Explore,
            Rng::new([3, 1, 4, 1]),
        )
        .unwrap();
        hand.run(20_000);
        let NodeKind::Decision(root) = &mut hand.nodes[0].kind else {
            panic!("the root decides")
        };
        let says = |d: &super::Decision| {
            (0..169)
                .flat_map(|hand| [d.average(hand), d.action_values(hand).unwrap()].concat())
                .collect::<Vec<f64>>()
        };
        let (visits, before) = (root.visits(), says(root));
        root.count_at_most(1_000);
        assert!(
            visits > 10_000 && root.visits() == 1_000,
            "{visits}, then {}",
            root.visits()
        );
        for (was, is) in before.iter().zip(says(root)) {
            assert!(
                (was.is_nan() && is.is_nan()) || (was - is).abs() <= 1e-9 * was.abs().max(1.0),
                "{was}, then {is}"
            );
        }
        root.count_at_most(5_000);
        assert_eq!(root.visits(), 1_000, "never more than there were");
    }
}
