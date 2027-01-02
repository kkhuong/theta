//! `postflop_turn_cards` and `postflop_river_cards`: a decision on the turn or the river read by what that street's card did to the board.
//!
//! Every card is put in one or more groups ([`classify`]): an overcard (above every card of the
//! board), a card that pairs the top card, one that pairs a lower card, a flush card (the
//! third, fourth or fifth card of a suit on the board), a straight card (it makes a straight possible that
//! was not: a five-rank window, the ace also low, holds three different board ranks with the card
//! and held fewer before), or a blank (none of these). A card can be in two groups (an overcard
//! that is also a flush card). Then the decision after each card is read with
//! `postflop_node`, and each group gets the actor's action frequencies, weighted by the combos the
//! actor holds there, and its EV and equity. How often a card comes with these two ranges is each card's `ev_weight`.
//!
//! The idea (a "Turn cards" view of a turn decision) comes from GTOpen
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0, docs/using_gtopen.md); this is theta's own code.

use crate::Output;
use crate::spots::{while_held, Held, NodeKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_postflop::cards::card_str;
use theta_runtime::err;
use theta_runtime::error::Error;

/// The street whose card is looked at.
#[derive(Clone, Copy, PartialEq)]
pub enum Street {
    Turn,
    River,
}

impl Street {
    fn name(self) -> &'static str {
        match self {
            Street::Turn => "turn",
            Street::River => "river",
        }
    }

    /// The cards on the board before its own.
    fn cards_before(self) -> usize {
        match self {
            Street::Turn => 3,
            Street::River => 4,
        }
    }
}

/// The groups, in display order.
pub const GROUPS: [(&str, &str); 6] = [
    ("overcard", "Overcard"),
    ("pairs_top", "Pairs the top card"),
    ("pairs_lower", "Pairs a lower card"),
    ("flush", "Flush card (3rd or later of a suit)"),
    ("straight", "Straight card (a straight becomes possible)"),
    ("blank", "Blank"),
];

#[cfg(test)]
fn card_of(t: &str) -> Option<u8> {
    let c: Vec<char> = t.chars().collect();
    if c.len() != 2 {
        return None;
    }
    crate::postflop::card_index(c[0], c[1])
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

/// The groups of a card dealt on a board of three or four (cards as 4 * rank + suit). Never empty: a card in no
/// other group is a blank.
pub fn classify(board: &[u8], card: u8) -> Vec<&'static str> {
    let rank = card / 4;
    let ranks: Vec<u8> = board.iter().map(|c| c / 4).collect();
    let top = *ranks.iter().max().unwrap();
    let mut out = Vec::new();
    if rank > top {
        out.push("overcard");
    } else if rank == top {
        out.push("pairs_top");
    } else if ranks.contains(&rank) {
        out.push("pairs_lower");
    }
    let same_suit = board.iter().filter(|c| *c % 4 == card % 4).count();
    if same_suit >= 2 {
        out.push("flush");
    }
    // A new window with three different ranks that holds the card's rank.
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
    /// The actions up to the street's card.
    line: String,
    /// Actions after the card ("" is the street's first decision).
    #[serde(default)]
    after: String,
}

pub fn schema(street: Street) -> Value {
    let name = street.name();
    let spot = match street {
        Street::Turn => "A flop spot solved by postflop_solve (or loaded).",
        Street::River => "A flop or turn spot solved by postflop_solve (or loaded).",
    };
    let line = match street {
        Street::Turn => "The flop actions up to the turn card, as postflop_node's line (\"check, check\", \"bet 33, call\") or a Pio path (\"r:0:c:c\").",
        Street::River => "The actions, and the turn card, up to the river card, as postflop_node's line (\"check, check, 4h, bet 75, call\") or a Pio path (\"r:0:c:c:4h:b75:c\").",
    };
    json!({
        "type": "object", "additionalProperties": false, "required": ["line"],
        "properties": {
            "handle": {"type": "string", "description": spot},
            "file": {"type": "string", "description": "Instead of handle: a saved .theta file."},
            "line": {"type": "string", "description": line},
            "after": {"type": "string", "default": "", "description": format!("The {name}'s actions after the card (\"\": its first decision; \"bet 75\": the reply to that bet; with a Pio path, Pio tokens: \"b56\").")},
        }
    })
}

