//! Refactor phase 1 gate: theta-cards' evaluator against every evaluator theta had before (docs/REFACTOR_2026-12.md).
//! The old evaluators are frozen copies below, unchanged but for their module wrappers.

/// theta-preflop `eval.rs` before phase 1 (HRC class `lv`), reading the seven-card table, whose bytes are checked against the old build.
#[allow(dead_code, clippy::all)]
mod old_core {
    use std::primitive::u64;
    /// One bit per rank for a single suit (every fourth bit of 52).
    const SUIT_MASK: u64 = 0x1_1111_1111_1111;

    /// Per-bucket xor offsets of the perfect hash, indexed by the top six bits of
    /// the 24-bit rank signature.
    const HASH_OFFSETS: [u32; 64] = [
        248844, 344509, 578436, 1006297, 1049810, 1537951, 1627467, 2077693, 2185318, 2557799, 2785929,
        2922336, 3334005, 3411511, 3690340, 4129348, 4333610, 4593825, 4863681, 5008913, 5489331,
        5728048, 5791243, 6279771, 6503942, 6765490, 6822030, 7296176, 7361105, 7762452, 7999853,
        8324112, 8546647, 8844882, 9137396, 9228405, 9648941, 9747526, 10147779, 10344751, 10662433,
        10823273, 11151028, 11441832, 11638513, 11998481, 12240373, 12517381, 12589624, 13082003,
        13144746, 13502680, 13824205, 13924060, 14405355, 14620367, 14845254, 15120896, 15307881,
        15601796, 15922340, 16193284, 16422142, 16715797,
    ];


    #[inline]
    fn table(index: u32) -> i16 {
        let i = index as usize * 2;
        let t = theta_cards::eval::seven_card_table();
        i16::from_le_bytes([t[i], t[i + 1]])
    }

    /// Strength of the best five-card hand in `cards`. Intended for seven cards
    /// (two hole cards plus a full board), which is how HRC uses it.
    #[inline]
    pub fn evaluate(cards: u64) -> i16 {
        // Sum of per-suit rank bits: each rank gets a 4-bit count (0..=4).
        let mut counts: u64 = 0;
        for suit in 0..4 {
            let ranks = (cards >> suit) & SUIT_MASK;
            if ranks.count_ones() >= 5 {
                // Flush: compress the 13 spread rank bits into 13 adjacent bits.
                let r = ranks | (ranks >> 26);
                let r = r | (r >> 13);
                return table(111_541 ^ (r & 8191) as u32);
            }
            counts += ranks;
        }

        let quads = counts & (SUIT_MASK << 2);
        let sig: u32 = if quads != 0 {
            let x = (quads >> 1) | ((counts | (counts >> 1)) & SUIT_MASK);
            let x = x | (x >> 26);
            ((!x & 0x1FF_FFFF) as u32) >> 1
        } else {
            ((counts | (counts >> 26)) & 0xFF_FFFF) as u32
        };
        table(sig ^ HASH_OFFSETS[((sig >> 18) & 63) as usize])
    }
}

/// theta-postflop `eval.rs` before phase 1 (hiros-rs).
#[allow(dead_code, clippy::all)]
mod old_postflop {
    pub type Card = u8;
    fn rank(c: Card) -> u8 { c >> 2 }
    fn suit(c: Card) -> u8 { c & 3 }
    const HIGH: u32 = 0;
    const PAIR: u32 = 1;
    const TWO_PAIR: u32 = 2;
    const TRIPS: u32 = 3;
    const STRAIGHT: u32 = 4;
    const FLUSH: u32 = 5;
    const FULL_HOUSE: u32 = 6;
    const QUADS: u32 = 7;
    const STRAIGHT_FLUSH: u32 = 8;
    /// Highest rank of a straight inside a rank mask (ace may play low).
    fn straight_high(m: u16) -> Option<u32> {
        for h in (4..13).rev() {
            if (m >> (h - 4)) & 0x1F == 0x1F {
                return Some(h as u32);
            }
        }
        if m & 0x100F == 0x100F {
            return Some(3);
        }
        None
    }

    /// Pack the `n` highest ranks of a mask, most significant first, into the low 20 bits.
    fn top_ranks(m: u16, n: usize) -> u32 {
        let mut out = 0u32;
        let mut taken = 0;
        for r in (0..13).rev() {
            if taken == n {
                break;
            }
            if m & (1 << r) != 0 {
                out |= (r as u32) << (16 - 4 * taken);
                taken += 1;
            }
        }
        out
    }

