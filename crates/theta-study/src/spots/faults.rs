//! What the errors of a postflop spot's arguments mean to a person (theta-runtime `fault`): the parts that take a look
//! at the argument. The sentences are in `fault::said`.

use super::{set_range, Engine, SolveArgs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_postflop::cards::NoBoard;
use theta_runtime::fault::{said, within, Fault};

/// The argument that holds a player's range (`who`: OOP or IP).
pub(super) fn range_field(who: &str) -> &'static str {
    if who == "IP" {
        "ip_range"
    } else {
        "oop_range"
    }
}

/// A range `text` neither notation reads, because of `part`. `pio`: Pio's error.
pub(super) fn range_text(who: &str, text: &str, part: &str, pio: &str) -> String {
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
    let problem = match theta_postflop::cards::parse_board(text) {
        Err(NoBoard::Twice(_)) => "A card is on the board twice.".to_string(),
        _ => format!("\"{}\" is not a board. Write it like Kh7d2c.", text.trim()),
    };
    said::board(&problem).text(format!("board \"{text}\": {error}"))
}

/// The flops of a report that can be dealt, and the others.
pub(crate) struct Dealable {
    pub flops: Vec<(String, f64)>,
    pub skipped: Vec<Skipped>,
}

/// A flop left out, and why as a sentence.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Skipped {
    pub flop: String,
    pub weight: f64,
    pub why: String,
}

/// Sorts out a report's `flops` before the first is solved. One on which the players of `spot` cannot all hold a hand has
/// no answer and is left out; so is one that is there already, which would count twice in every average and be solved twice. An error when none is left.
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
    let suits_alike = e.tree_inputs().1.iter().all(|r| tells_no_suits(&r.0)) && a.bunching.is_none();
    for (flop, weight) in flops {
        let board = theta_postflop::cards::parse_board(&flop)?;
        let is_it = |other: &(String, f64)| theta_postflop::cards::parse_board(&other.0).is_ok_and(|b| crate::flopsets::same_flop(&b, &board, suits_alike));
        if let Some((first, _)) = out.flops.iter().find(|f| is_it(f)) {
            let why = format!("It is the same flop as {first} and counts once.");
            out.skipped.push(Skipped { flop, weight, why });
            continue;
        }
        match e.check_deals_on(&board, &folded) {
            Ok(()) => out.flops.push((flop, weight)),
            Err(why) => {
                let plain = theta_runtime::fault::of(&why).map_or(why.clone(), |f| f.plain);
                out.skipped.push(Skipped { flop: flop.clone(), weight, why: plain });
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

/// Whether the hands of every class are in a range (1326 weights) equally often, whatever their suits.
fn tells_no_suits(range: &[f32]) -> bool {
    let mut of_class = [None; theta_preflop::hands::NUM_CLASSES];
    range.iter().enumerate().all(|(i, w)| {
        let (a, b) = theta_postflop::cards::combo_cards(i);
        *of_class[theta_preflop::hands::class_of_cards(a, b)].get_or_insert(w) == w
    })
}

/// "2 flops left out: Kh7d2c, KsKd2c (Kh7d2c: ..)", from a report's `skipped_flops`.
pub(crate) fn skipped_text(skipped: &[Skipped]) -> Option<String> {
    let names: Vec<&str> = skipped.iter().map(|f| f.flop.as_str()).collect();
    let first = &skipped.first()?.why;
    let (few, more) = names.split_at(names.len().min(12));
    Some(format!(
        "{} flop{} left out: {}{} ({}: {first})",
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

#[cfg(test)]
mod tests {
    /// Told apart by the board itself, not by a word in the text (a board typed as "duplicate" was once "on the board twice").
    #[test]
    fn a_card_twice_is_not_a_board_that_cannot_be_read() {
        for (board, plain, text) in [
            (
                "Ks7h2dKs",
                "A card is on the board twice.",
                "duplicate card Ks",
            ),
            ("Ks7h2x", "\"Ks7h2x\" is not a board. Write it like Kh7d2c.", "bad card '2x'"),
            (
                "duplicate",
                "\"duplicate\" is not a board. Write it like Kh7d2c.",
                "Write the board like Kh7d2c.",
            ),
        ] {
            let e = crate::spots::solve(&serde_json::json!({"board": board, "pot": 10, "ante": 0, "stack": 10, "oop_range": "AA", "ip_range": "KK", "bunching": "none", "device": "cpu"})).err().unwrap();
            assert!(
                e.contains(&format!("board \"{board}\": ")) && e.contains(text),
                "{e}"
            );
            assert_eq!(theta_runtime::fault::of(&e).unwrap().plain, plain, "{e}");
        }
    }
}
