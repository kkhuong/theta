//! Builds and inspects the preflop all-in tables.
//!
//! HRC ships them as arrays of doubles (`2wh.dat`, `3wh.dat`). Every entry is
//! in fact an exact count, the number of (hole cards, board) combinations
//! with a given showdown outcome, divided by the number of all such
//! combinations. This tool works with the counts:
//!
//!     theta-data gen2 out.npy              enumerate the two-way table from scratch
//!     theta-data gen3 out.npy [classes]    enumerate the three-way table (hours)
//!     theta-data gen2-bunch out.tbn        the bunching effect's board table (theta-preflop `data/bunch2.tbn`):
//!                                          each two-way matchup's outcomes by the ranks on the board (first and
//!                                          second moments; theta-preflop `bunching`)
//!     theta-data convert 2wh.dat out.npy   HRC's doubles to counts
//!     theta-data compare a.npy b.npy       are two count tables equal?
//!     theta-data info file.npy             shape and totals
//!     theta-data native in out.tdat [hrc.dat] [level]
//!                                          theta's table file (counts + HRC's corrections): `in` is HRC's
//!                                          .dat or a .npy of counts; with a .npy, `hrc.dat` gives the corrections
//!     theta-data verify file.tdat hrc.dat  every entry bit for bit, both modes
//!     theta-data native-abs in.dat.br out_dir [level]
//!                                          an HRC abstraction as a theta file (same name, .tdat)
//!     theta-data verify-abs a.tdat b.dat.br every bucket equal
//!
//! Files are NumPy `.npy` arrays of unsigned 32-bit integers, shape
//! `(records, outcomes)`: `numpy.load("2wh.npy")` reads them directly.
//! Record and outcome order are those of HRC's files (see the README).

mod npy;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use theta_preflop::abstraction::{load_precomputed, Descriptor};
use theta_preflop::eval::evaluate;
use theta_preflop::hands::{class_of_cards, class_weight, NUM_CLASSES};
use theta_preflop::native::{self, equity::Counts};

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

/// Calls `visit` with every five-card board from `deck`, as a card mask.
fn for_each_board(deck: &[u8], mut visit: impl FnMut(u64)) {
    let n = deck.len();
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                for d in c + 1..n {
                    let mut mask = 0u64;
                    for &i in &[a, b, c, d] {
                        mask |= 1 << deck[i];
                    }
                    for &card in &deck[d + 1..] {
                        visit(mask | 1 << card);
                    }
                }
            }
        }
    }
}

struct Combo {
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
                out.push(Combo {
                    mask: 1 << a | 1 << b,
                    class,
                });
            }
        }
    }
    out
}

/// Runs `work(class)` for every hand class on every thread allowed (THETA_THREADS, else all cores).
fn for_each_class(classes: &[usize], work: impl Fn(usize) + Sync) {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let threads = theta_preflop::resources::threads();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                // Strong classes have the most opponents to cover; start with them.
                let Some(&class) = classes.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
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
    let table = Mutex::new(vec![0u32; pair_index(N, 0) * 3]);
    let classes: Vec<usize> = (0..N).rev().collect();
    for_each_class(&classes, |i| {
        let hero = canonical_combo(i);
        let deck: Vec<u8> = (0..52).filter(|&c| c != hero.0 && c != hero.1).collect();
        let opponents = combos(&deck, i);
        let mut counts = vec![[0u64; 3]; i + 1];
        for_each_board(&deck, |board| {
            let mine = evaluate(board | 1 << hero.0 | 1 << hero.1);
            for o in &opponents {
                if o.mask & board != 0 {
                    continue;
                }
                let theirs = evaluate(board | o.mask);
                let outcome = if mine == theirs {
                    0
                } else if mine > theirs {
                    1
                } else {
                    2
                };
                counts[o.class][outcome] += 1;
            }
        });
        let weight = class_weight(i) as u64;
        let mut table = table.lock().unwrap();
        for (j, row) in counts.iter().enumerate() {
            for (outcome, &count) in row.iter().enumerate() {
                table[pair_index(i, j) * 3 + outcome] =
                    u32::try_from(count * weight).expect("count fits 32 bits");
            }
        }
    });
    table.into_inner().unwrap()
}

