//! An edited spot starts from the spot it replaces (moved from `spots.rs` 2026-12-24, unchanged).

use serde_json::{json, Value};

use super::{spots, Spot};

/// An edited spot solved under the handle of the spot it replaces starts from that spot's regrets when the two are
/// near (GTOpen 1.62; theta-postflop `warm::carry` and `warm::edit_refusal`; results/warm_resolve_2026-12-22: 1.5-2x
/// fewer iterations after a stack or bet-size edit). The answer is solved to the same target as a cold solve, so only
/// the time changes. CPU only for now (the GPU starts from the game's regrets too, not measured yet).
/// `THETA_HEAD_START=0` turns it off. The answer's `run.head_start`: what was carried, or why not (null: no spot under
/// the handle).
pub(super) fn head_start(spot: &Spot, handle: Option<&str>) -> Value {
    let Some(handle) = handle else { return Value::Null };
    let Some(found) = spots().get(handle) else { return Value::Null };
    if std::env::var("THETA_HEAD_START").is_ok_and(|v| v == "0") {
        return json!({"from": handle, "refused": "THETA_HEAD_START=0"});
    }
    let Ok(old) = found.try_lock() else { return json!({"from": handle, "refused": "the old spot is in use"}) };
    let why = if !spot.fast || !old.fast {
        Some("not theta's kernel")
    } else if spot.device.gpu || spot.device.both.is_some() {
        Some("the GPU (not measured yet)")
    } else if old.upi_touched || old.spilled.is_some() {
        Some("the old spot was changed through UPI or put aside to disk")
    } else {
        None
    };
    if let Some(why) = why {
        return json!({"from": handle, "refused": why});
    }
    match spot.engine.head_start_from(&old.engine) {
        Ok(Ok(r)) => json!({"from": handle, "clock": r.iteration, "decisions": r.decisions, "carried": r.mapped,
            "actions_same": r.actions_same, "actions_near": r.actions_near, "actions_cold": r.actions_cold}),
        Ok(Err(why)) | Err(why) => json!({"from": handle, "refused": why}),
    }
}
