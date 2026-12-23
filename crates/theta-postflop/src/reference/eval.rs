//! The reference's own showdown: rank a 7-card hand by trying all 21 five-card subsets and classifying each by
//! counting (no lookup tables, no bit tricks, nothing shared with `theta_cards::eval`). Slow on purpose.
//!
//! A card is `rank * 4 + suit` (rank 0 = deuce .. 12 = ace), the engine's numbering: that is the game definition.
//! The score is `category << 20 | five tie-break ranks of 4 bits each`; higher beats lower, equal scores tie.

/// Category of a 5-card hand and its tie-break ranks, as one comparable number.
pub fn five(cards: [u8; 5]) -> u32 {
    let mut ranks: Vec<u32> = cards.iter().map(|&c| (c >> 2) as u32).collect();
    let flush = cards.iter().all(|&c| (c & 3) == (cards[0] & 3));
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    // Groups of equal rank: (count, rank), biggest count first, then higher rank first.
    let mut groups: Vec<(u32, u32)> = Vec::new();
    for &r in &ranks {
        match groups.iter_mut().find(|g| g.1 == r) {
            Some(g) => g.0 += 1,
            None => groups.push((1, r)),
        }
    }
    groups.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    // Straight: five distinct ranks in a row; the wheel A-2-3-4-5 counts five high.
    let mut straight_high: Option<u32> = None;
    if groups.len() == 5 {
        if ranks[0] - ranks[4] == 4 {
            straight_high = Some(ranks[0]);
        } else if ranks == [12, 3, 2, 1, 0] {
            straight_high = Some(3);
        }
    }
    let pack = |cat: u32, key: &[u32]| -> u32 {
        let mut s = cat << 20;
        for (i, &k) in key.iter().enumerate() {
            s |= k << (16 - 4 * i as u32);
        }
        s
    };
    let by_group: Vec<u32> = groups.iter().map(|g| g.1).collect();
    match (straight_high, flush, groups[0].0, groups.get(1).map(|g| g.0)) {
        (Some(h), true, _, _) => pack(8, &[h]),
        (_, _, 4, _) => pack(7, &by_group),
        (_, _, 3, Some(2)) => pack(6, &by_group),
        (_, true, _, _) => pack(5, &ranks),
        (Some(h), false, _, _) => pack(4, &[h]),
        (_, _, 3, _) => pack(3, &by_group),
        (_, _, 2, Some(2)) => pack(2, &by_group),
        (_, _, 2, _) => pack(1, &by_group),
        _ => pack(0, &ranks),
    }
}

/// The best five of seven cards.
pub fn seven(cards: &[u8]) -> u32 {
    assert_eq!(cards.len(), 7, "a showdown ranks seven cards");
    let mut best = 0;
    for skip_a in 0..7 {
        for skip_b in skip_a + 1..7 {
            let mut five_cards = [0u8; 5];
            let mut k = 0;
            for (i, &c) in cards.iter().enumerate() {
                if i != skip_a && i != skip_b {
                    five_cards[k] = c;
                    k += 1;
                }
            }
            best = best.max(five(five_cards));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> u8 {
        let b = s.as_bytes();
        let r = "23456789TJQKA".find(b[0] as char).unwrap() as u8;
        let u = "cdhs".find(b[1] as char).unwrap() as u8;
        r * 4 + u
    }
    fn hand(s: &str) -> Vec<u8> {
        s.split(' ').map(c).collect()
    }

    #[test]
    fn categories_order() {
        let order = [
            "2c 5d 9h Js Kc 3d 4h",         // king high
            "2c 2d 9h Js Kc 3d 4h",         // pair
            "2c 2d 9h 9s Kc 3d 4h",         // two pair
            "2c 2d 2h Js Kc 3d 4h",         // trips
            "2c 3d 4h 5s 6c Kd Kh",         // straight beats the pair
            "2h 7h 9h Jh Kh 3d 4c",         // flush
            "2c 2d 2h 9s 9c Kd 4h",         // full house
            "2c 2d 2h 2s 9c Kd 4h",         // quads
            "Ts Js Qs Ks As 3d 4h",         // royal straight flush
        ];
        let scores: Vec<u32> = order.iter().map(|h| seven(&hand(h))).collect();
        // The straight (index 4) is listed between trips and flush; every step must rise.
        for w in scores.windows(2) {
            assert!(w[0] < w[1], "{scores:?}");
        }
    }

    #[test]
    fn wheel_is_the_lowest_straight_and_ace_does_not_wrap() {
        let wheel = seven(&hand("Ac 2d 3h 4s 5c Kd 9h"));
        let six_high = seven(&hand("2c 3d 4h 5s 6c Kd 9h"));
        assert!(wheel < six_high);
        let no_wrap = seven(&hand("Qc Kd Ah 2s 3c 9d 8h"));
        assert!(no_wrap < wheel, "Q-K-A-2-3 is not a straight");
    }

    #[test]
    fn kickers_and_ties() {
        let a = seven(&hand("Ac Kd 9h 9s 2c 3d 4h"));
        let b = seven(&hand("Ac Qd 9h 9s 2c 3d 4h"));
        assert!(a > b);
        // The board plays: equal.
        let x = seven(&hand("2c 2d 2h 2s Ac 3d 4h"));
        let y = seven(&hand("2c 2d 2h 2s Ac 5d 6h"));
        assert_eq!(x, y);
        // Flush plus trips: the flush (5) beats trips.
        let f = seven(&hand("2h 3h 4h 5h 9h 9c 9d"));
        assert_eq!(f >> 20, 5, "a flush, not a straight flush");
    }
}
