//! `load` with `"lazy": true`: a complete save shown without loading it. The decisions `nodes`
//! names, the lines to them and the actions below them are read one by one through the file's
//! index (as HRC's viewer reads a save), put together as a small save of their own, and shown
//! from the stored numbers as a calculation shows them. A file of gigabytes answers in a
//! fraction of a second, where loading it whole takes as long as reading it and as much memory
//! as the hand needs to be solved further.
//!
//! Only for showing: nothing sampled, changed or written; a whole hand (a postflop calculation
//! shows its decisions per combo on its own board, through the solver); decisions named by
//! path. [`open`] says when; otherwise `load` fails, saying why, and the caller loads the file
//! without `lazy`.

use super::detail::{stored_node, Shown};
use theta_library::export::RangeTree;
use super::*;
use theta_hrc::viewer::Viewer;
use theta_save::{Body, Save, SavedNode};
use std::collections::{BTreeMap, BTreeSet};

/// The file, opened for single nodes, when `load` with these arguments can read it lazily;
/// otherwise an error that says why, starting with "lazy:".
pub(super) fn open(a: &LoadArgs) -> Result<Lazy, String> {
    let showing_only = !a.raw && a.iterations == 0
        && !a.until_settled
        && a.save.is_none()
        && !a.full
        && a.reset == ResetArg::None
        && a.steps.is_empty()
        && a.runout.is_none()
        && a.node.is_none()
        && a.add_branch.is_none()
        && a.solve_branch.is_none()
        && a.rare_spots.is_none()
        && a.target_ci.is_none()
        && a.save_viewer.is_none();
    if !showing_only {
        return Err("lazy: only for showing a hand; sampling, saving, steps, runout, full and the like need it loaded".into());
    }
    let by_path = |s: &Selector| matches!(s, Selector::Label(_));
    if !a.nodes.as_ref().is_some_and(|n| n.open.iter().chain(&n.selected).all(by_path)) {
        return Err("lazy: needs nodes, with the decisions named by path".into());
    }
    let viewer = Viewer::open(&a.path).map_err(|e| format!("lazy: {e}"))?;
    if theta_hrc::settings::starts_later(&viewer.settings)? {
        return Err("lazy: a postflop calculation is shown through its solver; load it without lazy".into());
    }
    if viewer.is_legacy() || viewer.is_empty() {
        return Err("lazy: the file has the older index (index.dat); load it without lazy".into());
    }
    let (setup, _) = theta_hrc::settings::hand_of(&viewer.settings)?;
    Ok(Lazy { viewer, setup, full: BTreeMap::new(), bare: BTreeMap::new(), paths: BTreeMap::new() })
}

/// The file and the nodes read from it so far.
pub(super) struct Lazy {
    viewer: Viewer<std::fs::File>,
    /// Nodes read with their numbers.
    full: BTreeMap<usize, SavedNode>,
    /// Nodes read for their place in the tree only.
    bare: BTreeMap<usize, SavedNode>,
    /// All actions from the start of the hand, per node read.
    paths: BTreeMap<usize, Vec<theta_preflop::betting::Action>>,
    setup: theta_preflop::betting::HandSetup,
}

impl Lazy {
    pub(super) fn before(&self) -> Vec<f64> {
        theta_save::before(&self.viewer.state)
    }

    /// Reads a node's place in the tree and its path (the parent's path must be known).
    fn bare(&mut self, id: usize) -> Result<&SavedNode, String> {
        if !self.bare.contains_key(&id) && !self.full.contains_key(&id) {
            let node = self.viewer.tree_node(id)?;
            let mut path = node.parent.and_then(|p| self.paths.get(&p)).cloned().unwrap_or_default();
            path.extend(&node.actions);
            self.paths.insert(id, path);
            self.bare.insert(id, node);
        }
        Ok(self.full.get(&id).or_else(|| self.bare.get(&id)).unwrap())
    }

    /// Reads a node with its numbers.
    fn full(&mut self, id: usize) -> Result<(), String> {
        if self.full.contains_key(&id) {
            return Ok(());
        }
        self.bare(id)?;
        let node = self.viewer.node(id)?;
        self.bare.remove(&id);
        self.full.insert(id, node);
        Ok(())
    }

    /// The nodes below a decision, their places read. Each names the decision it was reached from: in a file made by hand it may be another one, and
    /// a walk down would go in circles.
    fn children(&mut self, id: usize) -> Result<Option<Vec<usize>>, String> {
        let children: Vec<usize> = match &self.bare(id)?.body {
            Body::Decision { children, .. } => children.iter().flatten().copied().collect(),
            Body::End { .. } => return Ok(None),
        };
        for (i, &child) in children.iter().enumerate() {
            if self.bare(child)?.parent != Some(id) || children[..i].contains(&child) {
                return Err(theta_runtime::fault::said::file_unreadable("This file").text(format!("node {child} of the tree is reached from another node than its own parent, or twice")));
            }
        }
        Ok(Some(children))
    }

