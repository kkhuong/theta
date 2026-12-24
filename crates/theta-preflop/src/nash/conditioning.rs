//! How far the bunching effect lets a node's children outweigh it ([`Outweigh`]).

use super::*;

impl EndBunch {
    /// The smallest and the largest factor the table puts on a plain weight: a class's against one other class (over its
    /// `norm`), or that of the two classes meeting at all.
    pub(super) fn factors(&self, compat: Compat) -> [f64; 2] {
        let plain = two_way(compat);
        let sum = |t: &[f64], i: usize| t[i] + t[i + 1] + t[i + 2];
        let mut out = [1.0f64, 1.0];
        for a in 0..N {
            for b in 0..N {
                let i = (a * N + b) * 3;
                let p = sum(plain, i);
                if p > 0.0 {
                    let joint = sum(&self.table, i) / p;
                    let own = joint / self.norm[a];
                    out = [out[0].min(joint).min(own), out[1].max(joint).max(own)];
                }
            }
        }
        out
    }
}

impl End {
    /// A showdown after a third player folded counts classes by all three ranges and values them by the bunched table. Where
    /// the live hands block nearly all of what that player folds, the table can have nothing for a class that still counts: its
    /// value is then the one of the plain table. Without it the player's best response was not a number.
    pub(super) fn fill_blocked(&self, local: usize, equity: &[f64], evs: &mut HandEvs) {
        let Some(b) = &self.bunch else { return };
        for h in 0..N {
            if evs.weight[h] <= EPS || !evs.ev[h].is_nan() {
                continue;
            }
            let (mut sum, mut weight) = (0.0, 0.0);
            for (o, reach) in self.reach[1 - local].iter().enumerate() {
                for k in 0..3 {
                    // From this player's side: tie, win, loss.
                    let w = reach * b.plain[(h * N + o) * 3 + k];
                    let outcome = if k == 0 || local == 0 { k } else { 3 - k };
                    sum += w * equity[outcome];
                    weight += w;
                }
            }
            if weight > 0.0 {
                evs.ev[h] = sum / weight;
            }
        }
    }
}

impl Solver {
    /// Combines a node's children for `player` under the solve's check; where the loose one fails, under what the node's
    /// own bunching tables allow.
    pub(super) fn checked<T>(
        &self,
        index: usize,
        player: usize,
        combine: impl Fn(Outweigh) -> Result<T, String>,
    ) -> Result<T, String> {
        combine(Outweigh::of(self.bunching)).or_else(|e| match self.bunching {
            Bunching::None => Err(e),
            Bunching::Folded => combine(Outweigh::Loose(self.conditioning(index, player))),
        })
    }

    /// By how much of the node's weight its children can outweigh it through the folders' conditioning alone. With the plain
    /// tables they never do. A showdown's bunched weights are `low` to `high` times the plain ones ([`EndBunch::factors`]), so
    /// the children are at most the highest `high` below the node times what they should be, and the node, which is its first
    /// child, at least that child's `low`.
    pub(super) fn conditioning(&self, index: usize, player: usize) -> f64 {
        let compat = self.setup.compat;
        let mut known: HashMap<*const Vec<f64>, [f64; 2]> = HashMap::new();
        let mut factors = |end: &End| match &end.bunch {
            Some(b) if !b.table.is_empty() => *known
                .entry(Arc::as_ptr(&b.table))
                .or_insert_with(|| b.factors(compat)),
            _ => [1.0, 1.0],
        };
        let mut high = 1.0f64;
        let mut stack = vec![index];
        while let Some(i) = stack.pop() {
            match &self.nodes[i].kind {
                NodeKind::End(end) => high = high.max(factors(end)[1]),
                NodeKind::Decision(d) => stack.extend(&d.children),
            }
        }
        // The ends the node's own weight can come from.
        let mut low = 1.0f64;
        let mut stack = match &self.nodes[index].kind {
            NodeKind::Decision(d) => vec![d.children[0]],
            NodeKind::End(_) => Vec::new(),
        };
        while let Some(i) = stack.pop() {
            match &self.nodes[i].kind {
                NodeKind::End(end) => low = low.min(factors(end)[0]),
                NodeKind::Decision(d) if d.rest_first && d.actor != player => {
                    stack.push(d.children[0])
                }
                NodeKind::Decision(d) => stack.extend(&d.children),
            }
        }
        high / low - 1.0
    }
}
