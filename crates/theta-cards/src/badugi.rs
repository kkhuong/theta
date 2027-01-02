//! Badugi hand ranking (WSOP 4-card lowball). Aces low. Straights and flushes do not count.
//!
//! A Badugi is the largest subset of a 4-card hand whose cards all have different ranks and
//! different suits. Size wins first (4 beats 3 beats 2 beats 1). Same size: the lower high card
//! wins, then the next card, and so on. Identical ranks split; suits never break a tie.
//!
//! The nuts is A-2-3-4 of four suits. There are C(52,4) = 270,725 four-card hands and 17,160
//! pat Badugis (four cards, four ranks, four suits).
//!
//! This module ranks and deals. It does not solve. Hold'em evaluation stays in [`crate::eval`].

// A slot of a hand is an index into its cards, ranks and discard mask alike.
#![allow(clippy::needless_range_loop)]

use crate::cards::{card_name, parse_card, rank, suit, Card};
use theta_runtime::err;
use theta_runtime::error::Error;

/// Number of distinct 4-card hands.
pub const NUM_HANDS: usize = 270_725;

/// Ace-low rank of a card: A=1, 2=2, …, K=13.
#[inline]
pub fn ace_low(card: Card) -> u8 {
    let r = rank(card);
    if r == 12 {
        1
    } else {
        r + 2
    }
}

/// The letter of an ace-low rank.
pub fn rank_char(ace_low_rank: u8) -> char {
    match ace_low_rank {
        1 => 'A',
        2..=9 => (b'0' + ace_low_rank) as char,
        10 => 'T',
        11 => 'J',
        12 => 'Q',
        13 => 'K',
        _ => '?',
    }
}

/// The best Badugi inside a 4-card hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadugiHand {
    /// How many cards are in the Badugi: 1 to 4.
    pub size: u8,
    /// Ace-low ranks of those cards, sorted low to high. Unused slots are 0.
    pub ranks: [u8; 4],
    /// Bit `i` is set when input card `i` is in the Badugi.
    pub live: u8,
}

impl BadugiHand {
    /// Packed strength: larger is better. Size in bits 16–18, then inverted cards from the high card down.
    pub fn key(self) -> u32 {
        let mut k = 0u32;
        for i in 0..4 {
            let r = if (i as u8) < self.size {
                self.ranks[self.size as usize - 1 - i]
            } else {
                0
            };
            let inv = if r == 0 { 0 } else { 14 - r as u32 };
            k = (k << 4) | inv;
        }
        k | ((self.size as u32) << 16)
    }

    /// True when all four cards make a Badugi.
    pub fn is_pat(self) -> bool {
        self.size == 4
    }

    /// Short name: `pat A234`, `3-card 7`, `2-card 5`, `1-card K`.
    pub fn name(self) -> String {
        if self.size == 4 {
            let mut s = String::from("pat ");
            for i in 0..4 {
                s.push(rank_char(self.ranks[i]));
            }
            s
        } else {
            format!(
                "{}-card {}",
                self.size,
                rank_char(self.ranks[self.size as usize - 1])
            )
        }
    }
}

impl PartialOrd for BadugiHand {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BadugiHand {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match self.size.cmp(&other.size) {
            std::cmp::Ordering::Equal => {
                for i in (0..self.size as usize).rev() {
                    // Lower card wins.
                    match other.ranks[i].cmp(&self.ranks[i]) {
                        std::cmp::Ordering::Equal => {}
                        other_ord => return other_ord,
                    }
                }
                std::cmp::Ordering::Equal
            }
            other_ord => other_ord,
        }
    }
}

/// Rank a 4-card hand. Cards must be distinct; the caller checks that.
pub fn evaluate(cards: [Card; 4]) -> BadugiHand {
    let mut best = BadugiHand {
        size: 0,
        ranks: [0; 4],
        live: 0,
    };
    for mask in 1u8..16 {
        let mut subset = [0u8; 4];
        let mut n = 0usize;
        for i in 0..4 {
            if mask & (1 << i) != 0 {
                subset[n] = cards[i];
                n += 1;
            }
        }
        if !is_badugi(&subset[..n]) {
            continue;
        }
        let mut ranks = [0u8; 4];
        for i in 0..n {
            ranks[i] = ace_low(subset[i]);
        }
        ranks[..n].sort_unstable();
        let cand = BadugiHand {
            size: n as u8,
            ranks,
            live: mask,
        };
        if cand > best {
            best = cand;
        }
    }
    best
}