    pub fn eval(cards: &[Card]) -> u32 {
        debug_assert!((5..=7).contains(&cards.len()));
        let mut by_suit = [0u16; 4];
        let mut counts = [0u8; 13];
        let mut all = 0u16;
        for &c in cards {
            let r = rank(c) as usize;
            by_suit[suit(c) as usize] |= 1 << r;
            counts[r] += 1;
            all |= 1 << r;
        }
        // With at most 7 cards a flush can't coexist with quads or a full house.
        for m in by_suit {
            if m.count_ones() >= 5 {
                if let Some(h) = straight_high(m) {
                    return STRAIGHT_FLUSH << 20 | h << 16;
                }
                return FLUSH << 20 | top_ranks(m, 5);
            }
        }
        let (mut quad, mut trips, mut pairs) = (None, [0u32; 2], [0u32; 3]);
        let (mut nt, mut np) = (0, 0);
        for r in (0..13u32).rev() {
            match counts[r as usize] {
                4 => quad = Some(r),
                3 if nt < 2 => {
                    trips[nt] = r;
                    nt += 1;
                }
                2 if np < 3 => {
                    pairs[np] = r;
                    np += 1;
                }
                _ => {}
            }
        }
        if let Some(q) = quad {
            return QUADS << 20 | q << 16 | top_ranks(all & !(1 << q), 1) >> 4;
        }
        if nt >= 1 && (nt >= 2 || np >= 1) {
            let p = if nt >= 2 {
                trips[1].max(if np > 0 { pairs[0] } else { 0 })
            } else {
                pairs[0]
            };
            return FULL_HOUSE << 20 | trips[0] << 16 | p << 12;
        }
        if let Some(h) = straight_high(all) {
            return STRAIGHT << 20 | h << 16;
        }
        if nt == 1 {
            let t = trips[0];
            return TRIPS << 20 | t << 16 | top_ranks(all & !(1 << t), 2) >> 4;
        }
        if np >= 2 {
            let (a, b) = (pairs[0], pairs[1]);
            return TWO_PAIR << 20 | a << 16 | b << 12 | top_ranks(all & !(1 << a) & !(1 << b), 1) >> 8;
        }
        if np == 1 {
            let p = pairs[0];
            return PAIR << 20 | p << 16 | top_ranks(all & !(1 << p), 3) >> 4;
        }
        HIGH << 20 | top_ranks(all, 5)
    }
}

/// theta-multiway `eval.rs` before phase 1 (a copy of theta-postflop's).
#[allow(dead_code, clippy::all)]
mod old_multiway {
    pub type Card = u8;
    fn rank(c: Card) -> u8 { c >> 2 }
    fn suit(c: Card) -> u8 { c & 3 }
    const HIGH: u32 = 0;
    const PAIR: u32 = 1;
    const TWO_PAIR: u32 = 2;
    const TRIPS: u32 = 3;
    const STRAIGHT: u32 = 4;
    const FLUSH: u32 = 5;
    const FULL_HOUSE: u32 = 6;
    const QUADS: u32 = 7;
    const STRAIGHT_FLUSH: u32 = 8;
    /// Highest rank of a straight inside a rank mask (ace may play low).
    fn straight_high(m: u16) -> Option<u32> {
        for h in (4..13).rev() {
            if (m >> (h - 4)) & 0x1F == 0x1F {
                return Some(h as u32);
            }
        }
        if m & 0x100F == 0x100F {
            return Some(3);
        }
        None
    }

    /// Pack the `n` highest ranks of a mask, most significant first, into the low 20 bits.
    fn top_ranks(m: u16, n: usize) -> u32 {
        let mut out = 0u32;
        let mut taken = 0;
        for r in (0..13).rev() {
            if taken == n {
                break;
            }
            if m & (1 << r) != 0 {
                out |= (r as u32) << (16 - 4 * taken);
                taken += 1;
            }
        }
        out
    }

    pub fn eval(cards: &[Card]) -> u32 {
        debug_assert!((5..=7).contains(&cards.len()));
        let mut by_suit = [0u16; 4];
        let mut counts = [0u8; 13];
        let mut all = 0u16;
        for &c in cards {
            let r = rank(c) as usize;
            by_suit[suit(c) as usize] |= 1 << r;
            counts[r] += 1;
            all |= 1 << r;
        }
        // With at most 7 cards a flush can't coexist with quads or a full house.
        for m in by_suit {
            if m.count_ones() >= 5 {
                if let Some(h) = straight_high(m) {
                    return STRAIGHT_FLUSH << 20 | h << 16;
                }
                return FLUSH << 20 | top_ranks(m, 5);
            }
        }
        let (mut quad, mut trips, mut pairs) = (None, [0u32; 2], [0u32; 3]);
        let (mut nt, mut np) = (0, 0);
        for r in (0..13u32).rev() {
            match counts[r as usize] {
                4 => quad = Some(r),
                3 if nt < 2 => {
                    trips[nt] = r;
                    nt += 1;
                }
                2 if np < 3 => {
                    pairs[np] = r;
                    np += 1;
                }
                _ => {}
            }
        }
        if let Some(q) = quad {
            return QUADS << 20 | q << 16 | top_ranks(all & !(1 << q), 1) >> 4;
        }
        if nt >= 1 && (nt >= 2 || np >= 1) {
            let p = if nt >= 2 {
                trips[1].max(if np > 0 { pairs[0] } else { 0 })
            } else {
                pairs[0]
            };
            return FULL_HOUSE << 20 | trips[0] << 16 | p << 12;
        }
        if let Some(h) = straight_high(all) {
            return STRAIGHT << 20 | h << 16;
        }
        if nt == 1 {
            let t = trips[0];
            return TRIPS << 20 | t << 16 | top_ranks(all & !(1 << t), 2) >> 4;
        }
        if np >= 2 {
            let (a, b) = (pairs[0], pairs[1]);
            return TWO_PAIR << 20 | a << 16 | b << 12 | top_ranks(all & !(1 << a) & !(1 << b), 1) >> 8;
        }
        if np == 1 {
            let p = pairs[0];
            return PAIR << 20 | p << 16 | top_ranks(all & !(1 << p), 3) >> 4;
        }
        HIGH << 20 | top_ranks(all, 5)
    }
}