fn join(parts: &[&str]) -> String {
    parts.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The decision after one card, or why there is none.
#[derive(Serialize)]
struct OnCard {
    card: String,
    groups: Vec<&'static str>,
    #[serde(flatten)]
    read: Read,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Read {
    Decision(Decision),
    /// No decision follows the line there.
    Other { r#type: &'static str },
    Failed { error: String },
}

#[derive(Serialize)]
struct Decision {
    combos: Option<f64>,
    /// How often the actor's hands are dealt against the other's on this card: what an average of EVs over the cards goes by.
    ev_weight: Option<f64>,
    ev: Option<f64>,
    /// The other player's own EV: with rake or under ICM it is not the pot less the actor's.
    other_ev: Option<f64>,
    equity: Option<f64>,
    pot: f64,
    behind: Chips,
    invested: Chips,
    actions: Vec<TakenOnCards>,
}

#[derive(Serialize)]
struct Chips {
    oop: f64,
    ip: f64,
}

impl From<[f64; 2]> for Chips {
    fn from([oop, ip]: [f64; 2]) -> Chips {
        Chips { oop, ip }
    }
}

/// Of one card its EV too.
#[derive(Serialize)]
struct TakenOnCards {
    key: String,
    label: String,
    frequency: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ev: Option<Option<f64>>,
}

/// A group: the frequencies by the actor's combos after each card, EV and equity by the deals.
#[derive(Serialize)]
struct Group {
    group: &'static str,
    label: &'static str,
    cards: usize,
    card_list: Vec<String>,
    ev: Option<f64>,
    equity: Option<f64>,
    actions: Vec<TakenOnCards>,
}

pub fn run(street: Street, args: &Value) -> Result<Output, Error> {
    let a: Args = crate::parse(args)?;
    if a.handle.is_none() && a.file.is_none() {
        return Err(err!("give handle (a solved spot) or file"));
    }
    // (Some of the cards are no answer: told to stop, it ends before the next one.)
    let _watch = theta_runtime::control::results();
    while_held(&a.handle, &a.file, |spot| report(street, &a, spot))?
}

fn report(street: Street, a: &Args, mut spot: Held) -> Result<Output, Error> {
    let chance = spot.node(&a.line, false)?;
    let NodeKind::Chance { board: board_text } = chance.kind else {
        return Err(err!("the line \"{}\" does not end where the {} is dealt (it is a {} node)", a.line, street.name(), chance.kind.name()));
    };
    let board = crate::postflop::board_arg(&board_text)?;
    if board.len() != street.cards_before() {
        return Err(err!("the {} is not the next card here: the board is {board_text}", street.name()));
    }
    // A Pio path ("r:0:c:c") continues with ":" tokens ("b75"), a line with ", " words.
    let pio = a.line.trim().starts_with("r:0");
    // Every card the deck still holds. A suit-isomorphic tree reads a card through its twin,
    // so each card is asked for by name.
    let mut cards = Vec::new();
    let mut actor = None;
    let mut keys: Vec<(String, String)> = Vec::new();
    for c in (0u8..52).filter(|c| !board.contains(c)) {
        theta_runtime::interrupt::check()?;
        let card = card_str(c);
        let at = if pio { [a.line.as_str(), &card, &a.after].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(":") } else { join(&[&a.line, &card, &a.after]) };
        let read = match spot.node(&at, true) {
            Err(error) => Read::Failed { error },
            Ok(n) => match n.kind {
                NodeKind::Decision { player: p, pot, invested, .. } => {
                    actor.get_or_insert(p);
                    for x in &n.actions {
                        if !keys.iter().any(|k| k.0 == x.action.key()) {
                            keys.push((x.action.key(), x.action.label.clone()));
                        }
                    }
                    Read::Decision(Decision {
                        combos: crate::flop_report::round(n.combos[p], 4), ev_weight: crate::flop_report::round(n.dealt[p], 4), ev: n.values[p].ev, other_ev: n.values[1 - p].ev, equity: n.values[p].eq,
                        pot: pot + invested[0] + invested[1], behind: n.behind.into(), invested: invested.into(),
                        actions: n.actions.into_iter().map(|x| TakenOnCards { key: x.action.key(), label: x.action.label, frequency: x.frequency, ev: Some(x.ev.flatten()) }).collect(),
                    })
                }
                other => Read::Other { r#type: other.name() },
            },
        };
        cards.push(OnCard { card, groups: classify(&board, c), read });
    }
    let mut groups = Vec::new();
    for (group, label) in GROUPS {
        let of: Vec<&OnCard> = cards.iter().filter(|c| c.groups.contains(&group)).collect();
        if of.is_empty() {
            continue;
        }
        let members: Vec<&Decision> = of.iter().filter_map(|c| match &c.read {
            Read::Decision(d) => Some(d),
            _ => None,
        }).collect();
        let mean = |by: &dyn Fn(&Decision) -> Option<f64>, f: &dyn Fn(&Decision) -> Option<f64>| {
            let w: f64 = members.iter().map(|d| by(d).unwrap_or(0.0)).sum();
            (w > 0.0).then(|| members.iter().map(|d| by(d).unwrap_or(0.0) * f(d).unwrap_or(0.0)).sum::<f64>() / w).and_then(|x| crate::flop_report::round(x, 4))
        };
        let taken = |k: &str| mean(&|d| d.combos, &|d| d.actions.iter().find(|x| x.key == k)?.frequency);
        groups.push(Group {
            group, label, cards: of.len(), card_list: of.iter().map(|c| c.card.clone()).collect(), ev: mean(&|d| d.ev_weight, &|d| d.ev), equity: mean(&|d| d.ev_weight, &|d| d.equity),
            actions: keys.iter().map(|(k, l)| TakenOnCards { key: k.clone(), label: l.clone(), frequency: taken(k), ev: None }).collect(),
        });
    }
    let seat = actor.and_then(|p| Some(spot.seats()?[p].clone()));
    let actor = actor.map(|p| ["OOP", "IP"][p]);
    let mut text = format!("{} on the {} after {} ({}):\n", seat.as_deref().or(actor).unwrap_or("?"), street.name(), if a.line.is_empty() { "the start" } else { &a.line }, board_text);
    for g in &groups {
        let f = g.actions.iter().map(|x| format!("{} {:.0}%", x.label, x.frequency.unwrap_or(0.0) * 100.0)).collect::<Vec<_>>().join(", ");
        text.push_str(&format!("  {:<44} {} cards  {f}\n", g.label, g.cards));
    }
    let mut json = json!({"handle": spot.handle, "board": board_text, "line": a.line, "after": a.after, "player": actor, "groups": groups, "cards": cards});
    if let Some(seat) = seat {
        json["seat"] = json!(seat);
    }
    Ok(Output {
        json,
        text: text.trim_end().to_string(),
    })
}

/// The groups of every turn card of a flop, by name.
#[cfg(test)]
fn classify_all(flop: &str) -> Result<Vec<(String, Vec<&'static str>)>, String> {
    let f = crate::postflop::board_arg(flop)?;
    Ok((0u8..52).filter(|c| !f.contains(c)).map(|c| (card_str(c), classify(&f, c))).collect())
}

#[cfg(test)]
fn card(t: &str) -> u8 {
    card_of(t).expect("a card")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How often each action is taken after a card comes from the solve itself, by the names the app reads.
    #[test]
    fn a_card_says_its_decision_or_why_there_is_none() {
        let of = |read: Read| json!(OnCard { card: "2c".into(), groups: vec!["blank"], read });
        assert_eq!(of(Read::Failed { error: "x".into() }), json!({"card": "2c", "groups": ["blank"], "error": "x"}));
        assert_eq!(of(Read::Other { r#type: "end" }), json!({"card": "2c", "groups": ["blank"], "type": "end"}));
    }

    /// Ks7d2c4h. An ace: above the king, and A 2 4 stand in A..5. A 5: 2 4 5 in 2..6. A queen: Q K alone.
    #[test]
    fn a_river_card_goes_by_all_four_cards() {
        let board = crate::postflop::board_arg("Ks7d2c4h").unwrap();
        for (river, want) in [("As", vec!["overcard", "straight"]), ("5c", vec!["straight"]), ("Qc", vec!["blank"]), ("4c", vec!["pairs_lower"]), ("Kd", vec!["pairs_top"])] {
            assert_eq!(classify(&board, card(river)), want, "{river}");
        }
        // The third, and the fourth, heart on the river.
        for board in ["Ks7h2c4h", "Kh7h2c4h"] {
            assert!(classify(&crate::postflop::board_arg(board).unwrap(), card("9h")).contains(&"flush"), "{board}");
        }
    }

    fn groups(flop: &str, turn: &str) -> Vec<&'static str> {
        let f = crate::postflop::board_arg(flop).unwrap();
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
}
