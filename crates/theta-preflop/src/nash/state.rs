//! Everything an enumerated solve knows beyond its tree, word for word: for a file it is opened from to the bit, and solved on as if it had never been
//! closed ([`Solver::state`]). The numbers of the hand's ends are running sums of every iteration's changes: they are not what the strategies
//! give when they are added up again, so they are kept, not worked out.
//!
//! One walk writes and reads: a number that one of them knew and the other did not would shift all behind it, which the counts between them notice.
//! Left out, as the next iteration or the reader makes them again to the bit: the EVs of a decision's actions (`child_evs`, each iteration's own), the tasks
//! (none between iterations), the tables of the bunching effect (functions of the ranges beside them), the device.

use super::rnr::{NodeRnr, Rnr};
use super::*;
use crate::mc::TreeNode;

/// Where the words go to, or come from: each call leaves in the slice what is in the file.
pub trait Tape {
    fn floats(&mut self, values: &mut [f64]) -> Result<(), String>;
    fn word(&mut self, value: &mut u64) -> Result<(), String>;
}

/// What a file says an end of the hand is worth and what it is worth here: the largest difference, as a share of the larger one.
#[derive(Debug, Clone, PartialEq)]
pub struct Apart {
    pub path: String,
    pub file: f64,
    pub here: f64,
}

fn count(t: &mut dyn Tape, n: usize) -> Result<(), String> {
    let mut w = n as u64;
    t.word(&mut w)?;
    ensure!(w == n as u64, "the numbers of the solve are not those of its tree ({w} where {n} belong)");
    Ok(())
}

/// A number the solver has once it is known how many there are; `most`: more is no such list.
fn length(t: &mut dyn Tape, n: usize, most: usize) -> Result<usize, String> {
    let mut w = n as u64;
    t.word(&mut w)?;
    ensure!(w <= most as u64, "the numbers of the solve are damaged ({w} of at most {most})");
    Ok(w as usize)
}

fn flag(t: &mut dyn Tape, b: bool) -> Result<bool, String> {
    Ok(length(t, usize::from(b), 1)? == 1)
}

fn number(t: &mut dyn Tape, v: &mut f64) -> Result<(), String> {
    t.floats(std::slice::from_mut(v))
}

fn rows(t: &mut dyn Tape, v: &mut [Hands]) -> Result<(), String> {
    v.iter_mut().try_for_each(|r| t.floats(r))
}

fn maybe(t: &mut dyn Tape, v: &mut Option<f64>) -> Result<(), String> {
    if flag(t, v.is_some())? {
        number(t, v.get_or_insert(0.0))
    } else {
        *v = None;
        Ok(())
    }
}

fn maybe_rows(t: &mut dyn Tape, v: &mut Option<Vec<Hands>>, n: usize) -> Result<(), String> {
    if flag(t, v.is_some())? {
        rows(t, v.get_or_insert_with(|| vec![vec![0.0; N]; n]))
    } else {
        *v = None;
        Ok(())
    }
}

/// Frequencies as the solver keeps them.
fn frequencies(v: &[Hands]) -> Result<(), String> {
    ensure!(v.iter().flatten().all(|x| (-EPS..=1.0 + EPS).contains(x)), "a frequency of the solve is not one");
    Ok(())
}

fn small(t: &mut dyn Tape, v: &mut u32) -> Result<(), String> {
    let mut w = u64::from(*v);
    t.word(&mut w)?;
    *v = u32::try_from(w).map_err(|_| "the numbers of the solve are damaged")?;
    Ok(())
}

impl Algorithm {
    fn state(&mut self, t: &mut dyn Tape) -> Result<(), String> {
        match self {
            Algorithm::FictitiousPlay { iteration, divisor, step } => {
                small(t, iteration)?;
                number(t, divisor)?;
                number(t, step)
            }
            Algorithm::CfrPlus { iteration, decay, random } => {
                small(t, iteration)?;
                number(t, decay)?;
                t.word(&mut random.0)
            }
        }
    }
}

