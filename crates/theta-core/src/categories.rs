//! Hand categories on a board, for study: what a hand has made (set, top pair with a good
//! kicker, ...) and what it draws to (flush draw, open-ended straight draw, ...), in the
//! spirit of PioSOLVER's and GTO Wizard's hand-class filters (theta's own rules, below).
//!
//! Cards are theta-core's indexes (`rank * 4 + suit`). A hand's made category counts only
//! what its hole cards add: on K77 a hand K5 is top pair (not two pair) and 98 is ace-high's
//! poorer cousin "nothing"; a hand that only plays the board's straight or flush is
//! "nothing" (or ace/king high) too.
//!
//! Made categories, best first:
//! - `straight_flush`, `quads`, `full_house`, `flush`, `straight` (hand better than the board alone);
//! - `set` (pocket pair matching a board card), `trips` (one hole card matching a board pair);
//! - `two_pair` (both hole cards pair two different board cards);
//! - `overpair` (pocket pair above every board card);
//! - `top_pair_top_kicker`, `top_pair_good_kicker`, `top_pair_weak_kicker`: a hole card pairs
//!   the board's highest rank; the kicker is the best rank still unseen (not on the board,
//!   not the pair) for "top", the 2nd or 3rd best for "good", else "weak";
//! - `pocket_below_top` (pocket pair between the top two board ranks);
//! - `middle_pair` (a hole card pairs the second board rank, or a pocket pair between the
//!   second and third);
//! - `weak_pair` (any lower pair);
//! - `ace_high`, `king_high`, `nothing`.
//!
//! Draws (flop and turn only; a hand can have several):
//! - `flush_draw`: four cards of a suit with at least one hole card and no flush yet;
//!   `nut_flush_draw` when a hole card is the best rank of that suit not on the board;
//! - `oesd`: no straight yet and at least two ranks complete a straight that uses a hole card
//!   (open-enders and double gutters); `gutshot`: exactly one such rank;
//! - `combo_draw`: a flush draw with a straight draw;
//! - `backdoor_flush`: on the flop, three cards of a suit with two hole cards (no flush draw);
//! - `overcards`: no pair and both hole cards above the board (flop and turn).

use crate::cards::CardSet;

/// Made-hand categories, best first.
pub const MADE: [&str; 19] = [
    "straight_flush",
    "quads",
    "full_house",
    "flush",
    "straight",
    "set",
    "trips",
    "two_pair",
    "overpair",
    "top_pair_top_kicker",
    "top_pair_good_kicker",
    "top_pair_weak_kicker",
    "pocket_below_top",
    "middle_pair",
    "weak_pair",
    "ace_high",
    "king_high",
    "nothing",
    // Not used by `categorise` (a placeholder so the list ends where the labels do).
    "blocked",
];

/// Readable labels of [`MADE`].
pub const MADE_LABELS: [&str; 19] = [
    "Straight flush",
    "Quads",
    "Full house",
    "Flush",
    "Straight",
    "Set",
    "Trips",
    "Two pair",
    "Overpair",
    "Top pair, top kicker",
    "Top pair, good kicker",
    "Top pair, weak kicker",
    "Pocket pair below top pair",
    "Middle pair",
    "Weak pair",
    "Ace high",
    "King high",
    "Nothing",
    "Blocked",
];

/// Draw flags, in this order (bit i = DRAWS[i]).
pub const DRAWS: [&str; 7] = ["flush_draw", "nut_flush_draw", "oesd", "gutshot", "combo_draw", "backdoor_flush", "overcards"];
pub const DRAW_LABELS: [&str; 7] =
    ["Flush draw", "Nut flush draw", "Open-ended (8+ outs)", "Gutshot", "Combo draw", "Backdoor flush draw", "Overcards"];

pub const FLUSH_DRAW: u8 = 1;
pub const NUT_FLUSH_DRAW: u8 = 2;
pub const OESD: u8 = 4;
pub const GUTSHOT: u8 = 8;
pub const COMBO_DRAW: u8 = 16;
pub const BACKDOOR_FLUSH: u8 = 32;
pub const OVERCARDS: u8 = 64;

/// Coarse groups for a summary (GTO Wizard's simplified view): index into [`GROUPS`].
pub const GROUPS: [&str; 6] = ["Two pair or better", "Overpair / top pair", "Middle and weak pairs", "Draws", "Overcards / high card", "Air"];

