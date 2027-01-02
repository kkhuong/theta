//! The quiz's verdict as an operation (`quiz_grade`): a choice at any decision, before or after the flop, judged by the numbers a solve gives there.
//! The rule is `theta_grade::verdict`; `postflop_quiz` deals a hand of an open spot and judges by the same.

use crate::{parse, Output};
use serde::Deserialize;
use serde_json::{json, Value};
use theta_grade::verdict::{judge, Choice};
use theta_runtime::err;
use theta_runtime::error::Error;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GradeArgs {
    strategy: Vec<Option<f64>>,
    evs: Vec<Option<f64>>,
    action: usize,
    #[serde(default)]
    pot_swing: Option<f64>,
    #[serde(default)]
    fixed: bool,
}

pub fn grade_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["strategy", "evs", "action"],
        "properties": {
            "strategy": {"type": "array", "items": {"type": ["number", "null"], "minimum": 0, "maximum": 1}, "description": "How often the solve takes each action with the hand."},
            "evs": {"type": "array", "items": {"type": ["number", "null"]}, "description": "What each action is worth to the hand, in any one unit; null: not known, and then the action is not judged. After the flop: a hand's worth in postflop_exploit."},
            "action": {"type": "integer", "minimum": 0, "description": "The action chosen: its index."},
            "pot_swing": {"type": ["number", "null"], "minimum": 0, "description": "What the pot is worth to the player to act, in the unit of evs: table.pot_swing of a decision of nash or load (detail table); pot_swing of postflop_node, or its pot_value where there is none (chip EV). Null: nothing (the seat is safe), or not known; then nothing is close."},
            "fixed": {"type": "boolean", "default": false, "description": "The decision is nodelocked, or its player plays as a model: its mix is what was typed in, and the EV alone judges."},
        }
    })
}

pub fn grade(args: &Value) -> Result<Output, Error> {
    let asked: GradeArgs = parse(args)?;
    let actions = asked.evs.len();
    if asked.strategy.len() != actions || asked.action >= actions {
        return Err(err!(
            "{} frequencies and {actions} EVs for action {}: one of each per action",
            asked.strategy.len(),
            asked.action
        ));
    }
    let strategy: Vec<f64> = asked
        .strategy
        .iter()
        .map(|share| share.unwrap_or(0.0))
        .collect();
    let graded = judge(&Choice {
        strategy: &strategy,
        evs: &asked.evs,
        chosen: asked.action,
        pot: asked.pot_swing,
        standard_error: 0.0,
        fixed: asked.fixed,
    });
    let cost = match (graded.ev_loss, graded.ev_loss_pct_pot, graded.without_ev) {
        (Some(loss), Some(pct), _) => format!("EV loss {loss:.4} ({pct:.2}% of the pot)"),
        (Some(loss), None, _) => format!("EV loss {loss:.4}"),
        (None, _, Some(action)) if action != asked.action => {
            format!("action {action}, which it plays too, has no EV")
        }
        (None, ..) => "its EV is not known".into(),
    };
    let text = format!(
        "{}: the solve plays it {:.0}% of the time, {cost}",
        graded.verdict.name(),
        graded.frequency * 100.0
    );
    let mut answer = json!(graded);
    answer["words"] = json!(graded.verdict.words());
    Ok(Output { json: answer, text })
}
