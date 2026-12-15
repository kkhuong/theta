//! `postflop_turn_cards`: a turn decision read by what the turn card did to the flop.
//!
//! Every turn card is put in one or more groups ([`classify`]): an overcard (above every flop
//! card), a card that pairs the top flop card, one that pairs a lower flop card, a flush card (the
//! third or fourth card of a suit on the board), a straight card (it makes a straight possible that
//! was not: a five-rank window, the ace also low, holds three different board ranks with the turn
//! and held fewer before), or a blank (none of these). A card can be in two groups (an overcard
//! that is also a flush card). Then the decision after each turn card is read with
//! `postflop_node`, and each group gets the actor's action frequencies, weighted by the combos the
//! actor holds there, and its EV and equity.
//!
//! The idea (a "Turn cards" view of a turn decision) comes from GTOpen
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0, docs/using_gtopen.md); this is theta's own code.

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};

const RANKS: &str = "23456789TJQKA";
const SUITS: &str = "cdhs";

/// The groups, in display order.
pub(crate) const GROUPS: [(&str, &str); 6] = [
    ("overcard", "Overcard"),
    ("pairs_top", "Pairs the top card"),
    ("pairs_lower", "Pairs a lower card"),
    ("flush", "Flush card (3rd or 4th of a suit)"),
    ("straight", "Straight card (a straight becomes possible)"),
    ("blank", "Blank"),
];

#[cfg(test)]
fn parse_card(t: &str) -> Option<u8> {
    let c: Vec<char> = t.chars().collect();
    if c.len() != 2 {
        return None;
    }
    Some(RANKS.find(c[0].to_ascii_uppercase())? as u8 * 4 + SUITS.find(c[1].to_ascii_lowercase())? as u8)
}

fn card_name(c: u8) -> String {
    format!("{}{}", RANKS.as_bytes()[(c / 4) as usize] as char, SUITS.as_bytes()[(c % 4) as usize] as char)
}

/// Windows (by their low end) that hold at least three different ranks of `ranks`.
fn windows(ranks: &[u8]) -> Vec<u8> {
    let mut mask = 0u16;
    for &r in ranks {
        mask |= 1 << (r + 1);
        if r == 12 {
            mask |= 1;
        }
    }
    (0..10u8).filter(|&lo| (mask & (0x1F << lo)).count_ones() >= 3).collect()
}

/// The groups of a turn card on a flop (cards as 4 * rank + suit). Never empty: a card in no
/// other group is a blank.
pub(crate) fn classify(flop: &[u8], turn: u8) -> Vec<&'static str> {
    let rank = turn / 4;
    let ranks: Vec<u8> = flop.iter().map(|c| c / 4).collect();
    let top = *ranks.iter().max().unwrap();
    let mut out = Vec::new();
    if rank > top {
        out.push("overcard");
    } else if rank == top {
        out.push("pairs_top");
    } else if ranks.contains(&rank) {
        out.push("pairs_lower");
    }
    let same_suit = flop.iter().filter(|c| *c % 4 == turn % 4).count();
    if same_suit >= 2 {
        out.push("flush");
    }
    // A new window with three different ranks that holds the turn's rank.
    if !ranks.contains(&rank) {
        let before = windows(&ranks);
        let mut after_ranks = ranks.clone();
        after_ranks.push(rank);
        let new = windows(&after_ranks).into_iter().any(|lo| !before.contains(&lo));
        if new {
            out.push("straight");
        }
    }
    if out.is_empty() {
        out.push("blank");
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    file: Option<String>,
    /// The flop actions up to the turn card.
    line: String,
    /// Turn actions after the card ("" is the first turn decision).
    #[serde(default)]
    after: String,
}

