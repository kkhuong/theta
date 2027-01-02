//! The JSON view of imported hands (the `import_hands` and `tracker_import` operations, My Hands, the
//! review): every field a program reads of a [`Hand`], a one-line summary for people, and the reading of a
//! request's text or file (refactor phase 4: was theta-api's `history.rs`).

use crate::{jdate, jtext, Event, Hand};
use serde_json::{json, Value};
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_preflop::betting::{ActionKind, AnteType};
use theta_preflop::hands::class_name;

fn chips(hundredths: i64) -> f64 {
    hundredths as f64 / 100.0
}

fn date(millis: Option<i64>) -> Value {
    millis.map_or(Value::Null, |m| json!(jdate::format(m)))
}

/// A hand as the operations return it: players, blinds, the hero, the actions by street, the board and
/// the arguments of `nash` for it.
pub fn hand_json(h: &Hand, include_text: bool) -> Value {
    let players: Vec<Value> = h
        .seats
        .iter()
        .zip(h.stacks())
        .map(|(s, stack)| {
            let mut p = json!({"name": s.name, "seat": s.seat, "stack": chips(stack)});
            if s.bounty > 0.0 {
                p["bounty"] = json!(s.bounty);
            }
            if s.cards != 0 {
                p["cards"] = json!(s.card_names().concat());
            }
            p
        })
        .collect();
    // HRC counts streets by the boards dealt before an action.
    let mut street = 0;
    let mut actions = Vec::new();
    let mut board = Vec::new();
    for e in &h.events {
        match e {
            Event::Board { cards, .. } => {
                street += 1;
                board.push(json!(jtext::card_names(*cards).concat()));
            }
            Event::Action(a) => {
                let kind = match a.kind {
                    ActionKind::Fold => "fold",
                    ActionKind::Check => "check",
                    ActionKind::Call => "call",
                    ActionKind::Raise => "raise",
                };
                let mut v = json!({"street": street, "player": a.player, "action": kind});
                if matches!(a.kind, ActionKind::Call | ActionKind::Raise) {
                    v["amount"] = json!(chips(a.amount));
                    v["all_in"] = json!(a.all_in);
                }
                actions.push(v);
            }
        }
    }
    let [big, small, ante] = h.blinds();
    let mut nash = json!({
        "stacks": h.stacks().into_iter().map(chips).collect::<Vec<_>>(),
        "big_blind": chips(big),
        "small_blind": chips(small),
        "ante": chips(ante),
    });
    let ante_type = match h.ante_type {
        _ if ante == 0 => None,
        // (Not said: left out, so that a solve asks for it.)
        None => None,
        Some(AnteType::Regular) => Some("regular"),
        Some(AnteType::BigBlindAnteFirst) => Some("bb_ante_first"),
        Some(AnteType::BigBlindBlindFirst) => Some("bb_blind_first"),
    };
    if let Some(kind) = ante_type {
        nash["ante_type"] = json!(kind);
    }
    if h.skip_sb {
        nash["skip_sb"] = json!(true);
    }
    if h.moving_button {
        nash["moving_button"] = json!(true);
    }
    let mut v = json!({
        "site": h.site.id(),
        "id": h.id,
        "name": h.name(),
        "date": date(h.date),
        "tournament": h.tournament.as_ref().map(|t| json!({
            "id": t.id, "buy_in": t.buy_in, "fee": t.fee, "entrants": t.entrants,
            "first_hand": date(t.first_hand), "last_hand": date(t.last_hand),
        })),
        "big_blind": chips(big),
        "small_blind": chips(small),
        "ante": chips(ante),
        "skip_sb": h.skip_sb,
        "moving_button": h.moving_button,
        "players": players,
        "hero": h.hero,
        "hero_hand": h.hero_seat().and_then(|s| s.hand_class()).map(class_name),
        "bounties": h.bounties(),
        "actions": actions,
        "board": board,
        "effective_stack": (h.effective_stack() >= 0).then(|| chips(h.effective_stack())),
        "push_or_fold": h.is_push_fold(false),
        "nash": nash,
    });
    if let Some(kind) = ante_type {
        v["ante_type"] = json!(kind);
    }
    if let Some(reason) = &h.unsolvable {
        // Shown, not solved: no arguments for a solve that would have another pot.
        v["nash"] = Value::Null;
        v["not_solvable"] = json!(reason);
        v["antes"] = json!(h.antes);
    }
    if include_text {
        v["text"] = json!(h.text);
    }
    v
}

/// One line per hand for people: site, id, date, blinds, stacks (the hero's in brackets), the hero's cards.
pub fn summary(h: &Hand) -> String {
    let [big, small, ante] = h.blinds();
    let stacks: Vec<String> = h
        .stacks()
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if Some(i) == h.hero {
                format!("[{}]", chips(*s))
            } else {
                chips(*s).to_string()
            }
        })
        .collect();
    let hero = match h.hero_seat() {
        Some(s) if s.cards != 0 => format!("  hero {}", s.card_names().concat()),
        _ => String::new(),
    };
    format!(
        "{:<18} {:<16} {}  {}/{}{}  {}{}{}",
        h.site.id(),
        h.id.as_deref().unwrap_or("-"),
        h.date.map_or("-".to_string(), jdate::format),
        chips(small),
        chips(big),
        match (ante > 0, h.ante_type) {
            (false, _) => String::new(),
            (_, None) => format!("/{} ante, who posts it is not said", chips(ante)),
            (_, Some(AnteType::Regular)) => format!("/{}", chips(ante)),
            _ => format!("/{} BB ante", chips(ante)),
        },
        stacks.join(","),
        if h.skip_sb { "  (no SB)" } else { "" },
        hero,
    )
}

/// Why a text has no hand in it, for a feature that needs one.
pub fn nothing_read(text: &str) -> Error {
    theta_runtime::fault::said::no_hands(crate::cash_hands(text) > 0).error("no hand could be read from the text")
}

/// The largest file of hands read at once: reading one takes three times its size in memory.
const LARGEST: u64 = 512 << 20;

/// The hand-history text of a request: `text` itself, or the contents of the file `path`.
pub fn source(text: Option<String>, path: Option<&str>) -> Result<String, Error> {
    match (text, path) {
        (Some(text), None) => Ok(text),
        (None, Some(path)) => {
            let unreadable = |e: std::io::Error| err!("path: cannot read {path}: {e}").caused_by(e);
            let size = std::fs::metadata(path).map_err(unreadable)?.len();
            if size > LARGEST {
                return Err(err!("path: {path} has {} MB; at most {} MB of hands are read at once: split the file", size >> 20, LARGEST >> 20));
            }
            let bytes = std::fs::read(path).map_err(unreadable)?;
            // Hand histories of some sites are Latin-1 (player names); every byte is a character there.
            Ok(String::from_utf8(bytes)
                .unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect()))
        }
        (Some(_), Some(_)) => Err("give text or path, not both".into()),
        (None, None) => Err(
            "missing field `text`: give the hand history as text, or a file of it as path".into(),
        ),
    }
}