/// theta-data `eval.rs` before phase 1 (independent, from the rules of poker).
#[allow(dead_code, clippy::all)]
mod old_data {

    const HIGH_CARD: u32 = 0;
    const PAIR: u32 = 1;
    const TWO_PAIR: u32 = 2;
    const TRIPS: u32 = 3;
    const STRAIGHT: u32 = 4;
    const FLUSH: u32 = 5;
    const FULL_HOUSE: u32 = 6;
    const QUADS: u32 = 7;
    const STRAIGHT_FLUSH: u32 = 8;

    pub struct Evaluator {
        /// For a 13-bit rank mask: the bit of the highest card of the best straight, or 0.
        straight: Vec<u16>,
        /// The mask reduced to its highest 1, 2, 3 and 5 bits.
        top: [Vec<u16>; 6],
    }

    fn keep_top(mask: u16, n: u32) -> u16 {
        let mut m = mask;
        while m.count_ones() > n {
            m &= m - 1; // drop the lowest bit
        }
        m
    }

    impl Evaluator {
        pub fn new() -> Self {
            let mut straight = vec![0u16; 8192];
            for (mask, slot) in straight.iter_mut().enumerate() {
                let mask = mask as u16;
                for high in (3..13).rev() {
                    // Five consecutive ranks ending at `high`; the wheel (A-5) uses the ace as low.
                    let run: u16 = if high == 3 { 0b1_0000_0000_1111 } else { 0b11111 << (high - 4) };
                    if mask & run == run {
                        *slot = 1 << high;
                        break;
                    }
                }
            }
            let top = std::array::from_fn(|n| (0..8192u16).map(|m| keep_top(m, n as u32)).collect());
            Evaluator { straight, top }
        }

        /// Value of the best five-card hand among the cards given as one 13-bit rank mask per suit.
        #[inline]
        pub fn evaluate(&self, suits: [u16; 4]) -> u32 {
            let [a, b, c, d] = suits;
            for s in suits {
                if s.count_ones() >= 5 {
                    let high = self.straight[s as usize];
                    return if high != 0 {
                        STRAIGHT_FLUSH << 26 | (high as u32) << 13
                    } else {
                        FLUSH << 26 | (self.top[5][s as usize] as u32) << 13
                    };
                }
            }
            let any = a | b | c | d;
            let four = a & b & c & d;
            if four != 0 {
                let kicker = self.top[1][(any & !four) as usize];
                return QUADS << 26 | (four as u32) << 13 | kicker as u32;
            }
            let three = (a & b & c) | (a & b & d) | (a & c & d) | (b & c & d);
            let two = (a & b) | (a & c) | (a & d) | (b & c) | (b & d) | (c & d);
            if three != 0 {
                let trips = self.top[1][three as usize];
                let pair = self.top[1][(two & !trips) as usize];
                if pair != 0 {
                    return FULL_HOUSE << 26 | (trips as u32) << 13 | pair as u32;
                }
            }
            let high = self.straight[any as usize];
            if high != 0 {
                return STRAIGHT << 26 | (high as u32) << 13;
            }
            if three != 0 {
                let kickers = self.top[2][(any & !three) as usize];
                return TRIPS << 26 | (three as u32) << 13 | kickers as u32;
            }
            match two.count_ones() {
                0 => HIGH_CARD << 26 | (self.top[5][any as usize] as u32) << 13,
                1 => PAIR << 26 | (two as u32) << 13 | self.top[3][(any & !two) as usize] as u32,
                _ => {
                    let pairs = self.top[2][two as usize];
                    TWO_PAIR << 26 | (pairs as u32) << 13 | self.top[1][(any & !pairs) as usize] as u32
                }
            }
        }
    }
}

/// theta-preflop `categories.rs` `hand_value` before phase 1.
#[allow(dead_code, clippy::all)]
mod old_categories {
    fn rank(c: u8) -> u8 { c / 4 }
    fn suit(c: u8) -> u8 { c % 4 }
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
}