pub(crate) fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["line"],
        "properties": {
            "handle": {"type": "string", "description": "A flop spot solved by postflop_solve (or loaded)."},
            "file": {"type": "string", "description": "Instead of handle: a saved .cfr file."},
            "line": {"type": "string", "description": "The flop actions up to the turn card, as postflop_node's line (\"check, check\", \"bet 33, call\") or a Pio path (\"r:0:c:c\")."},
            "after": {"type": "string", "default": "", "description": "Turn actions after the card (\"\": the first turn decision; \"bet 75\": the reply to that bet; with a Pio path, Pio tokens: \"b56\", \"b56:c\")."},
        }
    })
}

fn node(a: &Args, line: &str) -> Result<Value, String> {
    let mut q = json!({"line": line});
    if let Some(h) = &a.handle {
        q["handle"] = json!(h);
    }
    if let Some(f) = &a.file {
        q["file"] = json!(f);
    }
    crate::postflop::node(&q).map(|o| o.json)
}

fn join(parts: &[&str]) -> String {
    parts.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

fn r4(x: f64) -> Value {
    if x.is_finite() { json!((x * 1e4).round() / 1e4) } else { Value::Null }
}

pub(crate) fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    if a.handle.is_none() && a.file.is_none() {
        return Err("give handle (a solved spot) or file".into());
    }
    let chance = node(&a, &a.line)?;
    if chance["type"] != "chance" {
        return Err(format!("the line \"{}\" does not end where the turn is dealt (it is a {} node)", a.line, chance["type"].as_str().unwrap_or("?")));
    }
    let board_text = chance["board"].as_str().unwrap_or("").to_string();
    let flop = crate::postflop_study::parse_board(&board_text)?;
    if flop.len() != 3 {
        return Err(format!("the turn-card view reads the turn: the board here is {board_text}"));
    }
    let handle = chance["handle"].as_str().map(str::to_string);
    let a = Args { handle: handle.or(a.handle), ..a };
    // A Pio path ("r:0:c:c") continues with ":" tokens ("b75"), a line with ", " words.
    let pio = a.line.trim().starts_with("r:0");
    // Every turn card the deck still holds. A suit-isomorphic tree reads a card through its twin,
    // so each card is asked for by name.
    let mut cards = Vec::new();
    let mut actor = Value::Null;
    let mut keys: Vec<(String, String)> = Vec::new();
    for c in 0u8..52 {
        if flop.contains(&c) {
            continue;
        }
        let name = card_name(c);
        let at = if pio { [a.line.as_str(), &name, &a.after].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(":") } else { join(&[&a.line, &name, &a.after]) };
        let n = match node(&a, &at) {
            Ok(n) => n,
            Err(e) => {
                cards.push(json!({"card": name, "groups": classify(&flop, c), "error": e}));
                continue;
            }
        };
        if n["type"] != "decision" {
            cards.push(json!({"card": name, "groups": classify(&flop, c), "type": n["type"]}));
            continue;
        }
        if actor.is_null() {
            actor = n["player"].clone();
        }
        let who = if n["player"] == "OOP" { "oop" } else { "ip" };
        let combos: f64 = n["grid"].as_object().map(|g| g.values().map(|c| c["combos"].as_f64().unwrap_or(0.0)).sum()).unwrap_or(0.0);
        let mut acts = Vec::new();
        for x in n["actions"].as_array().into_iter().flatten() {
            let label = x["label"].as_str().unwrap_or("?").to_string();
            let key = action_key(x);
            if !keys.iter().any(|k| k.0 == key) {
                keys.push((key.clone(), label.clone()));
            }
            acts.push(json!({"key": key, "label": label, "frequency": x["frequency"], "ev": x["ev"]}));
        }
        cards.push(json!({
            "card": name, "groups": classify(&flop, c), "combos": r4(combos),
            "ev": n["players"][who]["ev"], "equity": n["players"][who]["equity"], "pot": n["pot"], "actions": acts,
        }));
    }
    // Groups: weighted by the actor's combos after each card.
    let mut groups = Vec::new();
    for (g, label) in GROUPS {
        let members: Vec<&Value> = cards.iter().filter(|c| c["groups"].as_array().is_some_and(|l| l.iter().any(|x| x == g)) && c.get("actions").is_some()).collect();
        let count = cards.iter().filter(|c| c["groups"].as_array().is_some_and(|l| l.iter().any(|x| x == g))).count();
        if count == 0 {
            continue;
        }
        let w: f64 = members.iter().map(|c| c["combos"].as_f64().unwrap_or(0.0)).sum();
        let avg = |f: &dyn Fn(&Value) -> Option<f64>| -> Value {
            if w <= 0.0 {
                return Value::Null;
            }
            r4(members.iter().map(|c| c["combos"].as_f64().unwrap_or(0.0) * f(c).unwrap_or(0.0)).sum::<f64>() / w)
        };
        let actions: Vec<Value> = keys
            .iter()
            .map(|(k, l)| {
                json!({"key": k, "label": l, "frequency": avg(&|c: &Value| c["actions"].as_array().and_then(|a| a.iter().find(|x| x["key"] == *k)).and_then(|x| x["frequency"].as_f64()))})
            })
            .collect();
        groups.push(json!({
            "group": g, "label": label, "cards": count,
            "card_list": cards.iter().filter(|c| c["groups"].as_array().is_some_and(|l| l.iter().any(|x| x == g))).map(|c| c["card"].clone()).collect::<Vec<_>>(),
            "ev": avg(&|c: &Value| c["ev"].as_f64()), "equity": avg(&|c: &Value| c["equity"].as_f64()),
            "actions": actions,
        }));
    }
    let mut text = format!("{} on the turn after {} ({}):\n", actor.as_str().unwrap_or("?"), if a.line.is_empty() { "the flop" } else { &a.line }, board_text);
    for g in &groups {
        let f = g["actions"].as_array().unwrap().iter().map(|x| format!("{} {:.0}%", x["label"].as_str().unwrap_or(""), x["frequency"].as_f64().unwrap_or(0.0) * 100.0)).collect::<Vec<_>>().join(", ");
        text.push_str(&format!("  {:<44} {:>2} cards  {f}\n", g["label"].as_str().unwrap_or(""), g["cards"]));
    }
    Ok(Output {
        json: json!({"handle": a.handle, "board": board_text, "line": a.line, "after": a.after, "player": actor, "groups": groups, "cards": cards}),
        text: text.trim_end().to_string(),
    })
}

