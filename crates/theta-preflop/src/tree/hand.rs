//! The tree of a hand, for every solver that plays it out before the flop (docs/design/one_preflop_tree_2027-01.md): who acts where, what each action leads to,
//! the line to every node. What a solver keeps at a decision (`D`) and at an end (`E`) is its own: [`crate::mc`] keeps regrets its threads share, by bucket;
//! [`crate::nash`] strategies and reaches by hand class.

use crate::betting::{format_path, Action};
use std::ops::{Deref, DerefMut};

/// A decision of somebody.
#[derive(Debug, Clone)]
pub struct Decision<D> {
    pub actor: usize,
    /// 0 preflop, 1 flop, 2 turn, 3 river.
    pub street: usize,
    /// The node each action leads to.
    pub children: Vec<usize>,
    pub own: D,
}

/// The end of a hand.
#[derive(Debug, Clone)]
pub struct End<E> {
    /// The street the hand is on when it ends, those dealt without a decision counted. None: from a file of HRC's, which does not say.
    pub street: Option<u8>,
    pub own: E,
}

#[derive(Debug, Clone)]
pub enum NodeKind<D, E> {
    Decision(Decision<D>),
    End(End<E>),
}

#[derive(Debug, Clone)]
pub struct Node<D, E> {
    /// The node above, and which of its actions leads here. [`HandTree::new`] finds it.
    parent: Option<(usize, usize)>,
    /// The actions from the node above: more than one where somebody had no choice.
    pub edge: Vec<Action>,
    /// All actions from the start of the hand.
    pub path: Vec<Action>,
    pub kind: NodeKind<D, E>,
}

impl<D, E> Node<D, E> {
    /// Not in a tree yet: nobody knows what is above it.
    pub fn new(edge: Vec<Action>, path: Vec<Action>, kind: NodeKind<D, E>) -> Self {
        Node {
            parent: None,
            edge,
            path,
            kind,
        }
    }

    /// The node above, and which of its actions leads here.
    pub fn parent(&self) -> Option<(usize, usize)> {
        self.parent
    }

    pub fn path_string(&self) -> String {
        format_path(&self.path)
    }

    pub fn decision(&self) -> Option<&Decision<D>> {
        match &self.kind {
            NodeKind::Decision(decision) => Some(decision),
            NodeKind::End(_) => None,
        }
    }

    pub fn decision_mut(&mut self) -> Option<&mut Decision<D>> {
        match &mut self.kind {
            NodeKind::Decision(decision) => Some(decision),
            NodeKind::End(_) => None,
        }
    }

    pub fn end(&self) -> Option<&End<E>> {
        match &self.kind {
            NodeKind::End(end) => Some(end),
            NodeKind::Decision(_) => None,
        }
    }
}

/// The nodes of a hand, each before those below it; the first is the root. Read as a slice. Another set of nodes, or others below one, is another tree
/// ([`Self::new`]).
#[derive(Debug, Clone)]
pub struct HandTree<D, E> {
    nodes: Vec<Node<D, E>>,
}

impl<D, E> HandTree<D, E> {
    /// The tree of `nodes` as their children say it, without room for more.
    pub fn new(mut nodes: Vec<Node<D, E>>) -> Self {
        nodes.shrink_to_fit();
        nodes.iter_mut().for_each(|node| node.parent = None);
        for above in 0..nodes.len() {
            let children = nodes[above]
                .decision()
                .map_or(vec![], |decision| decision.children.clone());
            for (action, child) in children.into_iter().enumerate() {
                nodes[child].parent = Some((above, action));
            }
        }
        HandTree { nodes }
    }

    /// The nodes, to make another tree of.
    pub fn take(&mut self) -> Vec<Node<D, E>> {
        std::mem::take(&mut self.nodes)
    }

    /// The way from the root to a node: each decision on it and the action taken there.
    pub fn line_to(&self, node: usize) -> Vec<(usize, usize)> {
        let mut line: Vec<(usize, usize)> =
            std::iter::successors(self.nodes[node].parent, |&(above, _)| {
                self.nodes[above].parent
            })
            .collect();
        line.reverse();
        line
    }
}

impl<D, E> Deref for HandTree<D, E> {
    type Target = [Node<D, E>];

    fn deref(&self) -> &Self::Target {
        &self.nodes
    }
}

impl<D, E> DerefMut for HandTree<D, E> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.nodes
    }
}

impl<'a, D, E> IntoIterator for &'a HandTree<D, E> {
    type Item = &'a Node<D, E>;
    type IntoIter = std::slice::Iter<'a, Node<D, E>>;

    fn into_iter(self) -> Self::IntoIter {
        self.nodes.iter()
    }
}

impl<'a, D, E> IntoIterator for &'a mut HandTree<D, E> {
    type Item = &'a mut Node<D, E>;
    type IntoIter = std::slice::IterMut<'a, Node<D, E>>;

    fn into_iter(self) -> Self::IntoIter {
        self.nodes.iter_mut()
    }
}
