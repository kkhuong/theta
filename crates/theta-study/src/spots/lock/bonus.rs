//! `postflop_incentives`: a bonus on an action while the spot is solved.

use super::*;

/// The decisions with incentives: `[{path, incentives}]` (theta's kernel only).
pub(in crate::spots) fn incentive_list(spot: &Spot) -> Value {
    json!(spot.nodelocks.incentives.iter().filter_map(|p| spot.engine.incentives_at(p).ok().flatten().map(|v| json!({"path": p, "incentives": v}))).collect::<Vec<_>>())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IncentiveArgs {
    handle: String,
    #[serde(default)]
    line: Option<String>,
    /// One number per action (postflop_node's order), or per action name.
    #[serde(default)]
    incentives: Option<Value>,
    #[serde(default)]
    all_runouts: bool,
    /// Remove this decision's incentives; without a line, every decision's (Pio's clear_incentives).
    #[serde(default)]
    clear: bool,
}

pub fn incentives_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle"], "properties": {
        "handle": {"type": "string"},
        "line": {"type": "string", "description": "The decision, as postflop_node's line. Without one: list (or with clear, remove) every decision's incentives."},
        "incentives": {"description": "A bonus per action in the spot's units (as postflop_node's EVs) per unit of the hand's matchup, added to that action's value while solving only (Pio's set_incentives_node); the EVs reported never include it. An array in postflop_node's action order, or an object by action name ({\"bet 75\": 0.5}; actions not named get 0).",
                       "oneOf": [{"type": "array", "items": {"type": "number"}}, {"type": "object", "additionalProperties": {"type": "number"}}]},
        "all_runouts": {"type": "boolean", "default": false, "description": "The same incentives at this action line on every turn and river card (Pio's set_incentives_line)."},
        "clear": {"type": "boolean", "default": false, "description": "Remove the incentives (of line, or of every decision: Pio's clear_incentives)."}
    }})
}

/// `postflop_incentives`: Pio's set_incentives_node / _line, show_incentives and clear_incentives on a spot of
/// theta's kernel. Sets them without solving (postflop_resolve or a nodelock solves on); undo with postflop_lock undo.
pub fn incentives(args: &Value) -> Result<Output, String> {
    let a: IncentiveArgs = crate::parse(args)?;
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    if !spot.fast {
        return Err("incentives: theta's kernel (algorithm \"theta\") only; use the upi operation's set_incentives_node".into());
    }
    if a.line.is_some() || a.incentives.is_some() || a.clear {
        spot.engine.may_edit_locks()?;
    }
    let mut edit = Edit::new();
    match (&a.line, &a.incentives, a.clear) {
        (None, None, false) => {}
        (None, None, true) => {
            for p in spot.nodelocks.incentives.clone() {
                edit.remember(&spot, &p)?;
                spot.engine.set_incentives(&p, None)?;
            }
            spot.nodelocks.incentives.clear();
        }
        (Some(line), v, clear) => {
            if v.is_some() == clear {
                return Err("give incentives or clear".into());
            }
            let (path, _) = resolve(&mut spot, line)?;
            let actions = spot.actions(&path)?;
            let row: Option<Vec<f32>> = match v {
                None => None,
                Some(Value::Array(xs)) => {
                    if xs.len() != actions.len() {
                        return Err(format!("incentives: {} numbers for {} actions", xs.len(), actions.len()));
                    }
                    Some(xs.iter().map(|x| x.as_f64().filter(|x| x.is_finite()).map(|x| x as f32).ok_or("incentives: finite numbers")).collect::<Result<_, _>>()?)
                }
                Some(Value::Object(m)) => {
                    let mut r = vec![0f32; actions.len()];
                    for (k, x) in m {
                        let x = x.as_f64().filter(|x| x.is_finite()).ok_or(format!("incentives \"{k}\": a finite number"))?;
                        r[action_index(&actions, k)?] = x as f32;
                    }
                    Some(r)
                }
                Some(_) => return Err("incentives: an array or an object".into()),
            };
            let row = row.filter(|r| r.iter().any(|&x| x != 0.0));
            let targets = if a.all_runouts { runouts(&mut spot, &path)? } else { vec![path] };
            for t in &targets {
                edit.remember(&spot, t)?;
                spot.engine.set_incentives(t, row.clone())?;
                set_listed(&mut spot.nodelocks.incentives, t, row.is_some());
            }
        }
        (None, Some(_), _) => return Err("incentives: give the line of the decision".into()),
    }
    if !edit.nodes.is_empty() {
        // Set without a solve: the strategies shown are those before the incentives until the spot is solved on.
        spot.kept.stale = Some("incentives changed without a solve: solve again (postflop_resolve)".into());
    }
    let changed = !edit.nodes.is_empty();
    edit.commit(&mut spot);
    if changed {
        // Measured with them, as a file of this spot is when it is opened.
        spot.results = super::spot_results(&mut spot)?;
        spot.engine.release_pool();
    }
    let list = incentive_list(&spot);
    let n = list.as_array().map_or(0, Vec::len);
    let mut json = json!({"handle": a.handle, "incentives": list});
    if let Some(why) = &spot.kept.stale {
        json["stale"] = json!(why);
    }
    Ok(Output { text: format!("{n} decision(s) with incentives"), json })
}