fn is_badugi(cards: &[Card]) -> bool {
    let mut ranks = 0u16;
    let mut suits = 0u8;
    for &c in cards {
        let rb = 1u16 << ace_low(c);
        let sb = 1u8 << suit(c);
        if ranks & rb != 0 || suits & sb != 0 {
            return false;
        }
        ranks |= rb;
        suits |= sb;
    }
    true
}

/// The letters of a list of cards, two a card.
fn letters(text: &str) -> Vec<char> {
    let is_letter = |c: &char| !c.is_whitespace() && *c != ',';
    text.chars().filter(is_letter).collect()
}

fn card_of(letters: &[char]) -> Result<Card, Error> {
    let name: String = letters.iter().collect();
    parse_card(&name).ok_or_else(|| err!("could not parse card {name}"))
}

/// Four distinct cards from text such as `"As2h3d4c"`.
pub fn parse_hand(s: &str) -> Result<[Card; 4], Error> {
    let chars = letters(s);
    if chars.len() != 8 {
        return Err("expected four cards, e.g. As2h3d4c".into());
    }
    let mut cards = [0u8; 4];
    let mut seen = 0u64;
    for i in 0..4 {
        let c = card_of(&chars[i * 2..i * 2 + 2])?;
        if seen & (1u64 << c) != 0 {
            return Err(err!("duplicate card {}", card_name(c)));
        }
        seen |= 1u64 << c;
        cards[i] = c;
    }
    Ok(cards)
}

/// `"As2h3d4c"` in the order given.
pub fn hand_text(cards: [Card; 4]) -> String {
    cards.iter().map(|&c| card_name(c)).collect()
}

/// Cards of `cards` whose bits are set in `mask`, in input order.
pub fn masked_text(cards: [Card; 4], mask: u8) -> String {
    (0..4)
        .filter(|&i| mask & (1 << i) != 0)
        .map(|i| card_name(cards[i]))
        .collect()
}

/// Who wins a showdown: 1 hero, -1 villain, 0 split.
pub fn showdown(hero: [Card; 4], villain: [Card; 4]) -> Result<i8, Error> {
    let mut seen = 0u64;
    for &c in hero.iter().chain(villain.iter()) {
        if seen & (1u64 << c) != 0 {
            return Err(err!("card {} is in both hands", card_name(c)));
        }
        seen |= 1u64 << c;
    }
    Ok(match evaluate(hero).cmp(&evaluate(villain)) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    })
}

/// Shuffles cards, the same way for the same seed: a deck, and what it is shuffled with again when it runs out.
#[derive(Clone, Debug)]
pub struct Shuffler(u64);

impl Shuffler {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// The next number (xorshift64).
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn shuffle(&mut self, cards: &mut [Card]) {
        for i in (1..cards.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            cards.swap(i, j);
        }
    }
}

fn full_deck() -> [Card; 52] {
    let mut d = [0u8; 52];
    for i in 0..52 {
        d[i] = i as u8;
    }
    d
}

/// Deal `n` non-overlapping 4-card hands from a deck shuffled with `seed`. `n` is 1 or 2.
pub fn deal(seed: u64, n: usize) -> Result<Vec<[Card; 4]>, Error> {
    if n != 1 && n != 2 {
        return Err("deal 1 or 2 hands".into());
    }
    let mut deck = full_deck();
    Shuffler::new(seed).shuffle(&mut deck);
    let mut out = Vec::with_capacity(n);
    for h in 0..n {
        let mut hand = [0u8; 4];
        hand.copy_from_slice(&deck[h * 4..h * 4 + 4]);
        out.push(hand);
    }
    Ok(out)
}

