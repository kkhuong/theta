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
//! HRC's rule format and rule choice, moved here from theta-api in refactor phase 6; theta-api's `fgs_depth`
//! operation and `nash`'s `depth_rules` use them.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

/// `plugin_customization.ini`: `fgs.depthrules.rules`, with `fgs.depthrules.enablerules=true`,
/// `fgs.depth=1` and `fgs.ignore3watdepth=1`.
pub const DEFAULT_RULES: &str = "2,4,3;5,7,2;2,10,1";

/// Why a text is no depth rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DepthRuleError {
    Empty,
    Unread(String),
}

impl fmt::Display for DepthRuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DepthRuleError::Empty => f.write_str("an empty depth rule"),
            DepthRuleError::Unread(text) => write!(f, "\"{text}\" is not a depth rule (\"min players,max players,depth\")"),
        }
    }
}

impl std::error::Error for DepthRuleError {}

impl Case for DepthRuleError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

/// `FutureGameSimPrefPage.a(String)`: one rule, in either spelling.
pub fn parse_rule(text: &str) -> Result<[i32; 3], DepthRuleError> {
    let bad = || DepthRuleError::Unread(text.into());
    if text.is_empty() {
        return Err(DepthRuleError::Empty);
    }
    let last_word = |part: &str| -> Result<i32, DepthRuleError> {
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
pub fn parse_rules(text: &str) -> Result<Vec<[i32; 3]>, DepthRuleError> {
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
    match rules
        .iter()
        .position(|r| r[0] <= players && r[1] >= players)
    {
        Some(index) => (rules[index][2], Some(index)),
        None => (1, None),
    }
}

/// The rules an FGS model asks for with `depth_rules` (`"auto"` or `"default"`: HRC's own).
pub fn rules_of(text: &str) -> Result<Vec<[i32; 3]>, DepthRuleError> {
    parse_rules(if text == "auto" || text == "default" {
        DEFAULT_RULES
    } else {
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        let rules = parse_rules(DEFAULT_RULES).unwrap();
        assert_eq!(rules, [[2, 4, 3], [5, 7, 2], [2, 10, 1]]);
        assert_eq!(
            (2..=10).map(|n| depth_for(&rules, n).0).collect::<Vec<_>>(),
            [3, 3, 3, 2, 2, 2, 1, 1, 1]
        );
        assert_eq!(rule_text([2, 4, 3]), "Players: 2 - 4 => Depth: 3");
        assert_eq!(rule_text([2, 10, 1]), "Else => Depth: 1");
        assert_eq!(parse_rule("Players: 3 - 6 => Depth: 4").unwrap(), [3, 6, 4]);
        assert_eq!(parse_rule("Else => Depth: 7").unwrap(), [2, 10, 7]);
        assert_eq!(parse_rule("5").unwrap(), [5, 10, 1]);
        assert!(parse_rule("a,b,c").is_err() && parse_rule("1,2,3,4").is_err());
        assert_eq!(depth_for(&[[3, 4, 5]], 2), (1, None));
    }
}
