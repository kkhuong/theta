//! `runout_bets`: bet menus that vary by runout and line (GTO Wizard's library picks one size per player per
//! runout), into the engine's `RunoutSizes` (`theta_postflop::tree::RunoutSizes`).
//!
//! A solve's `runout_bets` is a list of rules, or `{"file": path}` naming a JSON file with that list (or
//! `{"rules": [...]}`, as `scripts/gtow_runout_spot.sn` writes). A rule:
//!
//! - `street`: "turn" or "river";
//! - `cards` (optional): the cards dealt after the spot's board up to that street, turn first ("4h 9s", "* 9s" for
//!   any turn and the 9s river; a turn root's river rule: "9s"); absent = any runout;
//! - `line` (optional): the node path's action tokens since the root, chance cards left out ("c:c" = check,
//!   check; "b170:c" = a bet to 170 chips since the root, called; "" = the street's first decision at the root);
//!   absent = any line;
//! - `spr` (optional): `[low, high]`, the stack-to-pot ratio when the street begins (chips behind / pot), low
//!   included, high left out (`null` or absent: no upper bound); such a rule names no `cards`. GTO Wizard's library
//!   picks its river sizes by it (`tree_preset: "gtow_library"`, `spots::preset`);
//! - `oop` / `ip` (optional): that player's menu on the street, as `bets`' street objects (`bet`, `raise` with
//!   levels, `donk`); kinds left out keep the spot's `bets`, a player left out keeps them all. "a" in any list
//!   offers the all-in.
//!
//! The first rule that matches a decision wins.

use super::engine::Engine;
use super::{raise_levels, size_tokens, SolveArgs, STREETS};
use serde_json::Value;
use theta_postflop::cards::parse_card;
use theta_postflop::tree::{fmt_chips, RunoutRule, RunoutSizes, StreetSizes};

/// The rules of a solve's `runout_bets` as JSON (the file read when it names one).
pub(crate) fn rules_json(v: &Value) -> Result<Vec<Value>, String> {
    match v {
        Value::Array(a) => Ok(a.clone()),
        Value::Object(m) if m.contains_key("rules") => rules_json(&m["rules"]),
        Value::Object(m) if m.contains_key("file") => {
            let path = m["file"].as_str().ok_or("runout_bets.file: a path")?;
            let text = std::fs::read_to_string(path).map_err(|e| format!("runout_bets.file {path}: {e}"))?;
            let inner: Value = serde_json::from_str(&text).map_err(|e| format!("runout_bets.file {path}: {e}"))?;
            if inner.get("file").is_some() {
                return Err(format!("runout_bets.file {path}: a rules file cannot name another file"));
            }
            rules_json(&inner)
        }
        _ => Err("runout_bets: a list of rules, {\"rules\": [...]} or {\"file\": path}".into()),
    }
}

/// `runout_bets` as a spot keeps it (its settings, saved in .theta / .cfr files): the rules themselves, the file read
/// when it names one, so a save loads back after the rules file moved or changed. Nothing when it cannot be read (the solve that built the
/// tree read it, so that happens only if it changed in between): never its path, which would go into a file others open.
pub(super) fn as_saved(v: &Option<Value>) -> Option<Value> {
    match v.as_ref()? {
        x @ Value::Object(m) if m.contains_key("file") => rules_json(x).map(Value::Array).ok(),
        x => Some(x.clone()),
    }
}

/// The sizes (% of the pot) of a list as it is typed ("33,75,a", 75 or [33, "a"]), and whether it offers the all-in: of every bet menu, for any number of
/// players.
pub fn sizes_of(v: &Value, what: &str) -> Result<(Vec<f64>, bool), String> {
    let toks = size_tokens(v, what)?;
    let allin = toks.iter().any(|t| t == "a");
    let sizes = toks.iter().filter(|t| *t != "a").map(|t| t.parse::<f64>().map_err(|e| format!("{what}: {e}"))).collect::<Result<_, _>>()?;
    Ok((sizes, allin))
}

