//! What the session knows of the nodelocks of a spot, and the edits to undo.

use super::*;
use crate::spots::engine::NodeLock;

/// A spot's nodelock bookkeeping of this run of the program: the edits `undo` / `undo_all` take back, newest last, and what the tree itself says.
#[derive(Default)]
pub(in crate::spots) struct Book {
    /// How the solve itself played the decisions nodelocked since, from before their first nodelock (`played_by_the_solve`).
    pub(super) played: std::collections::HashMap<String, Vec<action::Taken>>,
    /// Decisions given incentives by postflop_incentives.
    pub(in crate::spots) incentives: Vec<String>,
    pub(super) edits: Vec<Edit>,
    /// The call that put the player model on (`as_model::Put`), for the same call again; none for a file's model.
    pub(in crate::spots) put: Option<super::as_model::Put>,
    /// A `.cfr` that did not say which hands were nodelocked: what was taken for them (`cfr_locks`), said on opening.
    pub(in crate::spots) guessed: Option<String>,
    /// Edits dropped by the caps (MAX_EDITS, MAX_EDIT_BYTES): undo_all then goes back only as far as the oldest kept.
    pub(super) dropped: usize,
}

/// At most this many edits are kept for undo (the oldest go first).
pub(super) const MAX_EDITS: usize = 200;

/// And at most this many bytes of them: an edit keeps each nodelocked decision's rows (actions x 1326 f64, 32 KB for
/// three actions), so 200 `unlock_all` or `all_runouts` edits over hundreds of nodelocked rivers would otherwise hold
/// gigabytes. The newest edit is always kept.
pub(super) const MAX_EDIT_BYTES: usize = 64 << 20;

/// One postflop_lock / postflop_incentives call: what each decision it changed had before.
pub(super) struct Edit {
    pub(super) nodes: Vec<Prior>,
}

/// A decision before an edit: its lock in the tree (rows and hands, `Engine::lock_at`) and its incentives.
pub(super) struct Prior {
    pub(super) path: String,
    pub(super) lock: Option<(Vec<Vec<f64>>, Vec<bool>)>,
    pub(super) incentives: Option<Vec<f32>>,
    /// What was known of its nodelock; None: it had none, and `lock` is a player model's.
    pub(super) nodelock: Option<Nodelock>,
}

impl Edit {
    pub(super) fn new() -> Edit {
        Edit { nodes: Vec::new() }
    }

    /// Records `path` as it is now, once per edit (theta's kernel only: the readers are the Game's).
    pub(super) fn remember(&mut self, spot: &Spot, path: &str) -> Result<(), String> {
        if !spot.fast || self.nodes.iter().any(|p| p.path == path) {
            return Ok(());
        }
        self.nodes.push(Prior {
            path: path.to_string(),
            lock: spot.engine.lock_at(path)?,
            incentives: spot.engine.incentives_at(path)?,
            nodelock: spot.kept.nodelocks.at(path).cloned(),
        });
        Ok(())
    }

    pub(super) fn commit(self, spot: &mut Spot) {
        if !self.nodes.is_empty() {
            let edits = &mut spot.nodelocks.edits;
            edits.push(self);
            // The oldest go first, by count and by bytes (the newest stays even alone over the byte cap).
            let mut bytes: usize = edits.iter().map(Edit::bytes).sum();
            let mut drop = 0;
            while edits.len() - drop > 1 && (edits.len() - drop > MAX_EDITS || bytes > MAX_EDIT_BYTES) {
                bytes -= edits[drop].bytes();
                drop += 1;
            }
            edits.drain(..drop);
            spot.nodelocks.dropped += drop;
        }
    }

    /// The memory the edit keeps (its rows, masks, incentives and paths).
    pub(super) fn bytes(&self) -> usize {
        self.nodes
            .iter()
            .map(|p| {
                let rows = p.lock.as_ref().map_or(0, |(r, m)| r.iter().map(|x| x.len() * 8).sum::<usize>() + m.len());
                p.path.len() + rows + p.incentives.as_ref().map_or(0, |x| x.len() * 4) + std::mem::size_of::<Prior>()
            })
            .sum()
    }
}

