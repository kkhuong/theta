//! A long training of a deep hand ([`TableSpec::kept`]) for two to six players, kept as it goes.
//!
//!     cargo run --release -p theta-draw --example train_table -- OUT_FOLDER HOURS PLAYERS [THREADS] [BIG_BLINDS]
//!
//! Goes on with the training OUT_FOLDER holds, if there is one. Theta reads strategy.bin as `PLAYERSmax.bin` in the
//! badugi folder of its cache.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use theta_draw::solve::table::{TableSpec, TableTrainer};
use theta_draw::solve::StoreError;

const SAVE_EVERY: Duration = Duration::from_secs(30 * 60);
/// Between looks at the clock.
const STEP: u64 = 20;

fn main() -> Result<(), StoreError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, hours, players, rest @ ..] = &args[..] else {
        usage()
    };
    let (Ok(hours), Ok(players)) = (hours.parse::<f64>(), players.parse::<usize>()) else {
        usage()
    };
    let threads = rest
        .first()
        .map_or_else(theta_runtime::resources::threads, |t| {
            t.parse().unwrap_or_else(|_| usage())
        });
    let spec = match rest.get(1).map(|b| b.parse()) {
        None => TableSpec::kept(players),
        Some(Ok(big_blinds)) => TableSpec::kept_with(players, big_blinds),
        Some(Err(_)) => usage(),
    };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| StoreError::File(e.into()))?;
    let state = out.join("state.bin");
    let mut trainer = if state.exists() {
        TableTrainer::resume(spec, &state)?
    } else {
        TableTrainer::new(spec)?
    };
    println!("from {} passes, {threads} threads", trainer.passes());
    let (start, mut saved) = (Instant::now(), Instant::now());
    let end = Duration::from_secs_f64(hours * 3600.0);
    loop {
        let over = start.elapsed() >= end;
        if over || saved.elapsed() >= SAVE_EVERY {
            // A full disk must not end hours of training: it goes on, and tries again at the next turn.
            match save(&trainer, &out) {
                Ok(()) => println!(
                    "{} passes, {} views after {:.0} min",
                    trainer.passes(),
                    trainer.views(),
                    start.elapsed().as_secs_f64() / 60.0
                ),
                Err(e) if over => return Err(e),
                Err(e) => println!("not saved at {} passes: {e}", trainer.passes()),
            }
            saved = Instant::now();
        }
        if over {
            return Ok(());
        }
        trainer.train(STEP, threads);
    }
}

/// The training to go on from, the one before it, the strategy, and what they are of.
fn save(trainer: &TableTrainer, out: &Path) -> Result<(), StoreError> {
    let io = |e: std::io::Error| StoreError::File(e.into());
    let state = out.join("state.bin");
    if state.exists() {
        let before = out.join("state-before.bin");
        if before.exists() {
            std::fs::remove_file(&before).map_err(io)?;
        }
        // A second name for the same bytes: the new file takes the first name only once it is whole.
        std::fs::hard_link(&state, &before).map_err(io)?;
    }
    trainer.save(&state)?;
    trainer.strategy().save(&out.join("strategy.bin"))?;
    let about = format!(
        "{{\"passes\":{},\"views\":{},\"hand_groups\":{},\"made_by\":\"train_table\",\"average_now\":\"{}\",\"description\":{}}}\n",
        trainer.passes(),
        trainer.views(),
        trainer.hand_groups(),
        trainer.averaged_now(),
        trainer.spec().describe()
    );
    theta_runtime::files::write_whole(&out.join("game.json"), about).map_err(io)
}

fn usage() -> ! {
    eprintln!("train_table OUT_FOLDER HOURS PLAYERS [THREADS] [BIG_BLINDS]");
    std::process::exit(2);
}
