//! The poker game of a file: the cards (`poker_game`) and how bets are made (`betting`). Two fields of every list, summary and fingerprint, with one value each
//! today, so that a file of another game is known as one, and its numbers are never taken for hold'em's.

use crate::error::Error;
use crate::fault::said;
use serde_json::Value;

pub const GAME: &str = "holdem";
pub const BETTING: &str = "no_limit";

/// What a fingerprint starts with: no two games have one in common.
pub fn in_a_fingerprint() -> Vec<u8> {
    format!("{GAME}\0{BETTING}\0").into_bytes()
}

/// Refuses the list `v` of another game, by its name, before anything else of its file is read: it may be built from what this Theta has no name for. A
/// field that is missing or no text is left to the list's reader, who names it; the other one is enough to know another game by.
pub fn solved(v: &Value) -> Result<(), Error> {
    let (game, betting) = (v["poker_game"].as_str().unwrap_or(GAME), v["betting"].as_str().unwrap_or(BETTING));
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
        // One of the two is enough.
        assert!(solved(&json!({"poker_game": "badugi"})).unwrap_err().to_string().contains("does not solve badugi. ") && solved(&json!({"betting": "limit"})).unwrap_err().to_string().contains("limit hold'em. "));
    }
}
