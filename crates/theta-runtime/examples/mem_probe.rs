//! Memory probe for the cross-platform memory check (results/mem_xplat_2026-12-19, CI job `mem-xplat`): what theta
//! reads as the machine's memory, and the real peak memory of a command, the same way on Linux, macOS and Windows.
//!
//!   mem_probe avail                    prints `total_bytes<TAB>available_bytes` (theta_runtime::sysinfo's readings)
//!   mem_probe run OUT -- CMD [ARGS..]  runs CMD (stdin, stdout, stderr inherited), waits, writes
//!                                      `peak_bytes<TAB>wall_s<TAB>exit_code` to OUT and exits with CMD's code
//!
//! The peak is [`theta_runtime::os::child_peak_memory`]: the child's peak resident set (Unix `ru_maxrss` of the
//! waited child, the figure GNU `time -v` / BSD `time -l` print) or peak working set (Windows `PeakWorkingSetSize`).

use std::process::{Command, ExitCode};
use std::time::Instant;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("avail") => {
            let show = |v: Option<u64>| v.map_or_else(|| "NA".to_string(), |b| b.to_string());
            println!("{}\t{}", show(theta_runtime::sysinfo::total_memory()), show(theta_runtime::sysinfo::available_memory()));
            ExitCode::SUCCESS
        }
        Some("run") if args.len() >= 4 && args[2] == "--" => {
            let start = Instant::now();
            let mut child = match Command::new(&args[3]).args(&args[4..]).spawn() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("mem_probe: cannot start {}: {e}", args[3]);
                    return ExitCode::from(127);
                }
            };
            let status = child.wait().expect("wait for the child");
            let wall = start.elapsed().as_secs_f64();
            let peak = theta_runtime::os::child_peak_memory(&child).map_or_else(|| "NA".to_string(), |b| b.to_string());
            let code = status.code().unwrap_or(-1);
            std::fs::write(&args[1], format!("{peak}\t{wall:.3}\t{code}\n")).expect("write the result file");
            ExitCode::from(code.clamp(0, 255) as u8)
        }
        _ => {
            eprintln!("usage: mem_probe avail | mem_probe run OUT -- CMD [ARGS..]");
            ExitCode::from(2)
        }
    }
}