/// Which cards of `hand` the text names.
fn thrown(hand: [Card; 4], discard: &str) -> Result<[bool; 4], Error> {
    let mut flags = [false; 4];
    let chars = letters(discard);
    if chars.len() % 2 != 0 {
        return Err("discard cards look like As2h".into());
    }
    for pair in chars.chunks(2) {
        let c = card_of(pair)?;
        let Some(i) = hand.iter().position(|&x| x == c) else {
            return Err(err!("{} is not in the hand", card_name(c)));
        };
        if flags[i] {
            return Err(err!("duplicate discard {}", card_name(c)));
        }
        flags[i] = true;
    }
    Ok(flags)
}

/// Replace the cards each hand names in its discard, one hand after the other. Drawn cards come from one deck without any card
/// of these hands, shuffled with `seed`, so no card is ever in two places.
pub fn draw_all<const N: usize>(
    hands: [([Card; 4], &str); N],
    seed: u64,
) -> Result<[[Card; 4]; N], Error> {
    let mut out = 0u64;
    for c in hands.iter().flat_map(|x| x.0) {
        if out & (1u64 << c) != 0 {
            return Err(err!("{} is in both hands", card_name(c)));
        }
        out |= 1u64 << c;
    }
    let mut deck: Vec<Card> = (0..52u8).filter(|&c| out & (1u64 << c) == 0).collect();
    Shuffler::new(seed).shuffle(&mut deck);
    let mut deck = deck.into_iter();
    let mut next = hands.map(|x| x.0);
    for (next, (hand, discard)) in next.iter_mut().zip(hands) {
        for (card, throw) in next.iter_mut().zip(thrown(hand, discard)?) {
            if throw {
                *card = deck.next().ok_or("no card is left to draw")?;
            }
        }
    }
    Ok(next)
}

