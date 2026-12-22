//! Memory probe for the cross-platform memory check (results/mem_xplat_2026-12-19, CI job `mem-xplat`): what theta
//! reads as the machine's memory, and the real peak memory of a command, the same way on Linux, macOS and Windows.
//!
//!   mem_probe avail                    prints `total_bytes<TAB>available_bytes` (theta_runtime::sysinfo's readings)
//!   mem_probe run OUT -- CMD [ARGS..]  runs CMD (stdin, stdout, stderr inherited), waits, writes
//!                                      `peak_bytes<TAB>wall_s<TAB>exit_code<TAB>anon_bytes<TAB>file_bytes` to OUT
//!                                      and exits with CMD's code
//!
//! `anon_bytes` / `file_bytes` (Linux only, NA elsewhere): the largest `RssAnon` and `RssFile` of the child's
//! `/proc/PID/status`, sampled every 10 ms: how much of the peak is the process's own memory and how much is
//! file-backed pages (the program's code and read-only data, which the kernel can drop and read again).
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
            let (mut anon, mut file) = (None::<u64>, None::<u64>);
            let status = loop {
                if let Some(s) = child.try_wait().expect("wait for the child") {
                    break s;
                }
                if let Ok(text) = std::fs::read_to_string(format!("/proc/{}/status", child.id())) {
                    let field = |name: &str| {
                        text.lines().find_map(|l| l.strip_prefix(name)?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()).map(|kb| kb * 1024)
                    };
                    if let Some(a) = field("RssAnon:") {
                        anon = Some(anon.map_or(a, |x| x.max(a)));
                    }
                    if let Some(f) = field("RssFile:") {
                        file = Some(file.map_or(f, |x| x.max(f)));
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            let wall = start.elapsed().as_secs_f64();
            let peak = theta_runtime::os::child_peak_memory(&child).map_or_else(|| "NA".to_string(), |b| b.to_string());
            let code = status.code().unwrap_or(-1);
            let show = |v: Option<u64>| v.map_or_else(|| "NA".to_string(), |b| b.to_string());
            std::fs::write(&args[1], format!("{peak}\t{wall:.3}\t{code}\t{}\t{}\n", show(anon), show(file))).expect("write the result file");
            ExitCode::from(code.clamp(0, 255) as u8)
        }
        _ => {
            eprintln!("usage: mem_probe avail | mem_probe run OUT -- CMD [ARGS..]");
            ExitCode::from(2)
        }
    }
}
