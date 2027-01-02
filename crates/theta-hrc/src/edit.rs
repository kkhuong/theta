//! Changes HRC makes to a hand in memory, made to a saved hand: "Add
//! Postflop Strategy Data" (`ConvertpostflopHandler`, `eF`) and "Change
//! Postflop Abstraction" (`ChangeabstractionsHandler`, `eB`).
//!
//! A file holds what a loaded hand holds (single-precision numbers), so the
//! result is the file HRC writes after loading the hand, running the command
//! and saving.

use serde_json::{json, Value};
use std::fmt;
use theta_runtime::error::{Case, Error};
use theta_runtime::fault::Fault;
use theta_save::inputs::Inputs;
use theta_save::{Body, DecisionData, Save};

/// `NodeStrategyStore.c()` of the store that keeps strategy sums for the node only.
pub const NODE_SUMS: u32 = 25;
/// ... and of the one that keeps them per bucket too.
pub const NODE_AND_BUCKET_SUMS: u32 = 27;

/// HRC's message when there is nothing to convert.
pub const NOTHING_TO_CONVERT: &str =
    "This hand either doesn't have postflop nodes or it was already converted.";
/// HRC's status line for a node that would gain from the conversion (`RangeView`).
pub const NO_AVERAGES: &str = "This node did not store averaged strategy data and may display poor mixed strategies postflop. \
                               Use 'Hand: Add Postflop Strategy Data' to improve accuracy.";

/// Number of values a store of `kind` has for `actions` actions and
/// `buckets` buckets (`mA`, `mB`, `mE`, `mD`); `None` for other kinds.
pub fn store_len(kind: u32, actions: usize, buckets: usize) -> Option<usize> {
    match kind {
        23 => Some(1 + buckets * (2 * actions + 1)),
        25 => Some(1 + actions + buckets * actions),
        27 => Some(1 + actions + 2 * buckets * actions),
        31 => Some(1 + actions + buckets * (2 * actions + 1)),
        _ => None,
    }
}

/// What the stores of a saved hand say about its postflop nodes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PostflopData {
    /// Decisions after the flop.
    pub decisions: usize,
    /// ... of them with a data record.
    pub with_data: usize,
    /// ... of them without strategy sums per bucket (type 25): what "Add
    /// Postflop Strategy Data" converts, and where HRC's range view warns
    /// once a board is chosen.
    pub without_averages: usize,
    /// Values the conversion adds (one per bucket and action of those nodes).
    pub added_values: usize,
}

/// Counts for [`add_postflop_data`], without changing anything.
pub(crate) fn postflop_data(save: &Save) -> PostflopData {
    let mut out = PostflopData::default();
    for node in &save.nodes {
        let Body::Decision {
            street,
            children,
            data,
            ..
        } = &node.body
        else {
            continue;
        };
        if *street == 0 {
            continue;
        }
        out.decisions += 1;
        let Some(data) = data else { continue };
        out.with_data += 1;
        if data.kind == NODE_SUMS {
            out.without_averages += 1;
            out.added_values += data.buckets * children.len();
        }
    }
    out
}