/// theta-upi `pio_cats.rs` evaluators before phase 1 (Pio's category words, nibble 24 = category).
#[allow(dead_code, clippy::all)]
mod old_pio {
    use std::sync::OnceLock;
    pub type Card = u8;
    struct Tables {
        pop: Vec<u8>,
        top: Vec<u8>,
        pack: Vec<u32>,
        straight: Vec<u32>,
    }

    fn tables() -> &'static Tables {
        static T: OnceLock<Tables> = OnceLock::new();
        T.get_or_init(build_tables)
    }

    fn build_tables() -> Tables {
        let n = 8192;
        let mut pop = vec![0u8; n];
        let mut top = vec![0u8; n];
        let mut pack = vec![0u32; n];
        let mut straight = vec![0u32; n];
        for mask in 1..n {
            let mut count = 0u8;
            let mut packed = 0u32;
            for rank in (0..=12).rev() {
                if mask & (1 << rank) != 0 {
                    count += 1;
                    if count < 6 {
                        packed = packed * 16 + rank as u32;
                        if count == 1 {
                            top[mask] = rank as u8;
                        }
                    }
                }
            }
            pop[mask] = count;
            pack[mask] = packed;
        }
        let mut s = 0x1f00u32;
        for _ in 0..9 {
            let value = (top[s as usize] as u32) << 16 | 0x400_0000;
            let mut e1 = 0x1000u32;
            for _ in 0..13 {
                let base = s | e1;
                let mut e2 = 0x1000u32;
                for _ in 0..13 {
                    let idx = (base | e2) as usize;
                    if straight[idx] == 0 {
                        straight[idx] = value;
                    }
                    e2 >>= 1;
                }
                e1 >>= 1;
            }
            s >>= 1;
        }
        let wheel = [
            0x100f, 0x180f, 0x140f, 0x120f, 0x110f, 0x108f, 0x104f, 0x102f, 0x101f,
        ];
        let mut extra = 0x1000u32;
        for _ in 0..13 {
            for m in wheel {
                let idx = (extra | m) as usize;
                if straight[idx] == 0 {
                    straight[idx] = 0x403_0000;
                }
            }
            extra >>= 1;
        }
        Tables {
            pop,
            top,
            pack,
            straight,
        }
    }

    #[inline]
    fn bit(c: Card) -> u64 {
        let rank = (c >> 2) as u32;
        let suit = (c & 3) as u32;
        1u64 << (suit * 16 + rank)
    }

    pub fn lanes_of(cards: &[Card]) -> u64 {
        let mut lanes = 0u64;
        for &c in cards {
            lanes |= bit(c);
        }
        lanes
    }

    struct Split {
        l0: u16,
        l1: u16,
        l2: u16,
        l3: u16,
        orr: u16,
    }

    fn split(lanes: u64) -> Split {
        let l0 = lanes as u16;
        let l1 = (lanes >> 16) as u16;
        let l2 = (lanes >> 32) as u16;
        let l3 = (lanes >> 48) as u16;
        Split {
            l0,
            l1,
            l2,
            l3,
            orr: l0 | l1 | l2 | l3,
        }
    }

    fn pop_of(mask: u16) -> u8 {
        tables().pop[mask as usize]
    }

    fn top_of(mask: u16) -> u32 {
        tables().top[mask as usize] as u32
    }

    fn pack_of(mask: u16) -> u32 {
        tables().pack[mask as usize]
    }

    fn straight_of(mask: u16) -> u32 {
        tables().straight[mask as usize]
    }

    /// Continue while the running suit-popcount stays at or under `sparse`.
    /// The first suit whose own popcount is above 4 is the flush. A suit that
    /// pushes the sum past `sparse` with popcount 1..=4 means there is no flush.
    /// If the first three suits stay sparse, the flush is the fourth suit.
    fn flush_suit(lanes: u64, sparse: i32) -> Option<u16> {
        let mut sum = 0i32;
        for shift in [0u32, 16, 32] {
            let suit = ((lanes >> shift) & 0xffff) as u16;
            let p = pop_of(suit) as i32;
            sum += p;
            if sum <= sparse {
                continue;
            }
            if p > 4 {
                return Some(suit);
            }
            return None;
        }
        Some(((lanes >> 48) & 0xffff) as u16)
    }

    fn flush_value(suit: u16) -> u32 {
        let s = straight_of(suit);
        if s == 0 {
            pack_of(suit) | 0x500_0000
        } else {
            s + 0x400_0000
        }
    }

    pub fn eval5(lanes: u64) -> u32 {
        let s = split(lanes);
        let pc = pop_of(s.orr);
        if pc == 4 {
            let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
            return top_of(s.orr ^ xor) << 16 | pack_of(xor) << 4 | 0x100_0000;
        }
        if pc < 5 {
            if pc == 2 {
                let and01 = s.l0 & s.l1;
                if s.l3 & s.l2 & and01 == 0 {
                    let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
                    return top_of(s.orr ^ xor) << 12 | top_of(xor) << 16 | 0x600_0000;
                }
                return top_of(s.orr ^ and01) << 12 | top_of(and01) << 16 | 0x700_0000;
            }
            if pc != 3 {
                return 0;
            }
            let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
            if xor != s.orr {
                return pack_of(s.orr ^ xor) << 12 | top_of(xor) << 8 | 0x200_0000;
            }
            let trip = first_nonzero([s.l0 & s.l1, s.l0 & s.l2, s.l1 & s.l2]);
            return pack_of(s.orr ^ trip) << 8 | top_of(trip) << 16 | 0x300_0000;
        }
        if pc != 5 {
            return 0;
        }
        if let Some(suit) = flush_suit(lanes, 0) {
            return flush_value(suit);
        }
        let st = straight_of(s.orr);
        if st == 0 {
            pack_of(s.orr)
        } else {
            st
        }
    }

    pub fn eval6(lanes: u64) -> u32 {
        let s = split(lanes);
        let pc = pop_of(s.orr);
        let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
        match pc {
            0 | 1 => 0,
            2 => {
                if pop_of(xor) == 0 {
                    let quad = s.l0 & s.l1 & s.l2 & s.l3;
                    0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
                } else {
                    0x600_0000 | pack_of(xor) << 12
                }
            }
            3 => {
                if xor == 0 {
                    0x200_0000 | pack_of(s.orr) << 8
                } else if s.l0 & s.l1 & s.l2 & s.l3 != 0 {
                    let quad = s.l0 & s.l1 & s.l2 & s.l3;
                    0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
                } else {
                    let trips = first_nonzero([
                        s.l0 & s.l1 & s.l2,
                        s.l0 & s.l1 & s.l3,
                        if s.l0 & s.l2 & s.l3 != 0 {
                            s.l0 & s.l2 & s.l3
                        } else {
                            s.l1 & s.l2 & s.l3
                        },
                    ]);
                    let pair = xor ^ s.orr;
                    0x600_0000 | top_of(trips) << 16 | top_of(pair) << 12
                }
            }
            4 => {
                if xor == s.orr {
                    let trip = if s.l0 & s.l1 != 0 {
                        s.l0 & s.l1
                    } else {
                        s.l2 & s.l3
                    };
                    let kickers = (pack_of(s.orr ^ trip) << 4) & !0xff;
                    0x300_0000 | top_of(trip) << 16 | kickers
                } else {
                    0x200_0000 | pack_of(s.orr ^ xor) << 12 | top_of(xor) << 8
                }
            }
            5 => {
                if let Some(suit) = flush_suit(lanes, 1) {
                    return flush_value(suit);
                }
                let st = straight_of(s.orr);
                if st != 0 {
                    return st;
                }
                let kickers = pack_of(xor) & !0xf;
                top_of(s.orr ^ xor) << 16 | kickers | 0x100_0000
            }
            6 => {
                if let Some(suit) = flush_suit(lanes, 1) {
                    return flush_value(suit);
                }
                let st = straight_of(s.orr);
                if st != 0 {
                    st
                } else {
                    pack_of(s.orr)
                }
            }
            _ => 0,
        }
    }

    pub fn eval7(lanes: u64) -> u32 {
        let s = split(lanes);
        let pc = pop_of(s.orr);
        if pc > 7 {
            return 0;
        }
        let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
        match pc {
            2 => {
                let quad = s.l0 & s.l1 & s.l2 & s.l3;
                0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
            }
            3 => {
                if pop_of(xor) == 3 {
                    let both = first_pop2([
                        s.l0 & s.l1,
                        s.l0 & s.l2,
                        s.l0 & s.l3,
                        s.l1 & s.l2,
                        s.l1 & s.l3,
                        s.l2 & s.l3,
                    ]);
                    0x600_0000 | pack_of(both) << 12
                } else if (s.l0 & s.l1) & (s.l2 & s.l3) != 0 {
                    let quad = (s.l0 & s.l1) & (s.l2 & s.l3);
                    0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
                } else {
                    0x600_0000 | top_of(xor) << 16 | top_of(s.orr ^ xor) << 12
                }
            }
            4 => {
                if pop_of(xor) == 1 {
                    let pairs = s.orr ^ xor;
                    let packed = pack_of(pairs);
                    let low = packed & 0xf;
                    let mixed = xor | (1u16 << low);
                    let kicker = top_of(mixed);
                    let high = (packed & !0xf) | kicker;
                    0x200_0000 | high << 8
                } else if (s.l0 & s.l1) & (s.l2 & s.l3) != 0 {
                    let quad = (s.l0 & s.l1) & (s.l2 & s.l3);
                    0x700_0000 | top_of(quad) << 16 | top_of(xor) << 12
                } else {
                    let pair_bits = xor ^ s.orr;
                    let mut trips = (s.l0 & s.l1) & !pair_bits;
                    if trips == 0 {
                        trips = (s.l2 & s.l3) & !pair_bits;
                    }
                    0x600_0000 | top_of(trips) << 16 | top_of(pair_bits) << 12
                }
            }
            5 => {
                if let Some(suit) = flush_suit(lanes, 2) {
                    return flush_value(suit);
                }
                let st = straight_of(s.orr);
                if st != 0 {
                    return st;
                }
                if pop_of(xor) == 5 {
                    let mut trips = s.l0 & s.l1;
                    if trips == 0 {
                        trips = s.l2 & s.l3;
                    }
                    let rest = xor ^ trips;
                    0x300_0000 | top_of(trips) << 16 | (pack_of(rest) & !0xff)
                } else {
                    0x200_0000 | top_of(xor) << 8 | pack_of(s.orr ^ xor) << 12
                }
            }
            6 => {
                if let Some(suit) = flush_suit(lanes, 2) {
                    return flush_value(suit);
                }
                let st = straight_of(s.orr);
                if st != 0 {
                    return st;
                }
                let kickers = ((pack_of(xor) as i32) >> 4) as u32 & !0xf;
                0x100_0000 | top_of(s.orr ^ xor) << 16 | kickers
            }
            7 => {
                if let Some(suit) = flush_suit(lanes, 2) {
                    return flush_value(suit);
                }
                let st = straight_of(s.orr);
                if st != 0 {
                    st
                } else {
                    pack_of(s.orr)
                }
            }
            _ => 0,
        }
    }

    fn first_nonzero(masks: [u16; 3]) -> u16 {
        for m in masks {
            if m != 0 {
                return m;
            }
        }
        0
    }

    fn first_pop2(masks: [u16; 6]) -> u16 {
        for m in masks.iter().take(5) {
            if pop_of(*m) == 2 {
                return *m;
            }
        }
        masks[5]
    }
}