/// "check", "bet 75", "raise 100", "allin", "call", "fold": the same action on every turn card.
fn action_key(x: &Value) -> String {
    match (x["action"].as_str(), x["allin"].as_bool()) {
        (_, Some(true)) => "allin".into(),
        (Some("bet"), _) => format!("bet {:.0}", x["pct_pot"].as_f64().unwrap_or(0.0)),
        (Some("raise"), _) => format!("raise {:.0}", x["pct_pot"].as_f64().unwrap_or(0.0)),
        (Some(a), _) => a.to_string(),
        _ => x["label"].as_str().unwrap_or("?").to_string(),
    }
}

/// The groups of every turn card of a flop, by name.
#[cfg(test)]
fn classify_all(flop: &str) -> Result<Vec<(String, Vec<&'static str>)>, String> {
    let f = crate::postflop_study::parse_board(flop)?;
    Ok((0u8..52).filter(|c| !f.contains(c)).map(|c| (card_name(c), classify(&f, c))).collect())
}

#[cfg(test)]
fn card(t: &str) -> u8 {
    parse_card(t).expect("a card")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(flop: &str, turn: &str) -> Vec<&'static str> {
        let f = crate::postflop_study::parse_board(flop).unwrap();
        classify(&f, card(turn))
    }

    #[test]
    fn rainbow_king_high_card_by_card() {
        // Kh7d2c: no flush draw is possible to complete (one card of each suit), so no card is a
        // flush card. Straight windows on the flop: none (K, 7, 2 are never three in five ranks).
        let f = "Kh7d2c";
        for (t, want) in [
            ("Ah", vec!["overcard"]),            // A: window TJQKA has only K and A: no straight.
            ("Kd", vec!["pairs_top"]),
            ("7c", vec!["pairs_lower"]),
            ("2h", vec!["pairs_lower"]),
            ("Qs", vec!["blank"]),               // K Q: two ranks in a window.
            ("6s", vec!["blank"]),               // 7 6 (and 2): 2..6 holds 2, 6 only; 3..7 holds 6, 7.
            ("5s", vec!["blank"]),               // 3..7 holds 5, 7; 2..6 holds 2, 5: two each.
            ("4s", vec!["blank"]),               // 3..7 holds 4, 7; A..5 / 2..6 hold 2, 4.
            ("3s", vec!["blank"]),               // 3..7: 3, 7; 2..6: 2, 3; A..5: 2, 3.
            ("8s", vec!["blank"]),               // 4..8: 7, 8 only.
            ("9s", vec!["blank"]),
            ("Ts", vec!["blank"]),
            ("Js", vec!["blank"]),               // 9..K: J, K only.
        ] {
            assert_eq!(groups(f, t), want, "{f} {t}");
        }
        // Every card: 3 overcards (A), 3 pair the K, 6 pair a lower card, none flush or straight.
        let all = classify_all(f).unwrap();
        assert_eq!(all.len(), 49);
        let n = |g: &str| all.iter().filter(|(_, l)| l.contains(&g)).count();
        assert_eq!((n("overcard"), n("pairs_top"), n("pairs_lower"), n("flush"), n("straight"), n("blank")), (4, 3, 6, 0, 0, 36));
    }

    #[test]
    fn two_tone_connected_card_by_card() {
        // 9h8h4c: two hearts (a third heart is a flush card). No window holds three flop ranks
        // (4..8 holds 4 8, 5..9 holds 8 9), so a card that brings a third rank into one is a
        // straight card.
        let f = "9h8h4c";
        for (t, want) in [
            ("Th", vec!["overcard", "flush", "straight"]), // T98: window 6..T / 7..J / 8..Q.
            ("Tc", vec!["overcard", "straight"]),
            ("Jd", vec!["overcard", "straight"]),          // J98 in 7..J.
            ("Qd", vec!["overcard", "straight"]),          // Q98 in 8..Q.
            ("Kd", vec!["overcard"]),                      // 9..K holds 9, K only.
            ("Ad", vec!["overcard"]),
            ("9d", vec!["pairs_top"]),
            ("8s", vec!["pairs_lower"]),
            ("4h", vec!["pairs_lower", "flush"]),
            ("7d", vec!["straight"]),                      // 7 8 9 (and 4..8: 4 7 8).
            ("6d", vec!["straight"]),                      // 6 8 9 in 5..9; 4 6 8 in 4..8.
            ("5d", vec!["straight"]),                      // 5 8 9 in 5..9; 4 5 8 in 4..8.
            ("3d", vec!["blank"]),                         // 3..7: 3, 4; A..5: 3, 4: two each.
            ("2h", vec!["flush"]),                         // A..5 / 2..6: 2, 4: no straight.
            ("2d", vec!["blank"]),
        ] {
            assert_eq!(groups(f, t), want, "{f} {t}");
        }
        let all = classify_all(f).unwrap();
        let n = |g: &str| all.iter().filter(|(_, l)| l.contains(&g)).count();
        // 11 hearts are left; overcards T J Q K A x4 = 20.
        assert_eq!(n("flush"), 11);
        assert_eq!(n("overcard"), 20);
        // Straight ranks T J Q 7 6 5: 6 ranks x 4 suits.
        assert_eq!(n("straight"), 24);
    }

    #[test]
    fn monotone_and_wheel_and_paired() {
        // Ac5c4c: three clubs: a fourth club is a flush card. A..5 already holds A 4 5; a 3 makes
        // 2..6 hold 3 4 5: new.
        let f = "Ac5c4c";
        assert_eq!(groups(f, "Kc"), vec!["flush"], "below the ace: no overcard");
        assert_eq!(groups(f, "Ad"), vec!["pairs_top"]);
        assert_eq!(groups(f, "3d"), vec!["straight"]);
        assert_eq!(groups(f, "2d"), vec!["straight"], "2..6 holds 2 4 5");
        assert_eq!(groups(f, "6d"), vec!["straight"], "2..6 / 3..7 / 4..8 hold 4 5 6");
        assert_eq!(groups(f, "7d"), vec!["straight"], "3..7 holds 4 5 7");
        assert_eq!(groups(f, "8d"), vec!["straight"], "4..8 holds 4 5 8");
        assert_eq!(groups(f, "9d"), vec!["blank"], "5..9 holds 5 9");
        assert_eq!(groups(f, "Kd"), vec!["blank"], "TJQKA holds A K");
        assert_eq!(groups(f, "5d"), vec!["pairs_lower"]);
        let all = classify_all(f).unwrap();
        assert_eq!(all.iter().filter(|(_, l)| l.contains(&"flush")).count(), 10);
        // A paired flop: 7c7d2h. A third 7 pairs the top card.
        assert_eq!(groups("7c7d2h", "7h"), vec!["pairs_top"]);
        assert_eq!(groups("7c7d2h", "2c"), vec!["pairs_lower"]);
        assert_eq!(groups("7c7d2h", "6h"), vec!["blank"], "two hearts with the 6: not yet three");
        assert_eq!(groups("7c7h2h", "6h"), vec!["flush"]);
        assert_eq!(groups("7c7d2h", "5s"), vec!["blank"], "3..7 holds 5 7; 2..6 holds 2 5");
        assert_eq!(groups("7c7d2h", "8s"), vec!["overcard"]);
        // KsQdJc: 9..K and T..A already hold three ranks (J Q K). A T fills 8..Q (T J Q): new.
        assert_eq!(groups("KsQdJc", "Th"), vec!["straight"]);
        assert_eq!(groups("KsQdJc", "Ah"), vec!["overcard"], "no new window: TJQKA held three already");
        assert_eq!(groups("KsQdJc", "9h"), vec!["straight"], "8..Q holds 9 J Q: new");
    }

    #[test]
    fn operation_groups_a_solved_flop() {
        let r = crate::call(
            "postflop_solve",
            &json!({"board": "9h8h4c", "pot": 10, "stack": 20, "oop_range": "AA,KK,99,88,44,AhKh,QhJh,T7s,65s", "ip_range": "AA,QQ,TT,AK,JTs,76s",
                    "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}},
                    "accuracy": 5, "max_iterations": 30}),
        )
        .unwrap();
        let h = r.json["handle"].as_str().unwrap().to_string();
        let v = crate::call("postflop_turn_cards", &json!({"handle": h, "line": "check, check"})).unwrap().json;
        assert_eq!(v["player"], "OOP");
        let cards = v["cards"].as_array().unwrap();
        assert_eq!(cards.len(), 49);
        assert!(cards.iter().all(|c| c.get("actions").is_some()), "every turn card is read (isomorphic twins too)");
        let g = |name: &str| v["groups"].as_array().unwrap().iter().find(|x| x["group"] == name).cloned().unwrap();
        assert_eq!(g("flush")["cards"], 11);
        assert_eq!(g("overcard")["cards"], 20);
        assert_eq!(g("straight")["cards"], 24);
        for grp in v["groups"].as_array().unwrap() {
            let t: f64 = grp["actions"].as_array().unwrap().iter().map(|a| a["frequency"].as_f64().unwrap()).sum();
            assert!((t - 1.0).abs() < 1e-3, "{grp}");
        }
        // The reply to a turn bet: IP acts.
        let v2 = crate::call("postflop_turn_cards", &json!({"handle": h, "line": "check, check", "after": "bet 75"})).unwrap().json;
        assert_eq!(v2["player"], "IP");
        assert!(crate::call("postflop_turn_cards", &json!({"handle": h, "line": "check"})).is_err(), "not where the turn is dealt");
        crate::call("postflop_close", &json!({"handle": h})).unwrap();
    }
}
