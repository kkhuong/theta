//! A seven-card evaluator written from the rules of poker, with no data file.
//!
//! Deliberately independent of `theta_core::eval`, which looks hands up in a
//! table taken from HRC: the equity tables generated with this evaluator
//! then confirm that table as well.
//!
//! A hand's value is `category << 26 | major << 13 | minor`, where `major`
//! and `minor` are 13-bit rank masks (or a single rank bit), so that comparing
//! values compares hands.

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

#[cfg(test)]
mod tests {
    use super::*;

    fn value(e: &Evaluator, cards: &str) -> u32 {
        let mut suits = [0u16; 4];
        for card in cards.as_bytes().chunks(2) {
            let rank = "23456789TJQKA".find(card[0] as char).unwrap();
            let suit = "cdhs".find(card[1] as char).unwrap();
            suits[suit] |= 1 << rank;
        }
        e.evaluate(suits)
    }

    #[test]
    fn categories_and_kickers() {
        let e = Evaluator::new();
        let ordered = [
            "7c5d4h3s2cTdJh", // jack high
            "7c6d4h3s2cTdAh", // ace high
            "2c2d4h5s7c9dJh", // pair of twos
            "AcAd4h5s7c9dJh", // pair of aces
            "2c2d3h3s7c9dJh", // twos and threes
            "2c2d3h3s7c7dJh", // sevens and threes, jack kicker
            "2c2d2h5s7c9dJh", // trips
            "Ac2d3h4s5c9dJh", // wheel
            "2c3d4h5s6c9dJh", // six-high straight
            "2c5c7c9cJc3d4h", // flush
            "2c2d2h3s3c9dJh", // twos full of threes
            "2c2d2h3s3c3dJh", // threes full of twos
            "2c2d2h2s3c9dJh", // quads
            "Ac2c3c4c5c9dJh", // steel wheel
            "TcJcQcKcAc9dJh", // royal flush
        ];
        let values: Vec<u32> = ordered.iter().map(|h| value(&e, h)).collect();
        for pair in values.windows(2) {
            assert!(pair[0] < pair[1], "{values:?}");
        }
        // The best five cards decide; the rest is ignored.
        assert_eq!(value(&e, "AcKdQhJsTc2d3h"), value(&e, "AdKhQsJcTd4h5s"));
        assert_eq!(value(&e, "AcAdKhKsQcQd2h"), value(&e, "AhAsKcKdQhJs2c"));
    }
}
