//! A long training of the whole heads-up hand, kept as it goes: the state to go on from, and the strategy so far.
//!
//!     cargo run --release -p theta-draw --example train_badugi -- OUT_FOLDER HOURS [THREADS]
//!
//! Goes on with the training OUT_FOLDER holds, if there is one.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use theta_draw::solve::blueprint::Blueprint;
use theta_draw::solve::pairs::SamplerSpec;
use theta_draw::solve::ranges::RangeTrainer;
use theta_draw::solve::strategy::Trainer;
use theta_draw::solve::StoreError;

const STACK: u32 = 200;
const SEED: u64 = 1;
const SAVE_EVERY: Duration = Duration::from_secs(15 * 60);
/// Between looks at the clock.
const STEP: u64 = 100;

fn main() -> Result<(), StoreError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, hours, rest @ ..] = &args[..] else {
        eprintln!("train_badugi OUT_FOLDER HOURS [THREADS]");
        std::process::exit(2);
    };
    let (out, hours) = (
        PathBuf::from(out),
        hours.parse::<f64>().expect("HOURS: a number"),
    );
    let threads = rest
        .first()
        .map_or_else(theta_runtime::resources::threads, |t| {
            t.parse().expect("THREADS: a whole number")
        });
    let spec = SamplerSpec::long_training(STACK, SEED);
    std::fs::create_dir_all(&out).expect("OUT_FOLDER");
    let (state, strategy) = (out.join("state.bin"), out.join("strategy.bin"));
    let mut trainer = if state.exists() {
        RangeTrainer::resume(spec.clone(), &state)?
    } else {
        RangeTrainer::new(spec.clone())?
    };
    println!("from {} passes, {threads} threads", trainer.passes());
    let (start, mut saved) = (Instant::now(), Instant::now());
    let end = Duration::from_secs_f64(hours * 3600.0);
    loop {
        let over = start.elapsed() >= end;
        if over || saved.elapsed() >= SAVE_EVERY {
            trainer.save(&state)?;
            Blueprint::so_far(&trainer, spec.clone())?.save(&strategy)?;
            println!(
                "{} passes after {:.0} min",
                trainer.passes(),
                start.elapsed().as_secs_f64() / 60.0
            );
            saved = Instant::now();
        }
        if over {
            return Ok(());
        }
        trainer.train(STEP, threads)?;
    }
}
