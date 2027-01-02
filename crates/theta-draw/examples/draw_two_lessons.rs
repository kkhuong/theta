//! Makes lessons for a net that values spots from draw 2 on (`solve::lessons`).
//!
//!     cargo run --release -p theta-draw --example draw_two_lessons -- FILE PLAYERS OUT HOURS [THREADS] [SEED] [HOW] [NET]
//!
//! HOW: `processor` solves each to 0.2% of the pot, `card` (feature `gpu-cubecl`) 200 passes of 128 side by side, `open`
//! leaves them to `scripts/badugi/draw_two_gpu.py`. `check` makes none: it holds the card to the processor on spots like
//! those it is to solve, and fails where they differ. Run it on every sort of card before `card`.
//!
//! With NET, a net already trained, the spots are not made up: they are those the net is asked about while draw 1 is
//! solved with it.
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
use theta_draw::solve::lessons::{question, tables, Asker, Lesson, Question};
#[cfg(feature = "gpu-cubecl")]
use theta_draw::solve::table::CardGrade;
use theta_draw::solve::table::{TableSpec, TableStrategy};
use theta_runtime::resources;

/// Passes on the card, and spots side by side.
const ON_CARD: (u32, usize) = (200, 128);
/// To what share of the pot the processor solves.
const TARGET: f64 = 0.002;
/// A lesson this far from solved, as a share of the pot, says that something is wrong.
const FAR: f32 = 0.05;
/// `check`: how many spots, how many at once, and for how many passes each step of the card is compared.
#[cfg(feature = "gpu-cubecl")]
const CHECKED: (usize, usize, u32) = (128, 16, 20);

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
    asker: Option<&Asker>,
    seed: u64,
    next: &AtomicU64,
    seen: &Mutex<HashSet<u64>>,
    end: Instant,
    to: SyncSender<Result<Question, String>>,
) {
    while Instant::now() < end {
        let n = next.fetch_add(1, Ordering::Relaxed);
        let mut rng = Rng::new(seed.wrapping_mul(1 << 40) + n);
        let some = match asker {
            Some(asker) => asker.questions(&mut rng),
            None => question(s, &mut rng).map(|x| x.into_iter().collect()),
        };
        let some: Vec<Result<Question, String>> = match some {
            Ok(some) => some.into_iter().map(Ok).collect(),
            Err(e) => vec![Err(format!("spot {n}: {e}"))],
        };
        for x in some {
            let new = |x: &Question| seen.lock().expect("the spots so far").insert(x.print());
            if x.as_ref().is_ok_and(|x| !new(x)) {
                continue;
            }
            // One solve of draw 1 asks more than is solved in minutes.
            if Instant::now() >= end || to.send(x).is_err() {
                return;
            }
        }
    }
}

#[cfg(feature = "gpu-cubecl")]
fn on_card(s: &TableStrategy, spots: &[Question]) -> Result<Vec<Lesson>, Failure> {
    Ok(theta_draw::solve::lessons::solve_on_card(
        s, spots, ON_CARD.0,
    )?)
}

#[cfg(feature = "gpu-cubecl")]
fn check(s: &TableStrategy, seed: u64) -> Result<(), Failure> {
    let (begun, mut rng) = (Instant::now(), Rng::new(seed));
    let (many, at_once, steps) = CHECKED;
    let mut found = Vec::new();
    while found.len() < many {
        let mut spots = Vec::new();
        while spots.len() < at_once {
            spots.extend(question(s, &mut rng)?);
        }
        found.extend(theta_draw::solve::lessons::check_card(
            s, &spots, steps, ON_CARD.0,
        )?);
    }
    let mean =
        |of: &dyn Fn(&(f32, CardGrade)) -> f64| found.iter().map(of).sum::<f64>() / many as f64;
    let most = |of: &dyn Fn(&(f32, CardGrade)) -> f64| found.iter().map(of).fold(0.0, f64::max);
    let (step, off, misread) = (
        most(&|x| x.0.into()),
        most(&|x| x.1.off),
        most(&|x| x.1.misread.into()),
    );
    println!(
        "{many} spots, % of the pot: a step of the card is at most {:.5} from the processor's; after {} passes a perfect \
         opponent wins {:.3}, at most {:.3}; the card is at most {:.5} wrong about its own strategy ({:.0} s)",
        100.0 * step,
        ON_CARD.0,
        100.0 * mean(&|x| x.1.off),
        100.0 * off,
        100.0 * misread,
        begun.elapsed().as_secs_f64()
    );
    let right =
        step < 1e-4 && off < 0.01 && misread < 1e-3 && found.iter().all(|x| x.1.off.is_finite());
    if right {
        Ok(())
    } else {
        Err(format!("the card is wrong: {found:?}").into())
    }
}