/// Puts a decision back as `prior` recorded it.
pub(super) fn restore(spot: &mut Spot, prior: &Prior) -> Result<(), String> {
    let path = &prior.path;
    match &prior.nodelock {
        Some(nodelock) => {
            let model = model_beneath(spot, path)?;
            let (rows, mask) = prior.lock.as_ref().ok_or_else(|| format!("{path}: the nodelock to undo to is gone"))?;
            spot.engine.fast_lock(path, rows, Some(mask))?;
            spot.kept.nodelocks.put(path, nodelock.asked.clone(), model);
        }
        None if spot.kept.nodelocks.has(path) => {
            take_off(spot, path)?;
        }
        // (A model's play that somebody took off. Without one, a model that came on since keeps its own.)
        None => {
            if let Some((rows, mask)) = &prior.lock {
                spot.engine.fast_lock(path, rows, Some(mask))?;
            }
        }
    }
    if spot.engine.incentives_at(path)? != prior.incentives {
        spot.engine.set_incentives(path, prior.incentives.clone())?;
    }
    set_listed(&mut spot.nodelocks.incentives, path, prior.incentives.is_some());
    Ok(())
}

/// How the player model plays at `path`, for a nodelock that is put over it. None: no model is on its player, or the decision is the user's already.
pub(super) fn model_beneath(spot: &mut Spot, path: &str) -> Result<Option<NodeLock>, Error> {
    let Some(player) = modelled_player(spot).filter(|_| !spot.kept.nodelocks.has(path)) else { return Ok(None) };
    match spot.node(path)? {
        NodeKind::Decision { player: acts, .. } if acts == player => Ok(spot.engine.lock_at(path)?),
        _ => Ok(None),
    }
}

fn modelled_player(spot: &Spot) -> Option<usize> {
    spot.kept.model.as_ref().filter(|_| spot.fast).map(|model| model.player as usize)
}

/// What is at a decision once the nodelock is off.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Then {
    /// It is solved.
    Free,
    /// The player model plays there.
    Model,
    /// It is solved, though its player plays as a model elsewhere: the model was put on after the nodelock and left it out.
    FreeBesideTheModel,
}

/// Takes the nodelock at `path` off, in the tree and off the list; the player model that was there before it plays again.
pub(super) fn take_off(spot: &mut Spot, path: &str) -> Result<Then, Error> {
    let known = spot.kept.nodelocks.at(path).cloned();
    if !spot.fast {
        spot.engine.cmd(&format!("unlock_node {path}"))?;
    } else {
        spot.engine.fast_unlock(path)?;
    }
    spot.kept.nodelocks.keep(|other| other != path);
    let (Some(known), Some(player)) = (known, modelled_player(spot)) else { return Ok(Then::Free) };
    if let Some((rows, mask)) = &known.model {
        spot.engine.fast_lock(path, rows, Some(mask))?;
        return Ok(Then::Model);
    }
    let acts = matches!(spot.node(path)?, NodeKind::Decision { player: acts, .. } if acts == player);
    Ok(if acts { Then::FreeBesideTheModel } else { Then::Free })
}

/// What the answer says of the decisions that were taken off, where a player plays as a model. None: nothing to say.
pub(super) fn model_note(then: &[Then]) -> Option<String> {
    let count = |what: Then| then.iter().filter(|then| **then == what).count();
    let at = |count: usize| if then.len() == 1 { "here".to_string() } else { format!("at {count} of these decisions") };
    let back = Some(count(Then::Model)).filter(|count| *count > 0).map(|count| match then.len() {
        1 => "the player model plays here again".to_string(),
        _ => format!("the player model plays again {}", at(count)),
    });
    let left_out = Some(count(Then::FreeBesideTheModel)).filter(|count| *count > 0).map(|count| {
        format!("the player model does not play {}: it was put on after the nodelock and left that out; put it on again to have it there too", at(count))
    });
    let notes: Vec<String> = back.into_iter().chain(left_out).collect();
    (!notes.is_empty()).then(|| notes.join(". "))
}

/// The player model on the spot goes off, or another comes on: no nodelock and no undo brings the old one back.
pub(in crate::spots) fn forget_the_model(spot: &mut Spot) {
    spot.kept.nodelocks.forget_the_model();
    for prior in spot.nodelocks.edits.iter_mut().flat_map(|edit| &mut edit.nodes) {
        match &mut prior.nodelock {
            Some(nodelock) => nodelock.model = None,
            None => prior.lock = None,
        }
    }
}

pub(super) fn set_listed(list: &mut Vec<String>, path: &str, on: bool) {
    let at = list.iter().position(|l| l == path);
    match (at, on) {
        (None, true) => list.push(path.to_string()),
        (Some(i), false) => {
            list.remove(i);
        }
        _ => {}
    }
}