/// "Add Postflop Strategy Data": every node whose store keeps strategy
/// sums for the node only (type 25) gets one that keeps them per bucket
/// as well (type 27, `mB.a(mA)`): counter, node sums and regrets are
/// taken over, and each bucket's sums start as its current strategy, the
/// positive regrets normalised. A node with locked actions is left as it
/// is, as in HRC (its store is a wrapper there, which the job skips).
/// Returns the number of nodes converted.
pub(crate) fn add_postflop_data(save: &mut Save) -> Result<usize, Error> {
    let mut converted = 0;
    for (id, node) in save.nodes.iter_mut().enumerate() {
        let Body::Decision {
            children,
            data: Some(data),
            ..
        } = &mut node.body
        else {
            continue;
        };
        if data.kind != NODE_SUMS || !data.locked.is_empty() {
            continue;
        }
        let (n, buckets) = (children.len(), data.buckets);
        if n < 2 {
            return Err(EditError::SingleAction(id).into());
        }
        if store_len(NODE_SUMS, n, buckets) != Some(data.values.len()) {
            return Err(EditError::OtherSize { node: id, values: data.values.len(), buckets, actions: n }.into());
        }
        let mut values =
            Vec::with_capacity(store_len(NODE_AND_BUCKET_SUMS, n, buckets).unwrap_or(0));
        // The counter restarts from the rounded value (`mB.b()`), which is what gets written.
        values.push(theta_preflop::jmath::round(f64::from(data.values[0])) as f32);
        values.extend_from_slice(&data.values[1..1 + n]);
        for bucket in 0..buckets {
            let regrets = &data.values[1 + n + bucket * n..1 + n + (bucket + 1) * n];
            values.extend_from_slice(regrets);
            // Regret matching in double precision (`mv`).
            let positive: Vec<f64> = regrets.iter().map(|&r| f64::from(r).max(0.0)).collect();
            let mut sum = 0.0;
            for p in &positive {
                sum += p;
            }
            for p in positive {
                values.push(if sum > 0.0 {
                    (p / sum) as f32
                } else {
                    (1.0 / n as f64) as f32
                });
            }
        }
        data.kind = NODE_AND_BUCKET_SUMS;
        data.values = values;
        converted += 1;
    }
    Ok(converted)
}

/// Why a saved hand is not changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    SingleAction(usize),
    /// A node with another number of values than its buckets and actions need.
    OtherSize { node: usize, values: usize, buckets: usize, actions: usize },
    LaterStreet,
    NoPostflop,
    CannotReset { node: usize, kind: u32 },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use EditError::*;
        match self {
            SingleAction(node) => write!(f, "node {node} has a single action"),
            OtherSize { node, values, buckets, actions } => write!(f, "node {node}: {values} values for {buckets} buckets and {actions} actions"),
            LaterStreet => f.write_str("Changing abstractions is not yet possiblle for postflop calculations, coming soon."),
            NoPostflop => f.write_str("This hand has been calculated with the postflop mode disabled, this operation is not available."),
            CannotReset { node, kind } => write!(f, "node {node} has data of type {kind}, which cannot be reset to another abstraction"),
        }
    }
}

impl std::error::Error for EditError {}

impl Case for EditError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

/// The abstraction entries of the settings for flop, turn and river: `(buckets, id)`.
pub(crate) fn abstractions(save: &Save) -> Option<Vec<(i64, Option<String>)>> {
    if let Ok(Some(list)) = Inputs::among(&save.settings) {
        let registry = theta_preflop::abstraction::Registry::global();
        return list.tables()?.into_iter().map(|id| Some((i64::from(registry.get(&id)?.buckets), Some(id)))).collect();
    }
    let list = save.settings["engine"]["configuration"]["abstractions"].as_array()?;
    (1..=3)
        .map(|street| {
            let entry = list.iter().find(|e| e["street"] == street)?;
            Some((
                entry["buckets"].as_i64()?,
                entry["id"].as_str().map(str::to_string),
            ))
        })
        .collect()
}

