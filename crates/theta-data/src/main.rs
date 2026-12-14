//! Builds and inspects the preflop all-in tables.
//!
//! HRC ships them as arrays of doubles (`2wh.dat`, `3wh.dat`). Every entry is
//! in fact an exact count, the number of (hole cards, board) combinations
//! with a given showdown outcome, divided by the number of all such
//! combinations. This tool works with the counts:
//!
//!     theta-data gen2 out.npy              enumerate the two-way table from scratch
//!     theta-data gen3 out.npy [classes]    enumerate the three-way table (hours)
//!     theta-data convert 2wh.dat out.npy   HRC's doubles to counts
//!     theta-data compare a.npy b.npy       are two count tables equal?
//!     theta-data info file.npy             shape and totals
//!
//! Files are NumPy `.npy` arrays of unsigned 32-bit integers, shape
//! `(records, outcomes)`: `numpy.load("2wh.npy")` reads them directly.
//! Record and outcome order are those of HRC's files (see the README).

mod eval;
mod npy;

use eval::Evaluator;
use theta_core::hands::{class_of_cards, class_weight, NUM_CLASSES};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const N: usize = NUM_CLASSES;

/// Ordered ways to deal hole cards to two and to three players, and the boards left for each.
const DEALS_2: u64 = 1326 * 1225;
const BOARDS_2: u64 = 1_712_304; // C(48, 5)
const DEALS_3: u64 = 1326 * 1225 * 1128;
const BOARDS_3: u64 = 1_370_754; // C(46, 5)

fn pair_index(i: usize, j: usize) -> usize {
    i * (i + 1) / 2 + j
}

fn triple_index(i: usize, j: usize, k: usize) -> usize {
    i * (i + 1) * (i + 2) / 6 + j * (j + 1) / 2 + k
}

/// One combo per hand class; by suit symmetry it stands for the whole class.
fn canonical_combo(class: usize) -> (u8, u8) {
    let (row, col) = (class / 13, class % 13);
    let (high, low) = (row.max(col) as u8, row.min(col) as u8);
    if row == col {
        (high * 4, high * 4 + 1)
    } else if row > col {
        (high * 4, low * 4) // suited
    } else {
        (high * 4, low * 4 + 1)
    }
}

#[inline]
fn add(suits: &mut [u16; 4], card: u8) {
    suits[(card % 4) as usize] |= 1 << (card / 4);
}

/// Calls `visit` with every five-card board from `deck`, as a card mask and suit masks.
fn for_each_board(deck: &[u8], mut visit: impl FnMut(u64, [u16; 4])) {
    let n = deck.len();
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                for d in c + 1..n {
                    let mut four = [0u16; 4];
                    let mut mask = 0u64;
                    for &i in &[a, b, c, d] {
                        add(&mut four, deck[i]);
                        mask |= 1 << deck[i];
                    }
                    for &card in &deck[d + 1..] {
                        let mut suits = four;
                        add(&mut suits, card);
                        visit(mask | 1 << card, suits);
                    }
                }
            }
        }
    }
}

struct Combo {
    cards: (u8, u8),
    mask: u64,
    class: usize,
}

/// Opposing combos from `deck` whose class index does not exceed `limit`.
fn combos(deck: &[u8], limit: usize) -> Vec<Combo> {
    let mut out = Vec::new();
    for (i, &a) in deck.iter().enumerate() {
        for &b in &deck[i + 1..] {
            let class = class_of_cards(a, b);
            if class <= limit {
                out.push(Combo { cards: (a, b), mask: 1 << a | 1 << b, class });
            }
        }
    }
    out
}

/// Runs `work(class)` for every hand class on every thread allowed (THETA_THREADS, else all cores).
fn for_each_class(classes: &[usize], work: impl Fn(usize) + Sync) {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let threads = theta_core::resources::threads();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                // Strong classes have the most opponents to cover; start with them.
                let Some(&class) = classes.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                work(class);
                let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                eprint!("\r{finished}/{} classes", classes.len());
            });
        }
    });
    eprintln!();
}

