//! theta's save of a hand solved with the Monte Carlo engine: the save model ([`Save`]: the hand's
//! settings, the state, the tree and what every node has learned), moving a solver into it
//! ([`Save::of_solver`]) and theta's own file format for it ([`native`], `.theta`: zstd-compressed
//! chunks with an index), and the save of a whole postflop report ([`report`]: flop, turn and river
//! reports in one `.theta` file).
//!
//! The model is the content of HRC's `.hrcz` too (`settings` and `state` are HRC's `settings.json` and
//! `state.json`, node data is HRC's store layout), so the two formats convert without loss. Everything
//! that reads or writes HRC's files or HRC's settings is the compatibility crate theta-hrc (refactor
//! phase 3), which builds on this one; this crate does not depend on it.

pub mod enumerated;
mod fingerprint;
pub mod groups;
pub mod inputs;
pub mod line;
pub mod native;
pub mod next_hands;
pub mod report;
pub mod setup;

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
pub use fingerprint::{fingerprint, of_a_save, of_its_settings, with_the_list};

use serde_json::{json, Value};
use theta_preflop::betting::{Action, ActionKind, HandSetup};
use theta_preflop::grain::Grain;
use theta_preflop::named;
use theta_preflop::nash::EquityModel;
use theta_runtime::file_notes::Notes;
use theta_preflop::mc::{McSolver, NodeKind, TreeNode};

/// Write `path` whole (`theta_runtime::files::save_with`): a reader sees the old file or the whole new one, never a mix.
pub fn write_file_atomically(
    path: &std::path::Path,
    write: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> Result<(), Error>,
) -> Result<(), Error> {
    theta_runtime::files::save_with(path, Error::from, write)
        .context(path.display())
}

/// A node's record in `nodedata.dat` when the node is a decision.
#[derive(Debug, Clone, PartialEq)]
pub struct DecisionData {
    /// Layout of `values` (`NodeStrategyStore.c()`): 23 and 25 are the ones
    /// the solver of whole hands uses, see `theta_preflop::mc`.
    pub kind: u32,
    pub buckets: usize,
    /// Actions locked to a fixed frequency per bucket.
    pub locked: Vec<(usize, Vec<f32>)>,
    pub values: Vec<f32>,
}