    fn label(&self, id: usize) -> String {
        theta_preflop::betting::format_path(&self.paths[&id])
    }

    /// The decision at a path and the nodes on the way to it, as `selection` finds it.
    fn walk(&mut self, wanted: &str) -> Result<Option<Vec<usize>>, String> {
        let wanted = theta_preflop::betting::Named::new(wanted);
        self.bare(0)?;
        let Some(mut at) = wanted.next(&self.setup, std::iter::once((0, &self.paths[&0][..]))) else { return Ok(None) };
        let mut way = vec![at];
        loop {
            if wanted.is_as_long_as(&self.paths[&at]) {
                return Ok(self.children(at)?.map(|_| way));
            }
            let Some(children) = self.children(at)? else { return Ok(None) };
            // (`children` has read their places.)
            let Some(next) = wanted.next(&self.setup, children.iter().map(|&child| (child, &self.paths[&child][..]))) else { return Ok(None) };
            way.push(next);
            at = next;
        }
    }
}

/// The result of `load` for the decisions `a.view.nodes` names, read lazily from `file`.
pub(super) fn view(mut file: Lazy, a: &McOptions) -> Result<Output, String> {
    let arg = a.view.nodes.clone().unwrap_or_default();
    let label = |s: &Selector| match s {
        Selector::Label(l) => l.clone(),
        Selector::Index(i) => i.to_string(),
    };
    // What `selection::choose` picks, found from the root down.
    file.bare(0)?;
    let mut shown = BTreeSet::from([0usize]);
    let mut on_way = BTreeSet::from([0usize]);
    let mut missing = Vec::new();
    let wanted: Vec<(String, usize)> = arg
        .open
        .iter()
        .map(|s| (label(s), arg.depth))
        .chain(arg.selected.iter().map(|s| (label(s), 0)))
        .collect();
    for (name, depth) in &wanted {
        let Some(way) = file.walk(name)? else {
            missing.push(json!(name));
            continue;
        };
        let mut level = vec![*way.last().unwrap()];
        on_way.extend(way);
        for step in 0..=*depth {
            let mut below = Vec::new();
            for &node in &level {
                shown.insert(node);
                on_way.insert(node);
                if step < *depth {
                    below.extend(file.children(node)?.unwrap_or_default());
                }
            }
            level = below;
        }
    }
    // A range export reads a decision that need not be shown, and the line to it.
    if let Some(export) = a.export.as_ref().filter(|e| !e.node().trim().is_empty()) {
        let way = file.walk(export.node())?.ok_or_else(|| format!("export.node: no decision with the path \"{}\"", export.node().trim()))?;
        on_way.extend(way);
    }
    // Every decision shown or on the way, with its numbers and the actions below it.
    for &id in &on_way {
        if file.children(id)?.is_some() {
            file.full(id)?;
        }
    }
    let (save, new_id) = small_save(&file);

    let (setup, model) = theta_hrc::settings::hand_of(&save.settings)?;
    let n = setup.players();
    let seats = seats_of(&setup);
    let (mut start, mut ev) = (save.before(), save.after());
    let detail = a.view.detail_of(&model, &setup, &start)?;
    let pot = super::quality::Pot::of(&setup, &start, "", detail.factor())?;
    detail.convert(&mut start);
    detail.convert(&mut ev);
    let tree = crate::viewed::ViewerTree::new(&save)?;
    let configured = theta_hrc::settings::has_card_groups(&save.settings)?;
    let mut text = String::new();
    for p in 0..n.min(start.len()).min(ev.len()) {
        text.push_str(&format!("{:<5} start {:>10.4}  ev {:>10.4}  ({:+.4})\n", seats[p], start[p], ev[p], ev[p] - start[p]));
    }
    let mut nodes = Vec::new();
    let mut deals = 0;
    // By its path, whether a decision before the flop had enough deals.
    let mut solved = BTreeMap::new();
    for &id in &shown {
        theta_preflop::interrupt::check()?;
        let at = new_id[&id];
        let Body::Decision { street, player, children, .. } = &save.nodes[at].body else { continue };
        let d = tree.stored(at).ok_or_else(|| format!("the file has no strategies for the decision {}", file.label(id)))?;
        let path = file.label(id);
        let seat = &seats[usize::from(*player)];
        text.push_str(&format!("\n{path} {seat} to act\n"));
        let per_class: Vec<Vec<f64>> = (0..d.buckets()).map(|c| d.shown(c)).collect();
        // The buckets are hand classes before the flop, and after it without an abstraction.
        let classes = *street == 0 || !configured;
        let actions: Vec<Value> = children
            .iter()
            .enumerate()
            .map(|(i, child)| {
                let edge = &save.nodes[child.expect("read with its parent")].actions;
                let strategy: Vec<f64> = per_class.iter().map(|row| row[i]).collect();
                describe(edge, &strategy, classes, false, &mut text)
            })
            .collect();
        if id == 0 {
            deals = d.visits();
        }
        let mut value = json!({
            "path": path, "type": "decision", "player": player, "seat": seat,
            "street": street, "visits": d.visits(), "actions": actions,
        });
        let range = || tree.class_reach(at, usize::from(*player)).unwrap_or_else(|_| vec![1.0; NUM_CLASSES]);
        let unsolved = match classes {
            true => unsolved::Unsolved::of_classes(&per_class, range),
            false => unsolved::Unsolved::of_buckets(&per_class),
        };
        unsolved::Unsolved::say(unsolved, &mut value, &mut text);
        stored_node(&tree, at, &detail, true, Shown::Editor, &mut value)?;
        if *street == 0 {
            solved.insert(file.label(id), d.visited_enough());
            let old_id: BTreeMap<usize, usize> = new_id.iter().map(|(&o, &n)| (n, o)).collect();
            let gain = || super::detail::gain_shown(d, &range(), &detail, start.iter().sum());
            super::detail::mark_rare_saved(&save, at, super::detail::Sampled::new(d, &gain), &mut value, &seats, &|n| old_id.get(&n).map(|&o| file.label(o)).unwrap_or_default());
        }
        nodes.push(value);
    }
    let accuracy = theta_save::inputs::accuracy(&save.settings)?;
    let hand = super::quality::Sampled { setup: &setup, accuracy: accuracy.as_ref(), pot, factor: detail.factor(), stopped: false, unsolved: false, measured_when: super::quality::WHEN_OPENED_WHOLE };
    hand.put(&mut nodes, |line| solved.get(line).copied());
    let mut value = json!({
        "seats": seats, "start_equity": start, "ev": ev, "engine": "monte_carlo",
        "iterations": 0, "nodes": nodes, "lazy": true, "deals": deals,
        "selection": {"root": file.label(0), "decisions": null, "missing": missing},
        "settings": theta_save::inputs::without_ours(&save.settings), "file_info": file.viewer.notes().told(),
    });
    detail.describe(&setup, &mut value);
    super::leafnet::describe(&save.settings, &model, setup.players(), &mut value, &mut text);
    super::session::say_stale(save.stale(), &mut value, &mut text);
    super::rarespots::say(None, theta_save::inputs::rare_pass(&save.settings)?, &mut value, &mut text);
    if let Some(export) = &a.export {
        let unit = crate::library::export_unit(&model, setup.big_blind, export.display(), || Ok(save.before()))?;
        value["export"] = crate::library::export_ranges(&tree.range_nodes(unit), export, &save.settings, &hand.hand())?;
    }
    let mut text = text.trim_end().to_string();
    hand.hand().put(&mut value, &mut text);
    Ok(Output { json: value, text })
}

