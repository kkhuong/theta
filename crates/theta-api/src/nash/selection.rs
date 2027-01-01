//! `nodes`: a part of the tree instead of all of it in the result of `nash`, `load` and a live
//! session's `/result` and run, for a view that shows a few rows of a large tree.
//!
//! `{"open": [decisions], "selected": decision, "depth": n}`: the result carries the hand's
//! summary as always (seats, EVs, start equities, unit, memory, warnings, ..), the first
//! decision, each open decision with the decisions down to `depth` levels below it (default 1:
//! the decisions its actions lead to, which are the rows a tree shows under it), and the
//! selected decision; no other node. Each node is exactly what the whole result has for it, in
//! the same order. Decisions are named as elsewhere: by path (`"[R250, C]"` or `"R250, C"`) or
//! by position among the decisions. `selection` in the result says `root` (the first
//! decision's path), `decisions` (how many the tree has) and `missing` (the names that reach no
//! decision: the tree has changed since they were taken). Making it costs what it returns: the
//! decisions are found by walking down from the root, not by going through the tree.

use super::*;
use std::collections::BTreeSet;
use theta_preflop::betting::{Action, HandSetup, Named};

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct NodesArg {
    #[serde(default)]
    pub open: Vec<Selector>,
    #[serde(default)]
    pub selected: Option<Selector>,
    #[serde(default = "one")]
    pub depth: usize,
}

fn one() -> usize {
    1
}

pub(crate) fn nodes_schema() -> Value {
    let decision = json!({"type": ["string", "integer"], "description": "A decision: its path (\"[R250, C]\" or \"R250, C\") or its position among the decisions"});
    json!({
        "type": "object", "additionalProperties": false,
        "description": "Only a part of the tree: the first decision, each open decision with the decisions down to depth levels \
            below it, and the selected decision; the summary (EVs, start equities, unit, memory, ..) as always. Each node is exactly \
            what the whole result has for it. Adds \"selection\" {root, decisions (in the whole tree), missing (names that reach no \
            decision)}. Without it, every decision.",
        "properties": {
            "open": {"type": "array", "items": decision, "default": []},
            "selected": decision,
            "depth": {"type": "integer", "minimum": 0, "default": 1, "description": "Levels below each open decision (1: the decisions its actions lead to; 0: the decision alone)"},
        }
    })
}

/// A tree, as far as choosing nodes from it needs.
pub(crate) trait Shape {
    fn len(&self) -> usize;
    /// The nodes the actions of a decision lead to; `None` for an end.
    fn children(&self, index: usize) -> Option<&[usize]>;
    fn setup(&self) -> &HandSetup;
    fn path(&self, index: usize) -> &[Action];
    /// The actions that lead to a node from the one above it.
    fn edge(&self, index: usize) -> &[Action];
}

/// Index of the decision a selector names: its position among the decisions in the order they are listed, or its path.
pub(crate) fn decision(tree: &dyn Shape, selector: &Selector) -> Result<usize, String> {
    let mut decisions = (0..tree.len()).filter(|&i| tree.children(i).is_some());
    match selector {
        Selector::Index(i) => decisions.nth(*i).ok_or_else(|| format!("there are only {} decisions", (0..tree.len()).filter(|&i| tree.children(i).is_some()).count())),
        Selector::Label(label) => Named::new(label)
            .find(tree.setup(), decisions.clone().map(|i| (i, &[][..], tree.path(i))))
            .ok_or_else(|| amounts::not_found("no decision is reached by", label, decisions.map(|i| format_path(tree.path(i))))),
    }
}

/// The decision a text names, of `order`, the decisions as they are listed: its position among them, or its path; the first node if empty.
pub(crate) fn decision_typed<'a>(text: &str, setup: &HandSetup, order: &[usize], path: impl Fn(usize) -> &'a Vec<Action> + Copy) -> Result<usize, String> {
    let text = text.trim();
    match text.parse::<usize>() {
        Ok(index) => order.get(index).copied().ok_or_else(|| format!("there are only {} decisions", order.len())),
        Err(_) if text.is_empty() => Ok(0),
        Err(_) => Named::new(text)
            .find(setup, order.iter().map(|&i| (i, &[][..], &path(i)[..])))
            .ok_or_else(|| format!("no decision is reached by \"{text}\"")),
    }
}

/// Position of the action of the decision `node` a selector names.
pub(crate) fn action(tree: &dyn Shape, node: usize, selector: &Selector) -> Result<usize, String> {
    let children = tree.children(node).unwrap_or(&[]);
    match selector {
        Selector::Index(i) if *i < children.len() => Ok(*i),
        Selector::Index(_) => Err(format!("the decision has {} actions", children.len())),
        Selector::Label(label) => Named::new(label)
            .find(tree.setup(), children.iter().enumerate().map(|(k, &c)| (k, tree.path(node), tree.edge(c))))
            .ok_or_else(|| amounts::not_found("the decision has no action", label, children.iter().map(|&c| format_path(tree.edge(c))))),
    }
}

