//! The spot ledger's command line (docs/USAGE.md, "Spot ledger"):
//!
//!   cargo run --release -p theta-ledger --example ledger -- [--ledger PATH] COMMAND ...
//!
//! The ledger file: --ledger PATH, else $LEDGER. Commands:
//!   init DS [--base N] [--limit N]            create a dataset (its own number space, first number N, default 0)
//!   exclude DS A B WHY...                     numbers [A, B) belong to someone else: never claimed
//!   claim DS COUNT [--worker W] [--machine M] [--ttl SECS]
//!   assign DS COUNT --worker POD [--machine M] [--ttl-hours H]   a block for a pod (default 48 h); prints LEDGER_RANGE
//!   renew ID [--ttl SECS]   release ID   done DS A B   fail DS N WHY...   skip DS A B WHY...   retry DS [A B]
//!   status [--json]                           datasets and leases
//!   gaps DS [--upto N]                        unfinished numbers below the frontier (or N)
//!   reconcile DS FILE... [--merge OUT] [--key n] [--ver-key label_version]   mark the files' spots done, report duplicates and gaps, write OUT
//!   compact                                   shrink the log to a snapshot

use std::path::PathBuf;
use theta_ledger::ledger::{err, Result};
use theta_ledger::reconcile::reconcile;
use theta_ledger::{now, Ledger, Worker};

const HELP: &str = include_str!("ledger.rs");

