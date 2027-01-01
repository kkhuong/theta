//! Hold'em preflop count tables written by `gen_pf_tables` (`0x14014c010`).
//!
//! Plane 0 then plane 1, each 169 by 169 little-endian f64. Class 0 is AA and
//! class 168 is 22. Plane 0 at `[row][col]` counts boards where a column-class
//! combo strictly beats a row-class combo. Plane 1 counts ties. The board loop
//! in that function stores `C(52,5)` records (`0xedf120 / 6`).

use std::io::Write;
use std::path::Path;

use rayon::prelude::*;

use theta_postflop::cards::{all_combos, rank, Card, NUM_COMBOS};
use theta_postflop::eval::eval;

use crate::preflop::pio_class;

/// The hand classes: a table is `N` by `N`.
pub const N: usize = 169;

/// Boards the writer walks. `0xedf120 / 6`.
pub const HOLDEM_BOARDS: u32 = 2_598_960;

/// The cards dealt from, and every combo with its class.
pub struct Deck {
    pub cards: Vec<u8>,
    /// Combo is in the deck when both of its cards are.
    pub live: Vec<bool>,
    pub class: Vec<u16>,
    pub hole: Vec<(Card, Card)>,
}

impl Deck {
    /// The ranks from `min_rank` on: 0, hold'em; 4, short deck.
    pub fn from_rank(min_rank: u8) -> Self {
        let cards: Vec<u8> = (0..52u8).filter(|&c| rank(c) >= min_rank).collect();
        let hole = all_combos();
        let live = hole.iter().map(|&(hi, lo)| rank(hi) >= min_rank && rank(lo) >= min_rank).collect();
        let class: Vec<u16> = (0..NUM_COMBOS)
            .map(|i| pio_class(i) as u16)
            .collect();
        Self {
            cards,
            live,
            class,
            hole,
        }
    }
}

/// What was counted: at `[a * N + b]` the times class `a` beats class `b`, and the times they tie.
pub struct Work {
    pub wins: Vec<u64>,
    pub ties: Vec<u64>,
}

impl Default for Work {
    fn default() -> Self {
        Self::new()
    }
}

impl Work {
    pub fn new() -> Self {
        Self {
            wins: vec![0; N * N],
            ties: vec![0; N * N],
        }
    }

    fn merge(mut self, other: Self) -> Self {
        for (a, b) in self.wins.iter_mut().zip(other.wins) {
            *a += b;
        }
        for (a, b) in self.ties.iter_mut().zip(other.ties) {
            *a += b;
        }
        self
    }
}

/// What [`add_board`] counts in; all 0 between two boards.
pub struct Scratch {
    order: Vec<u16>,
    ranks: Vec<u32>,
    better_total: Vec<u32>,
    better_card: Vec<u32>,
    tie_total: Vec<u32>,
    tie_card: Vec<u32>,
}

impl Default for Scratch {
    fn default() -> Self {
        Self::new()
    }
}

impl Scratch {
    /// Whether it is all 0 again.
    pub fn is_clear(&self) -> bool {
        [&self.better_total, &self.better_card, &self.tie_total, &self.tie_card].iter().all(|counts| counts.iter().all(|&x| x == 0))
    }

    pub fn new() -> Self {
        Self {
            order: Vec::with_capacity(NUM_COMBOS),
            ranks: vec![0; NUM_COMBOS],
            better_total: vec![0; N],
            better_card: vec![0; 52 * N],
            tie_total: vec![0; N],
            tie_card: vec![0; 52 * N],
        }
    }
}

pub fn hand_rank(board: &[u8; 5], hole: (Card, Card)) -> u32 {
    eval(&[
        board[0], board[1], board[2], board[3], board[4], hole.0, hole.1,
    ])
}

