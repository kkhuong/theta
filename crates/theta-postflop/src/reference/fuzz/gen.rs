//! Random boards, ranges and folded ranges.

use super::super::checks::Rng;
use super::model::FoldedRange;

/// Seeds the generator so that neighbouring seeds and different families are unrelated.
pub fn rng(seed: u64, family: u64) -> Rng {
    let mut z = seed
        .wrapping_add(family.wrapping_mul(0xA076_1D64_78BD_642F))
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let mut r = Rng((z ^ (z >> 27)) | 1);
    for _ in 0..4 {
        r.next();
    }
    r
}

/// Card `rank` (0 = deuce) of `suit`.
fn card(rank: usize, suit: usize) -> u8 {
    (rank * 4 + suit) as u8
}

/// A board of `n` cards of one kind; the kind's name.
pub fn board(r: &mut Rng, n: usize) -> (Vec<u8>, &'static str) {
    let kinds = [
        "random",
        "rainbow",
        "two-tone",
        "monotone",
        "paired",
        "trips",
        "connected",
        "low",
        "high",
        "quads",
    ];
    let kind = kinds[r.below(if n >= 4 { kinds.len() } else { kinds.len() - 1 })];
    // By rejection: any board that fits the kind (its flop for the suit kinds).
    loop {
        let mut b: Vec<u8> = vec![];
        let (x, s) = (r.below(9), r.below(4));
        while b.len() < n {
            let c = match kind {
                "monotone" => card(r.below(13), s),
                "connected" => card(x + r.below(5), r.below(4)),
                "low" => card(r.below(6), r.below(4)),
                "high" => card(7 + r.below(6), r.below(4)),
                _ => r.below(52) as u8,
            };
            if !b.contains(&c) {
                b.push(c);
            }
            if kind == "monotone" && b.len() == 3 {
                while b.len() < n {
                    let c = r.below(52) as u8;
                    if !b.contains(&c) {
                        b.push(c);
                    }
                }
            }
        }
        match kind {
            "paired" => b[1] = (b[0] & !3) | ((b[0] & 3) + 1 + r.below(3) as u8) % 4,
            "trips" => {
                b[1] = (b[0] & !3) | ((b[0] & 3) + 1) % 4;
                b[2] = (b[0] & !3) | ((b[0] & 3) + 2) % 4;
            }
            "quads" => {
                for i in 1..4 {
                    b[i] = (b[0] & !3) | ((b[0] & 3) + i as u8) % 4;
                }
            }
            _ => {}
        }
        let mut u = b.clone();
        u.sort_unstable();
        u.dedup();
        let suits = {
            let mut s: Vec<u8> = b[..3].iter().map(|c| c & 3).collect();
            s.sort_unstable();
            s.dedup();
            s.len()
        };
        let ok = u.len() == n
            && match kind {
                "rainbow" => suits == 3,
                "two-tone" => suits == 2,
                _ => true,
            };
        if ok {
            return (b, kind);
        }
    }
}

/// Every combo of a hand class (pair, suited, or with `offsuit` offsuit: 12 combos).
fn class(r: &mut Rng, offsuit: bool) -> Vec<(u8, u8)> {
    let (mut a, mut b) = (r.below(13), r.below(13));
    if a < b && !offsuit {
        (a, b) = (b, a);
    }
    let mut out = vec![];
    for s in 0..4 {
        for t in 0..4 {
            if a == b {
                if s < t {
                    out.push((card(a, s), card(a, t)));
                }
            } else if (a > b) == (s == t) {
                out.push((card(a, s), card(b, t)));
            }
        }
    }
    out
}

const WEIGHTS: [f32; 8] = [1.0, 1.0, 1.0, 0.5, 0.25, 0.9, 0.01, 1e-4];

/// A range of about `size` combos that miss the board (some of its hands may also touch it: they must be dropped).
/// `symmetric`: whole hand classes, so that suits are interchangeable (`offsuit` ones among them).
pub fn range(
    r: &mut Rng,
    board: &[u8],
    size: usize,
    symmetric: bool,
    offsuit: bool,
) -> Vec<(u8, u8, f32)> {
    let mut out: Vec<(u8, u8, f32)> = vec![];
    let live = |out: &Vec<(u8, u8, f32)>| {
        out.iter()
            .filter(|h| !board.contains(&h.0) && !board.contains(&h.1))
            .count()
    };
    let put = |out: &mut Vec<(u8, u8, f32)>, a: u8, b: u8, w: f32| {
        let (a, b) = (a.max(b), a.min(b));
        if !out.iter().any(|h| (h.0, h.1) == (a, b)) {
            out.push((a, b, w));
        }
    };
    while live(&out) < size {
        let w = *r.pick(&WEIGHTS);
        if symmetric {
            // Offsuit classes are 12 combos: keep the range near its size.
            let c = class(r, offsuit);
            if out.is_empty() || live(&out) + c.len() <= size + 4 {
                for (a, b) in c {
                    put(&mut out, a, b, w);
                }
            } else {
                break;
            }
        } else {
            let (a, b) = (r.below(52) as u8, r.below(52) as u8);
            if a != b {
                put(&mut out, a, b, w);
            }
        }
    }
    out
}

