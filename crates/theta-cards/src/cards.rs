//! Cards, card sets, boards and the 1326 two-card combos.
//!
//! A card is an index `rank * 4 + suit` with ranks `2..A` = `0..12` and suits `c d h s` = `0..3` (HRC classes
//! `lM` / `lt`, and hiros-rs: the same numbering). A set of cards is a 52-bit mask ([`CardSet`]). Combo `i`
//! holds cards `(hi, lo)` with `hi > lo`, numbered `hi * (hi - 1) / 2 + lo`, so the list starts 2d2c, 2h2c,
//! 2h2d, 2s2c ... and ends AsAh: the order of every per-combo vector in theta.
//!
//! Card text: theta has three readers that disagree on edge cases, kept as they were (refactor phase 1 report;
//! pinned by theta-api's `golden_ranges` test):
//! - [`parse_card_hrc`] (HRC, theta-preflop's former `parse_card`): rank in either case, suit lower-case only;
//! - [`parse_card`] (hiros-rs, theta-postflop's / theta-multiway's): rank and suit in either case; a non-ASCII
//!   character is cut to its low byte first (so `Ł` reads as `A`);
//! - Pio's `set_board` token (upper-case rank, lower-case suit, 3 to 5 cards, no repeats) is theta-pio's
//!   `board::parse_board_pio` (refactor phase 6).

/// A card: `rank * 4 + suit`.
pub type Card = u8;

/// A set of cards, one bit per card index.
pub type CardSet = u64;

pub const NUM_CARDS: usize = 52;
pub const NUM_COMBOS: usize = 1326;

pub const RANK_CHARS: [char; 13] = ['2', '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K', 'A'];
pub const SUIT_CHARS: [char; 4] = ['c', 'd', 'h', 's'];
pub const RANKS: &[u8; 13] = b"23456789TJQKA";
pub const SUITS: &[u8; 4] = b"cdhs";

#[inline]
pub fn rank(c: Card) -> u8 {
    c >> 2
}

#[inline]
pub fn suit(c: Card) -> u8 {
    c & 3
}

/// Rank index for a rank character; HRC accepts either case for T, J, Q, K, A.
pub fn rank_index(c: char) -> Option<u8> {
    let c = c.to_ascii_uppercase();
    RANK_CHARS.iter().position(|&r| r == c).map(|i| i as u8)
}

/// Suit index of a lower-case suit character (HRC).
pub fn suit_index(c: char) -> Option<u8> {
    SUIT_CHARS.iter().position(|&s| s == c).map(|i| i as u8)
}

/// Rank of a rank character in either case (hiros-rs; a non-ASCII character is cut to its low byte).
pub fn rank_from_char(ch: char) -> Option<u8> {
    RANKS.iter().position(|&r| r == ch.to_ascii_uppercase() as u8).map(|r| r as u8)
}

/// Suit of a suit character in either case (hiros-rs; a non-ASCII character is cut to its low byte).
pub fn suit_from_char(ch: char) -> Option<u8> {
    SUITS.iter().position(|&s| s == ch.to_ascii_lowercase() as u8).map(|s| s as u8)
}

/// Card index for a two-character card such as `"As"`, HRC's reading: the suit in lower case.
pub fn parse_card_hrc(s: &str) -> Option<u8> {
    let mut it = s.chars();
    let (r, su) = (it.next()?, it.next()?);
    if it.next().is_some() {
        return None;
    }
    Some(rank_index(r)? * 4 + suit_index(su)?)
}

/// Whether a step of a line is a dealt card ("Ah", as Theta and Pio write it) and no action ("c", "f", "b33").
pub fn is_card_name(step: &str) -> bool {
    !step.starts_with(|c: char| c.is_ascii_lowercase()) && parse_card_hrc(step).is_some()
}

/// Card index for a two-character card such as `"As"`, `"AS"` or `"as"` (hiros-rs's reading).
pub fn parse_card(s: &str) -> Option<Card> {
    let mut it = s.chars();
    let r = rank_from_char(it.next()?)?;
    let su = suit_from_char(it.next()?)?;
    if it.next().is_some() {
        return None;
    }
    Some(r * 4 + su)
}

/// `"As"`.
pub fn card_name(card: u8) -> String {
    format!("{}{}", RANK_CHARS[(card / 4) as usize], SUIT_CHARS[(card % 4) as usize])
}

/// `"As"` (the same text as [`card_name`]).
pub fn card_str(c: Card) -> String {
    let mut s = String::with_capacity(2);
    s.push(RANKS[rank(c) as usize] as char);
    s.push(SUITS[suit(c) as usize] as char);
    s
}