/// One player's menu: `base` (the spot's `bets` for the street) with the kinds the rule gives replaced.
fn street_sizes(v: &Value, base: &StreetSizes, what: &str) -> Result<StreetSizes, String> {
    let m = v.as_object().ok_or_else(|| format!("{what}: an object with bet, raise, donk"))?;
    for k in m.keys() {
        if !matches!(k.as_str(), "bet" | "raise" | "donk") {
            return Err(format!("{what}: unknown kind \"{k}\" (bet, raise, donk)"));
        }
    }
    let mut out = base.clone();
    let mut allin = None::<bool>;
    let mut note = |a: bool| allin = Some(allin.unwrap_or(false) | a);
    if let Some(b) = m.get("bet") {
        let (s, a) = sizes_of(b, &format!("{what}.bet"))?;
        out.bet = s;
        note(a);
    }
    if let Some(d) = m.get("donk") {
        let (s, a) = sizes_of(d, &format!("{what}.donk"))?;
        out.donk = Some(s);
        note(a);
    }
    if let Some(r) = m.get("raise") {
        out.reraise.clear();
        match raise_levels(r) {
            Some(levels) => {
                if levels.len() > 16 {
                    return Err(format!("{what}.raise: at most 16 raise levels"));
                }
                for (i, l) in levels.iter().enumerate() {
                    let (s, a) = sizes_of(l, &format!("{what}.raise level {}", i + 1))?;
                    out.set_raise_level(i as u32 + 1, s);
                    note(a);
                }
            }
            None => {
                let (s, a) = sizes_of(r, &format!("{what}.raise"))?;
                out.raise = s;
                note(a);
            }
        }
    }
    if let Some(a) = allin {
        out.allin = a;
    }
    Ok(out)
}

/// The rules of `runout_bets` for a spot on a board of `board_cards` cards, the spot's own menus `base`
/// ([player][street]).
pub(super) fn parse(v: &Value, board_cards: usize, base: &[[StreetSizes; 3]; 2]) -> Result<RunoutSizes, String> {
    let mut rules = vec![];
    for (i, r) in rules_json(v)?.iter().enumerate() {
        let what = format!("runout_bets[{i}]");
        let m = r.as_object().ok_or_else(|| format!("{what}: an object"))?;
        for k in m.keys() {
            if !matches!(k.as_str(), "street" | "cards" | "line" | "spr" | "oop" | "ip" | "note") {
                return Err(format!("{what}: unknown key \"{k}\" (street, cards, line, spr, oop, ip, note)"));
            }
        }
        let street = match m.get("street").and_then(Value::as_str) {
            Some("turn") => 1,
            Some("river") => 2,
            _ => return Err(format!("{what}.street: \"turn\" or \"river\"")),
        };
        if street + 3 <= board_cards {
            return Err(format!("{what}: the {} is already on a {board_cards}-card board", STREETS[street]));
        }
        let cards = match m.get("cards") {
            None | Some(Value::Null) => vec![],
            Some(c) => {
                let toks: Vec<String> = match c {
                    Value::String(s) => s.split([' ', ',']).filter(|t| !t.is_empty()).map(String::from).collect(),
                    Value::Array(a) => a.iter().map(|x| x.as_str().map(String::from).ok_or_else(|| format!("{what}.cards: card names"))).collect::<Result<_, _>>()?,
                    _ => return Err(format!("{what}.cards: \"4h 9s\" or [\"4h\", \"9s\"] (\"*\" for any card)")),
                };
                toks.iter()
                    .map(|t| if t == "*" { Ok(None) } else { parse_card(t).map(Some).ok_or_else(|| format!("{what}.cards: \"{t}\" is not a card")) })
                    .collect::<Result<Vec<_>, _>>()?
            }
        };
        if cards.len() > street + 3 - board_cards {
            return Err(format!("{what}.cards: {} cards, but the {} comes {} after the board", cards.len(), STREETS[street], street + 3 - board_cards));
        }
        let line = match m.get("line") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.split([':', ' ']).filter(|t| !t.is_empty()).map(String::from).collect()),
            Some(Value::Array(a)) => Some(a.iter().map(|x| x.as_str().map(String::from).ok_or_else(|| format!("{what}.line: tokens"))).collect::<Result<_, _>>()?),
            Some(_) => return Err(format!("{what}.line: tokens like \"c:b170:c\"")),
        };
        if let Some(l) = &line {
            let l: &Vec<String> = l;
            if let Some(t) = l.iter().find(|t| !(t.as_str() == "c" || t.strip_prefix('b').is_some_and(|n| n.parse::<f64>().is_ok_and(f64::is_finite)))) {
                return Err(format!("{what}.line: \"{t}\" is not an action token (c, b<chips>)"));
            }
        }
        // Bet tokens as the tree writes them (theta_postflop::tree::fmt_chips: "b170", "b170.50"): a rule written
        // "b170.0" or "b170.5" matched no node before (review 2026-12-20).
        let line: Option<Vec<String>> = line.map(|l: Vec<String>| {
            l.into_iter().map(|t| match t.strip_prefix('b').and_then(|n| n.parse::<f64>().ok()) {
                Some(x) => format!("b{}", fmt_chips(x)),
                None => t,
            }).collect()
        });
        let spr = match m.get("spr") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) if (1..=2).contains(&a.len()) => {
                let lo = a[0].as_f64().ok_or_else(|| format!("{what}.spr: [low, high] numbers (high null: no bound)"))?;
                let hi = match a.get(1) {
                    None | Some(Value::Null) => f64::INFINITY,
                    Some(x) => x.as_f64().ok_or_else(|| format!("{what}.spr: [low, high] numbers (high null: no bound)"))?,
                };
                if !(lo >= 0.0 && lo < hi) {
                    return Err(format!("{what}.spr: [{lo}, {hi}] is empty or negative"));
                }
                if cards.iter().any(Option::is_some) {
                    return Err(format!("{what}: a rule with spr names no cards"));
                }
                Some((lo, hi))
            }
            Some(_) => return Err(format!("{what}.spr: [low, high] (the street's starting stack-to-pot ratio)")),
        };
        let mut sizes = [None, None];
        for (p, key) in ["oop", "ip"].iter().enumerate() {
            if let Some(x) = m.get(*key) {
                sizes[p] = Some(street_sizes(x, &base[p][street], &format!("{what}.{key}"))?);
            }
        }
        rules.push(RunoutRule { street, cards, line, spr, sizes });
    }
    let out = RunoutSizes { rules };
    out.check(board_cards)?;
    Ok(out)
}

