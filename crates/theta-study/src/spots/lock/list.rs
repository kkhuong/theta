//! `postflop_locks`: the nodelocks of a spot.

use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocksArgs {
    handle: String,
    /// A decision: also the hands that never fold there.
    #[serde(default)]
    line: Option<String>,
    /// Each nodelock's hands too (Pio's show_locked_combos).
    #[serde(default)]
    combos: bool,
}

pub fn locks_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle"], "properties": {
        "handle": {"type": "string"},
        "combos": {"type": "boolean", "default": false, "description": "Also each nodelock's hands: 1326 numbers in Pio's hand order, 1 = nodelocked (Pio's show_locked_combos)."},
        "line": {"type": "string", "description": "A decision, as postflop_node's line: also unbeaten, the hands of the player who acts there that nothing in the other player's range beats on the river (no fit to a frequency lets them fold)."}
    }})
}

pub fn locks(args: &Value) -> Result<Output, String> {
    let request: LocksArgs = crate::parse(args)?;
    let spot = get(&request.handle)?;
    let mut spot = spot.lock().unwrap();
    let unbeaten = match request.line.as_deref() {
        Some(line) => {
            let (path, _) = resolve(&mut spot, line)?;
            let NodeKind::Decision { player, .. } = spot.node(&path)? else {
                return Err(format!("{path} is not a decision"));
            };
            let never = unbeaten_at(&mut spot, &path, player)?;
            Some((0..NUM_COMBOS).filter(|&combo| never[combo]).map(|combo| spot.hands[combo].clone()).collect::<Vec<_>>())
        }
        None => None,
    };
    let list = spot.kept.nodelocks.locked();
    let held = spot.kept.nodelocks.held();
    // What each nodelock set on purpose is: who, where (the line in words) and the nodelocked mix of the range. The
    // decisions only kept as solved by `earlier` (`held`) are listed apart, without details (there can be hundreds).
    let mut details = Vec::new();
    for path in list.iter().filter(|p| !held.contains(p)) {
        let Ok(NodeKind::Decision { player, board, .. }) = spot.node(path) else { continue };
        let range = spot.range_at(path, player)?;
        let strategy = spot.strategy(path).unwrap_or_default();
        let all: Vec<usize> = (0..NUM_COMBOS).collect();
        let actions = action::taken(spot.actions(path).unwrap_or_default(), &strategy, &range, &all);
        let mut detail = json!({"path": path, "player": if player == 0 { "OOP" } else { "IP" }, "board": board, "actions": actions});
        if spot.fast {
            if let Ok(Some((_, mask))) = spot.engine.lock_at(path) {
                // Hands in the range there that the nodelock holds, and whether that is all of them (Pio: whole node).
                let live: Vec<usize> = (0..NUM_COMBOS).filter(|&combo| range.get(combo).is_some_and(|&weight| weight > 0.0)).collect();
                let held = live.iter().filter(|&&combo| mask[combo]).count();
                detail["kind"] = json!(if held == live.len() { "all" } else { "partial" });
                detail["hands_locked"] = json!(held);
                if held < live.len() {
                    // A partial nodelock: the mix of the hands it holds, and their names when there are a few.
                    let locked: Vec<usize> = live.iter().copied().filter(|&combo| mask[combo]).collect();
                    let mix: Vec<Value> = strategy.iter().map(|r| mean(r, &range, &locked).map(finite).unwrap_or(Value::Null)).collect();
                    detail["locked_mix"] = json!(mix);
                    if locked.len() <= 12 {
                        detail["hands"] = json!(locked.iter().map(|&combo| spot.hands[combo].clone()).collect::<Vec<_>>());
                    }
                }
                if request.combos {
                    detail["combos"] = json!(mask.iter().map(|&m| m as u8).collect::<Vec<_>>());
                }
            }
            if let Ok(Some(v)) = spot.engine.incentives_at(path) {
                detail["incentives"] = json!(v);
            }
        }
        details.push(detail);
    }
    // Every nodelocked decision in the tree, whoever set it (postflop_lock, a player model, UPI commands).
    let in_tree = if spot.fast { spot.engine.locked_paths().ok() } else { None };
    let trust = if spot.fast { spot.engine.trust().ok().flatten().map(|(h, p)| json!({"hero": if h == 0 { "OOP" } else { "IP" }, "trust": p})) } else { None };
    let text = if list.is_empty() { "no nodelocked decisions".into() } else { format!("{}\n({} kept as solved for earlier play)", list.join("\n"), held.len()) };
    let mut json = json!({"handle": request.handle, "locked": list, "held": held, "details": details, "in_tree": in_tree, "edits": spot.nodelocks.edits.len(),
                          "incentives": incentive_list(&spot), "trust": trust, "model": as_model::chip(&request.handle), "target": spot.target_said()});
    if let Some(hands) = unbeaten {
        json["unbeaten"] = json!(hands);
    }
    Ok(Output { text, json })
}
