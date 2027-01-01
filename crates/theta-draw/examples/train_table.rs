//! A long training of a whole hand for two to six players, kept as it goes.
//!
//!     cargo run --release -p theta-draw --example train_table -- OUT_FOLDER HOURS THREADS PLAYERS STACK POT_STEP BETTOR GROUPED
//!
//! STACK in chips at limit 10/20. POT_STEP: pots that differ by less than so many percent are played alike, 0 for none.
//! BETTOR: 1 to remember who bet last in the round before. GROUPED: 1 to look at the
//! other seats less closely, for four players and more. Goes on with the training OUT_FOLDER holds, if there is one.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use theta_draw::solve::blueprint::BlueprintError;
use theta_draw::solve::table::{Crowd, Pots, TableSpec, TableTrainer};

const SEED: u64 = 1;
const SAVE_EVERY: Duration = Duration::from_secs(30 * 60);
/// Between looks at the clock.
const STEP: u64 = 20;

fn main() -> Result<(), BlueprintError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, hours, rest @ ..] = &args[..] else { usage() };
    let numbers: Vec<u32> = rest.iter().map(|x| x.parse().unwrap_or_else(|_| usage())).collect();
    let (&[threads, players, stack, step, bettor, grouped], Ok(hours)) = (&numbers[..], hours.parse::<f64>()) else { usage() };
    let pots = if step == 0 { Pots::Exact } else { Pots::Steps(step) };
    let crowd = if grouped > 0 { Crowd::Grouped } else { Crowd::Exact };
    let spec = TableSpec { pots, crowd, bettor: bettor > 0, ..TableSpec::whole_hand(players as usize, stack, SEED) };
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
            println!("{} passes, {} views after {:.0} min", trainer.passes(), trainer.views(), start.elapsed().as_secs_f64() / 60.0);
            saved = Instant::now();
        }
        if over {
            return Ok(());
        }
        trainer.train(STEP, threads as usize);
    }
}

fn usage() -> ! {
    eprintln!("train_table OUT_FOLDER HOURS THREADS PLAYERS STACK POT_STEP BETTOR GROUPED");
    std::process::exit(2);
}