// ------------------------------------------------------------------------------------------------
// The check.
//
// For every hand (all 2,598,960 five-card, 20,358,520 six-card and 133,784,560 seven-card hands in the
// exhaustive run; a random sample in the normal suite) theta-cards' evaluator gives a strength. Each old
// evaluator must agree with it:
// - theta-preflop's (seven cards): the same strength, bit for bit (the same code over a table whose bytes are
//   checked against the table the old build generated);
// - theta-postflop's and theta-multiway's (five to seven cards): the same packed value, bit for bit;
// - Pio's category words of theta-upi's `pio_cats` (five to seven cards): the packed value with the category
//   moved from bit 20 to bit 24, bit for bit;
// - theta-data's (seven cards), theta-preflop's `categories::hand_value` (five to seven cards on one scale) and
//   Pio's category words of theta-upi's `pio_cats` (per number of cards): one value per strength (no two hands
//   of one strength differ), values strictly increasing with the strength (the same order, ties included),
//   and the same category.
//
// Exhaustive: `scripts/eval-exhaustive.sh` (or `cargo test --release -p theta-cards --test eval_exhaustive --
// --ignored`).

use std::sync::atomic::{AtomicUsize, Ordering};
use theta_cards::eval::{evaluate, evaluate_n, packed, strength_category};

