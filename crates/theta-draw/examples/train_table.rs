//! A long training of a deep hand ([`TableSpec::deep`]) for two to six players, kept as it goes.
//!
//!     cargo run --release -p theta-draw --example train_table -- OUT_FOLDER HOURS PLAYERS [THREADS]
//!
//! Goes on with the training OUT_FOLDER holds, if there is one. Theta reads strategy.bin as `deep-PLAYERS.bin` in the
//! badugi folder of its cache.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use theta_draw::solve::blueprint::BlueprintError;
use theta_draw::solve::table::{TableSpec, TableTrainer};

/// Of [`TableSpec::deep`].
const SEED: u64 = 1;
const SAVE_EVERY: Duration = Duration::from_secs(30 * 60);
/// Between looks at the clock.
const STEP: u64 = 20;

fn main() -> Result<(), BlueprintError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, hours, players, rest @ ..] = &args[..] else { usage() };
    let (Ok(hours), Ok(players)) = (hours.parse::<f64>(), players.parse::<usize>()) else { usage() };
    let threads = rest.first().map_or_else(theta_runtime::resources::threads, |t| t.parse().unwrap_or_else(|_| usage()));
    let spec = TableSpec::deep(players);
    let game = spec.describe();
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| BlueprintError::File(e.into()))?;
    let (state, strategy) = (out.join("state.bin"), out.join("strategy.bin"));
    let mut trainer = if state.exists() { TableTrainer::resume(spec, &state)? } else { TableTrainer::new(spec)? };
    println!("from {} passes, {threads} threads", trainer.passes());
    let (start, mut saved) = (Instant::now(), Instant::now());
    let end = Duration::from_secs_f64(hours * 3600.0);
    loop {
        let over = start.elapsed() >= end;
        if over || saved.elapsed() >= SAVE_EVERY {
            trainer.save(&state)?;
            trainer.strategy().save(&strategy)?;
            // What the files are of, for people and other programs.
            let about = format!("{{\"passes\":{},\"views\":{},\"seed\":{},\"hand_groups\":{},\"made_by\":\"train_table\",\"description\":{game}}}\n", trainer.passes(), trainer.views(), SEED, trainer.hand_groups());
            std::fs::write(out.join("game.json"), about).map_err(|e| BlueprintError::File(e.into()))?;
            println!("{} passes, {} views after {:.0} min", trainer.passes(), trainer.views(), start.elapsed().as_secs_f64() / 60.0);
            saved = Instant::now();
        }
        if over {
            return Ok(());
        }
        trainer.train(STEP, threads);
    }
}

fn usage() -> ! {
    eprintln!("train_table OUT_FOLDER HOURS PLAYERS [THREADS]");
    std::process::exit(2);
}
