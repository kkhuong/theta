//! HRC's convergence indicator ("CI", `mq`): how much the strategies of a
//! calculation still moved during the latest stretch of sampling.
//!
//! HRC shows it while sampling ("CI: 4.20") and can stop a run when it
//! falls below a target ("MC-CFR [Target CI < x]", `bM.a(WeakReference, lW,
//! double, long, IProgressMonitor)`). It takes a new estimate about every
//! 15 seconds; here the caller decides when ([`Convergence::update`]).

use super::{McSolver, NodeKind};

/// The strategies and the update count of a node at one moment (`ms`).
struct Snapshot {
    strategy: Vec<Vec<f64>>,
    visits: f64,
}

pub struct Convergence {
    /// The decisions that are watched.
    nodes: Vec<usize>,
    last: Vec<Snapshot>,
    /// Updates of all watched nodes at the last estimate.
    total: f64,
    /// Estimates so far.
    estimates: u32,
    /// The indicator; not a number before the first estimate.
    pub ci: f64,
}

impl Convergence {
    /// Starts watching the tree below `root` (`mq(mf)`): for a preflop node
    /// the preflop decisions below it, for a later one the decisions of its
    /// street that keep a strategy per bucket. A decision that does not
    /// qualify hides everything below it.
    ///
    /// Taking a snapshot brings each node's stored update counter up to
    /// date, as it does in HRC, where every run starts with one; a run that
    /// is to match HRC's deal for deal must therefore create this at the
    /// same moment.
    pub fn new(solver: &McSolver, root: usize) -> Self {
        let street = solver.nodes[root].decision().map_or(0, |d| d.street);
        let mut nodes = Vec::new();
        let mut stack = vec![root];
        while let Some(index) = stack.pop() {
            let NodeKind::Decision(d) = &solver.nodes[index].kind else { continue };
            if d.street != street || (street > 0 && !d.own.store.kind.bucket_sums()) {
                continue;
            }
            nodes.push(index);
            stack.extend(d.children.iter().rev());
        }
        let last: Vec<Snapshot> = nodes.iter().map(|&index| Self::snapshot(solver, index)).collect();
        let total = last.iter().map(|s| s.visits).sum();
        Convergence { nodes, last, total, estimates: 0, ci: f64::NAN }
    }

    fn snapshot(solver: &McSolver, index: usize) -> Snapshot {
        let d = solver.nodes[index].decision().unwrap();
        d.own.store.write_out();
        Snapshot { strategy: (0..d.buckets()).map(|bucket| d.average(bucket)).collect(), visits: d.own.store.data[0].get() }
    }

    /// Estimates made so far; [`Self::update`] makes one when the watched
    /// decisions have been updated since the last.
    pub fn estimates(&self) -> u32 {
        self.estimates
    }

    /// Number of decisions watched.
    pub fn watched(&self) -> usize {
        self.nodes.len()
    }

    /// A new estimate from what changed since the last one (`mq.a(long)`
    /// without its clock). Per node, the change is half the sum of the
    /// absolute differences of all strategy values; the nodes are averaged
    /// with the square root of their new updates as weight, the result is
    /// scaled to one hundred million updates per node and its square root
    /// taken. From the third estimate on it is blended with the previous
    /// value, which then counts 5% more each time, up to 75%.
    ///
    /// Returns the indicator, or `None` while nothing has been sampled.
    pub fn update(&mut self, solver: &McSolver) -> Option<f64> {
        let (mut total, mut moved, mut weights) = (0.0, 0.0, 0.0);
        for (at, &index) in self.nodes.iter().enumerate() {
            let now = Self::snapshot(solver, index);
            let before = &self.last[at];
            total += now.visits;
            let weight = (now.visits - before.visits).sqrt();
            let mut distance = 0.0;
            for (a, b) in now.strategy.iter().zip(&before.strategy) {
                for (x, y) in a.iter().zip(b) {
                    distance += (x - y).abs();
                }
            }
            moved += weight * (distance / 2.0);
            weights += weight;
            self.last[at] = now;
        }
        let fresh = total - self.total;
        self.total = total;
        if fresh > 0.0 {
            let raw = (moved / weights * self.nodes.len() as f64 / fresh * 1.0e8).sqrt();
            if self.estimates == 0 {
                self.ci = raw;
            } else {
                let keep = (f64::from(self.estimates - 1) * 0.05).min(0.75);
                self.ci = keep * self.ci + (1.0 - keep) * raw;
            }
            self.estimates += 1;
        }
        (!self.ci.is_nan()).then_some(self.ci)
    }

    /// HRC's stopping rule (`mc.isFinished` in `bM`): there is an estimate
    /// and it is below `target`.
    pub fn reached(&self, target: f64) -> bool {
        !self.ci.is_nan() && self.ci < target
    }
}