/// SHA-256 of `lookup7card.dat` as theta-preflop's build script generated it before phase 1 (origin/main e6332ce).
const OLD_TABLE_SHA256: &str = "98cdcde01f39f77432c3f4dfaba842c31d6592d200218439a01ce77fde381a8e";

const NONE: u64 = u64::MAX;

/// Values of one order-only evaluator, indexed by strength.
struct Seen {
    name: &'static str,
    map: Vec<u64>,
    conflicts: u64,
    first: Option<String>,
}

impl Seen {
    fn new(name: &'static str) -> Seen {
        Seen { name, map: vec![NONE; 7463], conflicts: 0, first: None }
    }

    #[inline]
    fn see(&mut self, strength: i16, value: u64, set: u64) {
        let slot = &mut self.map[strength as usize];
        if *slot == NONE {
            *slot = value;
        } else if *slot != value {
            self.conflicts += 1;
            if self.first.is_none() {
                self.first = Some(format!("{}: hand {set:#x} strength {strength} value {value:#x}, earlier {:#x}", self.name, *slot));
            }
        }
    }

    fn merge(&mut self, other: &Seen) {
        self.conflicts += other.conflicts;
        if self.first.is_none() {
            self.first.clone_from(&other.first);
        }
        for s in 1..7463 {
            let v = other.map[s];
            if v == NONE {
                continue;
            }
            if self.map[s] == NONE {
                self.map[s] = v;
            } else if self.map[s] != v {
                self.conflicts += 1;
                if self.first.is_none() {
                    self.first = Some(format!("{}: strength {s} values {v:#x} and {:#x}", self.name, self.map[s]));
                }
            }
        }
    }

