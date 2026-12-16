//! "Create hand histories" with HRC's writer bugs fixed (`compat::Fixed`): hands played from
//! saved calculations are read back with the port's own PokerStars reader, and the books must
//! balance: what every player put in adds up to the pot, the pots of the showdown are the
//! pots of the summary, and what is collected is the pot less the rake.

use theta_preflop::compat::{self, Compat};
use theta_history::{self as history, Event};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

/// Chips in hundredths from "1,234.5" or "$12.50".
fn chips(text: &str) -> i64 {
    let clean: String = text.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    (clean.parse::<f64>().unwrap() * 100.0).round() as i64
}

fn check_books(hand_text: &str) {
    let lines: Vec<&str> = hand_text.lines().collect();
    // Posted antes and blinds.
    let mut put_in: HashMap<String, i64> = HashMap::new();
    for l in &lines {
        if let Some((who, rest)) = l.split_once(": posts ") {
            let amount = rest.trim_end_matches(" and is all-in").rsplit(' ').next().unwrap();
            assert!(chips(amount) > 0, "a post that is not positive: {l}\n{hand_text}");
            *put_in.entry(who.to_string()).or_default() += chips(amount);
        }
    }
    // Actions, street by street ("raises X to Y" is Y in all on the street).
    let mut street: HashMap<String, i64> = HashMap::new();
    let blinds: HashMap<String, i64> = lines
        .iter()
        .filter(|l| l.contains(": posts small blind ") || l.contains(": posts big blind "))
        .map(|l| {
            let (who, rest) = l.split_once(": posts ").unwrap();
            (who.to_string(), chips(rest.trim_end_matches(" and is all-in").rsplit(' ').next().unwrap()))
        })
        .collect();
    let mut preflop = true;
    for l in &lines {
        if l.starts_with("*** FLOP") || l.starts_with("*** TURN") || l.starts_with("*** RIVER") || l.starts_with("*** SHOW") || l.starts_with("*** SUMMARY") {
            for (who, amount) in street.drain() {
                let already = if preflop { blinds.get(&who).copied().unwrap_or(0) } else { 0 };
                *put_in.entry(who).or_default() += amount - already;
            }
            preflop = false;
        }
        let Some((who, rest)) = l.split_once(": ") else { continue };
        let rest = rest.trim_end_matches(" and is all-in");
        let base = || if preflop { blinds.get(who).copied().unwrap_or(0) } else { 0 };
        if let Some(amount) = rest.strip_prefix("calls ") {
            let now = street.get(who).copied().unwrap_or_else(base);
            street.insert(who.to_string(), now + chips(amount));
        } else if let Some(amount) = rest.strip_prefix("bets ") {
            street.insert(who.to_string(), chips(amount));
        } else if rest.starts_with("raises ") {
            street.insert(who.to_string(), chips(rest.rsplit(' ').next().unwrap()));
        }
    }
    for l in &lines {
        if let Some(rest) = l.strip_prefix("Uncalled bet (") {
            let (amount, who) = rest.split_once(") returned to ").unwrap();
            *put_in.get_mut(who).unwrap() -= chips(amount);
        }
    }
    let summary = lines.iter().find(|l| l.starts_with("Total pot ")).unwrap_or_else(|| panic!("no summary:\n{hand_text}"));
    let total = chips(summary.split(' ').nth(2).unwrap());
    let rake = chips(summary.rsplit(' ').next().unwrap());
    assert_eq!(put_in.values().sum::<i64>(), total, "{hand_text}");
    // Pots of the summary and of the showdown.
    let mut collected: HashMap<String, i64> = HashMap::new();
    for l in lines.iter().filter(|l| !l.starts_with("Seat ")) {
        if let Some((_, rest)) = l.split_once(" collected ") {
            let (amount, from) = rest.split_once(" from ").unwrap();
            *collected.entry(from.to_string()).or_default() += chips(amount);
        }
    }
    assert_eq!(collected.values().sum::<i64>(), total - rake, "{hand_text}");
    if summary.contains("Main pot") {
        let body = summary.split(" | ").next().unwrap();
        let main = chips(body.split("Main pot ").nth(1).unwrap().split(". ").next().unwrap().trim_end_matches('.'));
        assert_eq!(collected.get("main pot").copied(), Some(main), "{hand_text}");
        for (k, part) in body.split(" Side pot-").skip(1).enumerate() {
            let amount = chips(part.split(' ').nth(1).unwrap().trim_end_matches('.'));
            assert_eq!(collected.get(&format!("side pot-{}", k + 1)).copied(), Some(amount), "{hand_text}");
        }
    }
}

#[test]
fn written_hands_read_back_and_balance() {
    compat::set(Compat::Fixed);
    for (name, format) in [("selfplay_3way_pko", "tournament"), ("selfplay_hu_raked_postflop", "cash"), ("mc_hu_simple_tree", "tournament")] {
        let out = theta_api::call(
            "hand_histories",
            &json!({
                "path": fixture(&format!("{name}.hrcz")).to_str().unwrap(),
                "hands": 300, "batch_size": 300, "rng_state": [21, 2, 3, 4], "format": format,
                "first_hand": 7000000001u64, "tournament": 1700000000000u64, "date": "2026/01/02 03:04:05 UTC",
            }),
        )
        .unwrap();
        let text = out.json["text"].as_str().unwrap();
        let hands: Vec<&str> = text.split("\n\n").filter(|h| !h.trim().is_empty()).collect();
        assert_eq!(hands.len(), 300);
        for hand in &hands {
            check_books(hand);
        }
        if format == "tournament" {
            // The reader takes every hand, with the stacks of the seat lines.
            let read = history::import(text).unwrap();
            assert_eq!(read.hands.len(), 300, "{name}");
            for (hand, written) in read.hands.iter().zip(&hands) {
                let seats: Vec<i64> = written
                    .lines()
                    .filter(|l| l.starts_with("Seat ") && l.contains(" in chips"))
                    .map(|l| chips(l.split(" (").nth(1).unwrap().split(" in chips").next().unwrap()))
                    .collect();
                assert_eq!(hand.stacks(), seats, "{written}");
                assert!(hand.events.iter().any(|e| matches!(e, Event::Action(_))));
            }
        }
    }
}
