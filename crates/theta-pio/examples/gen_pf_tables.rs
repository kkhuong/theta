//! Enumerate the two 169 by 169 preflop count tables.
//!
//! `gen_pf_tables` writes this file: plane 0 then plane 1, each 169 by 169
//! little-endian f64, class id 0 (AA) through 168 (22). A cell counts ordered
//! pairs of disjoint combos of those classes, over every 5-card board dealt
//! from the cards still in the deck. Plane 0 at `[row][col]` is a strict win
//! for the column class against the row class. Plane 1 is a tie. The task
//! adds that loss into row `hero * 169 + villain`. The short-deck file is the
//! same shape on ranks six through ace; its win/tie split also treats
//! A-6-7-8-9 as a straight, so only the totals are compared here.
//!
//! `cargo run --release -p theta-pio --example gen_pf_tables -- check <6plus.dat>`
//! `cargo run --release -p theta-pio --example gen_pf_tables -- write <pf_tables.dat>`

use std::env;
use std::fs::File;
use std::io::Write;
use std::time::Instant;

use rayon::prelude::*;
use theta_postflop::cards::{rank, suit, Card, NUM_COMBOS};
use theta_postflop::eval::eval;

const N: usize = 169;

/// A 1 selects `w * w + 2 * b` as the suited class. Same table as `pio_class`.
const SUITED_IS_BASE: [&[u8]; 12] = [
    &[1],
    &[1, 0],
    &[1, 0, 0],
    &[0, 1, 1, 1],
    &[0, 1, 1, 1, 1],
    &[1, 1, 1, 1, 0, 0],
    &[0, 1, 1, 1, 0, 1, 0],
    &[0, 1, 1, 1, 0, 0, 0, 0],
    &[0, 1, 1, 1, 0, 1, 0, 1, 0],
    &[0, 1, 1, 1, 0, 1, 0, 1, 0, 0],
    &[1, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0],
    &[1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
];

fn pio_class(combo: usize, cards: &[(Card, Card)]) -> usize {
    let (hi, lo) = cards[combo];
    let a = 12 - rank(hi) as usize;
    let b = 12 - rank(lo) as usize;
    let (better, worse) = if a < b { (a, b) } else { (b, a) };
    if better == worse {
        return better * (better + 2);
    }
    let base = worse * worse + 2 * better;
    let suited = suit(hi) == suit(lo);
    let take_base = SUITED_IS_BASE[worse - 1][better] == 1;
    if suited == take_base {
        base
    } else {
        base + 1
    }
}

struct Deck {
    cards: Vec<u8>,
    /// Combo is in the deck when both of its cards are.
    live: Vec<bool>,
    class: Vec<u16>,
    hole: Vec<(Card, Card)>,
}

impl Deck {
    fn new(min_rank: u8) -> Self {
        let cards: Vec<u8> = (0..52u8).filter(|&c| rank(c) >= min_rank).collect();
        let mut hole = Vec::with_capacity(NUM_COMBOS);
        for hi in 1..52u8 {
            for lo in 0..hi {
                hole.push((hi, lo));
            }
        }
        let live: Vec<bool> = hole
            .iter()
            .map(|&(hi, lo)| rank(hi) >= min_rank && rank(lo) >= min_rank)
            .collect();
        let class: Vec<u16> = (0..NUM_COMBOS)
            .map(|i| pio_class(i, &hole) as u16)
            .collect();
        Self {
            cards,
            live,
            class,
            hole,
        }
    }
}

struct Work {
    wins: Vec<u64>,
    ties: Vec<u64>,
}

impl Work {
    fn new() -> Self {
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

struct Scratch {
    order: Vec<u16>,
    ranks: Vec<u32>,
    better_total: Vec<u32>,
    better_card: Vec<u32>,
    tie_total: Vec<u32>,
    tie_card: Vec<u32>,
}

impl Scratch {
    fn new() -> Self {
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

fn hand_rank(board: &[u8; 5], hole: (Card, Card)) -> u32 {
    let cards = [
        board[0], board[1], board[2], board[3], board[4], hole.0, hole.1,
    ];
    eval(&cards)
}

/// Add one board into `work`. `scratch` is cleared before return.
fn add_board(work: &mut Work, scratch: &mut Scratch, deck: &Deck, board: &[u8; 5]) {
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

fn brute_board(deck: &Deck, board: &[u8; 5]) -> Work {
    let mut work = Work::new();
    let blocked = board.iter().fold(0u64, |m, &c| m | (1u64 << c));
    let mut live = Vec::new();
    for combo in 0..NUM_COMBOS {
        if !deck.live[combo] {
            continue;
        }
        let (hi, lo) = deck.hole[combo];
        if blocked & (1u64 << hi | 1u64 << lo) != 0 {
            continue;
        }
        live.push((combo, hand_rank(board, (hi, lo)), hi, lo));
    }
    for a in 0..live.len() {
        for b in a + 1..live.len() {
            let (ia, ra, a0, a1) = live[a];
            let (ib, rb, b0, b1) = live[b];
            if a0 == b0 || a0 == b1 || a1 == b0 || a1 == b1 {
                continue;
            }
            let ca = deck.class[ia] as usize;
            let cb = deck.class[ib] as usize;
            if ra > rb {
                work.wins[ca * N + cb] += 1;
            } else if ra < rb {
                work.wins[cb * N + ca] += 1;
            } else {
                work.ties[ca * N + cb] += 1;
                work.ties[cb * N + ca] += 1;
            }
        }
    }
    work
}

fn enumerate(deck: &Deck) -> Work {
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
    let total = starts.len();
    let started = Instant::now();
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
            let k = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if k % 500 == 0 || k == total {
                eprintln!(
                    "{k}/{total} chunks  {:.1}s",
                    started.elapsed().as_secs_f64()
                );
            }
            work
        })
        .reduce(Work::new, Work::merge)
}

fn self_check(deck: &Deck) {
    let board = [
        deck.cards[0],
        deck.cards[1],
        deck.cards[2],
        deck.cards[3],
        deck.cards[4],
    ];
    let mut fast = Work::new();
    let mut scratch = Scratch::new();
    add_board(&mut fast, &mut scratch, deck, &board);
    let slow = brute_board(deck, &board);
    for i in 0..N * N {
        assert_eq!(fast.wins[i], slow.wins[i], "win {i}");
        assert_eq!(fast.ties[i], slow.ties[i], "tie {i}");
    }
    let leftover = scratch.better_total.iter().sum::<u32>()
        + scratch.better_card.iter().sum::<u32>()
        + scratch.tie_total.iter().sum::<u32>()
        + scratch.tie_card.iter().sum::<u32>();
    assert_eq!(leftover, 0);
    eprintln!("self-check matched a full pair enumeration on one board");
}

fn read_planes(path: &str) -> (Vec<f64>, Vec<f64>) {
    let bytes = std::fs::read(path).unwrap_or_else(|err| panic!("read {path}: {err}"));
    assert_eq!(
        bytes.len(),
        2 * N * N * 8,
        "{path} is not two 169 by 169 tables"
    );
    let mut plane = Vec::with_capacity(2 * N * N);
    for chunk in bytes.chunks_exact(8) {
        plane.push(f64::from_le_bytes(chunk.try_into().unwrap()));
    }
    let ties = plane.split_off(N * N);
    (plane, ties)
}

/// File plane 0 is the transpose of "row beats column".
fn file_wins(work: &Work, row: usize, col: usize) -> u64 {
    work.wins[col * N + row]
}

fn show_cell(tag: &str, work: &Work, wins: &[f64], ties: &[f64], i: usize, j: usize) {
    let a = i * N + j;
    let b = j * N + i;
    let file_sum = wins[a] + wins[b] + ties[a];
    let our_sum = (file_wins(work, i, j) + file_wins(work, j, i) + work.ties[a]) as f64;
    eprintln!(
        "{tag} file A {:.0}/{:.0} B {:.0} sum {file_sum:.0} | counted A {}/{} B {} sum {our_sum:.0}",
        wins[a],
        wins[b],
        ties[a],
        file_wins(work, i, j),
        file_wins(work, j, i),
        work.ties[a],
    );
}

fn compare(work: &Work, path: &str) {
    let (wins, ties) = read_planes(path);
    show_cell("AA/AA", work, &wins, &ties, 0, 0);
    show_cell("AA/AKs", work, &wins, &ties, 0, 1);
    show_cell("AA/AKo", work, &wins, &ties, 0, 2);
    show_cell("AA/KK", work, &wins, &ties, 0, 3);
    let mut bad_sum = 0usize;
    let mut bad_split = 0usize;
    for i in 0..N {
        for j in i..N {
            let a = i * N + j;
            let b = j * N + i;
            let file_sum = wins[a] + wins[b] + ties[a];
            let our_sum = (file_wins(work, i, j) + file_wins(work, j, i) + work.ties[a]) as f64;
            if file_sum != our_sum {
                bad_sum += 1;
            }
            if wins[a] != file_wins(work, i, j) as f64 || ties[a] != work.ties[a] as f64 {
                bad_split += 1;
            }
        }
    }
    if bad_sum != 0 {
        eprintln!("{bad_sum} class pairs have a different total");
        std::process::exit(1);
    }
    eprintln!("{bad_split} class pairs differ in the win/tie split; every total matches");
}

fn write_tables(work: &Work, path: &str) {
    let mut file = File::create(path).unwrap_or_else(|err| panic!("create {path}: {err}"));
    let mut plane = vec![0f64; N * N];
    for row in 0..N {
        for col in 0..N {
            plane[row * N + col] = file_wins(work, row, col) as f64;
        }
    }
    for &v in &plane {
        file.write_all(&v.to_le_bytes()).unwrap();
    }
    for &v in &work.ties {
        file.write_all(&(v as f64).to_le_bytes()).unwrap();
    }
    let aa_kk = file_wins(work, 3, 0) as f64;
    let kk_aa = file_wins(work, 0, 3) as f64;
    let ties = work.ties[3] as f64;
    let total = aa_kk + kk_aa + ties;
    eprintln!(
        "AA vs KK equity {:.4}%  (wins {:.0}, ties {:.0}, total {:.0})",
        (aa_kk + 0.5 * ties) / total * 100.0,
        aa_kk,
        ties,
        total
    );
    eprintln!("wrote {} bytes to {path}", 2 * N * N * 8);
}

/// One ordered combo pair, every board from the other 48 cards.
fn spot(hero: (Card, Card), vill: (Card, Card)) -> (u64, u64, u64) {
    let used = 1u64 << hero.0 | 1u64 << hero.1 | 1u64 << vill.0 | 1u64 << vill.1;
    let mut deck = Vec::new();
    for c in 0..52u8 {
        if used & (1u64 << c) == 0 {
            deck.push(c);
        }
    }
    let mut wins = 0u64;
    let mut losses = 0u64;
    let mut ties = 0u64;
    let n = deck.len();
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                for d in c + 1..n {
                    for e in d + 1..n {
                        let board = [deck[a], deck[b], deck[c], deck[d], deck[e]];
                        let hr = hand_rank(&board, hero);
                        let vr = hand_rank(&board, vill);
                        if hr > vr {
                            wins += 1;
                        } else if hr < vr {
                            losses += 1;
                        } else {
                            ties += 1;
                        }
                    }
                }
            }
        }
    }
    (wins, losses, ties)
}

fn main() {
    let mut args = env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    let path = args.next().unwrap_or_default();
    match cmd.as_str() {
        "spot" => {
            // AsAh vs KsKh. Published enumeration: 1,410,336 wins, 9,308 ties.
            let (wins, losses, ties) = spot((51, 50), (47, 46));
            eprintln!("AsAh vs KsKh wins {wins} losses {losses} ties {ties}");
            return;
        }
        "check" => {
            if path.is_empty() {
                eprintln!("usage: gen_pf_tables check <pf_tables_6plus.dat>");
                std::process::exit(2);
            }
            let deck = Deck::new(4);
            self_check(&deck);
            let started = Instant::now();
            let work = enumerate(&deck);
            eprintln!(
                "short deck enumerated in {:.1}s",
                started.elapsed().as_secs_f64()
            );
            compare(&work, &path);
        }
        "write" => {
            if path.is_empty() {
                eprintln!("usage: gen_pf_tables write <pf_tables.dat>");
                std::process::exit(2);
            }
            let deck = Deck::new(0);
            self_check(&deck);
            let started = Instant::now();
            let work = enumerate(&deck);
            eprintln!(
                "holdem enumerated in {:.1}s",
                started.elapsed().as_secs_f64()
            );
            write_tables(&work, &path);
        }
        _ => {
            eprintln!("usage: gen_pf_tables check <pf_tables_6plus.dat>");
            eprintln!("       gen_pf_tables write <pf_tables.dat>");
            std::process::exit(2);
        }
    }
}