/// A hand's category on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Category {
    /// Index into [`MADE`].
    pub made: u8,
    /// Bits of [`DRAWS`].
    pub draws: u8,
}

impl Category {
    pub fn made_name(&self) -> &'static str {
        MADE[self.made as usize]
    }
    pub fn draw_names(&self) -> Vec<&'static str> {
        (0..DRAWS.len()).filter(|i| self.draws & (1 << i) != 0).map(|i| DRAWS[i]).collect()
    }
    /// The coarse group ([`GROUPS`]): made hands first, then draws for hands without a pair.
    pub fn group(&self) -> usize {
        match self.made {
            0..=7 => 0,
            8..=11 => 1,
            12..=14 => 2,
            _ if self.draws & (FLUSH_DRAW | OESD | GUTSHOT) != 0 => 3,
            15 | 16 => 4,
            _ if self.draws & OVERCARDS != 0 => 4,
            _ => 5,
        }
    }
}

#[inline]
fn rank(c: u8) -> u8 {
    c / 4
}
#[inline]
fn suit(c: u8) -> u8 {
    c % 4
}

/// The high card of a straight in a 13-bit rank mask (bit r = rank r, 2 = bit 0), the wheel
/// counting as 5-high (rank 3); None without one.
pub fn straight_high(mask: u16) -> Option<u8> {
    for hi in (4..13u8).rev() {
        let need = 0x1Fu16 << (hi - 4);
        if mask & need == need {
            return Some(hi);
        }
    }
    // A-2-3-4-5
    if mask & 0x100F == 0x100F {
        return Some(3);
    }
    None
}

/// A comparable value of the best five-card hand among 5 to 7 cards: category in the high
/// bits (8 straight flush .. 0 high card), then the ranks that decide ties.
pub fn hand_value(cards: &[u8]) -> u32 {
    let mut counts = [0u8; 13];
    let mut suits = [0u16; 4];
    for &c in cards {
        counts[rank(c) as usize] += 1;
        suits[suit(c) as usize] |= 1 << rank(c);
    }
    let pack = |cat: u32, ranks: &[u8]| -> u32 {
        let mut v = cat;
        for i in 0..5 {
            v = v * 16 + ranks.get(i).map(|&r| r as u32 + 1).unwrap_or(0);
        }
        v
    };
    let top_of = |mask: u16, n: usize| -> Vec<u8> { (0..13u8).rev().filter(|r| mask & (1 << r) != 0).take(n).collect() };
    for &m in &suits {
        if m.count_ones() >= 5 {
            if let Some(hi) = straight_high(m) {
                return pack(8, &[hi]);
            }
        }
    }
    let mut mask = 0u16;
    for r in 0..13 {
        if counts[r] > 0 {
            mask |= 1 << r;
        }
    }
    let by = |n: u8| -> Vec<u8> { (0..13u8).rev().filter(|&r| counts[r as usize] == n).collect() };
    let (quads, trips, pairs) = (by(4), by(3), by(2));
    if let Some(&q) = quads.first() {
        let kick = top_of(mask & !(1 << q), 1);
        return pack(7, &[q, kick[0]]);
    }
    if let Some(&t) = trips.first() {
        // The best pair among another trips or the pairs.
        let mut second: Vec<u8> = trips[1..].iter().chain(pairs.iter()).copied().collect();
        second.sort_unstable_by(|a, b| b.cmp(a));
        if let Some(&p) = second.first() {
            return pack(6, &[t, p]);
        }
    }
    for &m in &suits {
        if m.count_ones() >= 5 {
            return pack(5, &top_of(m, 5));
        }
    }
    if let Some(hi) = straight_high(mask) {
        return pack(4, &[hi]);
    }
    if let Some(&t) = trips.first() {
        let k = top_of(mask & !(1 << t), 2);
        return pack(3, &[t, k[0], k[1]]);
    }
    if pairs.len() >= 2 {
        let (a, b) = (pairs[0], pairs[1]);
        let k = top_of(mask & !(1 << a) & !(1 << b), 1);
        return pack(2, &[a, b, k[0]]);
    }
    if let Some(&p) = pairs.first() {
        let k = top_of(mask & !(1 << p), 3);
        return pack(1, &[p, k[0], k[1], k[2]]);
    }
    pack(0, &top_of(mask, 5))
}

