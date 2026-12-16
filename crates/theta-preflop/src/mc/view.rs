//! What HRC's range view reads off a Monte Carlo decision besides its
//! strategy: the EV of each action (`NodeStrategyStore.m1982_b`, shown and
//! exported through `McActionRange`).

use super::Decision;

impl Decision {
    /// The EV of each action for a bucket, relative to the first action
    /// (`NodeStrategyStoreBase.m1982_b`, `ChunkedStoreBase.m1982_b`): the
    /// bucket's regret for the action minus its regret for the first one,
    /// over the sum of the weights the bucket was updated with. All NaN for
    /// a bucket that was never updated.
    ///
    /// `None` for a node whose store keeps no weights (types 25 and 27);
    /// HRC's range view fails on those.
    pub fn action_values(&self, bucket: usize) -> Option<Vec<f64>> {
        let store = &self.store;
        if !store.kind.weight() {
            return None;
        }
        let n = store.actions;
        let base = store.regrets(bucket);
        let weight = store.data[base + n].get();
        // Not `weight > 0`: HRC tests `<= 0`, so a NaN weight gives NaNs by division.
        if weight <= 0.0 {
            return Some(vec![f64::NAN; n]);
        }
        let first = store.data[base].get();
        Some((0..n).map(|a| (store.data[base + a].get() - first) / weight).collect())
    }
}
