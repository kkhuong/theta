//! `allin_commit` (GTO Wizard's all-in threshold) and the cash-game caps of a solve's arguments, into the engine
//! (moved out of `spots.rs` unchanged).

use super::engine::{self, Engine};
use super::bets::STREETS;
use super::{CapsArgs, SolveArgs};
use serde_json::{json, Value};

/// `allin_commit`, for a schema.
pub fn allin_commit_schema() -> Value {
    let share = json!({"type": "number", "description": "A share of the player's chips behind, 0 to 1: 0.65 is 65 %."});
    json!({"type": ["number", "object"], "additionalProperties": false,
           "properties": {"flop": share, "turn": share, "river": share},
           "description": "GTO Wizard's all-in threshold: a bet or raise that puts in at least this share of the player's chips behind becomes all-in (GTO Wizard's library: 0.65 on the flop and turn). A number for every street, or per street {\"flop\": 0.65, \"turn\": 0.65}; default off."})
}

/// `allin_commit` as the engine's per-street shares: a number for every street, or an object with `flop`,
/// `turn`, `river` (a street left out: off).
pub fn allin_commit(v: Option<&Value>) -> Result<Option<[f64; 3]>, String> {
    let share = |x: &Value, what: &str| -> Result<f64, String> {
        match x.as_f64() {
            Some(f) if (0.0..=1.0).contains(&f) => Ok(f),
            _ => Err(format!("allin_commit{what}: a share of the stack behind from 0 to 1 (GTO Wizard's 65% is 0.65)")),
        }
    };
    Ok(match v {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) => {
            let mut out = [0.0; 3];
            for (k, x) in m {
                let i = STREETS.iter().position(|s| s == k).ok_or_else(|| format!("allin_commit: unknown street \"{k}\" (flop, turn, river)"))?;
                out[i] = share(x, &format!(".{k}"))?;
            }
            Some(out)
        }
        Some(x) => Some([share(x, "")?; 3]),
    })
}

/// The bets and raises a street may have by the call: `cap`, else the opening bet and the raises the limits of a live game allow after it.
pub(super) fn wagers_given(cap: Option<u32>, caps: Option<&CapsArgs>) -> Option<u32> {
    cap.or_else(|| caps?.max_raises_per_street.map(|raises| raises.saturating_add(1)))
}

/// [`wagers_given`], else the default.
pub fn wagers_a_street(cap: Option<u32>, caps: Option<&CapsArgs>) -> u32 {
    wagers_given(cap, caps).unwrap_or(crate::defaults::now().cap)
}

/// The settings of the call's caps (`caps`) into the engine.
pub(super) fn apply_caps(e: &mut Engine, a: &SolveArgs) {
    if let Ok(Some(share)) = allin_commit(a.allin_commit.as_ref()) {
        e.set_allin_commit(share);
    }
    if let Some(c) = &a.caps {
        e.set_caps(engine::StreetCaps {
            max_bet: c.max_bet,
            max_bet_total: c.max_bet_total,
            max_raises: c.max_raises_per_street,
            bet_increment: c.bet_increment,
            min_bet: c.smallest_bet(),
        });
    }
}