/// Two-way table: for each pair of classes `i >= j`, in how many
/// (deal, board) combinations they tie, `i` wins, `j` wins.
fn generate_two_way() -> Vec<u32> {
    let evaluator = Evaluator::new();
    let table = Mutex::new(vec![0u32; pair_index(N, 0) * 3]);
    let classes: Vec<usize> = (0..N).rev().collect();
    for_each_class(&classes, |i| {
        let hero = canonical_combo(i);
        let deck: Vec<u8> = (0..52).filter(|&c| c != hero.0 && c != hero.1).collect();
        let opponents = combos(&deck, i);
        let mut counts = vec![[0u64; 3]; i + 1];
        for_each_board(&deck, |board, suits| {
            let mut mine = suits;
            add(&mut mine, hero.0);
            add(&mut mine, hero.1);
            let mine = evaluator.evaluate(mine);
            for o in &opponents {
                if o.mask & board != 0 {
                    continue;
                }
                let mut theirs = suits;
                add(&mut theirs, o.cards.0);
                add(&mut theirs, o.cards.1);
                let theirs = evaluator.evaluate(theirs);
                let outcome = if mine == theirs { 0 } else if mine > theirs { 1 } else { 2 };
                counts[o.class][outcome] += 1;
            }
        });
        let weight = class_weight(i) as u64;
        let mut table = table.lock().unwrap();
        for (j, row) in counts.iter().enumerate() {
            for (outcome, &count) in row.iter().enumerate() {
                table[pair_index(i, j) * 3 + outcome] = u32::try_from(count * weight).expect("count fits 32 bits");
            }
        }
    });
    table.into_inner().unwrap()
}

/// Index of a three-way outcome in HRC's order, from the three hand values.
#[inline]
fn outcome_3(a: u32, b: u32, c: u32) -> usize {
    use std::cmp::Ordering::*;
    // Each player's finishing rank is 1 + the number of players ahead of them.
    match (a.cmp(&b), a.cmp(&c), b.cmp(&c)) {
        (Equal, Equal, _) => 0,       // 111
        (Equal, Greater, _) => 1,     // 113
        (Greater, Equal, _) => 2,     // 131
        (Greater, Greater, Equal) => 3,   // 122
        (Greater, Greater, Greater) => 4, // 123
        (Greater, Greater, Less) => 5,    // 132
        (Less, Equal, _) => 6,        // 212: b wins, a and c tie behind
        (Equal, Less, _) => 7,        // 221: c wins, a and b tie behind
        (Less, Greater, _) => 8,      // 213
        (Greater, Less, _) => 9,      // 231
        (Less, Less, Equal) => 10,    // 311
        (Less, Less, Greater) => 11,  // 312
        (Less, Less, Less) => 12,     // 321
    }
}

/// Three-way table for the given first-seat classes (all records whose
/// largest class is one of them); the rest of the table stays zero.
fn generate_three_way(classes: &[usize]) -> Vec<u32> {
    let evaluator = Evaluator::new();
    let table = Mutex::new(vec![0u32; triple_index(N, 0, 0) * 13]);
    for_each_class(classes, |i| {
        let hero = canonical_combo(i);
        let deck: Vec<u8> = (0..52).filter(|&c| c != hero.0 && c != hero.1).collect();
        let opponents = combos(&deck, i);
        // counts[(j, k)][outcome] for j >= k, both at most i.
        let mut counts = vec![[0u64; 13]; pair_index(i + 1, 0)];
        let mut live: Vec<(usize, u64, u32)> = Vec::with_capacity(opponents.len());
        for_each_board(&deck, |board, suits| {
            let mut mine = suits;
            add(&mut mine, hero.0);
            add(&mut mine, hero.1);
            let mine = evaluator.evaluate(mine);
            live.clear();
            for o in &opponents {
                if o.mask & board == 0 {
                    let mut theirs = suits;
                    add(&mut theirs, o.cards.0);
                    add(&mut theirs, o.cards.1);
                    live.push((o.class, o.mask, evaluator.evaluate(theirs)));
                }
            }
            // Every ordered pair of opponents that do not share a card, the
            // one with the larger class in the second seat. Equal classes
            // are counted in both orders, as two different deals.
            for &(class_b, mask_b, value_b) in &live {
                for &(class_c, mask_c, value_c) in &live {
                    if class_c > class_b || mask_b & mask_c != 0 {
                        continue;
                    }
                    counts[pair_index(class_b, class_c)][outcome_3(mine, value_b, value_c)] += 1;
                }
            }
        });
        let weight = class_weight(i) as u64;
        let mut table = table.lock().unwrap();
        for j in 0..=i {
            for k in 0..=j {
                for outcome in 0..13 {
                    let count = counts[pair_index(j, k)][outcome] * weight;
                    table[triple_index(i, j, k) * 13 + outcome] = u32::try_from(count).expect("count fits 32 bits");
                }
            }
        }
    });
    table.into_inner().unwrap()
}