/// Parses concatenated cards (`"AsKd"`), ignoring spaces and commas (HRC's reading of each card).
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

    /// Parses `"AsKd2c"`, `"AsKd2c 7h"` or `"AsKd2c7h9s"`, no commas. An empty string is
    /// a preflop board. Fewer than three cards is rejected, as in HRC.
    pub fn parse(s: &str) -> Option<Self> {
        let chars: Vec<char> = s.chars().filter(|c| *c != ' ').collect();
        let cards: Option<Vec<Card>> = chars.chunks(2).map(|card| parse_card_hrc(&String::from_iter(card))).collect();
        Self::of(&cards?)
    }

    /// The board somebody gave for a hand that is played after the flop: [`Self::parse`], three to five cards.
    pub fn given(text: &str) -> Result<Self, &'static str> {
        Self::parse(text).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")
    }

    /// The board of cards in the order they were dealt: none, or three to five.
    pub fn of(cards: &[Card]) -> Option<Self> {
        if cards.is_empty() {
            return Some(Self::preflop());
        }
        if !(3..=5).contains(&cards.len()) {
            return None;
        }
        let mut streets = vec![0u64; cards.len() - 1];
        for (i, card) in cards.iter().enumerate() {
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

/// Up to five board cards stored inline (theta-postflop's node board: stream W33 made it inline instead of a
/// vector of its own per node). Derefs to `[Card]`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BoardCards {
    cards: [Card; 5],
    len: u8,
}

impl BoardCards {
    /// The board of `cards` (at most five).
    pub fn new(cards: &[Card]) -> BoardCards {
        assert!(cards.len() <= 5, "a board has at most five cards");
        let mut b = BoardCards::default();
        b.cards[..cards.len()].copy_from_slice(cards);
        b.len = cards.len() as u8;
        b
    }

    /// Deal `c` (a sixth card panics).
    pub fn push(&mut self, c: Card) {
        assert!(self.len < 5, "a board has at most five cards");
        self.cards[self.len as usize] = c;
        self.len += 1;
    }

    pub fn as_slice(&self) -> &[Card] {
        self
    }
}

impl PartialEq<BoardCards> for Vec<Card> {
    fn eq(&self, o: &BoardCards) -> bool {
        self[..] == **o
    }
}

impl std::ops::Deref for BoardCards {
    type Target = [Card];
    #[inline]
    fn deref(&self) -> &[Card] {
        &self.cards[..self.len as usize]
    }
}

impl std::ops::DerefMut for BoardCards {
    #[inline]
    fn deref_mut(&mut self) -> &mut [Card] {
        &mut self.cards[..self.len as usize]
    }
}

impl std::fmt::Debug for BoardCards {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl From<&[Card]> for BoardCards {
    fn from(c: &[Card]) -> BoardCards {
        BoardCards::new(c)
    }
}

impl From<Vec<Card>> for BoardCards {
    fn from(c: Vec<Card>) -> BoardCards {
        BoardCards::new(&c)
    }
}

impl From<&Vec<Card>> for BoardCards {
    fn from(c: &Vec<Card>) -> BoardCards {
        BoardCards::new(c)
    }
}

impl From<BoardCards> for Vec<Card> {
    fn from(b: BoardCards) -> Vec<Card> {
        b.to_vec()
    }
}

impl PartialEq<Vec<Card>> for BoardCards {
    fn eq(&self, o: &Vec<Card>) -> bool {
        **self == o[..]
    }
}

impl PartialEq<[Card]> for BoardCards {
    fn eq(&self, o: &[Card]) -> bool {
        **self == *o
    }
}

impl<'a> IntoIterator for &'a BoardCards {
    type Item = &'a Card;
    type IntoIter = std::slice::Iter<'a, Card>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Why a text is no board, each with its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoBoard {
    /// Every card can be read and one is there twice.
    Twice(String),
    Unread(String),
}

impl std::fmt::Display for NoBoard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (NoBoard::Twice(e) | NoBoard::Unread(e)) = self;
        f.write_str(e)
    }
}

impl From<NoBoard> for theta_runtime::error::Error {
    #[track_caller]
    fn from(e: NoBoard) -> theta_runtime::error::Error {
        theta_runtime::error::Error::new(e.to_string())
    }
}

impl From<NoBoard> for String {
    fn from(e: NoBoard) -> String {
        let (NoBoard::Twice(e) | NoBoard::Unread(e)) = e;
        e
    }
}

/// A board is written `Ks7h2d` or `Ks 7h 2d`, and no other way (any number of cards, no repeats). Who wants to know how many cards it has reads it too.
pub fn parse_board(s: &str) -> Result<Vec<Card>, NoBoard> {
    let bad = || NoBoard::Unread("Write the board like Kh7d2c.".into());
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains(',') {
        return Err(bad());
    }
    if compact.len() % 2 != 0 {
        return Err(bad());
    }
    let mut out = Vec::new();
    for i in (0..compact.len()).step_by(2) {
        // (None: half of a letter that is not ASCII.)
        let card = compact.get(i..i + 2).ok_or_else(bad)?;
        let c = parse_card(card).ok_or_else(|| NoBoard::Unread(format!("bad card '{card}'")))?;
        if out.contains(&c) {
            return Err(NoBoard::Twice(format!("duplicate card {}", card_str(c))));
        }
        out.push(c);
    }
    Ok(out)
}