/// The nodes read, as a save of their own: ids in the file's order, the parents and children
/// among them; a child not read is left out (`None`), as a viewer save leaves it out.
fn small_save(file: &Lazy) -> (Save, BTreeMap<usize, usize>) {
    let ids: BTreeSet<usize> = file.full.keys().chain(file.bare.keys()).copied().collect();
    let new_id: BTreeMap<usize, usize> = ids.iter().enumerate().map(|(n, &id)| (id, n)).collect();
    let nodes = ids
        .iter()
        .map(|id| {
            let node = file.full.get(id).or_else(|| file.bare.get(id)).unwrap();
            let body = match &node.body {
                Body::Decision { street, player, children, data } => Body::Decision {
                    street: *street,
                    player: *player,
                    children: children.iter().map(|c| c.and_then(|c| new_id.get(&c).copied())).collect(),
                    data: data.clone(),
                },
                Body::End { street, .. } => Body::End { data: None, street: *street },
            };
            SavedNode { parent: node.parent.and_then(|p| new_id.get(&p).copied()), actions: node.actions.clone(), body }
        })
        .collect();
    (Save { settings: file.viewer.settings.clone(), state: file.viewer.state.clone(), nodes, notes: Default::default(), game: Value::Null, next_hands: None, enumerated: None }, new_id)
}