fn fmt_ranges(r: &[(u64, u64)]) -> String {
    r.iter()
        .map(|(a, b)| format!("{a}..{b}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Removes `flag VALUE` from the arguments and returns the value.
fn take(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let i = args.iter().position(|a| a == flag)?;
    args.remove(i);
    (i < args.len()).then(|| args.remove(i))
}

fn num(s: &str) -> Result<u64> {
    s.replace('_', "")
        .parse()
        .or_else(|_| err(format!("{s:?} is not a number")))
}

fn float(s: Option<String>, default: f64, what: &str) -> Result<f64> {
    s.map_or(Ok(default), |v| {
        v.parse::<f64>()
            .or_else(|_| err(format!("{what}: {v:?} is not a number")))
    })
}

fn arg(args: &[String], i: usize, what: &str) -> Result<String> {
    args.get(i)
        .cloned()
        .map_or_else(|| err(format!("missing {what}")), Ok)
}

fn rest(args: &[String], from: usize) -> String {
    args.get(from..).unwrap_or(&[]).join(" ")
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let path = take(&mut args, "--ledger")
        .or_else(|| std::env::var("LEDGER").ok().filter(|v| !v.is_empty()));
    let json = args
        .iter()
        .position(|a| a == "--json")
        .map(|i| args.remove(i))
        .is_some();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        for l in HELP.lines().take_while(|l| l.starts_with("//")) {
            println!(
                "{}",
                l.trim_start_matches("//!")
                    .trim_start_matches("//")
                    .trim_start_matches(' ')
            );
        }
        return Ok(());
    }
    let Some(path) = path else {
        return err("no ledger: pass --ledger PATH or set LEDGER");
    };
    let mut l = Ledger::open(&path)?;
    let cmd = args.remove(0);
    let who = |args: &mut Vec<String>| {
        let machine = take(args, "--machine").unwrap_or_else(theta_ledger::feed::host_name);
        Worker {
            worker: take(args, "--worker").unwrap_or_else(|| format!("{machine}-cli")),
            machine,
        }
    };
    match cmd.as_str() {
        "init" => {
            let (base, limit, ver) = (
                take(&mut args, "--base"),
                take(&mut args, "--limit"),
                take(&mut args, "--ver"),
            );
            let ds = arg(&args, 0, "DS")?;
            l.define_dataset_v(
                &ds,
                base.map_or(Ok(0), |b| num(&b))?,
                limit.map(|v| num(&v)).transpose()?,
                ver.as_deref(),
            )?;
            println!("dataset {ds} ready");
        }
        "exclude" => l.exclude(
            &arg(&args, 0, "DS")?,
            num(&arg(&args, 1, "A")?)?,
            num(&arg(&args, 2, "B")?)?,
            &rest(&args, 3),
        )?,
        "claim" | "assign" => {
            let ttl = if cmd == "assign" {
                float(take(&mut args, "--ttl-hours"), 48.0, "--ttl-hours")? * 3600.0
            } else {
                float(take(&mut args, "--ttl"), 1800.0, "--ttl")?
            };
            let w = who(&mut args);
            let (ds, count) = (arg(&args, 0, "DS")?, num(&arg(&args, 1, "COUNT")?)?);
            let lease = if cmd == "assign" {
                l.assign(&ds, count, &w, ttl, now())?
            } else {
                l.claim(&ds, count, &w, ttl, now())?
            };
            match lease {
                Some(x) => println!(
                    "lease {} {} {}\nLEDGER_RANGE={}",
                    x.id,
                    ds,
                    fmt_ranges(&x.ranges),
                    fmt_ranges(&x.ranges)
                ),
                None => {
                    println!("nothing free in {ds}");
                    std::process::exit(3);
                }
            }
        }
        "renew" => {
            let ttl = float(take(&mut args, "--ttl"), 1800.0, "--ttl")?;
            l.renew(num(&arg(&args, 0, "ID")?)?, ttl, now())?
        }
        "release" => l.release(num(&arg(&args, 0, "ID")?)?, now())?,
        "done" => l.done(
            &arg(&args, 0, "DS")?,
            num(&arg(&args, 1, "A")?)?,
            num(&arg(&args, 2, "B")?)?,
            None,
        )?,
        "fail" => l.fail(
            &arg(&args, 0, "DS")?,
            num(&arg(&args, 1, "N")?)?,
            &rest(&args, 2),
            "cli",
        )?,
        "skip" => l.skip(
            &arg(&args, 0, "DS")?,
            num(&arg(&args, 1, "A")?)?,
            num(&arg(&args, 2, "B")?)?,
            &rest(&args, 3),
        )?,
        "retry" => {
            let (a, b) = if args.len() >= 3 {
                (num(&args[1])?, num(&args[2])?)
            } else {
                (0, u64::MAX)
            };
            l.retry(&arg(&args, 0, "DS")?, a, b)?;
        }
        "gaps" => {
            let upto = take(&mut args, "--upto").map(|v| num(&v)).transpose()?;
            let g = l.gaps(&arg(&args, 0, "DS")?, upto)?;
            println!(
                "{} numbers in {} ranges: {}",
                g.iter().map(|r| r.1 - r.0).sum::<u64>(),
                g.len(),
                fmt_ranges(&g)
            );
        }
        "reconcile" => {
            let (merge, key) = (
                take(&mut args, "--merge"),
                take(&mut args, "--key").unwrap_or_else(|| "n".into()),
            );
            let ver_key = take(&mut args, "--ver-key").unwrap_or_else(|| "label_version".into());
            let ds = arg(&args, 0, "DS")?;
            let files: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
            if files.is_empty() {
                return err("reconcile DS FILE...");
            }
            let r = reconcile(
                &mut l,
                &ds,
                &files,
                &key,
                &ver_key,
                merge.as_deref().map(std::path::Path::new),
            )?;
            println!(
                "{} files, {} lines ({} without a number, {} torn tails), {} unique spots",
                r.files, r.lines, r.bad_lines, r.torn_tails, r.unique
            );
            println!(
                "newly done {}, already done in the ledger {}",
                r.newly_done, r.already_done
            );
            let extra: u64 = r.duplicates.iter().map(|d| d.1 as u64 - 1).sum();
            let list: Vec<String> = r
                .duplicates
                .iter()
                .take(20)
                .map(|d| format!("{}x{}", d.0, d.1))
                .collect();
            println!(
                "duplicates: {} numbers ({extra} extra lines) {}",
                r.duplicates.len(),
                list.join(" ")
            );
            println!(
                "label versions (lines per version): {}",
                r.by_version
                    .iter()
                    .map(|(v, c)| format!("{v}={c}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            if !r.commits.is_empty() {
                println!(
                    "engine commits named in the versions (lines): {}",
                    r.commits
                        .iter()
                        .map(|(c, n)| format!("{c}={n}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
            }
            if !r.version_conflicts.is_empty() {
                let list: Vec<String> = r
                    .version_conflicts
                    .iter()
                    .take(10)
                    .map(|(n, v)| format!("{n}[{}]", v.join("|")))
                    .collect();
                println!(
                    "SAME NUMBER, DIFFERENT LABEL VERSIONS (not duplicates): {} numbers {}",
                    r.version_conflicts.len(),
                    list.join(" ")
                );
            }
            if !r.stale.is_empty() {
                println!("STALE (only another label version than the dataset's; not marked done): {} e.g. {:?}", r.stale.len(), &r.stale[..r.stale.len().min(10)]);
            }
            if !r.outside.is_empty() {
                println!(
                    "OUTSIDE the dataset's numbers (not marked): {} e.g. {:?}",
                    r.outside.len(),
                    &r.outside[..r.outside.len().min(10)]
                );
            }
            println!(
                "gaps below the frontier: {} numbers: {}",
                r.gap_count(),
                fmt_ranges(&r.gaps[..r.gaps.len().min(30)])
            );
            if let (Some(m), Some(out)) = (r.merged, merge) {
                println!("merged {m} lines to {out}");
            }
        }
        "compact" => {
            let (a, b) = l.compact(now())?;
            println!("log {a} -> {b} bytes");
        }
        "status" => {
            let s = l.refresh()?.clone();
            let t = now();
            if json {
                let ds: Vec<_> = s
                    .datasets
                    .iter()
                    .map(|(n, d)| serde_json::json!({"ds": n, "base": d.base, "limit": d.limit, "done": d.done.len(), "failed": d.failed.len(),
                        "skipped": d.skipped.len(), "frontier": s.frontier(n)}))
                    .collect();
                let ls: Vec<_> = s
                    .leases
                    .values()
                    .map(|x| serde_json::json!({"id": x.id, "ds": x.ds, "ranges": x.ranges, "worker": x.worker, "machine": x.machine,
                        "remote": x.remote, "active": x.active(t), "expires_in": x.until - t, "unfinished": s.unfinished(x)}))
                    .collect();
                println!(
                    "{}",
                    serde_json::json!({"datasets": ds, "leases": ls, "bad_lines": s.bad_lines, "orphans": s.orphans})
                );
            } else {
                for (n, d) in &s.datasets {
                    let leased: u64 = s
                        .leases
                        .values()
                        .filter(|x| &x.ds == n && x.active(t))
                        .map(|x| s.unfinished(x))
                        .sum();
                    let stale: u64 = s
                        .leases
                        .values()
                        .filter(|x| &x.ds == n && !x.active(t) && !x.released)
                        .map(|x| s.unfinished(x))
                        .sum();
                    println!(
                        "{n}: base {} frontier {} | done {} failed {} skipped {} | in progress {leased} | expired unfinished {stale} (back in the pool){}",
                        d.base,
                        s.frontier(n),
                        d.done.len(),
                        d.failed.len(),
                        d.skipped.len(),
                        d.limit.map_or(String::new(), |x| format!(" | limit {x}"))
                    );
                }
                for x in s.leases.values().filter(|x| x.active(t)) {
                    println!(
                        "  lease {} {} {} on {} {}: {} unfinished, expires in {:.0} s{}",
                        x.id,
                        x.ds,
                        fmt_ranges(&x.ranges),
                        x.worker,
                        x.machine,
                        s.unfinished(x),
                        x.until - t,
                        if x.remote { " (remote block)" } else { "" }
                    );
                }
                if s.bad_lines + s.orphans > 0 {
                    println!(
                        "note: {} unreadable log lines, {} events naming something unknown",
                        s.bad_lines, s.orphans
                    );
                }
            }
        }
        other => return err(format!("unknown command {other:?} (--help)")),
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("ledger: {e}");
        std::process::exit(1);
    }
}