impl Decision {
    fn state(&mut self, t: &mut dyn Tape, compat: Compat) -> Result<(), String> {
        let n = self.children.len();
        count(t, n)?;
        rows(t, &mut self.strategy)?;
        frequencies(&self.strategy)?;
        for l in &mut self.locked {
            *l = flag(t, *l)?;
        }
        maybe(t, &mut self.fp_active)?;
        maybe_rows(t, &mut self.regrets, n)?;
        if flag(t, self.rnr.is_some())? {
            let none = || vec![vec![0.0; N]; n];
            let r = self.rnr.get_or_insert_with(|| Box::new(NodeRnr { read: none(), free: none(), free_evs: Vec::new(), fp_active: None, regrets: None }));
            rows(t, &mut r.read)?;
            rows(t, &mut r.free)?;
            frequencies(&r.read)?;
            frequencies(&r.free)?;
            maybe(t, &mut r.fp_active)?;
            maybe_rows(t, &mut r.regrets, n)?;
        } else {
            self.rnr = None;
        }
        tilt::Tilt::state(&mut self.tilt, t, n, compat)
    }
}

impl End {
    /// What the end is worth here and in the file, where that differs most.
    /// `three_way`: the file has the ranges of the three-way showdowns' folders.
    fn state(&mut self, t: &mut dyn Tape, three_way: bool) -> Result<Option<(f64, f64)>, String> {
        count(t, self.states.len())?;
        let here = self.equity.clone();
        rows(t, &mut self.equity)?;
        ensure!(self.equity.iter().flatten().all(|v| v.is_finite()), "an end of the hand has no value");
        number(t, &mut self.total)?;
        rows(t, &mut self.reach)?;
        rows(t, &mut self.table)?;
        t.floats(&mut self.outcome_total)?;
        if let Some(three) = &mut self.triple {
            rows(t, &mut three.reach)?;
            rows(t, &mut three.weight)?;
            number(t, &mut three.total)?;
        }
        if let Some(b) = &mut self.bunch {
            let n = length(t, b.folds.len(), b.folders.len())?;
            ensure!(n == 0 || n == b.folders.len(), "the numbers of the solve are damaged (folded ranges)");
            b.folds.resize(n, vec![0.0; N]);
            rows(t, &mut b.folds)?;
            rows(t, &mut b.weight)?;
            number(t, &mut b.total)?;
        }
        if let Some(s) = self.shift.as_mut().filter(|_| three_way) {
            s.state(t)?;
        }
        let pairs = self.equity.iter().flatten().copied().zip(here.iter().flatten().copied());
        Ok(pairs.max_by(|a, b| share(*a).total_cmp(&share(*b))))
    }
}

/// How far two values are apart, as a share of the larger.
pub fn share((a, b): (f64, f64)) -> f64 {
    if a == b { 0.0 } else { (a - b).abs() / a.abs().max(b.abs()) }
}

impl Solver {
    /// A hand of the engine on a given tree, `tree[0]` its root and every node before its children: what [`Self::state`] fills. Nothing is in it until then.
    pub fn from_tree(setup: HandSetup, model: EquityModel, tree: &[TreeNode], algorithm: AlgorithmKind, bunching: Bunching) -> Result<Self, String> {
        let valuation = Self::checked(&setup, model)?;
        crate::interrupt::phase("tree")?;
        ensure!(tree.iter().enumerate().all(|(i, n)| n.children.iter().all(|&c| c > i && c < tree.len())), "a node of the tree comes before the one it follows");
        let defer = EndSet::wanted(&valuation);
        let mut nodes = Vec::new();
        let root = tree.first().ok_or("the file has no tree")?;
        let pos = follow(&Position::new(&setup), root)?;
        ensure!(pos.actor.is_some(), "{}", theta_runtime::fault::said::no_decision().text("nobody has a decision in this hand"));
        build(&mut nodes, &pos, None, 0, &setup, &valuation, true, &Source::Given(tree, 0), defer)?;
        ensure!(nodes.len() == tree.len(), "the tree has {} nodes, {} of them after its first", tree.len(), nodes.len());
        if defer {
            fill_end_equities(&mut nodes, &setup, &valuation)?;
        }
        let mut solver = Self::on(setup, valuation, nodes, algorithm, crate::nash_gpu::TreeKind::Raise);
        solver.bunching = bunching;
        solver.set_folders()?;
        Ok(solver)
    }

