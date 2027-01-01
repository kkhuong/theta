//! The `review_hands` operation: HRC's "Quick Analyze" of imported hands.
//! Hand histories and a prize structure in; per hand the hero's decision,
//! the push/fold Nash range for it and what his play gained or lost.

use theta_runtime::quality::Quality;
use crate::Output;
use theta_preflop::fgs::review::{Outcome, Settings, Verdict};
use theta_study::review;
use theta_preflop::hands::class_name;
use theta_history as history;
use theta_preflop::range::format_range;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewArgs {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    path: Option<String>,
    payouts: Vec<f64>,
    #[serde(default)]
    bounty: f64,
    #[serde(default = "ten")]
    max_effective_bb: f64,
    #[serde(default = "yes")]
    strict: bool,
    #[serde(default = "yes")]
    normalize: bool,
    #[serde(default = "default_warning")]
    warning_percent: f64,
    #[serde(default = "default_mistake")]
    mistake_percent: f64,
    #[serde(default)]
    full: bool,
}

fn ten() -> f64 {
    10.0
}
fn yes() -> bool {
    true
}
fn default_warning() -> f64 {
    0.1
}
fn default_mistake() -> f64 {
    -0.2
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["payouts"],
        "properties": {
            "text": {
                "type": "string",
                "description": "Contents of a hand-history file, or hands pasted together (as for import_hands). Give this or path."
            },
            "path": {
                "type": "string",
                "description": "A hand-history file to read instead of text (as for import_hands)."
            },
            "payouts": {
                "type": "array", "items": {"type": "number"},
                "description": "ICM prizes from first place down."
            },
            "bounty": {
                "type": "number", "default": 0,
                "description": "Knockout bounty on every player, in the unit of the prizes; 0 for none. \
                                Progressive bounties are not supported (nor are they in HRC's review)."
            },
            "max_effective_bb": {
                "type": "number", "default": 10,
                "description": "Skip hands in which the hero's effective stack is deeper than this many big blinds."
            },
            "strict": {
                "type": "boolean", "default": true,
                "description": "HRC's \"Strict all-in filter\": skip hands in which a player acted twice before \
                                the flop or there was action after it."
            },
            "normalize": {
                "type": "boolean", "default": true,
                "description": "Give eq_diff as a fraction of the prizes in play (HRC's \"Table Equity\" display); \
                                false gives it in the unit of the prizes."
            },
            "warning_percent": {
                "type": "number", "default": 0.1,
                "description": "A play with eq_diff below this many percent is marked \"warning\"."
            },
            "mistake_percent": {
                "type": "number", "default": -0.2,
                "description": "A play with eq_diff below this many percent is marked \"mistake\"."
            },
            "full": {
                "type": "boolean", "default": false,
                "description": "Also return, per hand class (169, in the order of the range operation), the range \
                                and the equity difference of playing over folding."
            }
        }
    })
}

/// HRC's `+0.00;-0.00`.
fn signed(x: f64) -> String {
    if x.is_infinite() {
        return if x > 0.0 { "+inf".to_string() } else { "-inf".to_string() };
    }
    let s = format!("{:.2}", x.abs());
    format!("{}{s}", if x.is_sign_negative() { '-' } else { '+' })
}

pub fn run(a: ReviewArgs) -> Result<Output, String> {
    if a.payouts.is_empty() {
        return Err("payouts: at least one prize is needed".to_string());
    }
    let settings = Settings {
        payouts: a.payouts,
        bounty: a.bounty,
        max_effective_bb: a.max_effective_bb,
        strict: a.strict,
        normalize: a.normalize,
        mistake: a.mistake_percent / 100.0,
        warning: a.warning_percent / 100.0,
    };
    let text = theta_history::view::source(a.text, a.path.as_deref())?;
    let mut import = history::import(&text)
        .map_err(|abort| format!("the import failed (HRC would import nothing from this text): {}", abort.0))?;
    import.merge_tournaments();

    let mut hands = Vec::new();
    let mut text = Vec::new();
    let (mut reviewed, mut skipped, mut failed) = (0, 0, 0);
    let (mut warnings, mut mistakes) = (0, 0);
    let reviews = review::review_all(&import.hands, &settings);
    for (h, outcome) in import.hands.iter().zip(reviews) {
        let mut v = json!({
            "site": h.site.id(),
            "id": h.id,
            "hero": h.hero,
            "hero_cards": h.hero_seat().filter(|s| s.cards != 0).map(|s| s.card_names().concat()),
        });
        let label = h.id.as_deref().unwrap_or("-");
        match outcome {
            Err(error) => {
                failed += 1;
                text.push(format!("{label:<18} failed: {error}"));
                v["error"] = json!(error);
            }
            Ok(Outcome::Skipped(reason)) => {
                skipped += 1;
                text.push(format!("{label:<18} skipped: {reason}"));
                v["skipped"] = json!(reason);
            }
            Ok(Outcome::Reviewed(r)) => {
                reviewed += 1;
                let decision = ["push", "call", "overcall"][r.seats.len().clamp(1, 3) - 1];
                let hand = class_name(r.hero_class);
                v["hero_hand"] = json!(hand);
                v["decision"] = json!(decision);
                v["seats"] = json!(r.seats);
                v["played"] = json!(r.played);
                v["stage"] = json!(r.stage);
                let verdict = match r.verdict {
                    Verdict::Good => "good",
                    Verdict::Warning => {
                        warnings += 1;
                        "warning"
                    }
                    Verdict::Mistake => {
                        mistakes += 1;
                        "mistake"
                    }
                };
                v["verdict"] = json!(verdict);
                let played = if r.played { decision } else { "fold" };
                match &r.result {
                    None => {
                        // JSON has no infinity: HRC's value here is +infinity, "nothing to decide".
                        v["eq_diff"] = Value::Null;
                        v["no_decision"] = json!(true);
                        text.push(format!("{label:<18} {hand:<4} nothing to decide (nobody entered the pot)"));
                    }
                    Some(result) => {
                        v["eq_diff"] = json!(r.eq_diff);
                        v["eq_diff_percent"] = json!(r.eq_diff * 100.0);
                        let in_range = result.range[r.hero_class] > 0.5;
                        v["in_range"] = json!(in_range);
                        v["range"] = json!(format_range(&result.range));
                        if a.full {
                            v["range_by_class"] = json!(result.range.to_vec());
                            v["ev_by_class"] = json!(result.ev.to_vec());
                        }
                        text.push(format!(
                            "{label:<18} {hand:<4} hero {played:<8} {decision} range {}: {}  EQDiff {}{}  {verdict}",
                            if in_range { "has it" } else { "lacks it" },
                            format_range(&result.range),
                            signed(r.eq_diff * 100.0),
                            if settings.normalize { "%" } else { " x0.01" },
                        ));
                    }
                }
            }
        }
        hands.push(v);
    }
    text.push(format!(
        "{reviewed} hands reviewed ({mistakes} mistakes, {warnings} warnings), {skipped} skipped{}",
        if failed > 0 { format!(", {failed} failed") } else { String::new() }
    ));
    // (The ranges are solved by a fixed number of steps, as HRC's Quick Analyze, and nobody measures them.)
    let quality = Quality::of_pct(None);
    let mut text = text.join("\n");
    quality.say(&mut text);
    Ok(Output {
        json: json!({
            "quality": quality,
            "hands": hands, "reviewed": reviewed, "skipped": skipped, "failed": failed,
            "mistakes": mistakes, "warnings": warnings,
        }),
        text,
    })
}
