//! HRC's `.hrcz` files ("complete save"): a hand solved with the Monte
//! Carlo engine — its settings, its tree and everything every node has
//! learned — so that it can be looked at again or solved further.
//!
//! [`format`] is the container, [`settings`] the description of the hand
//! inside it, and this module moves a solver in and out of a [`Save`].
//! [`native`] is theta's own format for the same content (`.theta`: zstd-compressed chunks
//! with an index); reading tells the two apart by their first bytes, writing goes by the
//! file's extension.

pub mod edit;
pub mod format;
pub mod native;
pub mod settings;
pub mod viewer;

pub use format::{Body, DecisionData, EndData, Save, SavedNode};

use theta_preflop::mc::{buckets_of, Buckets, McSolver, NodeKind, Rng, Sampling, TreeNode};
use serde_json::{json, Value};

impl Save {
    /// Everything `solver` knows. `settings` is the file's `settings.json`;
    /// see [`settings::hand_settings`] for the part HRC needs to load it.
    pub fn of_solver(solver: &McSolver, settings: Value) -> Result<Save, String> {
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
                                .filter_map(|a| Some((a, d.locked(a)?.iter().map(|&f| f as f32).collect())))
                                .collect(),
                            values: d.values().into_iter().map(|v| v as f32).collect(),
                        }),
                    },
                    NodeKind::End(end) => Body::End {
                        data: Some(EndData {
                            rows: end.outcome_count(),
                            values: (0..end.outcome_count()).flat_map(|o| end.equity(o)).map(|&v| v as f32).collect(),
                        }),
                    },
                };
                SavedNode { parent, actions: node.edge.clone(), body }
            })
            .collect();
        let sampled: Vec<Value> = if solver.iterations > 0 {
            solver.ev().into_iter().map(|v| json!(v)).collect()
        } else {
            vec![Value::Null; solver.setup.players()]
        };
        let state = json!({"eqpre": solver.start_equity()?, "eqpost": sampled});
        Ok(Save { settings, state, nodes })
    }

    /// The tree alone, in the form [`McSolver::from_tree`] takes.
    pub fn tree(&self) -> Result<Vec<TreeNode>, String> {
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
                Ok(TreeNode { actions: node.actions.clone(), children })
            })
            .collect()
    }

    /// A solver that continues where the file left off. The hand and the
    /// equity model come from the settings and the tree from the file, and
    /// so do the board and ranges of a postflop calculation; `abstraction`
    /// must be the one the hand was solved with
    /// ([`settings::abstraction_config`] describes it).
    ///
    /// As in HRC, the result is close to the saved solver but not the same:
    /// the file has single-precision numbers, for the equities at the end
    /// of the hand too.
    pub fn solver(&self, abstraction: Box<dyn Buckets>, sampling: Sampling, rng: Rng) -> Result<McSolver, String> {
        let (setup, model) = settings::hand_of(&self.settings)?;
        let subtree = settings::subtree_of(&self.settings, setup.players())?;
        let (mut solver, map) = McSolver::from_tree(setup, model, &self.tree()?, abstraction, sampling, rng)?;
        for (id, saved) in self.nodes.iter().enumerate() {
            if id % 1024 == 0 {
                theta_preflop::interrupt::check()?;
            }
            let Some(index) = map[id] else {
                return Err(format!("node {id} of the file is not part of its tree"));
            };
            let node = &mut solver.nodes[index];
            let path = node.path_string();
            match (&mut node.kind, &saved.body) {
                (NodeKind::Decision(d), Body::Decision { street, player, data, .. }) => {
                    if (d.street, d.actor) != (usize::from(*street), usize::from(*player)) {
                        return Err(format!("after [{path}] the file has player {player} on street {street} to act"));
                    }
                    let Some(data) = data else { continue };
                    let actions = d.children.len();
                    match buckets_of(data.kind, actions, data.values.len()) {
                        Some(buckets) if buckets == d.buckets() => {}
                        Some(buckets) => {
                            return Err(format!(
                                "the node after [{path}] was solved with {buckets} buckets, the abstraction given has {}",
                                d.buckets()
                            ))
                        }
                        None => return Err(format!("the node after [{path}] has data of the unsupported type {}", data.kind)),
                    }
                    let values: Vec<f64> = data.values.iter().map(|&v| f64::from(v)).collect();
                    d.restore(data.kind, &values).map_err(|e| format!("after [{path}]: {e}"))?;
                    for (action, frequencies) in &data.locked {
                        let frequencies: Vec<f64> = frequencies.iter().map(|&f| f64::from(f)).collect();
                        d.lock(*action, &frequencies).map_err(|e| format!("after [{path}]: {e}"))?;
                    }
                }
                (NodeKind::End(end), Body::End { data }) => {
                    let Some(data) = data else { continue };
                    let values: Vec<f64> = data.values.iter().map(|&v| f64::from(v)).collect();
                    end.restore(&values).map_err(|e| format!("after [{path}]: {e}"))?;
                }
                _ => return Err(format!("the node after [{path}] is not what the file says it is")),
            }
        }
        // A postflop calculation goes on dealing from its ranges around its board.
        if let Some(subtree) = subtree {
            solver.set_subtree(subtree)?;
        }
        Ok(solver)
    }

    /// `eqpre` or `eqpost` of the state: each player's equity before the
    /// hand, or as sampled by the last run (not a number before any run).
    pub fn equities(&self, key: &str) -> Vec<f64> {
        let list = self.state.get(key).and_then(Value::as_array);
        list.map_or_else(Vec::new, |l| l.iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect())
    }
}