    /// The order and the categories; returns the number of strengths seen.
    fn verify(&self, category: impl Fn(u64) -> u32) -> usize {
        assert_eq!(self.conflicts, 0, "{}", self.first.clone().unwrap_or_default());
        let mut last: Option<(usize, u64)> = None;
        let mut n = 0;
        for s in 1..7463 {
            let v = self.map[s];
            if v == NONE {
                continue;
            }
            n += 1;
            assert_eq!(category(v), strength_category(s as i16), "{}: category of strength {s} (value {v:#x})", self.name);
            if let Some((ls, lv)) = last {
                assert!(v > lv, "{}: strength {ls} -> {lv:#x}, {s} -> {v:#x}: not the same order", self.name);
            }
            last = Some((s, v));
        }
        n
    }
}

struct State {
    data: Seen,
    categories: Seen,
    pio: [Seen; 3],
    data_eval: old_data::Evaluator,
    hands: [u64; 8],
    bad: Vec<String>,
}

impl State {
    fn new() -> State {
        State {
            data: Seen::new("theta-data"),
            categories: Seen::new("categories::hand_value"),
            pio: [Seen::new("pio eval5"), Seen::new("pio eval6"), Seen::new("pio eval7")],
            data_eval: old_data::Evaluator::new(),
            hands: [0; 8],
            bad: Vec::new(),
        }
    }

    fn fail(&mut self, msg: String) {
        if self.bad.len() < 10 {
            self.bad.push(msg);
        }
    }

    #[inline]
    fn check(&mut self, cards: &[u8]) {
        let n = cards.len();
        self.hands[n] += 1;
        let set = cards.iter().fold(0u64, |m, &c| m | 1 << c);
        let s = evaluate_n(set);
        if n == 7 {
            let fast = evaluate(set);
            let old = old_core::evaluate(set);
            if fast != s || old != s {
                self.fail(format!("{cards:?}: evaluate {fast}, evaluate_n {s}, old theta-preflop {old}"));
            }
            let mut suits = [0u16; 4];
            for &c in cards {
                suits[(c & 3) as usize] |= 1 << (c >> 2);
            }
            let v = self.data_eval.evaluate(suits) as u64;
            self.data.see(s, v, set);
        }
        let p = packed(s);
        let (pf, mw) = (old_postflop::eval(cards), old_multiway::eval(cards));
        if pf != p || mw != p {
            self.fail(format!("{cards:?}: packed {p:#x}, old theta-postflop {pf:#x}, old theta-multiway {mw:#x}"));
        }
        self.categories.see(s, old_categories::hand_value(cards) as u64, set);
        let lanes = old_pio::lanes_of(cards);
        let word = match n {
            5 => old_pio::eval5(lanes),
            6 => old_pio::eval6(lanes),
            _ => old_pio::eval7(lanes),
        };
        self.pio[n - 5].see(s, word as u64, set);
        // Pio's word is the packed value with the category moved to bit 24 (theta-upi's `pio_cats` uses this view).
        if word != (p >> 20) << 24 | (p & 0xF_FFFF) {
            self.fail(format!("{cards:?}: Pio word {word:#x}, packed {p:#x}"));
        }
    }

    fn merge(&mut self, o: &State) {
        self.data.merge(&o.data);
        self.categories.merge(&o.categories);
        for k in 0..3 {
            self.pio[k].merge(&o.pio[k]);
        }
        for k in 0..8 {
            self.hands[k] += o.hands[k];
        }
        for b in &o.bad {
            self.fail(b.clone());
        }
    }
}

