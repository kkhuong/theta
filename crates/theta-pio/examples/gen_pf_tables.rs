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
use std::time::Instant;

use theta_pio::pf_tables::{add_board, enumerate, file_wins, hand_rank, write, Deck, Scratch, Work, N};
use theta_postflop::cards::{Card, NUM_COMBOS};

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

/// Every board of the deck, telling how far it is.
fn enumerate_aloud(deck: &Deck) -> Work {
    let started = Instant::now();
    enumerate(deck, |k, total| {
        if k.is_multiple_of(500) || k == total {
            eprintln!("{k}/{total} chunks  {:.1}s", started.elapsed().as_secs_f64());
        }
    })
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
    assert!(scratch.is_clear());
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
    let file = File::create(path).unwrap_or_else(|err| panic!("create {path}: {err}"));
    write(file, work).unwrap_or_else(|err| panic!("write {path}: {err}"));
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
        }
        "check" => {
            if path.is_empty() {
                eprintln!("usage: gen_pf_tables check <pf_tables_6plus.dat>");
                std::process::exit(2);
            }
            let deck = Deck::from_rank(4);
            self_check(&deck);
            let started = Instant::now();
            let work = enumerate_aloud(&deck);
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
            let deck = Deck::from_rank(0);
            self_check(&deck);
            let started = Instant::now();
            let work = enumerate_aloud(&deck);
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