impl Shape for theta_preflop::mc::McSolver {
    fn len(&self) -> usize {
        self.nodes.len()
    }
    fn children(&self, index: usize) -> Option<&[usize]> {
        self.nodes[index].decision().map(|d| d.children.as_slice())
    }
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn path(&self, index: usize) -> &[Action] {
        &self.nodes[index].path
    }
    fn edge(&self, index: usize) -> &[Action] {
        &self.nodes[index].edge
    }
}

impl Shape for Solver {
    fn len(&self) -> usize {
        self.nodes.len()
    }
    fn children(&self, index: usize) -> Option<&[usize]> {
        self.nodes[index].decision().map(|d| d.children.as_slice())
    }
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn path(&self, index: usize) -> &[Action] {
        &self.nodes[index].path
    }
    fn edge(&self, index: usize) -> &[Action] {
        &self.nodes[index].edge
    }
}

/// The nodes a selection names.
pub(crate) struct Chosen {
    /// To show, decisions and ends, in the order of the tree's nodes.
    pub shown: BTreeSet<usize>,
    /// The shown nodes and all the nodes above them.
    pub on_way: BTreeSet<usize>,
    pub root: Option<usize>,
    pub missing: Vec<Value>,
}

impl Chosen {
    pub fn shows(&self, index: usize) -> bool {
        self.shown.contains(&index)
    }

    /// `selection` of the result.
    pub fn json(&self, tree: &dyn Shape) -> Value {
        let decisions = (0..tree.len()).filter(|&i| tree.children(i).is_some()).count();
        json!({
            "root": self.root.map(|r| format_path(tree.path(r))),
            "decisions": decisions,
            "missing": self.missing,
        })
    }
}

/// The decision at a path and the nodes on the way to it, found from the root down.
fn walk(tree: &dyn Shape, root: usize, wanted: &str) -> Option<Vec<usize>> {
    let wanted = Named::new(wanted);
    let mut way = vec![root];
    let mut at = root;
    loop {
        if wanted.ends_at(tree.path(at)) {
            return tree.children(at).is_some().then_some(way);
        }
        let next = wanted.next(tree.setup(), tree.children(at)?.iter().map(|&child| (child, tree.path(child))))?;
        way.push(next);
        at = next;
    }
}

/// The decision a selector names, with the nodes on the way to it.
fn find(tree: &dyn Shape, root: usize, selector: &Selector) -> Option<Vec<usize>> {
    match selector {
        Selector::Label(label) => walk(tree, root, label),
        // The position among the decisions: a count through the nodes up to it.
        Selector::Index(i) => {
            let index = (0..tree.len()).filter(|&n| tree.children(n).is_some()).nth(*i)?;
            walk(tree, root, &format_path(tree.path(index)))
        }
    }
}

fn name(selector: &Selector) -> Value {
    match selector {
        Selector::Index(i) => json!(i),
        Selector::Label(label) => json!(label),
    }
}

/// What a selection names in a tree whose first node is `0`.
pub(crate) fn choose(tree: &dyn Shape, arg: &NodesArg) -> Chosen {
    let mut chosen = Chosen { shown: BTreeSet::new(), on_way: BTreeSet::new(), root: None, missing: Vec::new() };
    if tree.len() == 0 || tree.children(0).is_none() {
        chosen.missing = arg.open.iter().chain(&arg.selected).map(name).collect();
        return chosen;
    }
    chosen.root = Some(0);
    chosen.shown.insert(0);
    chosen.on_way.insert(0);
    let add = |selector: &Selector, depth: usize, chosen: &mut Chosen| {
        let Some(way) = find(tree, 0, selector) else {
            chosen.missing.push(name(selector));
            return;
        };
        let target = *way.last().unwrap();
        chosen.on_way.extend(way);
        // Breadth first, `depth` levels down.
        let mut level = vec![target];
        for step in 0..=depth {
            let mut below = Vec::new();
            for &node in &level {
                chosen.shown.insert(node);
                chosen.on_way.insert(node);
                if step < depth {
                    below.extend(tree.children(node).unwrap_or(&[]).iter().copied());
                }
            }
            level = below;
        }
    };
    for selector in &arg.open {
        add(selector, arg.depth, &mut chosen);
    }
    if let Some(selected) = &arg.selected {
        add(selected, 0, &mut chosen);
    }
    chosen
}

#[cfg(test)]
#[path = "selection_tests.rs"]
pub(crate) mod tests;