/// The bunching effect's board table (theta-preflop `bunching`, file format there): for each pair of
/// classes `i >= j` (the two-way table's record order) and each outcome (tie, `i` wins, `j` wins), the
/// board's rank moments of that outcome: `E[outcome * n_r]` for each rank `r` (13; `n_r` the cards of rank
/// `r` on the board) and `E[outcome * pairs_rs]` for each pair of ranks `r <= s` (91; `pairs_rs` the
/// unordered pairs of board cards with those ranks: `n_r n_s`, or `n_r (n_r - 1) / 2` when `r = s`),
/// over every board of the 48 cards left, averaged over the combos of the pair. Exact enumeration.
fn generate_bunch_table() -> Vec<f32> {
    const RANKS: usize = 13;
    const PAIRS_R: usize = 91;
    const PER: usize = (RANKS + PAIRS_R) * 3;
    const BOARDS_48: f64 = 1_712_304.0; // C(48, 5)
                                        // Index of the rank pair r <= s.
    let rank_pair = |r: usize, s: usize| s * (s + 1) / 2 + r;
    let table = Mutex::new(vec![0f32; pair_index(N, 0) * PER]);
    let classes: Vec<usize> = (0..N).rev().collect();
    for_each_class(&classes, |i| {
        let hero = canonical_combo(i);
        let deck: Vec<u8> = (0..52).filter(|&c| c != hero.0 && c != hero.1).collect();
        let opponents = combos(&deck, i);
        // sums[o][bin][outcome]: bins 0..13 the ranks, 13.. the rank pairs.
        let mut sums = vec![[[0u32; 3]; RANKS + PAIRS_R]; opponents.len()];
        let hero_mask = 1u64 << hero.0 | 1u64 << hero.1;
        for_each_board_cards(&deck, |board, cards| {
            let mine = evaluate(board | hero_mask);
            let mut bins = [0u8; 15];
            for (k, &c) in cards.iter().enumerate() {
                bins[k] = c >> 2;
            }
            let mut n = 5;
            for a in 0..5 {
                for b in a + 1..5 {
                    let (r, s) = (
                        (cards[a] >> 2).min(cards[b] >> 2) as usize,
                        (cards[a] >> 2).max(cards[b] >> 2) as usize,
                    );
                    bins[n] = (RANKS + rank_pair(r, s)) as u8;
                    n += 1;
                }
            }
            for (k, o) in opponents.iter().enumerate() {
                if o.mask & board != 0 {
                    continue;
                }
                let theirs = evaluate(board | o.mask);
                let outcome = if mine == theirs {
                    0
                } else if mine > theirs {
                    1
                } else {
                    2
                };
                let w = &mut sums[k];
                for &b in &bins {
                    w[b as usize][outcome] += 1;
                }
            }
        });
        let mut acc = vec![vec![0f64; PER]; i + 1];
        let mut combos_of = vec![0u32; i + 1];
        for (k, o) in opponents.iter().enumerate() {
            combos_of[o.class] += 1;
            for bin in 0..RANKS + PAIRS_R {
                for outcome in 0..3 {
                    acc[o.class][bin * 3 + outcome] += sums[k][bin][outcome] as f64 / BOARDS_48;
                }
            }
        }
        let mut table = table.lock().unwrap();
        for j in 0..=i {
            let n = combos_of[j].max(1) as f64;
            for v in 0..PER {
                table[pair_index(i, j) * PER + v] = (acc[j][v] / n) as f32;
            }
        }
    });
    table.into_inner().unwrap()
}

/// [`for_each_board`] that also passes the five cards.
fn for_each_board_cards(deck: &[u8], mut visit: impl FnMut(u64, &[u8; 5])) {
    let n = deck.len();
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                for d in c + 1..n {
                    let mask =
                        1u64 << deck[a] | 1u64 << deck[b] | 1u64 << deck[c] | 1u64 << deck[d];
                    for &card in &deck[d + 1..] {
                        visit(
                            mask | 1 << card,
                            &[deck[a], deck[b], deck[c], deck[d], card],
                        );
                    }
                }
            }
        }
    }
}

/// Index of a three-way outcome in HRC's order, from the three hand values.
#[inline]
fn outcome_3(a: i16, b: i16, c: i16) -> usize {
    use std::cmp::Ordering::*;
    // Each player's finishing rank is 1 + the number of players ahead of them.
    match (a.cmp(&b), a.cmp(&c), b.cmp(&c)) {
        (Equal, Equal, _) => 0,           // 111
        (Equal, Greater, _) => 1,         // 113
        (Greater, Equal, _) => 2,         // 131
        (Greater, Greater, Equal) => 3,   // 122
        (Greater, Greater, Greater) => 4, // 123
        (Greater, Greater, Less) => 5,    // 132
        (Less, Equal, _) => 6,            // 212: b wins, a and c tie behind
        (Equal, Less, _) => 7,            // 221: c wins, a and b tie behind
        (Less, Greater, _) => 8,          // 213
        (Greater, Less, _) => 9,          // 231
        (Less, Less, Equal) => 10,        // 311
        (Less, Less, Greater) => 11,      // 312
        (Less, Less, Less) => 12,         // 321
    }
}

