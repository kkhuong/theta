//! HRC's two commands that cut a tree back (`PruneactionHandler` with its
//! job `PruneActionJob`, `PrunechildrenHandler` with `PruneChildrenJob`).

use theta_runtime::err;
use crate::node_error::NodeError;
use theta_runtime::error::Error;
use super::{link, McSolver, Node, NodeKind, Store, Tree};

/// Copies the tree below old node `index` to `out` in pre-order, leaving
/// out what is no longer referenced. `children(index)` gives the children a
/// decision is to have (old indices). Returns the new index.
fn emit(old: &mut [Option<Node>], out: &mut Vec<Node>, index: usize, children: &dyn Fn(usize, &[usize]) -> Vec<usize>) -> usize {
    let node = old[index].take().expect("a node is reached twice");
    let kids = match &node.kind {
        NodeKind::Decision(decision) => children(index, &decision.children),
        NodeKind::End(_) => Vec::new(),
    };
    let at = out.len();
    out.push(node);
    let new: Vec<usize> = kids.into_iter().map(|kid| emit(old, out, kid, children)).collect();
    if let NodeKind::Decision(decision) = &mut out[at].kind {
        decision.children = new;
    }
    at
}

impl McSolver {
    /// HRC's "Prune Action" (`PruneActionJob.run`): removes action `action` of the
    /// decision `node` with everything below it.
    ///
    /// A decision left with one action disappears: the other action's node
    /// takes its place, reached by the actions that led to the decision and
    /// then its own (at the root, that node becomes the root, which it can
    /// only if it is a decision). Otherwise the decision goes on with the
    /// remaining actions and, as in HRC, with nothing learned: it gets an
    /// empty store of its kind, and its locks are gone.
    ///
    /// `sampled` says whether deals were sampled since the tree was built
    /// or loaded. HRC decides the first time a node is sampled whether its
    /// second action is a check that leads to another decision, and keeps
    /// the answer when the node behind that action is replaced.
    ///
    /// The indices of other nodes change.
    pub fn prune_action(&mut self, node: usize, action: usize, sampled: bool) -> Result<(), Error> {
        let d = self.find_decision(node)?;
        let n = d.children.len();
        if action >= n {
            return Err(NodeError::ActionsAt { node, actions: n }.into());
        }
        if n == 2 {
            let sibling = d.children[1 - action];
            if self.nodes[node].parent().is_none() && self.nodes[sibling].decision().is_none() {
                // HRC cancels without a word: an end of the hand cannot be the root.
                return Err(err!("the other action of the first decision ends the hand: nothing would be left of the tree"));
            }
            // The sibling is reached by the decision's actions and then its own.
            let mut edge = self.nodes[node].edge.clone();
            edge.extend(self.nodes[sibling].edge.iter().copied());
            self.nodes[sibling].edge = edge;
            let above = self.nodes[node].parent().map(|(above, _)| above);
            let flags = above.map(|parent| {
                let decision = self.nodes[parent].decision().unwrap();
                (decision.own.fold_despite_check, decision.own.check_continues)
            });
            let mut old: Vec<Option<Node>> = self.nodes.take().into_iter().map(Some).collect();
            let mut out = Vec::with_capacity(old.len());
            let replace = |_: usize, kids: &[usize]| -> Vec<usize> { kids.iter().map(|&kid| if kid == node { sibling } else { kid }).collect() };
            let root = if above.is_none() { sibling } else { 0 };
            emit(&mut old, &mut out, root, &replace);
            self.nodes = Tree::new(out);
            if let Some(above) = above {
                // Indices up to the decision's parent are unchanged by the rebuild.
                let children = self.nodes[above].decision().unwrap().children.clone();
                link(&mut self.nodes, above, children);
                if let (true, Some((fold, check)), NodeKind::Decision(decision)) = (sampled, flags, &mut self.nodes[above].kind) {
                    decision.own.fold_despite_check = fold;
                    decision.own.check_continues = check;
                }
            }
            return Ok(());
        }
        let (buckets, kind) = (d.buckets(), d.own.store.kind);
        let mut old: Vec<Option<Node>> = self.nodes.take().into_iter().map(Some).collect();
        let mut out = Vec::with_capacity(old.len());
        let drop = |index: usize, kids: &[usize]| -> Vec<usize> {
            kids.iter().enumerate().filter(|&(at, _)| !(index == node && at == action)).map(|(_, &kid)| kid).collect()
        };
        emit(&mut old, &mut out, 0, &drop);
        self.nodes = Tree::new(out);
        // `McDecisionNode.m1927_a`: a new node with a new store of the same kind.
        let children = self.nodes[node].decision().unwrap().children.clone();
        let NodeKind::Decision(decision) = &mut self.nodes[node].kind else { unreachable!() };
        decision.own.store = Store::new(buckets, n - 1, kind);
        decision.own.warm_up = 0;
        decision.own.warm_values = Box::default();
        decision.own.locks = vec![None; n - 1];
        link(&mut self.nodes, node, children);
        Ok(())
    }

    /// HRC's "Prune Children" (`PruneChildrenJob.run`): what follows action `action`
    /// of the decision `node` is replaced by the end of the hand that the
    /// first action of every decision below leads to (the fold or check
    /// line). The action is locked at its current frequencies, as HRC does.
    /// Nothing happens if the action ends the hand already. HRC offers this
    /// before the flop only.
    ///
    /// `sampled` as for [`Self::prune_action`]. Returns whether the tree changed.
    pub fn prune_children(&mut self, node: usize, action: usize, sampled: bool) -> Result<bool, Error> {
        let d = self.find_decision(node)?;
        if action >= d.children.len() {
            return Err(NodeError::ActionsAt { node, actions: d.children.len() }.into());
        }
        if d.street > 0 {
            return Err(err!("The prune children option is currently not available for postflop actions."));
        }
        let child = d.children[action];
        let mut end = child;
        while let Some(below) = self.nodes[end].decision() {
            end = below.children[0];
        }
        if end == child {
            return Ok(false);
        }
        let flags = (d.own.fold_despite_check, d.own.check_continues);
        let NodeKind::Decision(d) = &mut self.nodes[node].kind else { unreachable!() };
        d.lock_current(action)?;
        // The end is now reached by everything played after the decision.
        let from = self.nodes[node].path.len();
        self.nodes[end].edge = self.nodes[end].path[from..].to_vec();
        let mut old: Vec<Option<Node>> = self.nodes.take().into_iter().map(Some).collect();
        let mut out = Vec::with_capacity(old.len());
        let replace = |index: usize, kids: &[usize]| -> Vec<usize> {
            kids.iter().enumerate().map(|(i, &kid)| if index == node && i == action { end } else { kid }).collect()
        };
        emit(&mut old, &mut out, 0, &replace);
        self.nodes = Tree::new(out);
        let children = self.nodes[node].decision().unwrap().children.clone();
        link(&mut self.nodes, node, children);
        if let (true, NodeKind::Decision(decision)) = (sampled, &mut self.nodes[node].kind) {
            decision.own.fold_despite_check = flags.0;
            decision.own.check_continues = flags.1;
        }
        Ok(true)
    }
}
