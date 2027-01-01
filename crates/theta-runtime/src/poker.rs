//! The poker game of a file: the cards (`poker_game`) and how bets are made (`betting`). Two fields of every list, summary and fingerprint, with one value each
//! today, so that a file of another game is known as one, and its numbers are never taken for hold'em's.

use crate::error::Error;
use crate::fault::said;
use serde::Deserialize;
use serde_json::Value;

pub const GAME: &str = "holdem";
pub const BETTING: &str = "no_limit";

/// What a fingerprint starts with: no two games have one in common.
pub fn in_a_fingerprint() -> Vec<u8> {
    format!("{GAME}\0{BETTING}\0").into_bytes()
}

/// Refuses the list `v` of another game, by its name, before anything else of its file is read: it may be built from what this Theta has no name for. A
/// field that is missing or no text is left to the list's reader, who names it; the other one is enough to know another game by.
/// So is a list that names its `rules`: HRC's own, with its bugs, were a second set, and every list said which.
pub fn solved(v: &Value) -> Result<(), Error> {
    #[derive(Deserialize, Default)]
    struct Named {
        poker_game: Option<Value>,
        betting: Option<Value>,
        rules: Option<Value>,
    }
    let named = Named::deserialize(v).unwrap_or_default();
    if named.rules.is_some() {
        let why = "It is from an earlier Theta, whose files named the rules they were solved by (HRC's own with its bugs, or Theta's): solve it again";
        return Err(said::file_version(Some(false)).error(why));
    }
    fn text<'a>(given: &'a Option<Value>, usual: &'a str) -> &'a str {
        given.as_ref().and_then(Value::as_str).unwrap_or(usual)
    }
    let (game, betting) = (text(&named.poker_game, GAME), text(&named.betting, BETTING));
    if (game, betting) == (GAME, BETTING) {
        return Ok(());
    }
    Err(said::file_version(Some(true)).error(format!("This Theta does not solve {}. The file is whole; a newer Theta may open it", name(game, betting))))
}

/// A game as people call it.
fn name(game: &str, betting: &str) -> String {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric() || "_- '".contains(*c)).take(40).collect::<String>().replace('_', " ");
    let cards = match game {
        GAME => "hold'em".to_string(),
        g if g.starts_with("plo") || g.starts_with("omaha") => plain(g).to_uppercase(),
        g => plain(g),
    };
    match (game, betting) {
        (_, BETTING) => cards,
        // (Pot limit is in the name already.)
        (g, "pot_limit") if g.starts_with("plo") => cards,
        (_, b) => format!("{} {cards}", plain(b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn another_game_is_refused_by_its_name() {
        let says = |game: &str, betting: &str| solved(&json!({"poker_game": game, "betting": betting})).unwrap_err();
        assert!(solved(&json!({"poker_game": GAME, "betting": BETTING})).is_ok() && solved(&json!({"betting": BETTING})).is_ok());
        for (game, betting, name) in [("plo4", "pot_limit", "PLO4"), ("holdem", "limit", "limit hold'em"), ("badugi", "limit", "limit badugi"), ("plo5", "pot_limit", "PLO5")] {
            let e = says(game, betting);
            assert!(e.to_string().starts_with(&format!("This Theta does not solve {name}. ")) && !e.to_string().contains("damaged"), "{e}");
            assert!(e.fault().unwrap().plain.contains("newer"));
        }
        for rules in ["hrc", "fixed"] {
            let e = solved(&json!({"poker_game": GAME, "betting": BETTING, "rules": rules})).unwrap_err();
            assert!(e.to_string().contains("HRC's own") && e.to_string().contains("solve it again") && e.fault().unwrap().plain.contains("older version"), "{e}");
        }
        // One of the two is enough.
        assert!(solved(&json!({"poker_game": "badugi"})).unwrap_err().to_string().contains("does not solve badugi. ") && solved(&json!({"betting": "limit"})).unwrap_err().to_string().contains("limit hold'em. "));
    }
}
