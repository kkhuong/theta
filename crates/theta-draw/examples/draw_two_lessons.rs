//! Makes lessons for a net that values spots from draw 2 on (`solve::lessons`).
//!
//!     cargo run --release -p theta-draw --example draw_two_lessons -- FILE PLAYERS OUT HOURS [THREADS] [SEED] [HOW]
//!
//! HOW: `processor` solves each to 0.2% of the pot, `card` (feature `gpu-cubecl`) 100 passes of 128 side by side, `open`
//! leaves them to `scripts/badugi/draw_two_gpu.py`.
//!
//! OUT grows by one record a lesson, all little-endian `f32`: the pot in big bets, what a perfect opponent still wins,
//! and then the two ranges and the two rows of values, each of BUCKETS numbers, the first to act first. OUT.json says what
//! it is of and how it was made, and OUT.tables holds what `draw_two_gpu.py` needs: as `f32` the left and right factors,
//! the strength, the cards thrown with one and two draws left, and the two draws (`lessons::Tables`). A run makes its own
//! file, so what is in one has one source and no spot twice; give each its own SEED.

use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use theta_draw::hands::draw_value::Rng;
use theta_draw::solve::lessons::{question, tables, Lesson, Question};
use theta_draw::solve::table::{TableSpec, TableStrategy};
use theta_runtime::resources;

/// Passes on the card, and spots side by side.
const ON_CARD: (u32, usize) = (100, 128);
/// To what share of the pot the processor solves.
const TARGET: f64 = 0.002;

#[derive(Clone, Copy, PartialEq)]
enum How {
    Processor,
    Card,
    Open,
}

type Failure = Box<dyn std::error::Error>;

fn bytes(x: &Lesson) -> Vec<u8> {
    let rows = x.ranges.iter().chain(&x.values).flatten();
    let all = [x.pot, x.off].into_iter().chain(rows.copied());
    all.flat_map(f32::to_le_bytes).collect()
}

/// Spots, none of them twice, until `end` or until nobody takes them.
fn ask(
    s: &TableStrategy,
    seed: u64,
    next: &AtomicU64,
    seen: &Mutex<HashSet<u64>>,
    end: Instant,
    to: SyncSender<Result<Question, String>>,
) {
    while Instant::now() < end {
        let n = next.fetch_add(1, Ordering::Relaxed);
        let mut rng = Rng::new(seed.wrapping_mul(1 << 40) + n);
        let x = match question(s, &mut rng) {
            Ok(Some(x)) if seen.lock().expect("the spots so far").insert(x.print()) => Ok(x),
            Ok(_) => continue,
            Err(e) => Err(format!("spot {n}: {e}")),
        };
        if to.send(x).is_err() {
            return;
        }
    }
}

#[cfg(feature = "gpu-cubecl")]
fn on_card(s: &TableStrategy, spots: &[Question]) -> Result<Vec<Lesson>, Failure> {
    Ok(theta_draw::solve::lessons::solve_on_card(
        s, spots, ON_CARD.0,
    )?)
}

#[cfg(not(feature = "gpu-cubecl"))]
fn on_card(_: &TableStrategy, _: &[Question]) -> Result<Vec<Lesson>, Failure> {
    Err("built without the feature gpu-cubecl".into())
}

