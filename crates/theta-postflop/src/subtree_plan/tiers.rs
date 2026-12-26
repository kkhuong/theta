//! The cut for a GPU with many cores (results/gpu_speed_2026-12-24): many small units, then the nodes above them in
//! *tiers* of walks that run side by side, instead of one serial walk over the whole top tree.
//!
//! [`super::cut`] stops at 256 units and leaves everything above them to one workgroup. Measured on an RTX 4090 that is
//! wrong twice over: a turn with a real menu kept a unit of 2,116 terminals (24.4 ms an iteration, 4.2 with 1,024 units),
//! and the one top walk took 43 % of a small turn's iteration. Here every unit has at most `T` terminals and one river
//! board (its showdown layout then sits in registers), the smallest subtrees above the units with a walk of at most `F`
//! become the first tier's walks, their roots are the next tier's leaves, and so on up to the root. Each tier is one
//! launch. `T` and `F` are the pair with the least estimated time.
//!
//! The arithmetic is the plain walk's whatever the cut (a leaf's row is what the walk below it returned), so the bits do
//! not change.

use rayon::prelude::*;

/// The cut: units (largest first) and the tiers' walk roots, in the order they run (the last is the tree's root alone;
/// none: the whole tree is one unit).
#[derive(Clone, Debug, PartialEq)]
pub struct Tiers {
    pub units: Vec<u32>,
    pub walks: Vec<Vec<u32>>,
}

/// Estimated times, in units of one terminal's sweep (about 4.5 us on an RTX 4090, 400 hands): a launch, a workgroup's
/// start, a step of the path from the root, a node of an upper walk, its leaf below a decision and below a card.
const LAUNCH: f64 = 1.5;
const START: f64 = 0.7;
const STEP: f64 = 0.3;
const NODE: f64 = 0.5;
const LEAF: f64 = 0.35;
const CARD: f64 = 0.03;

/// The tree as the cut reads it: each node's children, terminals, nodes, depth, and whether it deals a card.
pub struct Tree<'a> {
    pub kids: &'a [Vec<u32>],
    pub terms: &'a [usize],
    pub size: &'a [u32],
    pub depth: &'a [u32],
    pub chance: &'a [bool],
}

impl Tree<'_> {
    fn inner(&self, v: u32) -> bool {
        !self.kids[v as usize].is_empty()
    }

    /// Per node, whether its subtree deals a card with play after it: such a subtree spans boards and is never a unit.
    fn deals(&self) -> Vec<bool> {
        let mut d = vec![false; self.kids.len()];
        for v in (0..d.len()).rev() {
            d[v] = self.kids[v].iter().any(|&k| d[k as usize] || (self.chance[v] && self.inner(k)));
        }
        d
    }

    /// The units of at most `t` terminals and `cap` nodes, and the nodes above them in pre-order.
    fn units(&self, deals: &[bool], t: usize, cap: usize) -> (Vec<u32>, Vec<u32>) {
        let (mut units, mut upper, mut st) = (vec![], vec![], vec![0u32]);
        while let Some(v) = st.pop() {
            let i = v as usize;
            if !self.inner(v) || (!deals[i] && self.terms[i] <= t && self.size[i] as usize <= cap) {
                units.push(v);
            } else {
                upper.push(v);
                st.extend(self.kids[i].iter().rev());
            }
        }
        (units, upper)
    }

    /// The time of `n` walks of `work` terminals in all, the longest `most`, on `par` workgroups at a time.
    fn pass(most: f64, work: f64, par: f64) -> f64 {
        LAUNCH + most.max(work / par)
    }

    fn unit_time(&self, units: &[u32], par: f64) -> f64 {
        let one = |v: u32| self.terms[v as usize] as f64 + START + STEP * self.depth[v as usize] as f64;
        let (most, work) = units.iter().fold((0.0f64, 0.0), |(m, w), &u| (m.max(one(u)), w + one(u)));
        Self::pass(most, work, par)
    }

    /// The tiers over `upper` with walks of at most `f` (a node with only leaves below it is always one), and their time.
    fn tiers(&self, upper: &[u32], leaf: &mut [bool], f: f64, par: f64) -> (Vec<Vec<u32>>, f64) {
        let mut up = upper.to_vec();
        let mut cost = vec![0.0f64; self.kids.len()];
        // Nodes with only leaves below them.
        let mut bare = vec![false; self.kids.len()];
        let (mut walks, mut time, mut marked) = (vec![], 0.0, vec![]);
        loop {
            // Pre-order: the root first, children after their parent.
            for &v in up.iter().rev() {
                let kids = &self.kids[v as usize];
                let leaves = kids.iter().filter(|&&k| leaf[k as usize]).count();
                let own = NODE + leaves as f64 * if self.chance[v as usize] && leaves == kids.len() { CARD } else { LEAF };
                cost[v as usize] = own + kids.iter().filter(|&&k| !leaf[k as usize]).map(|&k| cost[k as usize]).sum::<f64>();
                bare[v as usize] = leaves == kids.len();
            }
            let root = up[0];
            let fits = |v: u32| cost[v as usize] <= f || bare[v as usize];
            let (mut roots, mut rest, mut st) = (vec![], vec![], vec![root]);
            while let Some(v) = st.pop() {
                if fits(v) {
                    roots.push(v);
                } else {
                    rest.push(v);
                    st.extend(self.kids[v as usize].iter().rev().filter(|&&k| !leaf[k as usize]));
                }
            }
            let one = |v: u32| cost[v as usize] + START + STEP * self.depth[v as usize] as f64;
            let (most, work) = roots.iter().fold((0.0f64, 0.0), |(m, w), &u| (m.max(one(u)), w + one(u)));
            time += Self::pass(most, work, par);
            for &r in &roots {
                leaf[r as usize] = true;
                marked.push(r);
            }
            walks.push(roots);
            if rest.is_empty() {
                break;
            }
            up = rest;
        }
        for v in marked {
            leaf[v as usize] = false;
        }
        (walks, time)
    }
}