/// The category part of [`hand_value`] (8 straight flush .. 0 high card).
pub fn value_category(v: u32) -> u32 {
    v >> 20
}

/// Ranks that complete a straight using a hole card: ranks r (none made yet) where hole + board
/// + r makes a straight better than board + r alone.
fn straight_outs(board_mask: u16, all_mask: u16) -> u32 {
    if straight_high(all_mask).is_some() {
        return 0;
    }
    let mut n = 0;
    for r in 0..13u8 {
        let b = 1u16 << r;
        if let Some(hi) = straight_high(all_mask | b) {
            if straight_high(board_mask | b).is_none_or(|bh| hi > bh) {
                n += 1;
            }
        }
    }
    n
}

/// The category of `hole` on `board` (3 to 5 cards). Hole and board must not share cards.
pub fn categorise(board: &[u8], hole: (u8, u8)) -> Category {
    let (h1, h2) = hole;
    let mut all: Vec<u8> = board.to_vec();
    all.push(h1);
    all.push(h2);
    let hv = hand_value(&all);
    let bv = if board.len() >= 5 { hand_value(board) } else { 0 };
    let (hc, bc_cat) = (value_category(hv), if board.len() >= 5 { value_category(bv) } else { 0 });

    let mut bcount = [0u8; 13];
    let mut board_mask = 0u16;
    for &c in board {
        bcount[rank(c) as usize] += 1;
        board_mask |= 1 << rank(c);
    }
    let distinct: Vec<u8> = (0..13u8).rev().filter(|&r| bcount[r as usize] > 0).collect();
    let (r1, r2) = (rank(h1).max(rank(h2)), rank(h1).min(rank(h2)));
    let pocket = r1 == r2;

    // Board-only strength of 4-card or 3-card boards for straights/flushes: such boards have none.
    let improves = |cat: u32| -> bool { hc == cat && (board.len() < 5 || bc_cat < cat || hv > bv) };
    let made: u8 = if improves(8) {
        0
    } else if hc == 7 && (bcount.iter().all(|&n| n < 4)) {
        1
    } else if hc == 6 && (board.len() < 5 || bc_cat < 6 || hv > bv) && (bcount[r1 as usize] > 0 || bcount[r2 as usize] > 0 || pocket) {
        2
    } else if improves(5) && (suit(h1) == flush_suit(&all).unwrap_or(9) || suit(h2) == flush_suit(&all).unwrap_or(9)) {
        3
    } else if improves(4) {
        4
    } else if pocket && bcount[r1 as usize] == 1 {
        5
    } else if !pocket && (bcount[r1 as usize] == 2 || bcount[r2 as usize] == 2) && bcount[r1 as usize] < 3 && bcount[r2 as usize] < 3 {
        6
    } else if !pocket && bcount[r1 as usize] == 1 && bcount[r2 as usize] == 1 {
        7
    } else if pocket && bcount[r1 as usize] == 0 {
        if r1 > distinct[0] {
            8
        } else if distinct.len() < 2 || r1 > distinct[1] {
            12
        } else if distinct.len() < 3 || r1 > distinct[2] {
            13
        } else {
            14
        }
    } else if !pocket && (bcount[r1 as usize] == 1 || bcount[r2 as usize] == 1) {
        let (pr, kick) = if bcount[r1 as usize] == 1 { (r1, r2) } else { (r2, r1) };
        if pr == distinct[0] {
            // The kicker among the ranks still unseen, best first.
            let unseen: Vec<u8> = (0..13u8).rev().filter(|&r| r != pr && bcount[r as usize] == 0).collect();
            let pos = unseen.iter().position(|&r| r == kick).unwrap_or(99);
            if pos == 0 {
                9
            } else if pos <= 2 {
                10
            } else {
                11
            }
        } else if distinct.len() >= 2 && pr == distinct[1] {
            13
        } else {
            14
        }
    } else if r1 == 12 {
        15
    } else if r1 == 11 {
        16
    } else {
        17
    };

    let mut draws = 0u8;
    if board.len() < 5 {
        let mut suit_n = [0u8; 4];
        for &c in &all {
            suit_n[suit(c) as usize] += 1;
        }
        let has_flush = suit_n.iter().any(|&n| n >= 5);
        for s in 0..4u8 {
            let hole_n = (suit(h1) == s) as u8 + (suit(h2) == s) as u8;
            if suit_n[s as usize] == 4 && hole_n >= 1 && !has_flush {
                draws |= FLUSH_DRAW;
                // The best rank of the suit not on the board.
                let on_board: u16 = board.iter().filter(|&&c| suit(c) == s).fold(0, |m, &c| m | 1 << rank(c));
                let best = (0..13u8).rev().find(|r| on_board & (1 << r) == 0);
                let mine = [h1, h2].iter().filter(|&&c| suit(c) == s).map(|&c| rank(c)).max();
                if best.is_some() && best == mine {
                    draws |= NUT_FLUSH_DRAW;
                }
            }
            if board.len() == 3 && suit_n[s as usize] == 3 && hole_n == 2 && draws & FLUSH_DRAW == 0 {
                draws |= BACKDOOR_FLUSH;
            }
        }
        let all_mask = board_mask | 1 << r1 | 1 << r2;
        if made > 4 {
            match straight_outs(board_mask, all_mask) {
                0 => {}
                1 => draws |= GUTSHOT,
                _ => draws |= OESD,
            }
        }
        if draws & FLUSH_DRAW != 0 && draws & (OESD | GUTSHOT) != 0 {
            draws |= COMBO_DRAW;
        }
    }
    if board.len() < 5 && made >= 15 && r2 > distinct[0] {
        draws |= OVERCARDS;
    }
    Category { made, draws }
}

