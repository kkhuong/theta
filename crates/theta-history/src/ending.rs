//! How a hand ended, as the hand-history text says it: who took what from the pot, the part of a bet nobody
//! called, the cards turned over at a showdown and the site's words for them. HRC's parsers stop at the action
//! (a preflop calculation needs nothing after it), so this reads the lines after it on its own, for My Hands'
//! replay (`theta_study::myhands`).
//!
//! The idea of ending a replay with the hand's result is GTOpen's My Hands (1.48.0, commit 08da2c338,
//! github.com/MatthewPDingle/GTOpen, Apache-2.0); this reader is theta's own, written for the text formats of the
//! PokerStars family (PokerStars, GG, Winamax, 888, iPoker's text export and the other sites that print
//! "collected ... from pot" and "shows [..]"). A format that says none of this gives no ending ([`Ending::read`]
//! returns `None`); the caller then tells the ending from the actions alone.

use crate::jtext::card_names;
use crate::Hand;

/// What the text says of a hand's end, by player (the indexes of [`Hand::seats`]). Chips as the site prints them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ending {
    /// What each player took from the pot ("collected ... from pot", main and side pots added up).
    pub won: Vec<f64>,
    /// The part of each player's bet nobody called ("Uncalled bet (X) returned to NAME").
    pub returned: Vec<f64>,
    /// The two cards a player turned over ("AhKd"), `None` when he did not show.
    pub shown: Vec<Option<String>>,
    /// The site's words for a shown hand ("a pair of Kings"), where it prints them.
    pub rank: Vec<Option<String>>,
    /// The text marks a showdown, or someone showed.
    pub showdown: bool,
}

impl Ending {
    /// Reads the ending of `hand` from its text; `None` when the text names no winner and nobody showed.
    pub fn read(hand: &Hand) -> Option<Ending> {
        let names: Vec<&str> = hand.seats.iter().map(|s| s.name.as_str()).collect();
        Self::read_text(&hand.text, &names)
    }

    /// The same for a text and the players' names in [`Hand::seats`] order.
    pub fn read_text(text: &str, names: &[&str]) -> Option<Ending> {
        let n = names.len();
        let mut e = Ending {
            won: vec![0.0; n],
            returned: vec![0.0; n],
            shown: vec![None; n],
            rank: vec![None; n],
            showdown: false,
        };
        let mut any = false;
        for raw in text.lines() {
            let line = raw.trim();
            let upper = line.to_ascii_uppercase();
            if upper.starts_with("*** SUMMARY") {
                break;
            }
            if upper.starts_with("***")
                && (upper.contains("SHOW DOWN") || upper.contains("SHOWDOWN"))
            {
                e.showdown = true;
                continue;
            }
            if let Some(rest) = line.strip_prefix("Uncalled bet (") {
                // "Uncalled bet (1500) returned to Hero"
                if let (Some(close), Some(to)) = (rest.find(')'), rest.find(" returned to ")) {
                    if let (Some(x), Some(p)) =
                        (amount(&rest[..close]), who(&rest[to + 13..], names, true))
                    {
                        e.returned[p] += x;
                        any = true;
                    }
                }
                continue;
            }
            let Some(p) = who(line, names, false) else {
                continue;
            };
            let rest = line[names[p].len()..].trim_start_matches(':').trim_start();
            if let Some(r) = rest.strip_prefix("collected ") {
                // "Hero collected 2050 from pot", "... from side pot-1", "... from main pot"
                let r = r.split(" from ").next().unwrap_or(r);
                if let Some(x) = amount(r) {
                    e.won[p] += x;
                    any = true;
                }
            } else if let Some(r) = rest
                .strip_prefix("shows [")
                .or_else(|| rest.strip_prefix("shows  ["))
            {
                // "charlie: shows [Ah Kd] (a pair of Kings)"
                if let Some(close) = r.find(']') {
                    let set = crate::jtext::cards(Some(&r[..close])).unwrap_or(0);
                    if set.count_ones() == 2 {
                        e.shown[p] = Some(card_names(set).concat());
                        let words = r[close + 1..].trim();
                        if let Some(w) = words.strip_prefix('(').and_then(|w| w.strip_suffix(')')) {
                            e.rank[p] = Some(w.trim().to_string());
                        }
                        e.showdown = true;
                        any = true;
                    }
                }
            }
        }
        any.then_some(e)
    }
}

