//! Pio's board text (`set_board`), moved from theta-cards' `cards` in refactor phase 6: theta's own card readers
//! (`parse_card_hrc`, `parse_card`) stay in theta-cards; this one is Pio's convention.

use theta_cards::cards::Card;

/// Pio's board token: `AKQJT98765432` + `shdc`, length 6, 8, or 10, no repeats. Case-sensitive.
pub fn parse_board_pio(token: &str) -> Option<Vec<Card>> {
    let b = token.as_bytes();
    if b.len() != 6 && b.len() != 8 && b.len() != 10 {
        return None;
    }
    const RANKS: &[u8] = b"AKQJT98765432";
    const SUITS: &[u8] = b"shdc";
    let mut seen = [false; 52];
    let mut out = Vec::with_capacity(b.len() / 2);
    for i in (0..b.len()).step_by(2) {
        let pr = RANKS.iter().position(|&c| c == b[i])?;
        let ps = SUITS.iter().position(|&c| c == b[i + 1])?;
        let card = ((12 - pr as u8) << 2) | (3 - ps as u8);
        if seen[card as usize] {
            return None;
        }
        seen[card as usize] = true;
        out.push(card);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_cards::cards::parse_board;

    #[test]
    fn board() {
        assert_eq!(
            parse_board_pio("Ks7h2d"),
            Some(parse_board("Ks7h2d").unwrap())
        );
        assert_eq!(parse_board_pio("ks7h2d"), None);
        assert_eq!(parse_board_pio("KsKs2d"), None);
    }
}
