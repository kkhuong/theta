//! What the errors of a postflop spot's arguments mean to a person (theta-runtime `fault`): the parts that take a look
//! at the argument. The sentences are in `fault::said`.

use super::{set_range, Engine, SolveArgs};
use serde_json::{json, Value};
use theta_runtime::fault::{said, within, Fault};

/// The argument that holds a player's range (`who`: OOP or IP).
pub(super) fn range_field(who: &str) -> &'static str {
    if who == "IP" {
        "ip_range"
    } else {
        "oop_range"
    }
}

/// A range text neither notation reads. `pio`: Pio's error, which quotes the piece it stopped at ('8zz').
pub(super) fn range_text(who: &str, text: &str, pio: &str) -> String {
    // The whole text, where a piece of it is not known (Pio splits at commas only).
    let part = pio
        .split('\'')
        .nth(1)
        .filter(|p| !p.is_empty())
        .unwrap_or(text);
    said::range_text(who, range_field(who), part).text(format!(
        "the {who} range \"{text}\" is neither Pio nor HRC notation: {pio}"
    ))
}

/// A bet size that is none; `what` names its place as the arguments do: "bets oop river bet".
pub(super) fn bet_size(what: &str, size: &str) -> String {
    let words: Vec<&str> = what.split_whitespace().collect();
    let fault = match words[..] {
        [_, player, street, kind, ..] => said::bet_size(
            size,
            &format!("{}'s {kind} on the {street}", player.to_uppercase()),
            &format!("bets.{street}.{kind}"),
        ),
        _ => said::bet_size(size, what, "bets"),
    };
    fault.text(format!(
        "{what}: \"{size}\" is not a size (a % of the pot, or \"a\" for all-in)"
    ))
}

/// Which of the two is not usable.
pub(super) fn pot_or_stack(pot: f64) -> Fault {
    if pot > 0.0 && pot.is_finite() {
        said::stack()
    } else {
        said::pot()
    }
}

/// A board that cannot be set (`error`: why).
pub(super) fn board(text: &str, error: &str) -> String {
    let problem = if error.contains("duplicate") {
        "A card is on the board twice.".to_string()
    } else {
        format!("\"{}\" is not a board.", text.trim())
    };
    said::board(&problem).text(format!("board \"{text}\": {error}"))
}

/// The flops of a report that can be dealt, and the others.
pub(crate) struct Dealable {
    pub flops: Vec<(String, f64)>,
    /// Each flop left out: `{flop, weight, why}`, why as a sentence.
    pub skipped: Vec<Value>,
}

/// Sorts out a report's `flops` before the first is solved: one on which the players of `spot` cannot all hold a hand has
/// no answer and is left out (it ended the report when its turn came, every flop before it solved for nothing, until
/// 2026-12-24). An error when none is left.
pub(crate) fn dealable(spot: &Value, flops: Vec<(String, f64)>) -> Result<Dealable, String> {
    let mut out = Dealable {
        flops: vec![],
        skipped: vec![],
    };
    let Some((first, _)) = flops.first() else {
        return Ok(out);
    };
    let mut s = spot.clone();
    s["board"] = json!(first);
    let a: SolveArgs = crate::parse(&s)?;
    let mut e = Engine::new();
    set_range(&mut e, "OOP", &a.oop_range)?;
    set_range(&mut e, "IP", &a.ip_range)?;
    let folded = super::bunching::folded_hands(a.bunching.as_ref())?;
    let n = flops.len();
    let mut refused = None;
    for (flop, weight) in flops {
        let board = theta_postflop::cards::parse_board(&flop)?;
        match e.check_deals_on(&board, &folded) {
            Ok(()) => out.flops.push((flop, weight)),
            Err(why) => {
                let plain = theta_runtime::fault::of(&why).map_or(why.clone(), |f| f.plain);
                out.skipped
                    .push(json!({"flop": flop, "weight": weight, "why": plain}));
                refused.get_or_insert((flop, why));
            }
        }
    }
    match refused {
        Some((flop, why)) if out.flops.is_empty() => Err(within(
            &if n == 1 {
                flop
            } else {
                format!("None of the {n} flops can be dealt. {flop}")
            },
            &why,
        )),
        _ => Ok(out),
    }
}

/// "2 flops left out, no hands can be dealt on them: Kh7d2c, KsKd2c", from a report's `skipped_flops`.
pub(crate) fn skipped_text(v: &Value) -> Option<String> {
    let names: Vec<&str> = v["skipped_flops"]
        .as_array()?
        .iter()
        .filter_map(|f| f["flop"].as_str())
        .collect();
    let first = v["skipped_flops"][0]["why"].as_str()?;
    let (few, more) = names.split_at(names.len().min(12));
    Some(format!(
        "{} flop{} left out, no hands can be dealt there: {}{} ({}: {first})",
        names.len(),
        if names.len() == 1 { "" } else { "s" },
        few.join(", "),
        if more.is_empty() {
            String::new()
        } else {
            format!(" and {} more", more.len())
        },
        few[0]
    ))
}