/// `THETA_GPU_TIERS=T,F` (tuning): the most terminals of a unit and the most cost of an upper walk.
pub fn forced() -> Option<(usize, usize)> {
    let v = std::env::var("THETA_GPU_TIERS").ok()?;
    let (t, f) = v.split_once(',')?;
    Some((t.trim().parse().ok()?, f.trim().parse().ok()?))
}

/// The cut with the least estimated time a pass on a device that runs `par` workgroups side by side at full speed, or
/// with the sizes `only` names. `bounded`: with no more value rows than a run is counted with (native Metal; `gpu_need`).
pub fn tiers(tree: &Tree, cap: usize, par: usize, only: Option<(usize, usize)>, bounded: bool) -> Tiers {
    let par = par.max(1) as f64;
    let deals = tree.deals();
    let most = only.map_or(vec![2, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, crate::gpu_need::UNIT_TERMINALS], |o| vec![o.0]);
    // The value rows (one per unit and walk; the root's walk has slot 0) the cut may take: `gpu_need::most_slots` of what the largest units need,
    // whatever their walks. A run's memory is counted by it before the tree is built.
    let rows = |t: usize| {
        let (units, upper) = tree.units(&deals, t, cap);
        (units.len() + upper.len()) as u64
    };
    let room = if only.is_some() || !bounded { u64::MAX } else { crate::gpu_need::most_slots(rows(crate::gpu_need::UNIT_TERMINALS)) };
    let costs = only.map_or(vec![2.0, 4.0, 8.0, 16.0, 32.0, f64::INFINITY], |o| vec![o.1 as f64]);
    // Each unit size with its best tiers (each on its own core), then the first of the least.
    let of = |t: usize| -> (f64, Tiers) {
        let (units, upper) = tree.units(&deals, t, cap);
        if units.len() as u64 > room {
            return (f64::INFINITY, Tiers { units: vec![], walks: vec![] });
        }
        let base = tree.unit_time(&units, par);
        if upper.is_empty() {
            return (base, Tiers { units, walks: vec![] });
        }
        let mut leaf = vec![false; tree.kids.len()];
        units.iter().for_each(|&u| leaf[u as usize] = true);
        let fits = |walks: &[Vec<u32>]| units.len() as u64 + walks.iter().map(|w| w.len() as u64).sum::<u64>() <= room;
        let time_of = |(walks, time): (Vec<Vec<u32>>, f64)| if fits(&walks) { (walks, time) } else { (walks, f64::INFINITY) };
        let least = costs.iter().map(|&f| time_of(tree.tiers(&upper, &mut leaf, f, par))).reduce(|a, b| if b.1 < a.1 { b } else { a });
        let (walks, time) = least.expect("a walk size");
        (base + time, Tiers { units, walks })
    };
    let all: Vec<(f64, Tiers)> = most.into_par_iter().map(of).collect();
    let mut c = all.into_iter().reduce(|a, b| if b.0 < a.0 { b } else { a }).expect("a unit size").1;
    c.units.sort_by_key(|&u| std::cmp::Reverse(tree.terms[u as usize]));
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A random tree in pre-order: decisions of 2 to 4 actions, cards of `cards` children, to depth `d`.
    fn grow(kids: &mut Vec<Vec<u32>>, chance: &mut Vec<bool>, depth: &mut Vec<u32>, d: u32, at: u32, seed: &mut u64) -> u32 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let r = (*seed >> 33) as u32;
        let v = kids.len() as u32;
        kids.push(vec![]);
        chance.push(false);
        depth.push(at);
        if at < d && !r.is_multiple_of(5) {
            let card = r % 7 == 1;
            chance[v as usize] = card;
            for _ in 0..if card { 9 } else { 2 + r % 3 } {
                let k = grow(kids, chance, depth, d, at + 1, seed);
                kids[v as usize].push(k);
            }
        }
        v
    }

    /// Every node is walked exactly once: by its unit, or by the one tier walk whose root is its nearest walk root at or
    /// above it; every walk's leaves ran in an earlier pass; the last walk is the root's; units hold one board.
    #[test]
    fn every_node_is_walked_once_after_its_leaves() {
        let (mut trees, mut tiered) = (0, 0);
        for s in 0..200u64 {
            let (mut kids, mut chance, mut depth) = (vec![], vec![], vec![]);
            grow(&mut kids, &mut chance, &mut depth, 3 + (s % 7) as u32, 0, &mut (s * 77 + 5));
            let n = kids.len();
            let (mut terms, mut size) = (vec![1usize; n], vec![1u32; n]);
            for v in (0..n).rev().filter(|&v| !kids[v].is_empty()) {
                terms[v] = kids[v].iter().map(|&k| terms[k as usize]).sum();
                size[v] = 1 + kids[v].iter().map(|&k| size[k as usize]).sum::<u32>();
            }
            let tree = Tree { kids: &kids, terms: &terms, size: &size, depth: &depth, chance: &chance };
            for (cap, par) in [(usize::MAX, 128), (usize::MAX, 1), (7, 128), (usize::MAX, 100_000)] {
                let c = tiers(&tree, cap, par, s.is_multiple_of(3).then_some((1 + s as usize % 5, 3)), s % 2 == 0);
                trees += 1;
                tiered += (c.walks.len() > 1) as u32;
                // The pass a node was walked in (0: its unit's).
                let mut pass = vec![usize::MAX; n];
                for &u in &c.units {
                    for v in u..u + size[u as usize] {
                        assert_eq!(std::mem::replace(&mut pass[v as usize], 0), usize::MAX, "tree {s}: node {v} in two units");
                    }
                    assert!(size[u as usize] as usize <= cap || kids[u as usize].is_empty());
                    assert!((u..u + size[u as usize]).all(|v| !chance[v as usize] || kids[v as usize].iter().all(|&k| kids[k as usize].is_empty())));
                }
                if c.units == [0] {
                    assert!(c.walks.is_empty());
                    continue;
                }
                for (i, walks) in c.walks.iter().enumerate() {
                    for &r in walks {
                        let mut st = vec![r];
                        while let Some(v) = st.pop() {
                            if v != r && pass[v as usize] <= i {
                                continue; // a leaf: valued in an earlier pass
                            }
                            assert_eq!(std::mem::replace(&mut pass[v as usize], i + 1), usize::MAX, "tree {s}: node {v} walked twice, or before its leaves");
                            st.extend(&kids[v as usize]);
                        }
                    }
                }
                assert_eq!(c.walks.last().unwrap(), &[0]);
                assert!(pass.iter().all(|&p| p != usize::MAX), "tree {s}: a node no walk reaches");
            }
        }
        assert!(tiered > trees / 20, "{tiered} of {trees} cuts have tiers: the test tests nothing");
    }
}
