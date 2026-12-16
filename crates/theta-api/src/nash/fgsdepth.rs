//! HRC's automatic FGS depth: the "Auto Depth" of the hand setup wizard
//! (`hR`, `jz`) and the depth rules of the preference page "Future Game Sim."
//! (`FutureGameSimPrefPage`, `gc`, `gd`).
//!
//! A rule is `min players, max players, depth`; the first rule whose range
//! holds the number of players gives the depth, and 1 if none does. HRC
//! keeps the list as one text, `"2,4,3;5,7,2;2,10,1"`, and shows a rule as
//! `"Players: 2 - 4 => Depth: 3"` or, when it covers 2 to 10 players,
//! `"Else => Depth: 1"`.

use super::EquityArgs;
use crate::Output;
use theta_preflop::nash::EquityModel;
use serde::Deserialize;
use serde_json::{json, Value};

/// `plugin_customization.ini`: `fgs.depthrules.rules`, with `fgs.depthrules.enablerules=true`,
/// `fgs.depth=1` and `fgs.ignore3watdepth=1`.
pub const DEFAULT_RULES: &str = "2,4,3;5,7,2;2,10,1";

/// `FutureGameSimPrefPage.a(String)`: one rule, in either spelling.
pub fn parse_rule(text: &str) -> Result<[i32; 3], String> {
    let bad = || format!("\"{text}\" is not a depth rule (\"min players,max players,depth\")");
    if text.is_empty() {
        return Err("an empty depth rule".into());
    }
    let last_word = |part: &str| -> Result<i32, String> {
        let from = part.rfind(' ').map_or(0, |i| i + 1);
        part[from..].trim().parse::<i32>().map_err(|_| bad())
    };
    let mut rule = [2, 10, 1];
    if text.starts_with("Else") {
        rule[2] = last_word(text)?;
        return Ok(rule);
    }
    let plain = text.replace(" => ", ", ").replace(" - ", ", ");
    // Java's split drops trailing empty parts.
    let mut parts: Vec<&str> = plain.split(',').collect();
    while parts.last().is_some_and(|p| p.is_empty()) {
        parts.pop();
    }
    if parts.len() > 3 {
        return Err(bad());
    }
    for (i, part) in parts.iter().enumerate() {
        rule[i] = last_word(part)?;
    }
    Ok(rule)
}

/// `FutureGameSimPrefPage.a(int[])`: a rule as the preference page lists it.
pub fn rule_text(rule: [i32; 3]) -> String {
    if rule[0] <= 2 && rule[1] >= 10 {
        format!("Else => Depth: {}", rule[2])
    } else {
        format!("Players: {} - {} => Depth: {}", rule[0], rule[1], rule[2])
    }
}

/// The rules of a list as HRC stores it (`;` between rules).
pub fn parse_rules(text: &str) -> Result<Vec<[i32; 3]>, String> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut parts: Vec<&str> = text.split(';').collect();
    while parts.last().is_some_and(|p| p.is_empty()) {
        parts.pop();
    }
    parts.into_iter().map(parse_rule).collect()
}

/// `FutureGameSimPrefPage.a(int)` with the rules enabled: the depth of the
/// first rule that holds `players`, else 1. The second value is the rule's index.
pub fn depth_for(rules: &[[i32; 3]], players: usize) -> (i32, Option<usize>) {
    let players = players as i32;
    match rules.iter().position(|r| r[0] <= players && r[1] >= players) {
        Some(index) => (rules[index][2], Some(index)),
        None => (1, None),
    }
}

/// The rules an FGS model asks for with `depth_rules` (`"auto"` or `"default"`: HRC's own).
fn rules_of(text: &str) -> Result<Vec<[i32; 3]>, String> {
    parse_rules(if text == "auto" || text == "default" { DEFAULT_RULES } else { text })
}

/// The depth HRC's "Auto Depth" gives these arguments, if they ask for it.
pub(crate) fn of_arguments(equity: &EquityArgs, players: usize) -> Result<Option<usize>, String> {
    let EquityArgs::Fgs { depth_rules: Some(rules), .. } = equity else {
        return Ok(None);
    };
    let (depth, _) = depth_for(&rules_of(rules)?, players);
    usize::try_from(depth).map(Some).map_err(|_| format!("the depth rules give a depth of {depth}"))
}

/// Puts the automatic depth into an FGS model.
pub(crate) fn apply(model: &mut EquityModel, auto: Option<usize>) {
    if let (Some(auto), EquityModel::Fgs { depth, .. }) = (auto, model) {
        *depth = auto;
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        let rules = parse_rules(DEFAULT_RULES).unwrap();
        assert_eq!(rules, [[2, 4, 3], [5, 7, 2], [2, 10, 1]]);
        assert_eq!((2..=10).map(|n| depth_for(&rules, n).0).collect::<Vec<_>>(), [3, 3, 3, 2, 2, 2, 1, 1, 1]);
        assert_eq!(rule_text([2, 4, 3]), "Players: 2 - 4 => Depth: 3");
        assert_eq!(rule_text([2, 10, 1]), "Else => Depth: 1");
        assert_eq!(parse_rule("Players: 3 - 6 => Depth: 4").unwrap(), [3, 6, 4]);
        assert_eq!(parse_rule("Else => Depth: 7").unwrap(), [2, 10, 7]);
        assert_eq!(parse_rule("5").unwrap(), [5, 10, 1]);
        assert!(parse_rule("a,b,c").is_err() && parse_rule("1,2,3,4").is_err());
        assert_eq!(depth_for(&[[3, 4, 5]], 2), (1, None));
    }
}