/// A node's record in `nodedata.dat` at the end of a hand: `rows` showdown
/// results, each with one equity per seat.
#[derive(Debug, Clone, PartialEq)]
pub struct EndData {
    pub rows: usize,
    pub values: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Decision {
        street: u8,
        player: u8,
        /// `None` for a child that was left out of the file.
        children: Vec<Option<usize>>,
        data: Option<DecisionData>,
    },
    End {
        data: Option<EndData>,
        /// The street the hand is on when it ends, those dealt without a decision counted. None: from a file of HRC's, which does not say.
        street: Option<u8>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedNode {
    pub parent: Option<usize>,
    /// The actions from the parent to this node.
    pub actions: Vec<Action>,
    pub body: Body,
}

/// A saved hand; a node's index is its id in the file, and node 0 is the root.
#[derive(Debug, Clone, PartialEq)]
pub struct Save {
    pub settings: Value,
    pub state: Value,
    pub nodes: Vec<SavedNode>,
    /// What a `.theta` file says beside the game (an `.hrcz` has no place for it).
    pub notes: Notes,
    /// The game in words ([`theta_preflop::named`]), Null where nobody spelled it out.
    pub game: Value,
    /// FGS's values of the next hands, or why those in the file cannot be read; None: there are none (an `.hrcz` has no place for them).
    pub next_hands: next_hands::Kept,
    /// Every number of a hand of the enumerated engine, whose nodes then have none; None: a hand dealt by the Monte Carlo engine.
    pub enumerated: Option<enumerated::Exact>,
}

/// `pX`: kind in the low byte, then street (3 bits), all-in (1 bit) and
/// player (4 bits), then the amount in 48 bits.
pub fn encode_action(action: &Action) -> u64 {
    let kind = match action.kind {
        ActionKind::Fold => 0,
        ActionKind::Check => 1,
        ActionKind::Call => 2,
        ActionKind::Raise => 3,
    };
    let who = (u64::from(action.street) << 5)
        | (u64::from(action.all_in) << 4)
        | u64::from(action.player);
    kind | (who << 8) | ((action.amount as u64) << 16)
}

pub fn decode_action(code: u64) -> Result<Action, Error> {
    let kind = match code & 0xff {
        0 => ActionKind::Fold,
        1 => ActionKind::Check,
        2 => ActionKind::Call,
        3 => ActionKind::Raise,
        other => return Err(err!("unknown action code {other}")),
    };
    let who = (code >> 8) & 0xff;
    Ok(Action {
        street: (who >> 5) as u8,
        player: (who & 15) as u8,
        kind,
        amount: (code >> 16) as i64,
        all_in: who & 16 != 0,
        // Set for the whole file once its settings are read (`set_grain`).
        grain: Grain::ONE,
    })
}

/// The key of `handdata` that says how finely the file's hand is counted ([`theta_preflop::grain`]): every amount in
/// hundredths is of a hand whose chips are this many times the caller's. Written only when it is not 1; HRC ignores it and
/// opens the same hand in larger numbers.
pub const GRAIN_KEY: &str = "chipScale";

/// How finely the hand of a file's settings is counted.
pub fn grain_of(settings: &Value) -> Result<Grain, Error> {
    if let Some(list) = inputs::Inputs::among(settings)? {
        return Ok(list.hand()?.0.grain);
    }
    match &settings["handdata"][GRAIN_KEY] {
        Value::Null => Ok(Grain::ONE),
        v => v.as_i64().and_then(Grain::of_times).ok_or_else(|| err!("{GRAIN_KEY} is {v}; this program knows 1, 100 and 10000")),
    }
}

/// Puts the hand's grain on the actions of its nodes, whose stored amounts do not name it.
pub fn set_grain(nodes: &mut [SavedNode], grain: Grain) {
    if grain != Grain::ONE {
        nodes.iter_mut().flat_map(|n| &mut n.actions).for_each(|a| a.grain = grain);
    }
}

/// Bytes of a node's numbers as `.hrcz` and `.theta` store them (4 per value, plus an index per locked action).
pub fn node_data_len(node: &SavedNode) -> usize {
    match &node.body {
        Body::Decision { data: Some(d), .. } => {
            4 * (d.values.len() + d.locked.iter().map(|(_, f)| 1 + f.len()).sum::<usize>())
        }
        Body::End { data: Some(d), .. } => 4 * d.values.len(),
        _ => 0,
    }
}

fn equities(state: &Value, key: &str) -> Vec<f64> {
    state.get(key).and_then(Value::as_array).into_iter().flatten().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect()
}

/// [`Save::before`] of a hand's `state`.
pub fn before(state: &Value) -> Vec<f64> {
    equities(state, "eqpre")
}

/// [`Save::after`] of a hand's `state`.
pub fn after(state: &Value) -> Vec<f64> {
    equities(state, "eqpost")
}

/// The `state` of a hand that `solver` deals (null after it: nothing dealt).
pub fn state_of(solver: &McSolver) -> Result<Value, Error> {
    let sampled: Vec<Option<f64>> = if solver.iterations > 0 { solver.ev().into_iter().map(Some).collect() } else { vec![None; solver.setup.players()] };
    Ok(json!({"eqpre": solver.start_equity()?, "eqpost": sampled}))
}

/// `state` with what the players have after the hand as `from` has it.
pub fn with_after(mut state: Value, from: &Value) -> Value {
    state["eqpost"] = from["eqpost"].clone();
    state
}

impl Save {
    /// Everything `solver` knows. `settings` is the file's `settings.json`;
    /// theta-hrc's `settings::hand_settings` makes the part HRC needs to load it.
    pub fn of_solver(solver: &McSolver, settings: Value) -> Result<Save, Error> {
        if solver.is_half_learnt() {
            return Err("this hand is in the middle of solving rare spots: save it once the group of spots at hand is done".into());
        }
        // An action's amount has 48 bits in the file.
        if solver.setup.stacks.iter().any(|&s| s >= 1 << 47) {
            return Err("a stack this large cannot be saved: a file holds amounts below 1.4e12 chips".into());
        }
        let mut parents = vec![None; solver.nodes.len()];
        for (index, node) in solver.nodes.iter().enumerate() {
            for &child in node.decision().map_or(&[][..], |d| &d.children) {
                parents[child] = Some(index);
            }
        }
        let nodes = solver
            .nodes
            .iter()
            .zip(parents)
            .map(|(node, parent)| {
                let body = match &node.kind {
                    NodeKind::Decision(d) => Body::Decision {
                        street: d.street as u8,
                        player: d.actor as u8,
                        children: d.children.iter().map(|&c| Some(c)).collect(),
                        data: Some(DecisionData {
                            kind: d.store_kind(),
                            buckets: d.buckets(),
                            locked: (0..d.children.len())
                                .filter_map(|a| {
                                    Some((a, d.locked(a)?.iter().map(|&f| f as f32).collect()))
                                })
                                .collect(),
                            values: d.values_for_a_file(),
                        }),
                    },
                    NodeKind::End(end) => Body::End {
                        street: end.street,
                        data: Some(EndData {
                            rows: end.outcome_count(),
                            values: (0..end.outcome_count())
                                .flat_map(|o| end.equity(o))
                                .map(|&v| v as f32)
                                .collect(),
                        }),
                    },
                };
                SavedNode {
                    parent,
                    actions: node.edge.clone(),
                    body,
                }
            })
            .collect();
        let state = state_of(solver)?;
        // (The id before the copy: every later save of this solver is of the same solve.)
        solver.notes.id.get();
        let mut save = Save { settings, state, nodes, notes: solver.notes.clone(), game: Value::Null, next_hands: solver.valuation.next_hands().map(|k| Ok(k.into())), enumerated: None };
        save.spell_out(&solver.setup, &solver.valuation.model);
        save.game["method"] = solver.method();
        save.settings[inputs::FINGERPRINT] = json!(of_its_settings(solver, &save.settings));
        save.settings[inputs::METHOD] = json!(inputs::Method::of(solver));
        inputs::put_rare_pass(&mut save.settings, solver.rare_pass);
        inputs::put_accuracy(&mut save.settings, solver.accuracy.clone());
        match &solver.stale {
            Some(why) => save.settings[inputs::STALE] = json!(why),
            None => drop(save.settings.as_object_mut().and_then(|s| s.shift_remove(inputs::STALE))),
        }
        Ok(save)
    }

    /// The game in words, from the hand its settings mean.
    pub fn spell_out(&mut self, setup: &HandSetup, model: &EquityModel) {
        let tree = |k: &str| self.settings.get(k).cloned().unwrap_or(Value::Null);
        self.game = json!({
            "kind": if self.enumerated.is_some() { "a hand before the flop, every deal counted" } else { "a hand before the flop, solved by sampling" }, "table": named::table(setup, model), "payoff": named::payoff(setup, model),
            "tree": tree("treeconfig"), "bunching": "none", "method": self.game["method"].take(),
        });
        self.notes.tournament = named::tournament(setup, model, 0.0, false, &self.notes.tournament);
    }

    /// Refuses a file that no walk is safe on, or whose rows are not what its tree says. Every node is reached once from the root (a tree that leads back
    /// into itself would be walked until the memory is full), a decision is of one of the hand's `players` and streets; a decision's numbers fit its buckets and actions, before the flop its buckets are the 169
    /// hands, a nodelock is of one of its actions. Whoever shows a file without building its solver (which checks this too) asks first.
    pub fn check_rows(&self, players: usize) -> Result<(), Error> {
        let damaged = |why: String| theta_runtime::fault::said::file_unreadable("This file").error(why);
        let mut met = vec![false; self.nodes.len()];
        let mut stack = vec![0usize];
        while let Some(id) = stack.pop() {
            match met.get_mut(id) {
                None => return Err(damaged(format!("the file has no node {id}"))),
                Some(met) if *met => return Err(damaged(format!("node {id} of the tree is reached twice"))),
                Some(met) => *met = true,
            }
            let Body::Decision { street, player, children, .. } = &self.nodes[id].body else { continue };
            if usize::from(*player) >= players || *street > 3 {
                return Err(damaged(format!("node {id} is a decision of player {player} on street {street}, which this hand does not have")));
            }
            stack.extend(children.iter().flatten());
        }
        for (id, node) in self.nodes.iter().enumerate() {
            let Body::Decision { street, children, data: Some(d), .. } = &node.body else { continue };
            let n = children.len();
            let fits = n > 0
                && theta_preflop::mc::buckets_of(d.kind, n, d.values.len()) == Some(d.buckets)
                && (*street > 0 || d.buckets == theta_preflop::hands::NUM_CLASSES)
                && d.locked.iter().all(|(action, f)| *action < n && f.len() == d.buckets);
            if !fits {
                return Err(damaged(format!("node {id} of the file does not hold a number for every hand and action: it is damaged")));
            }
        }
        Ok(())
    }

    /// The tree alone, in the form [`McSolver::from_tree`] takes.
    pub fn tree(&self) -> Result<Vec<TreeNode>, Error> {
        self.nodes
            .iter()
            .map(|node| {
                let children = match &node.body {
                    Body::Decision { children, .. } => children
                        .iter()
                        .map(|c| c.ok_or("the file does not have the whole tree (a viewer save?)"))
                        .collect::<Result<Vec<usize>, _>>()?,
                    Body::End { .. } => Vec::new(),
                };
                Ok(TreeNode {
                    ends_on: match node.body {
                        Body::End { street, .. } => street,
                        Body::Decision { .. } => None,
                    },
                    actions: node.actions.clone(),
                    children,
                })
            })
            .collect()
    }

    /// Each player's equity before the hand (NaN: not known).
    pub fn before(&self) -> Vec<f64> {
        before(&self.state)
    }

    /// And after it, by the last deals.
    pub fn after(&self) -> Vec<f64> {
        after(&self.state)
    }

    pub fn set_after(&mut self, ev: &[f64]) {
        self.state["eqpost"] = json!(ev);
    }

    /// Why [`Self::after`] is not of the strategies as they are now.
    pub fn stale(&self) -> Option<&str> {
        inputs::stale(&self.settings)
    }

    /// Whether the file has its whole tree and data for every node; a
    /// viewer save does not.
    pub fn is_complete(&self) -> bool {
        self.nodes.iter().all(|node| match &node.body {
            Body::Decision { children, data, .. } => {
                data.is_some() && children.iter().all(Option::is_some)
            }
            Body::End { data, .. } => data.is_some(),
        })
    }

    /// The street of the root decision.
    pub fn first_street(&self) -> u8 {
        match self.nodes.first().map(|n| &n.body) {
            Some(Body::Decision { street, .. }) => *street,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_round_trip() {
        for action in [
            Action { street: 0, player: 3, kind: ActionKind::Raise, amount: 250_000, all_in: false, grain: Grain::ONE },
            Action { street: 3, player: 9, kind: ActionKind::Call, amount: 1 << 40, all_in: true, grain: Grain::ONE },
            Action { street: 1, player: 0, kind: ActionKind::Check, amount: 0, all_in: false, grain: Grain::ONE },
            Action { street: 2, player: 1, kind: ActionKind::Fold, amount: 0, all_in: false, grain: Grain::ONE },
        ] {
            assert_eq!(decode_action(encode_action(&action)).unwrap(), action);
        }
    }
}