/// A folding range of a few hand classes (the engine asks for suit-symmetric ones).
pub fn folded(r: &mut Rng, flop: &[u8]) -> FoldedRange {
    let classes = 3 + r.below(8);
    folded_of(r, flop, classes)
}

/// Seeds from here on are edge cases (`Spec2::edge`, `Spec3::edge`): the kind is the seed modulo `EDGES`.
pub const EDGE: u64 = 1 << 40;
pub const EDGES: u64 = 7;
pub const EDGE_NAMES: [&str; EDGES as usize] =
    ["3 to 7 folded, counted", "4 to 7 folded, sampled", "flop", "ICM extremes", "odd ranges", "0 or 1 iterations", "long, reduced by suits"];

/// Deals sampled for the weights of an edge spot (the product: 4,000,000).
pub const SAMPLES: u64 = 20_000;

/// Ranges at the edges: one combo each, a range the board blocks, ranges that share most cards, a board that plays.
pub fn odd_ranges(r: &mut Rng, board: &mut Vec<u8>, players: usize) -> (Vec<Vec<(u8, u8, f32)>>, &'static str) {
    let n = board.len();
    match r.below(4) {
        0 => ((0..players).map(|_| range(r, board, 1, false, false)[..].iter().copied().filter(|h| !board.contains(&h.0) && !board.contains(&h.1)).collect()).collect(), "one combo each"),
        1 => {
            let mut v: Vec<Vec<(u8, u8, f32)>> = (0..players).map(|_| range(r, board, 3, false, false)).collect();
            let (p, c) = (r.below(players), board[r.below(n)]);
            v[p] = (0..52u8).filter(|x| *x != c).take(5).map(|x| (x.max(c), x.min(c), 1.0)).collect();
            (v, "one range blocked by the board")
        }
        2 => {
            // Hands out of six or seven cards only.
            let mut live: Vec<u8> = vec![];
            while live.len() < 2 * players + 2 {
                let c = r.below(52) as u8;
                if !board.contains(&c) && !live.contains(&c) {
                    live.push(c);
                }
            }
            let v = (0..players)
                .map(|_| {
                    let mut out = vec![];
                    for i in 0..live.len() {
                        for j in 0..i {
                            if r.chance(0.5) {
                                out.push((live[i].max(live[j]), live[i].min(live[j]), *r.pick(&WEIGHTS)));
                            }
                        }
                    }
                    if out.is_empty() {
                        out.push((live[0].max(live[1]), live[0].min(live[1]), 1.0));
                    }
                    out
                })
                .collect();
            (v, "ranges out of the same few cards")
        }
        _ => {
            // Kings four times and an ace: every hand plays the board. Before the river, the four kings.
            *board = vec![44, 45, 46, 47, 48 + r.below(4) as u8];
            board.truncate(n);
            ((0..players).map(|_| range(r, board, 3, false, false)).collect(), "the board plays")
        }
    }
}

pub fn folded_of(r: &mut Rng, flop: &[u8], classes: usize) -> FoldedRange {
    let mut out: FoldedRange = vec![];
    for _ in 0..classes {
        let w = *r.pick(&[1.0f64, 1.0, 0.5, 0.25]);
        for (a, b) in class(r, true) {
            let (a, b) = (a.max(b), a.min(b));
            if !out.iter().any(|h| (h.0, h.1) == (a, b)) {
                out.push((a, b, w));
            }
        }
    }
    let _ = flop;
    out
}

/// `[(a, b, w)]` as the engine's 1326 weights.
pub fn weights(hands: &[(u8, u8, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; 1326];
    for &(a, b, w) in hands {
        v[crate::cards::combo_index(a, b)] = w;
    }
    v
}

/// `AhKh:0.5,...`
pub fn text(hands: &[(u8, u8, f32)]) -> String {
    let c = |x: u8| crate::cards::card_str(x);
    hands
        .iter()
        .map(|&(a, b, w)| {
            if w == 1.0 {
                format!("{}{}", c(a), c(b))
            } else {
                format!("{}{}:{w}", c(a), c(b))
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub fn board_text(b: &[u8]) -> String {
    b.iter().map(|&c| crate::cards::card_str(c)).collect()
}