/// Three-way table for the given first-seat classes (all records whose
/// largest class is one of them); the rest of the table stays zero.
fn generate_three_way(classes: &[usize]) -> Vec<u32> {
    let table = Mutex::new(vec![0u32; triple_index(N, 0, 0) * 13]);
    for_each_class(classes, |i| {
        let hero = canonical_combo(i);
        let deck: Vec<u8> = (0..52).filter(|&c| c != hero.0 && c != hero.1).collect();
        let opponents = combos(&deck, i);
        // counts[(j, k)][outcome] for j >= k, both at most i.
        let mut counts = vec![[0u64; 13]; pair_index(i + 1, 0)];
        let mut live: Vec<(usize, u64, i16)> = Vec::with_capacity(opponents.len());
        for_each_board(&deck, |board| {
            let mine = evaluate(board | 1 << hero.0 | 1 << hero.1);
            live.clear();
            for o in &opponents {
                if o.mask & board == 0 {
                    live.push((o.class, o.mask, evaluate(board | o.mask)));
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
                    table[triple_index(i, j, k) * 13 + outcome] =
                        u32::try_from(count).expect("count fits 32 bits");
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
        l => Err(format!(
            "{l} entries is neither a two-way nor a three-way table"
        )),
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let arg = |i: usize| {
        args.get(i)
            .map(String::as_str)
            .ok_or("missing argument; see the top of main.rs")
    };
    match arg(0)? {
        "gen2" => {
            let table = generate_two_way();
            npy::write(arg(1)?, &table, 3)
        }
        "gen2-bunch" => {
            let table = generate_bunch_table();
            let bytes = theta_preflop::bunching::encode_board_table(&table);
            std::fs::write(arg(1)?, bytes).map_err(|e| format!("{}: {e}", arg(1).unwrap_or("")))
        }
        "gen3" => {
            // Optionally only some first-seat classes, e.g. "168" or "0-20", to time or resume.
            let classes: Vec<usize> = match args.get(2) {
                None => (0..N).rev().collect(),
                Some(range) => {
                    let (a, b) = range.split_once('-').unwrap_or((range, range));
                    let parse = |s: &str| {
                        s.parse::<usize>()
                            .map_err(|_| format!("bad class range {range}"))
                    };
                    (parse(a)?..=parse(b)?.min(N - 1)).rev().collect()
                }
            };
            let table = generate_three_way(&classes);
            npy::write(arg(1)?, &table, 13)
        }
        "convert" => {
            let (counts, outcomes, worst) = convert(arg(1)?)?;
            println!(
                "{} records; entries differ from count / total by at most {worst:.1e} (relative)",
                counts.len() / outcomes
            );
            npy::write(arg(2)?, &counts, outcomes)
        }
        "compare" => {
            let (a, b) = (npy::read(arg(1)?)?, npy::read(arg(2)?)?);
            if a.len() != b.len() {
                return Err(format!(
                    "different sizes: {} and {} entries",
                    a.len(),
                    b.len()
                ));
            }
            let outcomes = outcomes_of(a.len())?;
            let differing = a
                .chunks(outcomes)
                .zip(b.chunks(outcomes))
                .filter(|(x, y)| x != y)
                .count();
            // A partial three-way run leaves records at zero; say how many were covered.
            let covered = a
                .chunks(outcomes)
                .zip(b.chunks(outcomes))
                .filter(|(x, y)| x.iter().any(|&v| v != 0) && y.iter().any(|&v| v != 0))
                .count();
            println!(
                "{} records, {covered} non-empty in both, {differing} differ",
                a.len() / outcomes
            );
            if differing == 0 {
                Ok(())
            } else {
                Err("the tables differ".into())
            }
        }
        "info" => {
            let table = npy::read(arg(1)?)?;
            let outcomes = outcomes_of(table.len())?;
            let total: u64 = table.iter().map(|&v| v as u64).sum();
            let all = if outcomes == 3 {
                DEALS_2 * BOARDS_2
            } else {
                DEALS_3 * BOARDS_3
            };
            // Records hold one seat order each; a record with distinct classes stands for several.
            println!(
                "{} records of {outcomes} outcomes; sum of counts {total}",
                table.len() / outcomes
            );
            println!(
                "all (deal, board) combinations for {} players: {all}",
                if outcomes == 3 { 2 } else { 3 }
            );
            Ok(())
        }
        "native" => {
            let input = arg(1)?;
            let level: i32 = args
                .get(4)
                .map_or(Ok(19), |l| l.parse())
                .map_err(|_| "level: a number")?;
            let table = if input.ends_with(".npy") {
                let counts = npy::read(input)?;
                let outcomes = outcomes_of(counts.len())?;
                let ulps = match args.get(3) {
                    Some(hrc) => {
                        let hrc = Counts::from_hrc(
                            &std::fs::read(hrc).map_err(|e| format!("{hrc}: {e}"))?,
                        )?;
                        if hrc.counts != counts {
                            return Err("the counts differ from the HRC file's".into());
                        }
                        Some(hrc.ulps)
                    }
                    None => None,
                };
                Counts::from_counts(outcomes, counts, ulps)?
            } else {
                Counts::from_hrc(&std::fs::read(input).map_err(|e| format!("{input}: {e}"))?)?
            };
            let started = std::time::Instant::now();
            let bytes = table.to_bytes(level);
            let ms = started.elapsed().as_millis();
            std::fs::write(arg(2)?, &bytes).map_err(|e| format!("{}: {e}", arg(2).unwrap()))?;
            let off = table.ulps.iter().filter(|&&u| u != 0).count();
            println!("wrote {}: {} bytes (zstd level {level}, {ms} ms); {off} of {} entries differ from HRC by one ulp", arg(2)?, bytes.len(), table.counts.len());
            for (tag, stored, raw, filter) in native::equity::section_sizes(&bytes)? {
                println!("  {tag}: {stored} bytes stored, {raw} raw, filter {filter}");
            }
            Ok(())
        }
        "verify" => {
            let started = std::time::Instant::now();
            let table = Counts::from_bytes(
                &std::fs::read(arg(1)?).map_err(|e| format!("{}: {e}", arg(1).unwrap()))?,
            )?;
            let decoded = started.elapsed();
            let hrc_bytes =
                std::fs::read(arg(2)?).map_err(|e| format!("{}: {e}", arg(2).unwrap()))?;
            let hrc = table.doubles(true);
            let own = table.doubles(false);
            let mut differ = 0usize;
            for (i, b) in hrc_bytes.chunks_exact(8).enumerate() {
                if hrc.get(i).map(|d| d.to_bits())
                    != Some(u64::from_le_bytes(b.try_into().unwrap()))
                {
                    differ += 1;
                }
            }
            let t = table.total as f64;
            let own_ok = own
                .iter()
                .zip(&table.counts)
                .all(|(&d, &c)| d == c as f64 / t);
            println!("{} entries; decoded in {:.1} ms; HRC mode: {differ} differ from {}; theta mode: count / total {}",
                     hrc.len(), decoded.as_secs_f64() * 1e3, arg(2)?, if own_ok { "exact" } else { "WRONG" });
            if differ == 0 && own_ok && hrc.len() * 8 == hrc_bytes.len() {
                Ok(())
            } else {
                Err("not bit-exact".into())
            }
        }
        "native-abs" => {
            let input = arg(1)?;
            let level: i32 = args
                .get(3)
                .map_or(Ok(19), |l| l.parse())
                .map_err(|_| "level: a number")?;
            let d = Descriptor::from_path(std::path::Path::new(input))
                .ok_or("not an abstraction file name")?;
            let file = std::fs::File::open(input).map_err(|e| format!("{input}: {e}"))?;
            let started = std::time::Instant::now();
            let a = load_precomputed(
                brotli_decompressor::Decompressor::new(file, 1 << 16),
                d.street,
                Some(&d.id),
            )?;
            let read_ms = started.elapsed().as_millis();
            let info = native::buckets::BucketsInfo {
                name: d.name.clone(),
                street: d.street,
                buckets: d.buckets,
                id: d.id.clone(),
            };
            let started = std::time::Instant::now();
            let bytes = native::buckets::to_bytes(&info, a.table(), level)?;
            let out = std::path::Path::new(arg(2)?).join(format!(
                "{}.{}.{}.{}.tdat",
                d.name, d.buckets, d.street, d.id
            ));
            std::fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
            let s = native::Container::parse(&bytes)?;
            let sec = s.section(b"BKTS")?;
            println!("{}: {} -> {} bytes (filter {}, width {}; brotli read {read_ms} ms, zstd {level} write {} ms)",
                     out.display(), std::fs::metadata(input).map(|m| m.len()).unwrap_or(0), bytes.len(), sec.filter, sec.width,
                     started.elapsed().as_millis());
            Ok(())
        }
        "load-old" | "load-new" => {
            // One load as the program does it, for timing and peak memory (/usr/bin/time -l):
            // load-old 3wh.dat.br (HRC's doubles, brotli), load-new 3wh.tdat (theta's counts, zstd).
            let t = std::time::Instant::now();
            let bytes = std::fs::read(arg(1)?).map_err(|e| e.to_string())?;
            let doubles: Vec<f64> = if arg(0)? == "load-old" {
                use std::io::Read;
                let mut out = Vec::new();
                brotli_decompressor::Decompressor::new(&bytes[..], 1 << 16)
                    .read_to_end(&mut out)
                    .map_err(|e| e.to_string())?;
                out.chunks_exact(8)
                    .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
                    .collect()
            } else {
                Counts::from_bytes(&bytes)?.doubles(args.get(2).is_some_and(|m| m == "hrc"))
            };
            println!(
                "{}: {} doubles in {:.1} ms",
                arg(0)?,
                doubles.len(),
                t.elapsed().as_secs_f64() * 1e3
            );
            Ok(())
        }
        "bench" => {
            // theta-data bench 3wh.tdat 3wh.dat.br: load times of the two forms.
            let t = std::time::Instant::now();
            let bytes = std::fs::read(arg(1)?).map_err(|e| e.to_string())?;
            let read = t.elapsed();
            let t = std::time::Instant::now();
            let file = native::Container::parse(&bytes)?;
            let raw = file.section(b"CNTS")?.raw()?;
            let zstd_ms = t.elapsed();
            if let Ok(dump) = std::env::var("THETA_DATA_DUMP") {
                std::fs::write(dump, &raw).map_err(|e| e.to_string())?;
            }
            let t = std::time::Instant::now();
            let _ = native::from_planes(&raw, 4);
            let planes_ms = t.elapsed();
            let t = std::time::Instant::now();
            let table = Counts::from_bytes(&bytes)?;
            let all = t.elapsed();
            let t = std::time::Instant::now();
            let d = table.doubles(true);
            let dbl = t.elapsed();
            println!("theta: read {read:?}, zstd CNTS {zstd_ms:?}, planes {planes_ms:?}, whole decode {all:?}, doubles {dbl:?} ({})", d.len());
            if let Some(br) = args.get(2) {
                use std::io::Read;
                let t = std::time::Instant::now();
                let compressed = std::fs::read(br).map_err(|e| e.to_string())?;
                let mut out = Vec::new();
                brotli_decompressor::Decompressor::new(&compressed[..], 1 << 16)
                    .read_to_end(&mut out)
                    .map_err(|e| e.to_string())?;
                let v: Vec<f64> = out
                    .chunks_exact(8)
                    .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
                    .collect();
                println!("hrc brotli: {:?} ({} doubles)", t.elapsed(), v.len());
            }
            if let Some(level) = args.get(3) {
                // Layout experiments at a given level: per-outcome columns, then byte planes.
                let level: i32 = level.parse().unwrap();
                let o = table.outcomes;
                let n = table.counts.len() / o;
                let mut cols = Vec::with_capacity(table.counts.len());
                for k in 0..o {
                    for r in 0..n {
                        cols.push(table.counts[r * o + k]);
                    }
                }
                let le =
                    |v: &[u32]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
                for (name, raw) in [
                    ("rows+planes", native::to_planes(&le(&table.counts), 4)),
                    ("columns+planes", native::to_planes(&le(&cols), 4)),
                    ("rows", le(&table.counts)),
                    ("columns", le(&cols)),
                ] {
                    let t = std::time::Instant::now();
                    let c = native::compress(&raw, level);
                    let ct = t.elapsed();
                    let t = std::time::Instant::now();
                    let _ = zstd::bulk::decompress(&c, raw.len()).unwrap();
                    println!(
                        "{name}: zstd {level}: {} bytes, compress {ct:?}, decompress {:?}",
                        c.len(),
                        t.elapsed()
                    );
                }
            }
            Ok(())
        }
        "abs-bench" => {
            // theta-data abs-bench file.dat.br level: sizes of layouts of one abstraction.
            let input = arg(1)?;
            let level: i32 = arg(2)?.parse().map_err(|_| "level")?;
            let d = Descriptor::from_path(std::path::Path::new(input))
                .ok_or("not an abstraction file name")?;
            let file = std::fs::File::open(input).map_err(|e| format!("{input}: {e}"))?;
            let a = load_precomputed(
                brotli_decompressor::Decompressor::new(file, 1 << 16),
                d.street,
                Some(&d.id),
            )?;
            let table = a.table();
            let boards = theta_preflop::abstraction::iso::canonical_boards(d.street);
            let cards = &theta_preflop::hands::combos().cards;
            let mut plain = Vec::new();
            let mut prev_board = Vec::new();
            let mut prev_combo = Vec::new();
            let mut full_xor = Vec::new();
            for (bi, (&board, row)) in boards.iter().zip(table.chunks_exact(1326)).enumerate() {
                let mut last = 0i32;
                for (c, &b) in row.iter().enumerate() {
                    let up = if bi > 0 {
                        table[(bi - 1) * 1326 + c]
                    } else {
                        -1
                    };
                    full_xor.push((b as u16) ^ (up as u16));
                    if cards[c] & board == 0 {
                        plain.push(b as u16);
                        prev_board.push(((b as i32 - up.max(0) as i32) as i16) as u16);
                        prev_combo.push(((b as i32 - last) as i16) as u16);
                        last = b as i32;
                    }
                }
            }
            let le = |v: &[u16]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
            let bits = 32 - (d.buckets as u32 - 1).leading_zeros();
            for (name, raw) in [
                ("u16", le(&plain)),
                ("u16 planes", native::to_planes(&le(&plain), 2)),
                (
                    "bits",
                    native::pack_bits(plain.iter().map(|&v| v as u32), bits),
                ),
                ("delta prev board", le(&prev_board)),
                (
                    "delta prev board planes",
                    native::to_planes(&le(&prev_board), 2),
                ),
                (
                    "delta prev combo planes",
                    native::to_planes(&le(&prev_combo), 2),
                ),
                (
                    "full xor prev board planes",
                    native::to_planes(&le(&full_xor), 2),
                ),
            ] {
                let t = std::time::Instant::now();
                let c = native::compress(&raw, level);
                let ct = t.elapsed();
                let t = std::time::Instant::now();
                let _ = zstd::bulk::decompress(&c, raw.len()).unwrap();
                println!(
                    "{name}: {} bytes (brotli {}), compress {ct:?}, decompress {:?}",
                    c.len(),
                    std::fs::metadata(input).unwrap().len(),
                    t.elapsed()
                );
            }
            Ok(())
        }
        "verify-abs" => {
            let started = std::time::Instant::now();
            let (info, table) = native::buckets::table(
                &std::fs::read(arg(1)?).map_err(|e| format!("{}: {e}", arg(1).unwrap()))?,
            )?;
            let native_ms = started.elapsed().as_secs_f64() * 1e3;
            let started = std::time::Instant::now();
            let file =
                std::fs::File::open(arg(2)?).map_err(|e| format!("{}: {e}", arg(2).unwrap()))?;
            let a = load_precomputed(
                brotli_decompressor::Decompressor::new(file, 1 << 16),
                info.street,
                Some(&info.id),
            )?;
            let hrc_ms = started.elapsed().as_secs_f64() * 1e3;
            let same = a.table() == &table[..];
            println!("{}: street {} buckets {}: {} (load: theta {native_ms:.0} ms, HRC brotli + SHA-256 {hrc_ms:.0} ms)",
                     arg(1)?, info.street, info.buckets, if same { "identical" } else { "DIFFERENT" });
            if same {
                Ok(())
            } else {
                Err("the tables differ".into())
            }
        }
        other => Err(format!("unknown command {other}; see the top of main.rs")),
    }
}

fn main() {
    // x86_64: the x86-64-v3 build beside this one, if any (on by default; THETA_X86_LEVEL=baseline: off).
    theta_runtime::x86_level::select_build();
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
        use theta_preflop::betting::OUTCOMES_3WAY;
        // Hand values 3 > 2 > 1; an outcome lists each player's finishing rank.
        for (index, ranks) in OUTCOMES_3WAY.iter().enumerate() {
            let value = |rank: u8| 4 - rank as i16;
            assert_eq!(
                outcome_3(value(ranks[0]), value(ranks[1]), value(ranks[2])),
                index,
                "{ranks:?}"
            );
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