/// A solve's `runout_bets` into the engine (after its `bets`): checked; nothing to do without it.
pub(super) fn apply(e: &mut Engine, a: &SolveArgs) -> Result<(), String> {
    let Some(v) = a.runout_bets.as_ref().filter(|v| !v.is_null()) else {
        return Ok(());
    };
    let cards = crate::mode::board_cards(&a.board);
    let base = e.sizes();
    let r = parse(v, cards, &base)?;
    e.set_runout(r);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> [[StreetSizes; 3]; 2] {
        let s = StreetSizes { bet: vec![33.0], raise: vec![60.0], reraise: vec![], donk: None, allin: true };
        [[s.clone(), s.clone(), s.clone()], [s.clone(), s.clone(), s]]
    }

    #[test]
    fn spr_ranges_parse_and_bad_ones_are_refused() {
        let r = parse(&json!([{"street": "river", "spr": [2, null], "oop": {"bet": "20,a"}}, {"street": "river", "spr": [0, 2]}]), 3, &base()).unwrap();
        assert_eq!(r.rules[0].spr, Some((2.0, f64::INFINITY)));
        assert_eq!(r.rules[1].spr, Some((0.0, 2.0)));
        for bad in [json!([{"street": "river", "spr": [2, 2]}]), json!([{"street": "river", "spr": "2"}]), json!([{"street": "river", "cards": "* 9s", "spr": [0, 1]}])] {
            assert!(parse(&bad, 3, &base()).is_err(), "{bad}");
        }
    }

    #[test]
    fn rules_parse_cards_lines_and_levels() {
        let v = json!([
            {"street": "river", "cards": "4h 9s", "line": "c:b170:c", "oop": {"bet": "20,a", "raise": "33,a | 75,a | a"}},
            {"street": "river", "cards": "* 9s", "ip": {"bet": "100"}},
            {"street": "turn", "line": ""},
        ]);
        let r = parse(&v, 3, &base()).unwrap();
        assert_eq!(r.rules.len(), 3);
        let a = &r.rules[0];
        assert_eq!((a.street, a.cards.len(), a.line.clone()), (2, 2, Some(vec!["c".to_string(), "b170".into(), "c".into()])));
        let oop = a.sizes[0].as_ref().unwrap();
        assert_eq!((oop.bet.clone(), oop.raise.clone(), oop.reraise.clone(), oop.allin), (vec![20.0], vec![33.0], vec![vec![75.0], vec![]], true));
        assert!(a.sizes[1].is_none(), "a player left out keeps bets");
        // Kinds left out keep bets; a list without "a" turns the all-in off.
        let ip = r.rules[1].sizes[1].as_ref().unwrap();
        assert_eq!((ip.bet.clone(), ip.raise.clone(), ip.allin), (vec![100.0], vec![60.0], false));
        assert_eq!(r.rules[1].cards, vec![None, parse_card("9s")]);
        assert_eq!(r.rules[2].line, Some(vec![]));
    }

    #[test]
    fn bet_tokens_are_written_as_the_tree_writes_them() {
        let v = json!([
            {"street": "river", "line": "b170.0:c"},
            {"street": "river", "line": ["c", "b170.5", "b0340"]},
        ]);
        let r = parse(&v, 4, &base()).unwrap();
        assert_eq!(r.rules[0].line, Some(vec!["b170".to_string(), "c".into()]));
        assert_eq!(r.rules[1].line, Some(vec!["c".to_string(), "b170.50".into(), "b340".into()]));
        assert!(parse(&json!([{"street": "river", "line": "binf"}]), 4, &base()).is_err());
    }

    #[test]
    fn bad_rules_say_why() {
        let b = base();
        for (v, cards, want) in [
            (json!([{"street": "turn"}]), 4, "already"),
            (json!([{"street": "river", "cards": "4h 9s"}]), 4, "cards"),
            (json!([{"street": "river", "cards": "9x"}]), 4, "not a card"),
            (json!([{"street": "river", "line": "x:c"}]), 4, "action token"),
            (json!([{"street": "flop"}]), 3, "street"),
            (json!([{"street": "river", "oop": {"bet": "big"}}]), 4, "not a size"),
            (json!([{"street": "river", "size": 3}]), 4, "unknown key"),
        ] {
            let e = parse(&v, cards, &b).unwrap_err();
            assert!(e.contains(want), "{v}: {e}");
        }
    }

    #[test]
    fn a_spot_keeps_the_rules_not_the_file() {
        let d = theta_runtime::tempdir::TempDir::new("runout-saved");
        let path = d.join("rules.json");
        let rules = json!([{"street": "turn", "cards": "4h", "oop": {"bet": "75"}}]);
        std::fs::write(&path, json!({"rules": rules}).to_string()).unwrap();
        let saved = as_saved(&Some(json!({"file": path.to_str().unwrap()})));
        assert_eq!(saved, Some(rules.clone()));
        // A list or {"rules": [...]} stays as given; none is null, and so is a file that cannot be read: no path is kept.
        assert_eq!(as_saved(&Some(rules.clone())), Some(rules));
        assert_eq!(as_saved(&None), None);
        let gone = json!({"file": d.join("missing.json").to_str().unwrap()});
        assert_eq!(as_saved(&Some(gone)), None);
    }

    #[test]
    fn rules_come_from_a_file() {
        let dir = theta_runtime::tempdir::TempDir::new("runout-bets");
        let path = dir.path().join("rules.json");
        std::fs::write(&path, json!({"rules": [{"street": "river", "cards": "9s", "oop": {"bet": "20,a"}}]}).to_string()).unwrap();
        let r = parse(&json!({"file": path.to_str().unwrap()}), 4, &base()).unwrap();
        assert_eq!(r.rules.len(), 1);
    }
}
