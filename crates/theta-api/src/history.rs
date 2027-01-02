//! The `import_hands` operation: hand histories in, parsed hands out, each
//! with the arguments for `nash`.

use crate::Output;
use theta_history::view::{hand_json, summary};
use theta_history::{self as history, Site};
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

pub fn run(a: ImportArgs) -> Result<Output, String> {
    let given = history::view::source(a.text, a.path.as_deref())?;
    let mut import = history::import(&given).map_err(|abort| {
        format!("the import failed (HRC would import nothing from this text): {}", abort.0)
    })?;
    import.merge_tournaments();
    let hands: Vec<Value> = import.hands.iter().map(|h| hand_json(h, a.include_text)).collect();
    let mut rejected = Vec::new();
    for chunk in &import.chunks {
        for reason in chunk.rejected.iter().flatten() {
            rejected.push(json!({"site": chunk.site.map(Site::id), "reason": reason.to_string()}));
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
    let not_solvable: Vec<&history::Hand> = import.hands.iter().filter(|h| h.unsolvable.is_some()).collect();
    if let Some(h) = not_solvable.first() {
        let (id, why) = (h.id.as_deref().unwrap_or("-"), h.unsolvable.as_deref().unwrap_or(""));
        text.push(format!("{} of them cannot be solved: their antes follow no rule the solver has (first: hand {id}, {why})", not_solvable.len()));
    }
    if hands.is_empty() && rejected.is_empty() {
        text.push(format!("supported: {}", history::SUPPORTED_SITES));
    }
    let mut out = json!({"hands": hands, "rejected": rejected, "unrecognized": unrecognized});
    let cash = if unrecognized > 0 { history::cash_hands(&given) } else { 0 };
    if cash > 0 {
        out["cash_hands"] = json!(cash);
    }
    if !not_solvable.is_empty() {
        out["not_solvable"] = json!(not_solvable.len());
    }
    Ok(Output {
        json: out,
        text: text.join("\n"),
    })
}
