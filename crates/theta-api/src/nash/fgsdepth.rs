//! HRC's automatic FGS depth: the "Auto Depth" of the hand setup wizard
//! (`hR`, `jz`) and the depth rules of the preference page "Future Game Sim."
//! (`FutureGameSimPrefPage`, `gc`, `gd`).
//!
//! A rule is `min players, max players, depth`; the first rule whose range
//! holds the number of players gives the depth, and 1 if none does. HRC
//! keeps the list as one text, `"2,4,3;5,7,2;2,10,1"`, and shows a rule as
//! `"Players: 2 - 4 => Depth: 3"` or, when it covers 2 to 10 players,
//! `"Else => Depth: 1"`.
//!
//! The rules themselves (format, parsing, the choice of a depth) are theta-hrc's `fgsdepth` (refactor phase 6);
//! `theta_study::equity::fgs_depth` applies them to an `equity` argument.

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};
use theta_hrc::fgsdepth::{depth_for, parse_rules, rule_text, DEFAULT_RULES};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FgsDepthArgs {
    players: usize,
    #[serde(default)]
    rules: Option<String>,
    #[serde(default = "enabled")]
    enabled: bool,
    #[serde(default = "one")]
    depth: i32,
}

fn enabled() -> bool {
    true
}

fn one() -> i32 {
    1
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["players"],
        "properties": {
            "players": {"type": "integer", "minimum": 2, "maximum": 10, "description": "Players in the hand."},
            "rules": {
                "type": "string", "default": DEFAULT_RULES,
                "description": "HRC's depth rules, the preference \"Depth selection rules\": \"min players,max players,depth\" \
                                separated by \";\" (HRC's list texts \"Players: 2 - 4 => Depth: 3\" and \"Else => Depth: 1\" are \
                                read too). The first rule that holds the number of players gives the depth; 1 if none does. \
                                In HRC's rule dialog players are 2 to 10 and the depth 0 to 20."
            },
            "enabled": {"type": "boolean", "default": true, "description": "HRC's \"Enable depth rules\". Off: the depth is `depth`, at least 1."},
            "depth": {"type": "integer", "default": 1, "description": "The fixed depth used when the rules are off (HRC's \"Depth\" field)."}
        }
    })
}

pub fn run(a: FgsDepthArgs) -> Result<Output, String> {
    let rules = parse_rules(a.rules.as_deref().unwrap_or(DEFAULT_RULES))?;
    let listed: Vec<Value> =
        rules.iter().map(|r| json!({"min_players": r[0], "max_players": r[1], "depth": r[2], "text": rule_text(*r)})).collect();
    // `jz.a(Gson)`: the rules' depth, or the fixed one but at least 1.
    let (depth, rule) = if a.enabled { depth_for(&rules, a.players) } else { (a.depth.max(1), None) };
    let stored: Vec<String> = rules.iter().map(|r| format!("{},{},{}", r[0], r[1], r[2])).collect();
    let value = json!({
        "depth": depth,
        "auto": a.enabled,
        "rule": rule,
        "label": if a.enabled { format!("{depth} (Auto)") } else { depth.to_string() },
        "rules": listed,
        "rules_text": stored.join(";"),
        "defaults": {"rules": DEFAULT_RULES, "enabled": true, "depth": 1, "depth_3way": 1},
    });
    let text = format!("depth {depth}{}", if a.enabled { " (Auto)" } else { "" });
    Ok(Output { json: value, text })
}
