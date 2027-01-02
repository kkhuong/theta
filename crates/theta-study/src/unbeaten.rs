//! The hands that never fold on the river, whatever frequency a tool has to reach (the owner's rule, 2026-12-28: "we should never fold the
//! nuts on the river. It doesn't matter if we need to hit the fold rate"). One rule for every tool that moves hands to a target: the
//! nodelock's fits, the exploit ladder, play as model, the app's own fill. A nodelock written for exact hands is not asked.

use theta_postflop::eval::eval;

/// Per hand of `mine` on a full `board`: can calling never lose? True where no hand the other player may hold (a weight above 0, no shared
/// card) beats it, a tie counting as unbeaten; so always for the nuts. A hand that meets none of the other's hands: only where no two
/// cards left in the deck beat it. Before the river every hand can still lose: all false.
pub(crate) fn unbeaten(board: &[u8], mine: &[(u8, u8)], theirs: impl Iterator<Item = ((u8, u8), f64)>) -> Vec<bool> {
    if board.len() != 5 {
        return vec![false; mine.len()];
    }
    let bit = |c: u8| 1u64 << c;
    let on_board = board.iter().fold(0u64, |m, &c| m | bit(c));
    let mut cards = [0u8; 7];
    cards[..5].copy_from_slice(board);
    let mut strength = |(a, b): (u8, u8)| {
        (cards[5], cards[6]) = (a, b);
        eval(&cards)
    };
    // Strongest first: the first one that shares no card says it.
    let sorted = |mut v: Vec<(u32, u64)>| {
        v.sort_unstable_by_key(|x| std::cmp::Reverse(x.0));
        v
    };
    let live = |(a, b): (u8, u8)| (bit(a) | bit(b)) & on_board == 0;
    let range = sorted(theirs.filter(|&(h, w)| w > 0.0 && live(h)).map(|(h, _)| (strength(h), bit(h.0) | bit(h.1))).collect());
    let mut deck: Option<Vec<(u32, u64)>> = None;
    let best = |v: &[(u32, u64)], m: u64| v.iter().find(|x| x.1 & m == 0).map(|x| x.0);
    mine.iter()
        .map(|&h| {
            if !live(h) {
                return false;
            }
            let (s, m) = (strength(h), bit(h.0) | bit(h.1));
            let top = best(&range, m).or_else(|| {
                let deck = deck.get_or_insert_with(|| sorted((0..52u8).flat_map(|a| (0..a).map(move |b| (a, b))).filter(|&h| live(h)).map(|h| (strength(h), bit(h.0) | bit(h.1))).collect()));
                best(deck, m)
            });
            top.is_none_or(|t| t <= s)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::cards::parse_board;

    fn all() -> Vec<(u8, u8)> {
        (0..52u8).flat_map(|a| (0..a).map(move |b| (a, b))).collect()
    }

    fn hand(s: &str) -> (u8, u8) {
        let c = parse_board(&format!("{s}2c")).or_else(|_| parse_board(&format!("{s}3d"))).unwrap();
        (c[0], c[1])
    }

    /// Every hand on boards of every kind against every hand left, pair by pair.
    #[test]
    fn as_every_hand_against_every_other() {
        for board in ["Kh7d2c5s9h", "AsKsQsJsTs", "8h8d8c8sAd", "2c2d7h7sKd", "4h5h6h9hKc", "TcJdQhKs2d"] {
            let b = parse_board(board).unwrap();
            let hands = all();
            let value = |h: (u8, u8)| eval(&[b[0], b[1], b[2], b[3], b[4], h.0, h.1]);
            let free = |h: (u8, u8)| !b.contains(&h.0) && !b.contains(&h.1);
            // Weights that leave most hands out, a different set per board; and a range nobody meets.
            for keep in [1usize, 7, 400, usize::MAX] {
                let w = |i: usize| if keep != usize::MAX && i.is_multiple_of(keep) { 1e-9 } else { 0.0 };
                let got = unbeaten(&b, &hands, hands.iter().enumerate().map(|(i, &h)| (h, w(i))));
                for (i, &h) in hands.iter().enumerate() {
                    let meets = |j: usize| free(hands[j]) && hands[j].0 != h.0 && hands[j].0 != h.1 && hands[j].1 != h.0 && hands[j].1 != h.1;
                    let inside: Vec<usize> = (0..hands.len()).filter(|&j| w(j) > 0.0 && meets(j)).collect();
                    let against: Vec<usize> = if inside.is_empty() { (0..hands.len()).filter(|&j| meets(j)).collect() } else { inside };
                    let want = free(h) && against.iter().all(|&j| value(hands[j]) <= value(h));
                    assert_eq!(got[i], want, "{board} keep {keep} hand {h:?}");
                }
            }
        }
    }

    #[test]
    fn the_nuts_a_tie_and_what_the_range_cannot_beat() {
        let b = parse_board("Kh7d2c5s9h").unwrap();
        let mine = [hand("8s6s"), hand("KsKd"), hand("AsAd")];
        let every = all();
        // 8-6 is the straight; a set of kings loses to it.
        assert_eq!(unbeaten(&b, &mine, every.iter().map(|&h| (h, 1.0))), [true, false, false]);
        // Nobody holds 8-6: the kings cannot lose.
        assert_eq!(unbeaten(&b, &mine, every.iter().map(|&h| (h, if h.0 / 4 == 6 && h.1 / 4 == 4 { 0.0 } else { 1.0 }))), [true, true, false]);
        // The board plays: everybody ties.
        let royal = parse_board("AsKsQsJsTs").unwrap();
        assert_eq!(unbeaten(&royal, &[hand("3c4d"), hand("9h9d")], every.iter().map(|&h| (h, 1.0))), [true, true]);
        // Before the river nothing is safe.
        assert_eq!(unbeaten(&b[..4], &mine, every.iter().map(|&h| (h, 1.0))), [false; 3]);
    }
}