/// [`draw_all`] of one hand.
pub fn draw(hand: [Card; 4], discard: &str, seed: u64) -> Result<[Card; 4], Error> {
    draw_all([(hand, discard)], seed).map(|[next]| next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_card;

    fn h(s: &str) -> [Card; 4] {
        parse_hand(s).unwrap()
    }

    #[test]
    fn nuts_and_trash() {
        let nuts = evaluate(h("As2h3d4c"));
        assert_eq!(nuts.size, 4);
        assert_eq!(nuts.name(), "pat A234");
        assert!(nuts.is_pat());
        let pair = evaluate(h("AsAh2d3c"));
        assert_eq!(pair.size, 3);
        let flush = evaluate(h("As2s3s4s"));
        assert_eq!(flush.size, 1);
        let king = evaluate(h("KsKhKdKc"));
        assert_eq!(king.size, 1);
        assert_eq!(king.name(), "1-card K");
    }

    #[test]
    fn size_beats_high_card() {
        let three = evaluate(h("As2h3dKd"));
        let four = evaluate(h("KsQhJdTc"));
        assert!(four > three);
        let seven = evaluate(h("As2h3d7c"));
        let eight = evaluate(h("As2h3d8c"));
        assert!(seven > eight);
    }

    #[test]
    fn suits_do_not_break_ties() {
        let a = evaluate(h("As2h3d4c"));
        let b = evaluate(h("Ah2d3c4s"));
        assert_eq!(a.cmp(&b), std::cmp::Ordering::Equal);
        assert_eq!(showdown(h("As2h3d4c"), h("Ah2c3s4d")).unwrap(), 0);
    }

    #[test]
    fn showdown_overlap_is_refused() {
        assert!(showdown(h("As2h3d4c"), h("As5h6d7c")).is_err());
        assert_eq!(showdown(h("As2h3d4c"), h("KsQhJdTc")).unwrap(), 1);
    }

    #[test]
    fn counts_hands_and_pats() {
        let mut n = 0usize;
        let mut pats = 0usize;
        let mut keys = std::collections::BTreeSet::new();
        for a in 0..52u8 {
            for b in (a + 1)..52 {
                for c in (b + 1)..52 {
                    for d in (c + 1)..52 {
                        n += 1;
                        let v = evaluate([a, b, c, d]);
                        assert!((1..=4).contains(&v.size));
                        if v.is_pat() {
                            pats += 1;
                        }
                        keys.insert((v.size, v.ranks));
                    }
                }
            }
        }
        assert_eq!(n, NUM_HANDS);
        assert_eq!(pats, 17_160);
        assert_eq!(keys.len(), 1_092);
    }

    #[test]
    fn brute_force_matches_evaluate() {
        // Independent check: try every subset, keep the best by the same rules written out.
        fn brute(cards: [Card; 4]) -> (u8, [u8; 4]) {
            let mut best_size = 0u8;
            let mut best_ranks = [99u8; 4];
            for mask in 1u8..16 {
                let mut subset = Vec::new();
                for i in 0..4 {
                    if mask & (1 << i) != 0 {
                        subset.push(cards[i]);
                    }
                }
                let mut ranks_ok = true;
                let mut suits_ok = true;
                for i in 0..subset.len() {
                    for j in (i + 1)..subset.len() {
                        if rank(subset[i]) == rank(subset[j]) {
                            ranks_ok = false;
                        }
                        if suit(subset[i]) == suit(subset[j]) {
                            suits_ok = false;
                        }
                    }
                }
                if !ranks_ok || !suits_ok {
                    continue;
                }
                let mut ranks = [0u8; 4];
                for (i, &c) in subset.iter().enumerate() {
                    ranks[i] = ace_low(c);
                }
                let n = subset.len();
                ranks[..n].sort_unstable();
                let better = n as u8 > best_size
                    || (n as u8 == best_size && {
                        let mut cmp = std::cmp::Ordering::Equal;
                        for i in (0..n).rev() {
                            cmp = ranks[i].cmp(&best_ranks[i]);
                            if cmp != std::cmp::Ordering::Equal {
                                break;
                            }
                        }
                        cmp == std::cmp::Ordering::Less
                    });
                if better {
                    best_size = n as u8;
                    best_ranks = ranks;
                }
            }
            (best_size, best_ranks)
        }
        let mut checked = 0usize;
        for a in 0..52u8 {
            for b in (a + 1)..52 {
                for c in (b + 1)..52 {
                    for d in (c + 1)..52 {
                        let cards = [a, b, c, d];
                        let v = evaluate(cards);
                        let (size, ranks) = brute(cards);
                        assert_eq!(v.size, size, "{}", hand_text(cards));
                        assert_eq!(v.ranks, ranks, "{}", hand_text(cards));
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, NUM_HANDS);
    }

    #[test]
    fn deal_and_draw_keep_four_distinct() {
        let hands = deal(1, 2).unwrap();
        assert_eq!(hands.len(), 2);
        let mut seen = 0u64;
        for hand in &hands {
            for &c in hand {
                assert_eq!(seen & (1u64 << c), 0);
                seen |= 1u64 << c;
            }
        }
        let drawn = draw(hands[0], &card_name(hands[0][0]), 2).unwrap();
        assert_ne!(drawn[0], hands[0][0]);
        assert_eq!(&drawn[1..], &hands[0][1..]);
        let pat = draw(hands[0], "", 3).unwrap();
        assert_eq!(pat, hands[0]);
        assert!(draw(hands[0], "As", 4).is_err() || hands[0].contains(&parse_card("As").unwrap()));
    }

    #[test]
    fn parse_rejects_short_and_duplicate() {
        assert!(parse_hand("As2h3d").is_err());
        assert!(parse_hand("AsAs2h3d").is_err());
        assert_eq!(hand_text(h("as2H3d4C")), "As2h3d4c");
    }

    #[test]
    fn two_hands_draw_from_one_deck() {
        for seed in 0..2_000 {
            let [a, b] = deal(seed, 2).unwrap()[..] else {
                panic!("two hands")
            };
            let all = [hand_text(a), hand_text(b)];
            let [c, d] = draw_all([(a, &all[0]), (b, &all[1])], seed).unwrap();
            let held = [a, b, c, d].concat().iter().fold(0u64, |x, c| x | 1 << c);
            assert_eq!(held.count_ones(), 16, "seed {seed}");
        }
        let a = h("As2h3d4c");
        assert!(draw_all([(a, ""), (h("As5h6d7c"), "")], 1).is_err());
    }
}