/// Reads one of HRC's tables and returns its entries as counts, with the
/// largest relative difference between an entry and its count's exact value.
fn convert(path: &str) -> Result<(Vec<u32>, usize, f64), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let (outcomes, total) = match bytes.len() {
        344_760 => (3, (DEALS_2 * BOARDS_2) as f64),
        85_155_720 => (13, (DEALS_3 * BOARDS_3) as f64),
        n => return Err(format!("{path}: {n} bytes is neither 2wh.dat nor 3wh.dat")),
    };
    let mut worst = 0.0f64;
    let counts = bytes
        .chunks_exact(8)
        .map(|b| {
            let value = f64::from_le_bytes(b.try_into().unwrap());
            let count = (value * total).round();
            if count > 0.0 {
                worst = worst.max((value - count / total).abs() / value);
            }
            count as u32
        })
        .collect();
    Ok((counts, outcomes, worst))
}

fn outcomes_of(len: usize) -> Result<usize, String> {
    match len {
        l if l == pair_index(N, 0) * 3 => Ok(3),
        l if l == triple_index(N, 0, 0) * 13 => Ok(13),
        l => Err(format!("{l} entries is neither a two-way nor a three-way table")),
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let arg = |i: usize| args.get(i).map(String::as_str).ok_or("missing argument; see the top of main.rs");
    match arg(0)? {
        "gen2" => {
            let table = generate_two_way();
            npy::write(arg(1)?, &table, 3)
        }
        "gen3" => {
            // Optionally only some first-seat classes, e.g. "168" or "0-20", to time or resume.
            let classes: Vec<usize> = match args.get(2) {
                None => (0..N).rev().collect(),
                Some(range) => {
                    let (a, b) = range.split_once('-').unwrap_or((range, range));
                    let parse = |s: &str| s.parse::<usize>().map_err(|_| format!("bad class range {range}"));
                    (parse(a)?..=parse(b)?.min(N - 1)).rev().collect()
                }
            };
            let table = generate_three_way(&classes);
            npy::write(arg(1)?, &table, 13)
        }
        "convert" => {
            let (counts, outcomes, worst) = convert(arg(1)?)?;
            println!("{} records; entries differ from count / total by at most {worst:.1e} (relative)", counts.len() / outcomes);
            npy::write(arg(2)?, &counts, outcomes)
        }
        "compare" => {
            let (a, b) = (npy::read(arg(1)?)?, npy::read(arg(2)?)?);
            if a.len() != b.len() {
                return Err(format!("different sizes: {} and {} entries", a.len(), b.len()));
            }
            let outcomes = outcomes_of(a.len())?;
            let differing = a.chunks(outcomes).zip(b.chunks(outcomes)).filter(|(x, y)| x != y).count();
            // A partial three-way run leaves records at zero; say how many were covered.
            let covered = a.chunks(outcomes).zip(b.chunks(outcomes)).filter(|(x, y)| x.iter().any(|&v| v != 0) && y.iter().any(|&v| v != 0)).count();
            println!("{} records, {covered} non-empty in both, {differing} differ", a.len() / outcomes);
            if differing == 0 { Ok(()) } else { Err("the tables differ".into()) }
        }
        "info" => {
            let table = npy::read(arg(1)?)?;
            let outcomes = outcomes_of(table.len())?;
            let total: u64 = table.iter().map(|&v| v as u64).sum();
            let all = if outcomes == 3 { DEALS_2 * BOARDS_2 } else { DEALS_3 * BOARDS_3 };
            // Records hold one seat order each; a record with distinct classes stands for several.
            println!("{} records of {outcomes} outcomes; sum of counts {total}", table.len() / outcomes);
            println!("all (deal, board) combinations for {} players: {all}", if outcomes == 3 { 2 } else { 3 });
            Ok(())
        }
        other => Err(format!("unknown command {other}; see the top of main.rs")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(message) = run(&args) {
        eprintln!("error: {message}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_way_outcomes_follow_hrc_order() {
        use theta_core::betting::OUTCOMES_3WAY;
        // Hand values 3 > 2 > 1; an outcome lists each player's finishing rank.
        for (index, ranks) in OUTCOMES_3WAY.iter().enumerate() {
            let value = |rank: u8| 4 - rank as u32;
            assert_eq!(outcome_3(value(ranks[0]), value(ranks[1]), value(ranks[2])), index, "{ranks:?}");
        }
    }

    #[test]
    fn canonical_combos_cover_every_class() {
        for class in 0..N {
            let (a, b) = canonical_combo(class);
            assert_eq!(class_of_cards(a, b), class);
        }
    }
}