fn main() -> Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, players, out, hours, rest @ ..] = &args[..] else {
        eprintln!(
            "draw_two_lessons FILE PLAYERS OUT HOURS [THREADS] [SEED] [processor | card | open]"
        );
        std::process::exit(2);
    };
    let threads = rest
        .first()
        .map_or(Ok(resources::threads()), |x| x.parse())?;
    let seed: u64 = rest.get(1).map_or(Ok(1), |x| x.parse())?;
    let word = rest.get(2).map_or("processor", |x| x);
    let how = match word {
        "processor" => How::Processor,
        "card" => How::Card,
        "open" => How::Open,
        _ => return Err(format!("{word}: processor, card or open").into()),
    };
    let s = TableStrategy::open_filed(TableSpec::kept(players.parse()?), Path::new(file))?;
    let end = Instant::now() + Duration::from_secs_f64(3600.0 * hours.parse::<f64>()?);
    let mut to = std::io::BufWriter::new(std::fs::File::create_new(out)?);
    let t = tables(&s);
    let about = format!(
        concat!(
            r#"{{"buckets":{},"factors":{},"buckets_print":"{:016x}","made_by":"draw_two_lessons","solved":"{}","#,
            r#""processor_target":{},"card_passes":{},"from_passes":{},"seed":{},"description":{}}}"#,
            "\n"
        ),
        s.hand_groups(),
        t.factors,
        s.buckets_print(),
        word,
        TARGET,
        ON_CARD.0,
        s.passes(),
        seed,
        s.spec().describe()
    );
    theta_runtime::files::write_whole(Path::new(&format!("{out}.json")), about)?;
    let [one, two] = &t.draws;
    let rows = [
        &t.left,
        &t.right,
        &t.strength,
        &t.count[0],
        &t.count[1],
        one,
        two,
    ];
    let rows: Vec<u8> = rows
        .into_iter()
        .flatten()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    theta_runtime::files::write_whole(Path::new(&format!("{out}.tables")), rows)?;

    let (next, seen, begun) = (AtomicU64::new(0), Mutex::default(), Instant::now());
    let (asks, asked) = sync_channel(2 * ON_CARD.1);
    let asked = Mutex::new(asked);
    let (answers, answered) = sync_channel::<Result<Vec<Lesson>, String>>(8);
    // The processor solves where it asks; a card takes the spots of all threads.
    let solvers = if how == How::Processor { threads } else { 1 };
    let askers = if how == How::Processor {
        threads.div_ceil(8)
    } else {
        threads
    };
    let many = if how == How::Processor { 1 } else { ON_CARD.1 };
    let solver = |answers: SyncSender<Result<Vec<Lesson>, String>>| loop {
        let some: Result<Vec<Question>, String> = asked
            .lock()
            .expect("the spots asked")
            .iter()
            .take(many)
            .collect();
        let solved = some.and_then(|some| match how {
            _ if some.is_empty() => Ok(Vec::new()),
            How::Card => on_card(&s, &some).map_err(|e| e.to_string()),
            How::Open => Ok(some.iter().map(Question::open).collect()),
            How::Processor => resources::as_worker(|| {
                some.iter()
                    .map(|x| x.solve(&s, TARGET))
                    .collect::<Result<_, _>>()
            })
            .map_err(|e| e.to_string()),
        });
        let last = !matches!(&solved, Ok(x) if !x.is_empty());
        if answers.send(solved).is_err() || last {
            return;
        }
    };
    std::thread::scope(|sc| -> Result<(), Failure> {
        for _ in 0..askers {
            let asks = asks.clone();
            sc.spawn(|| ask(&s, seed, &next, &seen, end, asks));
        }
        drop(asks);
        for _ in 0..solvers {
            let answers = answers.clone();
            sc.spawn(|| solver(answers));
        }
        drop(answers);
        let (mut made, mut said) = (0, Instant::now());
        for some in answered {
            for x in some.unwrap_or_else(|e| failed(&e)) {
                if !x.values.iter().flatten().all(|v| v.is_finite()) {
                    failed(&format!("no number in lesson {made}"));
                }
                to.write_all(&bytes(&x))
                    .unwrap_or_else(|e| failed(&format!("not written: {e}")));
                made += 1;
            }
            to.flush()
                .unwrap_or_else(|e| failed(&format!("not written: {e}")));
            if said.elapsed().as_secs() >= 60 {
                said = Instant::now();
                println!(
                    "{made} lessons, {:.0} an hour",
                    made as f64 / begun.elapsed().as_secs_f64() * 3600.0
                );
            }
        }
        println!(
            "{made} lessons in {:.1} min",
            begun.elapsed().as_secs_f64() / 60.0
        );
        Ok(())
    })
}

/// A wrong or torn lesson must not be followed by others.
fn failed(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1);
}