fn flush_suit(cards: &[u8]) -> Option<u8> {
    let mut n = [0u8; 4];
    for &c in cards {
        n[suit(c) as usize] += 1;
    }
    (0..4u8).find(|&s| n[s as usize] >= 5)
}

/// Every combo in Pio's (= theta-postflop's) 1326 order: (hi, lo) for hi in 1..52, lo < hi.
pub fn pio_combos() -> Vec<(u8, u8)> {
    let mut v = Vec::with_capacity(1326);
    for hi in 1..52u8 {
        for lo in 0..hi {
            v.push((hi, lo));
        }
    }
    v
}

/// Category of every combo in Pio's order; None where a card is on the board.
pub fn categorise_all(board: &[u8]) -> Vec<Option<Category>> {
    let set: CardSet = board.iter().fold(0, |s, &c| s | 1u64 << c);
    pio_combos()
        .into_iter()
        .map(|(a, b)| if set & (1u64 << a | 1u64 << b) != 0 { None } else { Some(categorise(board, (a, b))) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_card;

    fn cards(s: &str) -> Vec<u8> {
        s.as_bytes().chunks(2).map(|c| parse_card(std::str::from_utf8(c).unwrap()).unwrap()).collect()
    }
    fn cat(board: &str, hand: &str) -> Category {
        let h = cards(hand);
        categorise(&cards(board), (h[0], h[1]))
    }
    fn made(board: &str, hand: &str) -> &'static str {
        cat(board, hand).made_name()
    }

    /// Naive five-card category, for the brute force below.
    fn naive5(c: &[u8]) -> u32 {
        let mut counts = [0u8; 13];
        for &x in c {
            counts[rank(x) as usize] += 1;
        }
        let flush = c.iter().all(|&x| suit(x) == suit(c[0]));
        let mask = c.iter().fold(0u16, |m, &x| m | 1 << rank(x));
        let straight = mask.count_ones() == 5 && straight_high(mask).is_some();
        let mut n: Vec<u8> = counts.iter().copied().filter(|&k| k > 0).collect();
        n.sort_unstable_by(|a, b| b.cmp(a));
        match (straight, flush, n.as_slice()) {
            (true, true, _) => 8,
            (_, _, [4, ..]) => 7,
            (_, _, [3, 2]) => 6,
            (_, true, _) => 5,
            (true, _, _) => 4,
            (_, _, [3, ..]) => 3,
            (_, _, [2, 2, ..]) => 2,
            (_, _, [2, ..]) => 1,
            _ => 0,
        }
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn deal(&mut self, n: usize) -> Vec<u8> {
            let mut out = Vec::new();
            while out.len() < n {
                let c = (self.next() % 52) as u8;
                if !out.contains(&c) {
                    out.push(c);
                }
            }
            out
        }
    }

    /// The category of hand_value equals the best naive five-card category over every subset,
    /// and hand_value orders seven-card hands as theta-core's evaluator does.
    #[test]
    fn hand_value_matches_brute_force_and_the_evaluator() {
        let mut rng = Rng(0x9e3779b97f4a7c15);
        for n in [5usize, 6, 7] {
            for _ in 0..4000 {
                let c = rng.deal(n);
                let mut best = 0;
                for skip in 0..(1u32 << n) {
                    if skip.count_ones() as usize != n - 5 {
                        continue;
                    }
                    let five: Vec<u8> = (0..n).filter(|i| skip & (1 << i) == 0).map(|i| c[i]).collect();
                    best = best.max(naive5(&five));
                }
                assert_eq!(value_category(hand_value(&c)), best, "{c:?}");
            }
        }
        let set = |c: &[u8]| c.iter().fold(0u64, |s, &x| s | 1u64 << x);
        for _ in 0..20000 {
            let a = rng.deal(9);
            let (x, y) = (&a[..7], [&a[..5], &a[7..9]].concat());
            let mine = hand_value(x).cmp(&hand_value(&y));
            let theirs = crate::eval::evaluate(set(x)).cmp(&crate::eval::evaluate(set(&y)));
            assert_eq!(mine, theirs, "{x:?} vs {y:?}");
        }
    }

    #[test]
    fn made_categories_on_sample_boards() {
        let b = "Kh7d2c";
        assert_eq!(made(b, "KsKd"), "set");
        assert_eq!(made(b, "AsAd"), "overpair");
        assert_eq!(made(b, "AsKd"), "top_pair_top_kicker");
        assert_eq!(made(b, "KsQd"), "top_pair_good_kicker");
        assert_eq!(made(b, "KsJd"), "top_pair_good_kicker");
        assert_eq!(made(b, "KsTd"), "top_pair_weak_kicker");
        assert_eq!(made(b, "QsQd"), "pocket_below_top");
        assert_eq!(made(b, "8s7s"), "middle_pair");
        assert_eq!(made(b, "6s6d"), "middle_pair");
        assert_eq!(made(b, "3s3d"), "middle_pair", "between the second and third board ranks");
        assert_eq!(made("Kh7d4c", "3s3d"), "weak_pair");
        assert_eq!(made(b, "As2s"), "weak_pair");
        assert_eq!(made(b, "Ks7s"), "two_pair");
        assert_eq!(made(b, "AsQd"), "ace_high");
        assert_eq!(made(b, "QsJd"), "nothing");
        assert_eq!(made(b, "As3s"), "ace_high");
        // Paired board: the hole cards' share.
        let p = "Kh7d7c";
        assert_eq!(made(p, "AsKd"), "top_pair_top_kicker");
        assert_eq!(made(p, "As7s"), "trips");
        assert_eq!(made(p, "KsKd"), "full_house");
        assert_eq!(made(p, "QsQd"), "pocket_below_top");
        assert_eq!(made(p, "9s8s"), "nothing");
        // Straights and flushes.
        assert_eq!(made("9h8d7c", "JsTs"), "straight");
        assert_eq!(made("9h8h7h", "Ah2h"), "flush");
        assert_eq!(made("9h8h7h", "6h5h"), "straight_flush");
        assert_eq!(made("9h8h7h2h", "AcAd"), "overpair");
        // River: playing the board's straight is not a straight.
        assert_eq!(made("9h8d7c6s5h", "AsAd"), "overpair");
        assert_eq!(made("9h8d7c6s5h", "TsAd"), "straight");
        assert_eq!(made("Ah9h8h7h2h", "KcQd"), "king_high");
        assert_eq!(made("Ah9h8h7h2h", "Kh2d"), "flush");
    }

    #[test]
    fn draws_on_sample_boards() {
        let b = "Kh7h2c";
        let c = cat(b, "AhQh");
        assert!(c.draws & FLUSH_DRAW != 0 && c.draws & NUT_FLUSH_DRAW != 0, "{c:?}");
        assert!(cat(b, "5h4h").draws & FLUSH_DRAW != 0 && cat(b, "5h4h").draws & NUT_FLUSH_DRAW == 0);
        assert!(cat("9h8d2c", "JsTs").draws & OESD != 0);
        assert!(cat("9h8d2c", "JsTs").draws & BACKDOOR_FLUSH == 0);
        assert!(cat("9h8d2c", "Js7s").draws & GUTSHOT != 0);
        assert!(cat("9h8h2c", "JhTh").draws & COMBO_DRAW != 0);
        assert!(cat("9d8c2c", "AsKs").draws & OVERCARDS != 0);
        assert!(cat("9d8c2h", "AcKc").draws & BACKDOOR_FLUSH != 0);
        // Double gutter counts as eight outs.
        assert!(cat("Jd9c5h", "KsTs").draws & GUTSHOT != 0, "K-J-T-9: only a queen");
        assert!(cat("Td8c6h", "Qs9s").draws & OESD != 0, "a double gutter: J and 7");
        assert!(cat("9d7c5h", "Js8s").draws & OESD != 0, "J-9-8-7 . 5: 10 and 6 both complete");
        assert_eq!(cat("9h8d7c6s5h", "AsKs").draws, 0, "no draws on the river");
    }

    /// Draws by brute force: deal every next card and see what it makes.
    #[test]
    fn draws_match_dealing_every_card() {
        let mut rng = Rng(12345);
        for _ in 0..1500 {
            let n = 3 + (rng.next() % 2) as usize;
            let d = rng.deal(n + 2);
            let (board, hole) = (&d[..n], (d[n], d[n + 1]));
            let c = categorise(board, hole);
            let mut all = board.to_vec();
            all.extend([hole.0, hole.1]);
            let used: u64 = all.iter().fold(0, |s, &x| s | 1u64 << x);
            let (mut flush_outs, mut straight_ranks) = (0, 0u16);
            let already_flush = {
                let mut k = [0; 4];
                all.iter().for_each(|&x| k[suit(x) as usize] += 1);
                k.iter().any(|&x| x >= 5)
            };
            let board_mask = board.iter().fold(0u16, |m, &x| m | 1 << rank(x));
            let all_mask = all.iter().fold(0u16, |m, &x| m | 1 << rank(x));
            for x in 0..52u8 {
                if used & (1u64 << x) != 0 {
                    continue;
                }
                let mut next = all.clone();
                next.push(x);
                let mut k = [0; 4];
                next.iter().for_each(|&y| k[suit(y) as usize] += 1);
                let fs = (0..4).find(|&s| k[s] >= 5);
                if let Some(s) = fs {
                    if suit(hole.0) as usize == s || suit(hole.1) as usize == s {
                        flush_outs += 1;
                    }
                }
                let m = all_mask | 1 << rank(x);
                if straight_high(all_mask).is_none() {
                    if let Some(hi) = straight_high(m) {
                        if straight_high(board_mask | 1 << rank(x)).is_none_or(|bh| hi > bh) {
                            straight_ranks |= 1 << rank(x);
                        }
                    }
                }
            }
            let fd = !already_flush && flush_outs >= 1;
            assert_eq!(c.draws & FLUSH_DRAW != 0, fd, "flush draw {board:?} {hole:?}");
            if c.made > 4 {
                let ranks = straight_ranks.count_ones();
                assert_eq!(c.draws & OESD != 0, ranks >= 2, "oesd {board:?} {hole:?}");
                assert_eq!(c.draws & GUTSHOT != 0, ranks == 1, "gutshot {board:?} {hole:?}");
            }
        }
    }

    /// Every combo of sample boards gets exactly one made category consistent with what the
    /// hole cards pair.
    #[test]
    fn every_combo_is_consistent() {
        for b in ["Kh7d2c", "AsKsQs", "8c8d8h", "Jh9h8c7d", "2c3d4h5s6c", "QdQhQsQc2h", "Th9h4h"] {
            let board = cards(b);
            let all = categorise_all(&board);
            assert_eq!(all.iter().filter(|c| c.is_some()).count(), (52 - board.len()) * (51 - board.len()) / 2);
            let top = board.iter().map(|&c| rank(c)).max().unwrap();
            for ((a, z), c) in pio_combos().into_iter().zip(all) {
                let Some(c) = c else { continue };
                let paired_top = (rank(a) == top) != (rank(z) == top) && board.iter().filter(|&&x| rank(x) == top).count() == 1;
                if (9..=11).contains(&c.made) {
                    assert!(paired_top, "{b} {a} {z} {c:?}");
                }
                if c.made == 8 {
                    assert!(rank(a) == rank(z) && rank(a) > top);
                }
            }
        }
    }
}
