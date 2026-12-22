//! The port's side of `re/harness/run_eta.sh`: reads the lines of
//! `EtaHarness.java` on stdin and replays them with
//! [`theta_preflop::mc::TimeLeft`] (see `tests/common/time_left.rs`). Prints one
//! line per difference and a summary; `re/harness/compare_eta.py` runs both sides.

use std::io::BufRead;

#[path = "../tests/common/time_left.rs"]
mod time_left;

fn main() {
    let found = time_left::replay(std::io::stdin().lock().lines().map(|l| l.expect("a line")));
    for difference in &found.differences {
        println!("DIFFERENT {difference}");
    }
    println!(
        "{} steps compared, {} equal, {} different; {} more not comparable (clock ticked), \
         {} of the compared continue from HRC's state after such a step",
        found.compared,
        found.equal,
        found.compared - found.equal,
        found.ticks,
        found.resumed
    );
    println!(
        "estimates of the indicator: {}; looks that were not due: {}; steps with a time of arrival: {}; ETA texts: {:?}",
        found.estimates, found.waits, found.with_eta, found.texts
    );
    std::process::exit(i32::from(found.compared != found.equal));
}