/// A board as Theta writes it, in a file and everywhere else: `Kh7d2c`, however it was typed. (What is no board stays as it is.)
pub fn board_as_written(typed: &str) -> String {
    parse_board(typed).map_or_else(|_| typed.into(), |cards| board_str(&cards))
}

pub fn board_str(b: &[Card]) -> String {
    b.iter().map(|&c| card_str(c)).collect()
}

pub fn mask_of(cards: &[Card]) -> u64 {
    cards.iter().fold(0u64, |m, &c| m | (1u64 << c))
}

/// Two cards as bits (`mask_of` for the inner loops).
#[inline(always)]
pub fn mask_of_two(a: usize, b: usize) -> u64 {
    1 << a | 1 << b
}

/// The cards of a mask, lowest first.
#[inline(always)]
pub fn cards_in(mut mask: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let card = mask.trailing_zeros() as usize;
        (mask != 0).then(|| {
            mask &= mask - 1;
            card
        })
    })
}

/// Index of the combo made of two distinct cards.
#[inline]
pub fn combo_index(a: Card, b: Card) -> usize {
    let (hi, lo) = if a > b { (a as usize, b as usize) } else { (b as usize, a as usize) };
    hi * (hi - 1) / 2 + lo
}

/// Cards of combo `index`, higher card first. Index 0 is `2d2c`.
pub fn combo_cards(index: usize) -> (Card, Card) {
    let mut hi = 1usize;
    while hi * (hi + 1) / 2 <= index {
        hi += 1;
    }
    let lo = index - hi * (hi - 1) / 2;
    (hi as Card, lo as Card)
}

/// `(hi, lo)` cards of every combo, in combo order.
pub fn all_combos() -> Vec<(Card, Card)> {
    let mut v = Vec::with_capacity(NUM_COMBOS);
    for hi in 1..NUM_CARDS as u8 {
        for lo in 0..hi {
            v.push((hi, lo));
        }
    }
    v
}

pub fn combo_str(c: (Card, Card)) -> String {
    format!("{}{}", card_str(c.0), card_str(c.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_a_card_or_an_action() {
        assert!(["Ah", "Td", "2c"].iter().all(|t| is_card_name(t)));
        assert!(!["c", "f", "x", "b3", "b33", "r5", "ah", "AH", "10h", "", "1c"].iter().any(|t| is_card_name(t)));
    }

    #[test]
    fn card_indices_match_hrc_layout() {
        assert_eq!(parse_card_hrc("2c"), Some(0));
        assert_eq!(parse_card_hrc("2s"), Some(3));
        assert_eq!(parse_card_hrc("As"), Some(51));
        assert_eq!(parse_card_hrc("td"), Some(33));
        assert_eq!(parse_card_hrc("Xx"), None);
        assert_eq!(parse_card_hrc("AS"), None);
        assert_eq!(parse_card("AS"), Some(51));
        assert_eq!(card_name(51), "As");
        for c in 0..52 {
            assert_eq!(card_name(c), card_str(c));
        }
    }

    #[test]
    fn board_streets_are_cumulative() {
        let b = Board::parse("As Kd 2c 7h 9s").unwrap();
        assert_eq!(b.streets.len(), 4);
        assert_eq!(b.streets[0], 0);
        assert_eq!(b.streets[1].count_ones(), 3);
        assert_eq!(b.streets[2].count_ones(), 4);
        assert_eq!(b.streets[3].count_ones(), 5);
        assert_eq!(b.to_string_by_street(), "AsKd2c7h9s");
        assert_eq!(Board::parse("").unwrap(), Board::preflop());
        assert!(Board::parse("AsKd").is_none());
    }

    #[test]
    fn order() {
        let all = all_combos();
        assert_eq!(all.len(), NUM_COMBOS);
        assert_eq!(combo_str(all[0]), "2d2c");
        assert_eq!(combo_str(all[3]), "2s2c");
        assert_eq!(combo_cards(0), all[0]);
        assert_eq!(combo_cards(3), all[3]);
        assert_eq!(combo_cards(NUM_COMBOS - 1), all[NUM_COMBOS - 1]);
        assert_eq!(combo_str(all[NUM_COMBOS - 1]), "AsAh");
        for (i, &(a, b)) in all.iter().enumerate() {
            assert_eq!(combo_index(a, b), i);
            assert_eq!(combo_index(b, a), i);
        }
    }

    #[test]
    fn board() {
        assert_eq!(board_str(&parse_board("Ks 7h 2d").unwrap()), "Ks7h2d");
        assert!(parse_board("KsKs").is_err() && parse_board("Ks,7h,2d").is_err());
    }
}