#[cfg(not(feature = "gpu-cubecl"))]
fn check(_: &TableStrategy, _: u64) -> Result<(), Failure> {
    Err("built without the feature gpu-cubecl".into())
}

#[cfg(not(feature = "gpu-cubecl"))]
fn on_card(_: &TableStrategy, _: &[Question]) -> Result<Vec<Lesson>, Failure> {
    Err("built without the feature gpu-cubecl".into())
}

fn main() -> Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, players, out, hours, rest @ ..] = &args[..] else {
        eprintln!(
            "draw_two_lessons FILE PLAYERS OUT HOURS [THREADS] [SEED] [processor | card | open | check] [NET]"
        );
        std::process::exit(2);
    };
    let threads = rest
        .first()
        .map_or(Ok(resources::threads()), |x| x.parse())?;
    let seed: u64 = rest.get(1).map_or(Ok(1), |x| x.parse())?;
    let word = rest.get(2).map_or("processor", |x| x);
    let s = TableStrategy::open_filed(TableSpec::kept(players.parse()?), Path::new(file))?;
    let how = match word {
        "check" => return check(&s, seed),
        "processor" => How::Processor,
        "card" => How::Card,
        "open" => How::Open,
        _ => return Err(format!("{word}: processor, card, open or check").into()),
    };
    let asker = rest.get(3).map(|net| Asker::new(&s, Path::new(net)));
    let asker = asker.transpose()?;
    let end = Instant::now() + Duration::from_secs_f64(3600.0 * hours.parse::<f64>()?);
    let mut to = std::io::BufWriter::new(std::fs::File::create_new(out)?);
    let t = tables(&s);
    let about = format!(
        concat!(
            r#"{{"buckets":{},"factors":{},"buckets_print":"{:016x}","made_by":"draw_two_lessons","solved":"{}","#,
            r#""processor_target":{},"card_passes":{},"asked_by_a_net":{},"from_passes":{},"seed":{},"description":{}}}"#,
            "\n"
        ),
        s.hand_groups(),
        t.factors,
        s.buckets_print(),
        word,
        TARGET,
        ON_CARD.0,
        asker.is_some(),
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
            sc.spawn(|| {
                resources::as_worker(|| ask(&s, asker.as_ref(), seed, &next, &seen, end, asks))
            });
        }
        drop(asks);
        for _ in 0..solvers {
            let answers = answers.clone();
            sc.spawn(|| solver(answers));
        }
        drop(answers);
        let (mut made, mut said) = (0, Instant::now());
        let (mut off, mut worst) = (0.0, 0f32);
        for some in answered {
            for x in some.unwrap_or_else(|e| failed(&e)) {
                if !x.values.iter().flatten().all(|v| v.is_finite()) {
                    failed(&format!("no number in lesson {made}"));
                }
                if how != How::Open {
                    if x.off.is_nan() || x.off > FAR {
                        failed(&format!(
                            "lesson {made} is {} of the pot from solved",
                            x.off
                        ));
                    }
                    (off, worst) = (off + f64::from(x.off), worst.max(x.off));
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
            "{made} lessons in {:.1} min, {:.3}% of the pot from solved, the worst {:.3}%",
            begun.elapsed().as_secs_f64() / 60.0,
            100.0 * off / f64::from(made.max(1)),
            100.0 * worst
        );
        Ok(())
    })
}

/// A wrong or torn lesson must not be followed by others.
fn failed(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1);
}
