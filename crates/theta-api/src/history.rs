//! The `import_hands` operation: hand histories in, parsed hands out, each
//! with the arguments for `nash`.

use crate::Output;
use theta_preflop::betting::ActionKind;
use theta_preflop::hands::class_name;
use theta_preflop::history::{self, jdate, jtext, Event, Hand, Site};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportArgs {
    #[serde(default)]
    text: Option<String>,
    /// A hand-history file to read instead of `text`.
    #[serde(default)]
    path: Option<String>,
    /// Include the text of every hand in the result.
    #[serde(default)]
    include_text: bool,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "text": {
                "type": "string",
                "description": "Contents of a hand-history file, or one or more hands pasted together. \
                                Hands are separated by blank lines; the site is detected. Give this or path."
            },
            "path": {
                "type": "string",
                "description": "A hand-history file (.txt, .xml) to read instead of text; for files larger than a \
                                request may be. Bytes that are not UTF-8 are read as Latin-1."
            },
            "include_text": {
                "type": "boolean", "default": false,
                "description": "Also return the text each hand was read from."
            }
        }
    })
}

fn chips(hundredths: i64) -> f64 {
    hundredths as f64 / 100.0
}

fn date(millis: Option<i64>) -> Value {
    millis.map_or(Value::Null, |m| json!(jdate::format(m)))
}

pub(crate) fn hand_json(h: &Hand, include_text: bool) -> Value {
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
    if include_text {
        v["text"] = json!(h.text);
    }
    v
}

fn summary(h: &Hand) -> String {
    let [big, small, ante] = h.blinds();
    let stacks: Vec<String> = h
        .stacks()
        .iter()
        .enumerate()
        .map(|(i, s)| if Some(i) == h.hero { format!("[{}]", chips(*s)) } else { chips(*s).to_string() })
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
        if ante > 0 { format!("/{}", chips(ante)) } else { String::new() },
        stacks.join(","),
        if h.skip_sb { "  (no SB)" } else { "" },
        hero,
    )
}

/// The hand-history text of a request: `text` itself, or the contents of the file `path`.
pub(crate) fn source(text: Option<String>, path: Option<&str>) -> Result<String, String> {
    match (text, path) {
        (Some(text), None) => Ok(text),
        (None, Some(path)) => {
            let bytes = std::fs::read(path).map_err(|e| format!("path: cannot read {path}: {e}"))?;
            // Hand histories of some sites are Latin-1 (player names); every byte is a character there.
            Ok(String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect()))
        }
        (Some(_), Some(_)) => Err("give text or path, not both".to_string()),
        (None, None) => Err("missing field `text`: give the hand history as text, or a file of it as path".to_string()),
    }
}

pub fn run(a: ImportArgs) -> Result<Output, String> {
    let text = source(a.text, a.path.as_deref())?;
    let mut import = history::import(&text).map_err(|abort| {
        format!("the import failed (HRC would import nothing from this text): {}", abort.0)
    })?;
    import.merge_tournaments();
    let hands: Vec<Value> = import.hands.iter().map(|h| hand_json(h, a.include_text)).collect();
    let mut rejected = Vec::new();
    for chunk in &import.chunks {
        for reason in chunk.rejected.iter().flatten() {
            rejected.push(json!({"site": chunk.site.map(Site::id), "reason": reason}));
        }
    }
    let unrecognized = import.chunks.iter().filter(|c| c.rejected.is_empty() && c.length >= 20).count();
    let mut text: Vec<String> = import.hands.iter().map(summary).collect();
    text.push(format!(
        "{} hands imported, {} rejected{}",
        hands.len(),
        rejected.len(),
        if unrecognized > 0 { format!(", {unrecognized} pieces of text not recognized") } else { String::new() }
    ));
    if hands.is_empty() && rejected.is_empty() {
        text.push(format!("supported: {}", history::SUPPORTED_SITES));
    }
    Ok(Output {
        json: json!({"hands": hands, "rejected": rejected, "unrecognized": unrecognized}),
        text: text.join("\n"),
    })
}
