//! Makes lessons for a net that values spots from draw 2 on (`solve::lessons`).
//!
//!     cargo run --release -p theta-draw --example draw_two_lessons -- FILE PLAYERS OUT HOURS [THREADS] [SEED] [TARGET_PCT]
//!
//! OUT grows by one record a lesson, all little-endian `f32`: the pot in big bets, what a perfect opponent still wins,
//! and then the two ranges and the two rows of values, each of KINDS numbers, the first to act first. OUT.json says what
//! it is of. Another run with another SEED may go on with the same OUT.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use theta_draw::hands::draw_value::Rng;
use theta_draw::solve::lessons::lesson;
use theta_draw::solve::table::{TableSpec, TableStrategy};
use theta_runtime::resources;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, players, out, hours, rest @ ..] = &args[..] else {
        eprintln!("draw_two_lessons FILE PLAYERS OUT HOURS [THREADS] [SEED] [TARGET_PCT]");
        std::process::exit(2);
    };
    let threads = rest
        .first()
        .map_or(Ok(resources::threads()), |x| x.parse())?;
    let seed: u64 = rest.get(1).map_or(Ok(1), |x| x.parse())?;
    let target: f64 = rest.get(2).map_or(Ok(0.5), |x| x.parse())?;
    let s = TableStrategy::open_filed(TableSpec::kept(players.parse()?), Path::new(file))?;
    let end = Instant::now() + Duration::from_secs_f64(3600.0 * hours.parse::<f64>()?);
    let to = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)?;
    let to = Mutex::new(std::io::BufWriter::new(to));
    let (made, next, begun) = (AtomicU64::new(0), AtomicU64::new(0), Instant::now());
    let about = format!(
        "{{\"kinds\":{},\"kinds_print\":\"{:016x}\",\"target_pct\":{target},\"made_by\":\"draw_two_lessons\",\"from_passes\":{},\"description\":{}}}\n",
        s.hand_groups(),
        s.kinds_print(),
        s.passes(),
        s.spec().describe()
    );
    theta_runtime::files::write_whole(Path::new(&format!("{out}.json")), about)?;
    let work = || {
        resources::as_worker(|| {
            while Instant::now() < end {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let mut rng = Rng::new(seed.wrapping_mul(1 << 40) + n);
                let x = match lesson(&s, &mut rng, target / 100.0) {
                    Ok(Some(x)) => x,
                    Ok(None) => continue,
                    Err(e) => {
                        eprintln!("lesson {n}: {e}");
                        continue;
                    }
                };
                let rows = x.ranges.iter().chain(&x.values).flatten();
                let all = [x.pot, x.off].into_iter().chain(rows.copied());
                let bytes: Vec<u8> = all.flat_map(f32::to_le_bytes).collect();
                let mut to = to.lock().expect("the file of lessons");
                // A lesson is whole in the file or not there.
                if let Err(e) = to.write_all(&bytes).and_then(|()| to.flush()) {
                    eprintln!("not written: {e}");
                    return;
                }
                let made = made.fetch_add(1, Ordering::Relaxed) + 1;
                if made.is_multiple_of(100) || made == 10 {
                    println!(
                        "{made} lessons after {:.1} min",
                        begun.elapsed().as_secs_f64() / 60.0
                    );
                }
            }
        })
    };
    std::thread::scope(|sc| (0..threads).for_each(|_| drop(sc.spawn(work))));
    println!("{} lessons", made.load(Ordering::Relaxed));
    Ok(())
}