fn subsets(from: u8, left: usize, cards: &mut Vec<u8>, st: &mut State) {
    if left == 0 {
        st.check(cards);
        return;
    }
    for c in (left as u8 - 1)..from {
        cards.push(c);
        subsets(c, left - 1, cards, st);
        cards.pop();
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Every hand of 5, 6 and 7 cards, split by its two highest cards over every core.
fn exhaustive() -> State {
    let tasks: Vec<(u8, u8)> = (0..52u8).rev().flat_map(|a| (0..a).rev().map(move |b| (a, b))).collect();
    let next = AtomicUsize::new(0);
    let parts: Vec<State> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads())
            .map(|_| {
                scope.spawn(|| {
                    let mut st = State::new();
                    let mut cards = Vec::with_capacity(7);
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(a, b)) = tasks.get(i) else { break };
                        for n in 5..=7 {
                            cards.clear();
                            cards.extend([a, b]);
                            if b as usize >= n - 2 {
                                subsets(b, n - 2, &mut cards, &mut st);
                            }
                        }
                    }
                    st
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut all = State::new();
    for p in &parts {
        all.merge(p);
    }
    all
}

fn sampled(per_count: usize) -> State {
    let mut st = State::new();
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut cards = Vec::with_capacity(7);
    for n in 5..=7 {
        for _ in 0..per_count {
            cards.clear();
            let mut set = 0u64;
            while cards.len() < n {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let c = ((x >> 33) % 52) as u8;
                if set & 1 << c == 0 {
                    set |= 1 << c;
                    cards.push(c);
                }
            }
            st.check(&cards);
        }
    }
    st
}

fn verify(st: &State) -> String {
    assert!(st.bad.is_empty(), "bit-for-bit differences:\n{}", st.bad.join("\n"));
    let data = st.data.verify(|v| (v >> 26) as u32);
    let cats = st.categories.verify(|v| (v >> 20) as u32);
    let pio: Vec<usize> = st.pio.iter().map(|p| p.verify(|v| ((v >> 24) & 0xf) as u32)).collect();
    format!(
        "hands 5/6/7: {}/{}/{}; strengths seen: theta-data {data}, hand_value {cats}, pio 5/6/7 {pio:?}",
        st.hands[5], st.hands[6], st.hands[7]
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn seven_card_table_is_the_old_one() {
    assert_eq!(sha256_hex(theta_cards::eval::seven_card_table()), OLD_TABLE_SHA256);
}

/// The normal suite: 300,000 random hands of each size.
#[test]
fn old_evaluators_agree_on_a_sample() {
    let st = sampled(300_000);
    println!("{}", verify(&st));
}

/// Every hand (about 157 million): run by `scripts/eval-exhaustive.sh`.
#[test]
#[ignore]
fn old_evaluators_agree_on_every_hand() {
    assert_eq!(sha256_hex(theta_cards::eval::seven_card_table()), OLD_TABLE_SHA256);
    let t = std::time::Instant::now();
    let st = exhaustive();
    assert_eq!(st.hands[5], 2_598_960);
    assert_eq!(st.hands[6], 20_358_520);
    assert_eq!(st.hands[7], 133_784_560);
    let summary = verify(&st);
    println!("{summary}; {:.1} s on {} threads", t.elapsed().as_secs_f64(), threads());
    // Seven cards reach 4,824 of the 7,462 strengths.
    assert_eq!(st.data.map.iter().filter(|&&v| v != NONE).count(), 4824, "seven-card strengths");
}

/// Speed of each evaluator on one thread, nanoseconds per hand over the same 4 million random hands of each
/// size (run by `scripts/eval-exhaustive.sh`, under the benchmark lock).
#[test]
#[ignore]
fn speed_of_each_evaluator() {
    use std::hint::black_box;
    use std::time::Instant;
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut deal = |n: usize| -> Vec<(u64, [u8; 7])> {
        (0..4_000_000)
            .map(|_| {
                let mut cards = [0u8; 7];
                let mut set = 0u64;
                let mut k = 0;
                while k < n {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let c = ((x >> 33) % 52) as u8;
                    if set & 1 << c == 0 {
                        set |= 1 << c;
                        cards[k] = c;
                        k += 1;
                    }
                }
                (set, cards)
            })
            .collect()
    };
    let data = old_data::Evaluator::new();
    let mut lines = Vec::new();
    for n in [7usize, 6, 5] {
        let hands = deal(n);
        let mut time = |name: &str, f: &dyn Fn(u64, &[u8]) -> u64| {
            let t = Instant::now();
            let mut sum = 0u64;
            for (set, cards) in &hands {
                sum = sum.wrapping_add(f(black_box(*set), black_box(&cards[..n])));
            }
            black_box(sum);
            lines.push(format!("{n} cards  {name:<40} {:6.2} ns", t.elapsed().as_nanos() as f64 / hands.len() as f64));
        };
        if n == 7 {
            time("theta-cards evaluate (CardSet)", &|s, _| evaluate(s) as u64);
            time("old theta-preflop evaluate (CardSet)", &|s, _| old_core::evaluate(s) as u64);
            time("old theta-data Evaluator (suit masks)", &|_, c| {
                let mut suits = [0u16; 4];
                for &x in c {
                    suits[(x & 3) as usize] |= 1 << (x >> 2);
                }
                data.evaluate(suits) as u64
            });
        }
        time("theta-cards evaluate_n (CardSet)", &|s, _| evaluate_n(s) as u64);
        time("theta-cards eval (slice, packed)", &|_, c| theta_cards::eval::eval(c) as u64);
        time("old theta-postflop eval (slice)", &|_, c| old_postflop::eval(c) as u64);
        time("old categories::hand_value (slice)", &|_, c| old_categories::hand_value(c) as u64);
        time("old pio_cats eval5/6/7 (lanes)", &|_, c| {
            let lanes = old_pio::lanes_of(c);
            (match c.len() {
                5 => old_pio::eval5(lanes),
                6 => old_pio::eval6(lanes),
                _ => old_pio::eval7(lanes),
            }) as u64
        });
    }
    println!("{}", lines.join("\n"));
}
