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

/// Refuses a report's `spot` when one of its flops cannot be dealt, before the first is solved: such a flop ended the
/// report when its turn came, with every flop before it solved for nothing (2026-12-24).
pub(crate) fn check_flops(spot: &Value, flops: &[(String, f64)]) -> Result<(), String> {
    let Some((first, _)) = flops.first() else {
        return Ok(());
    };
    let mut s = spot.clone();
    s["board"] = json!(first);
    let a: SolveArgs = crate::parse(&s)?;
    let mut e = Engine::new();
    set_range(&mut e, "OOP", &a.oop_range)?;
    set_range(&mut e, "IP", &a.ip_range)?;
    for (flop, _) in flops {
        let board = theta_postflop::cards::parse_board(flop)?;
        e.check_deals_on(&board, None)
            .map_err(|m| within(flop, &m))?;
    }
    Ok(())
}
