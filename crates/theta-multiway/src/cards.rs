// Copied from theta-postflop (hiros-rs), AGPL-3.0-or-later.
//! Cards, boards and the 1326 two-card combos.
//!
//! A card is `rank * 4 + suit`: rank 0 = deuce .. 12 = ace, suit c = 0, d = 1, h = 2, s = 3.
//! Combo `i` holds cards `(hi, lo)` with `hi > lo`, numbered `hi * (hi - 1) / 2 + lo`, so the
//! list starts 2d2c, 2h2c, 2h2d, 2s2c ... and ends AsAh. This is the order hiros uses for every
//! per-combo vector; `re/NOTES.md` tracks whether it matches Pio's `show_hand_order`.

pub type Card = u8;

pub const NUM_CARDS: usize = 52;
pub const NUM_COMBOS: usize = 1326;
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

pub fn rank_from_char(ch: char) -> Option<u8> {
    RANKS
        .iter()
        .position(|&r| r == ch.to_ascii_uppercase() as u8)
        .map(|r| r as u8)
}

pub fn suit_from_char(ch: char) -> Option<u8> {
    SUITS
        .iter()
        .position(|&s| s == ch.to_ascii_lowercase() as u8)
        .map(|s| s as u8)
}

pub fn parse_card(s: &str) -> Option<Card> {
    let mut it = s.chars();
    let r = rank_from_char(it.next()?)?;
    let su = suit_from_char(it.next()?)?;
    if it.next().is_some() {
        return None;
    }
    Some(r * 4 + su)
}

pub fn card_str(c: Card) -> String {
    let mut s = String::with_capacity(2);
    s.push(RANKS[rank(c) as usize] as char);
    s.push(SUITS[suit(c) as usize] as char);
    s
}

/// Parse a board such as `Ks7h2d`, `Ks 7h 2d` or `Ks,7h,2d`.
pub fn parse_board(s: &str) -> Result<Vec<Card>, String> {
    let compact: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
    if compact.len() % 2 != 0 {
        return Err(format!("bad board '{s}'"));
    }
    let mut out = Vec::new();
    for i in (0..compact.len()).step_by(2) {
        let c = parse_card(&compact[i..i + 2])
            .ok_or_else(|| format!("bad card '{}'", &compact[i..i + 2]))?;
        if out.contains(&c) {
            return Err(format!("duplicate card {}", card_str(c)));
        }
        out.push(c);
    }
    Ok(out)
}

pub fn board_str(b: &[Card]) -> String {
    b.iter().map(|&c| card_str(c)).collect()
}

pub fn mask_of(cards: &[Card]) -> u64 {
    cards.iter().fold(0u64, |m, &c| m | (1u64 << c))
}

#[inline]
pub fn combo_index(a: Card, b: Card) -> usize {
    let (hi, lo) = if a > b {
        (a as usize, b as usize)
    } else {
        (b as usize, a as usize)
    };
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
        assert_eq!(board_str(&parse_board("Ks 7h,2d").unwrap()), "Ks7h2d");
        assert!(parse_board("KsKs").is_err());
    }
}