/// "Change Postflop Abstraction": `new` names the abstraction of flop,
/// turn and river as `(buckets, id)`. Every decision of a street whose
/// id changes gets an empty store of its kind with the new number of
/// buckets, without locks, and the settings name the new abstractions.
/// Returns the decisions reset per street. HRC offers this for whole
/// hands solved with postflop betting only.
pub(crate) fn change_abstraction(
    save: &mut Save,
    new: &[(usize, String); 3],
) -> Result<[usize; 4], Error> {
    if crate::settings::starts_later(&save.settings)? {
        return Err(EditError::LaterStreet.into());
    }
    let old = abstractions(save)
        .ok_or(EditError::NoPostflop)?;
    let mut reset = [0usize; 4];
    for (id, node) in save.nodes.iter_mut().enumerate() {
        let Body::Decision {
            street,
            children,
            data,
            ..
        } = &mut node.body
        else {
            continue;
        };
        let street = usize::from(*street);
        if street == 0
            || street > 3
            || old[street - 1].1.as_deref() == Some(new[street - 1].1.as_str())
        {
            continue;
        }
        let Some(data) = data else { continue };
        let buckets = new[street - 1].0;
        let len = store_len(data.kind, children.len(), buckets).ok_or(EditError::CannotReset { node: id, kind: data.kind })?;
        *data = DecisionData {
            kind: data.kind,
            buckets,
            locked: Vec::new(),
            values: vec![0.0; len],
        };
        reset[street] += 1;
    }
    // `eB`: the list anew, the preflop entry with its 169 hand classes.
    let mut list = vec![json!({"street": 0, "buckets": 169})];
    list.extend(
        new.iter()
            .enumerate()
            .map(|(i, (buckets, id))| json!({"street": i + 1, "buckets": buckets, "id": id})),
    );
    save.settings["engine"]["configuration"] = json!({"abstractions": Value::Array(list)});
    if let Some(mut list) = Inputs::among(&save.settings)? {
        list.set_tables([&new[0].1, &new[1].1, &new[2].1]);
        theta_save::inputs::put_list(&mut save.settings, &list)?;
        // (Another hand: `files::for_theta` names it.)
        theta_save::inputs::put_built_as(&mut save.settings, None);
        theta_save::inputs::put_stale(&mut save.settings, "the card groups were changed without deals: the EVs are from before; deal on");
    }
    Ok(reset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HrcSave;
    use theta_save::SavedNode;

    fn save() -> Save {
        let decision = |street: u8, kind: u32, buckets: usize, values: Vec<f32>| SavedNode {
            parent: None,
            actions: Vec::new(),
            body: Body::Decision {
                street,
                player: 0,
                children: vec![Some(1), Some(2)],
                data: Some(DecisionData {
                    kind,
                    buckets,
                    locked: Vec::new(),
                    values,
                }),
            },
        };
        Save {
            settings: json!({"engine": {"type": "montecarlo", "configuration": {"abstractions": [
                {"street": 0, "buckets": 169}, {"street": 1, "buckets": 2, "id": "f"}, {"street": 2, "buckets": 2, "id": "t"}, {"street": 3, "buckets": 2, "id": "r"}]}}}),
            state: json!({}),
            nodes: vec![
                decision(0, 23, 1, vec![0.0; 6]),
                decision(1, 25, 2, vec![7.0, 3.0, 4.0, 1.0, 3.0, -2.0, -5.0]),
                decision(2, 25, 2, vec![0.0; 7]),
            ],
            notes: Default::default(),
            game: Value::Null,
            next_hands: None, enumerated: None,
        }
    }

    #[test]
    fn conversion_and_reset() {
        let mut s = save();
        assert_eq!(
            s.postflop_data(),
            PostflopData {
                decisions: 2,
                with_data: 2,
                without_averages: 2,
                added_values: 8
            }
        );
        assert_eq!(s.add_postflop_data().unwrap(), 2);
        let Body::Decision { data: Some(d), .. } = &s.nodes[1].body else {
            panic!()
        };
        assert_eq!(d.kind, 27);
        assert_eq!(
            d.values,
            [7.0, 3.0, 4.0, 1.0, 3.0, 0.25, 0.75, -2.0, -5.0, 0.5, 0.5]
        );
        assert_eq!(s.postflop_data().without_averages, 0);
        assert_eq!(s.add_postflop_data().unwrap(), 0);
        // The turn gets another abstraction: its node is emptied, the flop's is kept.
        let reset = s
            .change_abstraction(&[(2, "f".into()), (3, "t2".into()), (2, "r".into())])
            .unwrap();
        assert_eq!(reset, [0, 0, 1, 0]);
        let Body::Decision { data: Some(d), .. } = &s.nodes[2].body else {
            panic!()
        };
        assert_eq!(
            (d.kind, d.buckets, d.values.len()),
            (27, 3, 1 + 2 + 2 * 3 * 2)
        );
        assert_eq!(
            s.settings["engine"]["configuration"]["abstractions"][2],
            json!({"street": 2, "buckets": 3, "id": "t2"})
        );
    }
}
