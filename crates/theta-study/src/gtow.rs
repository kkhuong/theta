//! `gtow_range`: ranges from GTO Wizard (theta_library::gtow) as 1326 per-combo weights, for
//! postflop_solve's ranges and anything else that takes a range (moved from theta-api in refactor phase 6, with the
//! postflop sessions that use it).

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use theta_preflop::hands::{class_name, NUM_CLASSES, NUM_COMBOS};
use theta_library::gtow;
use theta_runtime::err;
use theta_runtime::error::Error;

/// Where a GTO Wizard range comes from: its range text, a 1326-number combo array (GTO Wizard's
/// order is theta's), or a saved `kk/1` tree with the action line and the player.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Source {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub combos: Option<Vec<f64>>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

pub fn source_schema() -> Value {
    json!({"type": "object", "additionalProperties": false,
        "description": "A GTO Wizard range: text (\"AA,AKs:0.5,AsKd:0.25\"), combos (1326 weights in GTO Wizard's order, which is theta's), or file (a saved kk/1 tree) with line (action codes joined by '-', \"\" the first decision) and actor (the player whose range it is).",
        "properties": {
            "text": {"type": "string"},
            "combos": {"type": "array", "items": {"type": "number"}},
            "file": {"type": "string"},
            "line": {"type": "string", "default": ""},
            "actor": {"type": "string"},
        }})
}

/// The 1326 weights of a source.
pub fn weights(s: &Source) -> Result<Vec<f64>, Error> {
    match (&s.text, &s.combos, &s.file) {
        (Some(t), None, None) => gtow::range_from_text(t),
        (None, Some(c), None) => Ok(gtow::range_from_combos(c)?),
        (None, None, Some(f)) => {
            let actor = s.actor.as_deref().ok_or_else(|| err!("a GTO Wizard tree range needs the actor"))?;
            let tree = gtow::Tree::load(f)?;
            Ok(gtow::combos_of(&tree.range(s.line.as_deref().unwrap_or(""), actor)?))
        }
        _ => Err(err!("a GTO Wizard range takes exactly one of text, combos, file")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    range: Source,
}

pub fn schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["range"], "properties": {"range": source_schema()}})
}

pub fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    let w = weights(&a.range)?;
    let combos: f64 = w.iter().sum();
    // Per class: the mean weight of its combos (what a 13x13 grid shows).
    let mut sum = [0.0f64; NUM_CLASSES];
    let mut count = [0usize; NUM_CLASSES];
    for x in 0..52u8 {
        for y in 0..x {
            let c = theta_preflop::hands::class_of_cards(x, y);
            sum[c] += w[theta_preflop::hands::combo_index(x, y)];
            count[c] += 1;
        }
    }
    let mut classes = Map::new();
    let mut class_range = [0f32; NUM_CLASSES];
    for c in 0..NUM_CLASSES {
        if sum[c] > 0.0 {
            let mean = sum[c] / count[c] as f64;
            classes.insert(class_name(c), json!(mean));
            class_range[c] = mean as f32;
        }
    }
    let notation = theta_preflop::range::format_range(&class_range);
    let combo_text = theta_preflop::range::format_combo_range(&w, 4);
    debug_assert_eq!(w.len(), NUM_COMBOS);
    let mut value = json!({"combos": combos, "weights": w, "notation": notation, "combo_notation": combo_text, "classes": classes});
    // What the text says twice: the last one counts, and is said.
    if let Some(note) = a.range.text.as_deref().and_then(|t| gtow::read_range(t).ok()?.1) {
        value["note"] = json!(note);
    }
    Ok(Output { text: format!("{combos:.1} combos\n{notation}"), json: value })
}