/// The player a line starts with: the longest name that the line starts with, followed by ":" or a space
/// (`at_end`: the line is the name, possibly with trailing text such as a full stop).
fn who(line: &str, names: &[&str], at_end: bool) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, name) in names.iter().enumerate() {
        if name.is_empty() || !line.starts_with(name) {
            continue;
        }
        let next = line[name.len()..].chars().next();
        let ok = match next {
            None => true,
            Some(':') | Some(' ') => true,
            Some(c) => at_end && !c.is_alphanumeric(),
        };
        if ok && best.is_none_or(|b| names[b].len() < name.len()) {
            best = Some(i);
        }
    }
    best
}

/// A printed amount: "2050", "$1.25", "€0.50", "1,500", "2 050", "€2,50", "1.500", read by the hand readers' own
/// parser ([`crate::jtext::amount`]: one or two digits after a comma or point make it a decimal mark, three a
/// thousands mark), so the ending's chips are the hand's.
fn amount(s: &str) -> Option<f64> {
    let t: String = s
        .trim()
        .chars()
        .take_while(|c| !c.is_alphabetic() || c.is_ascii_punctuation())
        .collect();
    // A sentence's full stop ("won 10.00.") is not a decimal mark: drop marks after the last digit.
    let t = t
        .trim_end_matches(|c: char| !c.is_ascii_digit())
        .to_string();
    if !t.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    crate::jtext::amount(Some(&t))
        .ok()
        .filter(|x| x.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 3] = ["Hero", "charlie", "char"];

    #[test]
    fn a_fold_returns_the_bet_and_names_the_taker() {
        let text = "Hero: bets 1500\ncharlie: folds\nUncalled bet (1500) returned to Hero\nHero collected 2050 from pot\n*** SUMMARY ***\nSeat 1: charlie collected (99)";
        let e = Ending::read_text(text, &NAMES).unwrap();
        assert_eq!(e.won, vec![2050.0, 0.0, 0.0]);
        assert_eq!(e.returned, vec![1500.0, 0.0, 0.0]);
        assert!(!e.showdown);
    }

    #[test]
    fn a_showdown_keeps_the_cards_and_the_words_and_adds_the_pots() {
        let text = "*** SHOW DOWN ***\ncharlie: shows [Ah Kd] (a pair of Kings)\nHero: mucks hand\ncharlie collected $1.25 from side pot\ncharlie collected $10.75 from main pot\n";
        let e = Ending::read_text(text, &NAMES).unwrap();
        assert!(e.showdown);
        assert_eq!(e.won[1], 12.0);
        assert_eq!(e.shown[1].as_deref(), Some("AhKd"));
        assert_eq!(e.rank[1].as_deref(), Some("a pair of Kings"));
        assert_eq!(e.shown[0], None);
        // "char" is a prefix of "charlie": the longest name wins.
        assert_eq!(e.won[2], 0.0);
    }

    #[test]
    fn nothing_said_is_no_ending() {
        assert_eq!(Ending::read_text("Hero: folds\n", &NAMES), None);
        assert_eq!(amount("1,500"), Some(1500.0));
        assert_eq!(amount("€0.50 "), Some(0.5));
    }

    /// The hand readers take "€2,50" for 2.50 and "1.500" for 1,500 (`jtext::amount`); the ending read 250 and 1.5,
    /// so a pot and what was paid out of it disagreed (My Hands' replay showed the gap as unexplained or rake).
    #[test]
    fn amounts_are_read_as_the_hand_reads_them() {
        for (text, want) in [
            ("€2,50", 2.5),
            ("1.500 ", 1500.0),
            ("[ 2,270 ]", 2270.0),
            ("$1.25", 1.25),
            ("2 050", 2050.0),
            ("23,500.00", 23500.0),
        ] {
            assert_eq!(amount(text), Some(want), "{text}");
            assert_eq!(
                amount(text),
                crate::jtext::amount(Some(text)).ok(),
                "{text}"
            );
        }
        assert_eq!(amount("10.00."), Some(10.0));
        let e = Ending::read_text("Hero collected €2,50 from pot\n", &NAMES).unwrap();
        assert_eq!(e.won[0], 2.5);
    }
}
