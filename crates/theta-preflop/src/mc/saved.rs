//! A decision made from its record in a save file alone, without the tree
//! around it: what HRC's viewer does for each node it shows (`IndexedSaveReader`
//! builds an `McDecisionNode` from the record and asks it).

use theta_runtime::err;
use theta_runtime::error::Error;
use super::{buckets_of, Decision, Store, StoreKind};

impl Decision {
    /// The decision a saved record describes: `values` in the layout `kind`
    /// ([`Decision::values`]) and the locked actions with their frequencies
    /// per bucket. It answers what a decision of a solver answers about its
    /// strategies and EVs, and cannot be sampled.
    pub fn from_saved(
        actor: usize,
        street: usize,
        children: Vec<usize>,
        kind: u32,
        values: &[f64],
        locked: &[(usize, Vec<f64>)],
    ) -> Result<Decision, Error> {
        let actions = children.len();
        let store_kind = StoreKind::from_code(kind).ok_or_else(|| err!("the saved node has data of the unsupported type {kind}"))?;
        let buckets = buckets_of(kind, actions, values.len()).filter(|&count| count > 0).ok_or_else(|| err!("the saved node has no buckets"))?;
        let mut decision = Decision {
            warm_up: 0,
            warm_values: Box::default(),
            actor,
            street,
            children,
            store: Store::new(buckets, actions, store_kind),
            fold_despite_check: false,
            check_continues: false,
            locks: vec![None; actions],
        };
        decision.restore(kind, values)?;
        for (action, frequencies) in locked {
            decision.lock(*action, frequencies)?;
        }
        Ok(decision)
    }
}