    /// The tree in the form [`Self::from_tree`] takes.
    pub fn tree(&self) -> Vec<TreeNode> {
        self.nodes.iter().map(|n| TreeNode { actions: n.edge.clone(), children: n.decision().map_or(vec![], |d| d.children.clone()), ends_on: n.end().map(|e| e.street) }).collect()
    }

    /// Every number of the solve, onto `t` or from it (`reading`). Read into a solver of [`Self::from_tree`]; the hand must not be used after an error.
    /// What an end is worth here and in the file, where that is apart most; the file's is kept.
    pub fn state(&mut self, t: &mut dyn Tape, reading: bool) -> Result<Option<Apart>, String> {
        let compat = self.setup.compat;
        debug_assert!(self.tasks.is_empty(), "between iterations");
        // The first word: 1 push or fold, and 2 more where three-way showdowns count the folded players (a file from before 2026-12-29 has none that do).
        let counted = self.nodes.iter().any(|n| n.end().is_some_and(|e| e.shift.is_some()));
        let first = length(t, 2 * usize::from(counted) + usize::from(self.tree_kind == crate::nash_gpu::TreeKind::PushFold), 3)?;
        let (push, three_way) = (first & 1 == 1, first & 2 == 2);
        self.tree_kind = if push { crate::nash_gpu::TreeKind::PushFold } else { crate::nash_gpu::TreeKind::Raise };
        count(t, usize::from(self.bunching == Bunching::Folded))?;
        count(t, usize::from(self.is_fictitious_play()))?;
        self.iterations = length(t, self.iterations, u32::MAX as usize)?;
        self.algorithm.state(t)?;
        let players = self.setup.players();
        if flag(t, self.rnr.is_some())? {
            let r = self.rnr.get_or_insert_with(|| Rnr { p: 0.0, seats: vec![] });
            number(t, &mut r.p)?;
            let n = length(t, r.seats.len(), players)?;
            r.seats.resize(n, 0);
            for s in &mut r.seats {
                *s = length(t, *s, players - 1)?;
            }
            ensure!((0.0..=1.0).contains(&r.p), "the trust in the read is not from 0 to 1");
        } else {
            self.rnr = None;
        }
        count(t, self.nodes.len())?;
        let mut apart: Option<(usize, f64, f64)> = None;
        for (index, node) in self.nodes.iter_mut().enumerate() {
            if index % 256 == 0 {
                crate::interrupt::check()?;
            }
            match &mut node.kind {
                NodeKind::Decision(d) => d.state(t, compat)?,
                NodeKind::End(e) => {
                    let most = e.state(t, three_way)?;
                    if let Some((a, b)) = most.filter(|&m| share(m) > apart.map_or(0.0, |x| share((x.1, x.2)))) {
                        apart = Some((index, a, b));
                    }
                }
            }
        }
        // The end: nothing was left out or read twice.
        count(t, self.nodes.len())?;
        if !reading {
            return Ok(None);
        }
        let seats = self.rnr.as_ref().map_or(vec![], |r| r.seats.clone());
        for node in &self.nodes {
            let Some(d) = node.decision() else { continue };
            ensure!(d.rnr.is_some() == seats.contains(&d.actor), "after {}: a trusted read where none belongs, or none where one does", node.path_string());
        }
        self.tables_of_the_folded()?;
        self.shifts_of_the_folded();
        Ok(apart.map(|(i, file, here)| Apart { path: self.nodes[i].path_string(), file, here }))
    }
}
