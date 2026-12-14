//! Cards, card sets and boards.
//!
//! Ported from HRC classes `lM` (ranks) and `lt` (cards). A card is an index
//! `rank * 4 + suit` with ranks `2..A` = `0..12` and suits `c d h s` = `0..3`.
//! A set of cards is a 52-bit mask.

pub const RANK_CHARS: [char; 13] = ['2', '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K', 'A'];
pub const SUIT_CHARS: [char; 4] = ['c', 'd', 'h', 's'];

/// A set of cards, one bit per card index.
pub type CardSet = u64;

/// Rank index for a rank character; HRC accepts either case for T, J, Q, K, A.
pub fn rank_index(c: char) -> Option<u8> {
    let c = c.to_ascii_uppercase();
    RANK_CHARS.iter().position(|&r| r == c).map(|i| i as u8)
}

pub fn suit_index(c: char) -> Option<u8> {
    SUIT_CHARS.iter().position(|&s| s == c).map(|i| i as u8)
}

/// Card index for a two-character card such as `"As"`.
pub fn parse_card(s: &str) -> Option<u8> {
    let mut it = s.chars();
    let (r, su) = (it.next()?, it.next()?);
    if it.next().is_some() {
        return None;
    }
    Some(rank_index(r)? * 4 + suit_index(su)?)
}

pub fn card_name(card: u8) -> String {
    format!("{}{}", RANK_CHARS[(card / 4) as usize], SUIT_CHARS[(card % 4) as usize])
}

/// Parses concatenated cards (`"AsKd"`), ignoring spaces and commas.
pub fn parse_cards(s: &str) -> Option<CardSet> {
    let chars: Vec<char> = s.chars().filter(|c| *c != ' ' && *c != ',').collect();
    if chars.len() % 2 != 0 {
        return None;
    }
    let mut set = 0u64;
    for pair in chars.chunks(2) {
        let card = rank_index(pair[0])? * 4 + suit_index(pair[1])?;
        set |= 1u64 << card;
    }
    Some(set)
}

/// Card names from highest card index to lowest, as HRC prints them.
pub fn cards_to_string(set: CardSet) -> String {
    (0..52u8).rev().filter(|c| set & (1u64 << c) != 0).map(card_name).collect()
}

/// A board as HRC stores it: cumulative card sets per street.
/// `streets[0]` is always empty (preflop), `[1]` the flop, `[2]` flop plus
/// turn, `[3]` flop, turn and river.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    pub streets: Vec<CardSet>,
}

impl Board {
    pub fn preflop() -> Self {
        Board { streets: vec![0] }
    }

    /// Parses `"AsKd2c"`, `"AsKd2c 7h"` or `"AsKd2c7h9s"`. An empty string is
    /// a preflop board. Fewer than three cards is rejected, as in HRC.
    pub fn parse(s: &str) -> Option<Self> {
        let chars: Vec<char> = s.chars().filter(|c| *c != ' ' && *c != ',').collect();
        if chars.is_empty() {
            return Some(Self::preflop());
        }
        if chars.len() < 6 || chars.len() % 2 != 0 || chars.len() > 10 {
            return None;
        }
        let n = chars.len() / 2;
        let mut streets = vec![0u64; n - 1];
        for (i, pair) in chars.chunks(2).enumerate() {
            let card = rank_index(pair[0])? * 4 + suit_index(pair[1])?;
            // The first three cards all belong to the flop.
            streets[i.saturating_sub(1).max(1)] |= 1u64 << card;
        }
        for i in 1..streets.len() {
            streets[i] |= streets[i - 1];
        }
        Some(Board { streets })
    }

    /// All board cards dealt so far.
    pub fn cards(&self) -> CardSet {
        *self.streets.last().unwrap_or(&0)
    }

    /// Cards in street order (flop, turn, river); within a street highest first.
    pub fn to_string_by_street(&self) -> String {
        (1..self.streets.len())
            .map(|i| cards_to_string(self.streets[i] & !self.streets[i - 1]))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_indices_match_hrc_layout() {
        assert_eq!(parse_card("2c"), Some(0));
        assert_eq!(parse_card("2s"), Some(3));
        assert_eq!(parse_card("As"), Some(51));
        assert_eq!(parse_card("td"), Some(33));
        assert_eq!(parse_card("Xx"), None);
        assert_eq!(card_name(51), "As");
    }

    #[test]
    fn board_streets_are_cumulative() {
        let b = Board::parse("As Kd 2c, 7h 9s").unwrap();
        assert_eq!(b.streets.len(), 4);
        assert_eq!(b.streets[0], 0);
        assert_eq!(b.streets[1].count_ones(), 3);
        assert_eq!(b.streets[2].count_ones(), 4);
        assert_eq!(b.streets[3].count_ones(), 5);
        assert_eq!(b.to_string_by_street(), "AsKd2c7h9s");
        assert_eq!(Board::parse("").unwrap(), Board::preflop());
        assert!(Board::parse("AsKd").is_none());
    }
}