/// Add one board into `work`.
pub fn add_board(work: &mut Work, scratch: &mut Scratch, deck: &Deck, board: &[u8; 5]) {
    let blocked = board.iter().fold(0u64, |m, &c| m | (1u64 << c));
    let order = &mut scratch.order;
    order.clear();
    for combo in 0..NUM_COMBOS {
        if !deck.live[combo] {
            continue;
        }
        let (hi, lo) = deck.hole[combo];
        if blocked & (1u64 << hi | 1u64 << lo) != 0 {
            continue;
        }
        scratch.ranks[combo] = hand_rank(board, (hi, lo));
        order.push(combo as u16);
    }
    order.sort_unstable_by(|&a, &b| {
        scratch.ranks[b as usize]
            .cmp(&scratch.ranks[a as usize])
            .then(a.cmp(&b))
    });

    let mut start = 0;
    while start < order.len() {
        let rank = scratch.ranks[order[start] as usize];
        let mut end = start + 1;
        while end < order.len() && scratch.ranks[order[end] as usize] == rank {
            end += 1;
        }
        for &combo in &order[start..end] {
            let class = deck.class[combo as usize] as usize;
            let (hi, lo) = deck.hole[combo as usize];
            scratch.tie_total[class] += 1;
            scratch.tie_card[hi as usize * N + class] += 1;
            scratch.tie_card[lo as usize * N + class] += 1;
        }
        for &combo in &order[start..end] {
            let i = deck.class[combo as usize] as usize;
            let (hi, lo) = deck.hole[combo as usize];
            let hi = hi as usize;
            let lo = lo as usize;
            for j in 0..N {
                let beaters = scratch.better_total[j]
                    - scratch.better_card[hi * N + j]
                    - scratch.better_card[lo * N + j];
                if beaters != 0 {
                    work.wins[j * N + i] += beaters as u64;
                }
                let mut ties = scratch.tie_total[j]
                    - scratch.tie_card[hi * N + j]
                    - scratch.tie_card[lo * N + j];
                if j == i {
                    ties += 1;
                }
                if ties != 0 {
                    work.ties[i * N + j] += ties as u64;
                }
            }
        }
        for &combo in &order[start..end] {
            let class = deck.class[combo as usize] as usize;
            let (hi, lo) = deck.hole[combo as usize];
            scratch.better_total[class] += 1;
            scratch.better_card[hi as usize * N + class] += 1;
            scratch.better_card[lo as usize * N + class] += 1;
            scratch.tie_total[class] = 0;
            scratch.tie_card[hi as usize * N + class] = 0;
            scratch.tie_card[lo as usize * N + class] = 0;
        }
        start = end;
    }
    for &combo in order.iter() {
        let class = deck.class[combo as usize] as usize;
        let (hi, lo) = deck.hole[combo as usize];
        scratch.better_total[class] -= 1;
        scratch.better_card[hi as usize * N + class] -= 1;
        scratch.better_card[lo as usize * N + class] -= 1;
    }
}

/// Every board of the deck. `told(done, all)`: after each three first cards of a board.
pub fn enumerate(deck: &Deck, told: impl Fn(usize, usize) + Sync) -> Work {
    let n = deck.cards.len();
    let mut starts = Vec::new();
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                starts.push((a, b, c));
            }
        }
    }
    let done = std::sync::atomic::AtomicUsize::new(0);
    starts
        .par_iter()
        .fold(Work::new, |mut work, &(a, b, c)| {
            let mut scratch = Scratch::new();
            let n = deck.cards.len();
            for d in c + 1..n {
                for e in d + 1..n {
                    let board = [
                        deck.cards[a],
                        deck.cards[b],
                        deck.cards[c],
                        deck.cards[d],
                        deck.cards[e],
                    ];
                    add_board(&mut work, &mut scratch, deck, &board);
                }
            }
            told(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, starts.len());
            work
        })
        .reduce(Work::new, Work::merge)
}

/// `wins[col * 169 + row]` is the number of times `col` beats `row`.
pub fn file_wins(work: &Work, row: usize, col: usize) -> u64 {
    work.wins[col * N + row]
}

/// Create `path` and write both planes. `fopen` runs before the walk, so a
/// missing directory fails before any board is counted.
pub fn write_holdem(path: &Path) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    write(file, &enumerate(&Deck::from_rank(0), |_, _| {}))
}

/// Both planes of what was counted.
pub fn write(file: std::fs::File, work: &Work) -> std::io::Result<()> {
    let mut file = std::io::BufWriter::new(file);
    let mut plane = vec![0f64; N * N];
    for row in 0..N {
        for col in 0..N {
            plane[row * N + col] = file_wins(work, row, col) as f64;
        }
    }
    for &v in &plane {
        file.write_all(&v.to_le_bytes())?;
    }
    for &v in &work.ties {
        file.write_all(&(v as f64).to_le_bytes())?;
    }
    file.flush()?;
    Ok(())
}