/// `unlock_all`, `undo`, `undo_all`: change the nodelocks, then solve again as postflop_lock does.
pub(super) fn book_edit(spot: &mut Spot, a: &LockArgs) -> Result<Output, String> {
    if [a.unlock_all, a.undo, a.undo_all].iter().filter(|x| **x).count() > 1 {
        return Err("give one of unlock_all, undo, undo_all".into());
    }
    let before = results_json(spot);
    let mut changed: Vec<String> = Vec::new();
    let mut then = Vec::new();
    if a.unlock_all {
        let mut edit = Edit::new();
        if !spot.fast && spot.kept.nodelocks.locked().iter().any(|p| p.split(':').any(is_card_name)) {
            spot.engine.tell_twin_cards_apart();
        }
        for t in spot.kept.nodelocks.locked() {
            edit.remember(spot, &t)?;
            then.push(take_off(spot, &t)?);
            changed.push(t);
        }
        if !spot.fast {
            // Nodelocks UPI commands set on the spot (lock_node, lock_line, lock_up_to, combo_lock_node).
            spot.engine.cmd("unlock_all")?;
        }
        spot.kept.nodelocks.keep(|_| false);
        edit.commit(spot);
    } else {
        if !spot.fast {
            return Err("undo: nodelock edits are kept for theta's kernel (algorithm \"theta\") only".into());
        }
        let edits = if a.undo_all {
            std::mem::take(&mut spot.nodelocks.edits)
        } else if let Some(line) = a.line.as_deref() {
            // Pio's undo_edit <node>: the newest edit that changed that decision, at that decision only.
            let (path, _) = resolve(spot, line)?;
            let Some(i) = spot.nodelocks.edits.iter().rposition(|e| e.nodes.iter().any(|p| p.path == path)) else {
                return Err(format!("{path}: no nodelock edit to undo"));
            };
            let e = &mut spot.nodelocks.edits[i];
            let k = e.nodes.iter().position(|p| p.path == path).expect("found above");
            let prior = e.nodes.remove(k);
            if e.nodes.is_empty() {
                spot.nodelocks.edits.remove(i);
            }
            vec![Edit { nodes: vec![prior] }]
        } else {
            match spot.nodelocks.edits.pop() {
                Some(e) => vec![e],
                None => return Err("no nodelock edit to undo".into()),
            }
        };
        // Newest first, each edit's decisions in reverse, so a decision changed twice ends as it was first.
        for e in edits.iter().rev() {
            for prior in e.nodes.iter().rev() {
                restore(spot, prior)?;
                if !changed.contains(&prior.path) {
                    changed.push(prior.path.clone());
                }
            }
        }
    }
    let again = Again { accuracy: a.accuracy, accuracy_of: a.accuracy_of, max: a.max_iterations };
    let run = if changed.is_empty() { None } else { Some(spot.solve_again(again, |s, to| run_solver(s, to.accuracy, to.max, a.check_every, Some(&a.handle)))?) };
    if !changed.is_empty() && a.max_iterations == Some(0) {
        // The strategy sums still hold what the undone nodelocks wrote: the shown strategies are the old ones.
        spot.kept.stale = Some(format!("{} without a solve (max_iterations 0): the strategies shown are from before; solve again", if a.unlock_all { "unlocked" } else { "nodelock edit undone" }));
    }
    let after = results_json(spot);
    let what = if a.unlock_all { "unlocked all" } else if a.undo_all { "undid every nodelock edit" } else { "undid the nodelock edit" };
    let mut text = format!("{what}: {} decision(s); {} nodelocked now", changed.len(), spot.kept.nodelocks.locked().len());
    run.iter().flat_map(crate::accuracy::went_to).for_each(|l| text.push_str(&format!("\n{l}")));
    let mut json = json!({"handle": a.handle, "changed": changed, "locked": spot.kept.nodelocks.locked(), "held": spot.kept.nodelocks.held(), "edits": spot.nodelocks.edits.len(),
                          "before": before, "after": after, "run": run});
    if let Some(note) = model_note(&then) {
        text.push_str(&format!("\n{note}"));
        json["model_note"] = json!(note);
    }
    if a.undo_all && spot.nodelocks.dropped > 0 {
        // The oldest edits were not kept (the caps): the nodelocks are as they were after them, not as solved.
        text.push_str(&format!("; {} older edit(s) were not kept, so their nodelocks stay (unlock_all clears every nodelock)", spot.nodelocks.dropped));
        json["edits_dropped"] = json!(spot.nodelocks.dropped);
    }
    if let Some(why) = &spot.kept.stale {
        text.push_str(&format!("\nnot solved since: {why}"));
    }
    Ok(Output { text, json })
}
