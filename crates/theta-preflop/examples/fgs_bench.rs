//! Timing of Future Game Simulation and ICM on final-table spots (results/batch_2026-12-14.md).
//!
//! usage: cargo run --release --example fgs_bench -- <spot> <depth> [repeats]
//!        cargo run --release --example fgs_bench -- icm <players> [repeats]     (THETA_FGS_METHOD=many: icm_many)
//!        cargo run --release --example fgs_bench -- mtt <others> [repeats]     (THETA_FGS_METHOD=hrc|de|demany|hrcmtt)
//!        cargo run --release --example fgs_bench -- mtt<others> 0 [repeats]   (MTT ICM Nash tree, DE-ICM)
//!        cargo run --release --example fgs_bench -- tables                     (load time of the equity tables)
//!
//! Spots: `ft9` (9 handed, 10-25bb, BB ante 1bb from the stack posted first), `ft6` (6 handed,
//! 12-25bb, BB ante), `ft3` / `ft4` / `ft7` (3, 4 and 7 handed, the same way), `ft6ko` (ft6 with knockout bounties), `ft8nl` (8 handed, next blind level
//! from depth 2). Each run builds a push/fold Nash solver under FGS (valuing every end of the
//! tree, which is where FGS spends its time) and prints the median wall time and a checksum of
//! the end equities, so `THETA_FGS=classic` and the default can be compared. With
//! `FGS_BENCH_DUMP=FILE` a tree spot also writes `pool <prize pool>` and then every end equity of the
//! last repeat, one per line (`scripts/bench.sh` compares them within ARCHITECTURE.md principle 8).

use std::time::Instant;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::fgs::NextLevel;
use theta_preflop::mtt_de::MttMethod;
use theta_preflop::nash::{AlgorithmKind, Bounty, EquityModel, NodeKind, Solver};
use theta_preflop::tree::{CheckRules, SimpleRules, Sizings, TreeRules};

fn spot(name: &str, depth: usize) -> (HandSetup, EquityModel) {
    let bb = 2_000_i64 * 100;
    let bbs = |v: &[f64]| v.iter().map(|&x| (x * bb as f64) as i64).collect::<Vec<i64>>();
    let ft9 = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0];
    let (stacks, payouts, bounty, next_level) = match name {
        "ft9" => (bbs(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5, 12.0, 23.0]), ft9.to_vec(), None, None),
        "ft6" => (bbs(&[18.0, 12.5, 25.0, 14.0, 21.0, 16.5]), ft9[..6].to_vec(), None, None),
        "ft3" => (bbs(&[18.0, 12.5, 25.0]), ft9[..3].to_vec(), None, None),
        "ft4" => (bbs(&[18.0, 12.5, 25.0, 14.0]), ft9[..4].to_vec(), None, None),
        "ft7" => (bbs(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5]), ft9[..7].to_vec(), None, None),
        "ft6ko" => (bbs(&[18.0, 12.5, 25.0, 14.0, 21.0, 16.5]), ft9[..6].to_vec(), Some(Bounty::Knockout(4.0)), None),
        "ft8nl" => (
            bbs(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5, 12.0]),
            ft9[..8].to_vec(),
            None,
            Some(NextLevel { at_depth: 2, big_blind: 250_000, small_blind: 125_000, ante: 250_000 }),
        ),
        // `mttN`: ft9's table with N players at other tables (MTT ICM), the next 27 places paid.
        _ if name.starts_with("mtt") => {
            let others: usize = name[3..].parse().unwrap();
            let field: Vec<f64> = (0..others).map(|i| (8.0 + (i % 23) as f64) * 2_000.0).collect();
            let payouts: Vec<f64> = (0..others + 9).map(|i| if i < 27 { 2_000.0 / (1.0 + 0.3 * i as f64) } else { 0.0 }).collect();
            let mut setup = HandSetup::new(bbs(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5, 12.0, 23.0]), bb, bb / 2, bb).with_compat(theta_preflop::compat::mode());
            setup.ante_type = AnteType::BigBlindAnteFirst;
            let method = if std::env::var("THETA_FGS_METHOD").as_deref() == Ok("hrcmtt") { MttMethod::Hrc } else { MttMethod::Auto };
            return (setup, EquityModel::MttIcm { payouts, other_stacks: field, bounty: None, other_bounty: 0.0, method });
        }
        _ => panic!("unknown spot {name}"),
    };
    let mut setup = HandSetup::new(stacks, bb, bb / 2, bb).with_compat(theta_preflop::compat::mode());
    if name == "ft8nl" {
        setup.ante = bb;
    }
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let model = EquityModel::Fgs { payouts, bounty, depth, depth_3way: 1, next_level };
    (setup, model)
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let what = args.get(1).map(String::as_str).unwrap_or("ft6");
    let arg = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1usize);
    let repeats = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3usize);
    let mode = std::env::var("THETA_FGS_METHOD").unwrap_or_else(|_| theta_runtime::environment::FGS.get().map_or("default", theta_runtime::choice::Choice::name).into());
    let mut times = Vec::new();
    let mut checksum = 0.0f64;
    let mut detail = String::new();
    if what == "tables" {
        // Load time of the preflop equity tables (two-way, three-way, FGS's range tables) in a
        // fresh process; peak RSS is read from outside (`/usr/bin/time -l`).
        let start = Instant::now();
        let _ = theta_preflop::preflop::matchup(0, 1, theta_preflop::compat::mode());
        let three = theta_preflop::preflop3::table(theta_preflop::compat::mode()).unwrap();
        let t3 = start.elapsed().as_secs_f64();
        let fgs = theta_preflop::fgs::tables_bytes(Some(theta_preflop::compat::mode())).unwrap();
        let total = start.elapsed().as_secs_f64();
        println!(
            "tables three-way {:.3}s total {:.3}s bytes 2wh {} 3wh {} fgs {} mapped 3wh {} fgs {} checksum {:.12e}",
            t3,
            total,
            theta_preflop::preflop::loaded_bytes(),
            theta_preflop::preflop3::loaded_bytes(),
            fgs,
            theta_preflop::preflop3::mapped_bytes(),
            theta_preflop::fgs::mapped_bytes(),
            three.frequency(5, 77, 120) + three.results(168, 3, 90)[4]
        );
        return;
    }
    // Load the tables outside the timing.
    theta_preflop::fgs::tables_bytes(Some(theta_preflop::compat::mode())).unwrap();
    for _ in 0..repeats {
        let start = Instant::now();
        match what {
            "icm" => {
                let stacks: Vec<f64> = (0..arg).map(|i| 1000.0 + 137.0 * i as f64).collect();
                let payouts: Vec<f64> = (0..arg).map(|i| 100.0 / (1.0 + i as f64)).collect();
                let states: Vec<Vec<f64>> = (0..20000)
                    .map(|k| {
                        let mut s = stacks.clone();
                        s[k % arg] += k as f64;
                        s
                    })
                    .collect();
                if mode == "many" {
                    checksum = theta_preflop::equity::icm_many(&states, &payouts).iter().map(|e| e[0]).sum();
                } else {
                    checksum = states.iter().map(|s| theta_preflop::equity::icm(s, &payouts)[0]).sum();
                }
            }
            "mtt" => {
                // 400 tables (as the different ends of a tree) against one field of `arg` players.
                let others: Vec<f64> = (0..arg).map(|i| 10_000.0 + 977.0 * (i % 40) as f64).collect();
                let payouts: Vec<f64> = (0..(arg / 5).max(9)).map(|i| 1000.0 / (1.0 + i as f64)).collect();
                let tables: Vec<Vec<f64>> = (0..400)
                    .map(|k| {
                        // The same chips at the table in every hand: `x` chips move from one seat to another.
                        let mut t: Vec<f64> = (0..9).map(|i| 20_000.0 + 3_000.0 * i as f64).collect();
                        let x = 50.0 * (k % 97) as f64;
                        t[k % 9] += x;
                        t[(k / 9 + 1 + k) % 9] -= x;
                        t
                    })
                    .collect();
                checksum = 0.0;
                if mode == "demany" {
                    for e in theta_preflop::mtt_de::equities_many(&payouts, &tables, &others).unwrap() {
                        checksum += e.iter().sum::<f64>();
                    }
                } else {
                    for chips in &tables {
                        let e = match mode.as_str() {
                            "de" => theta_preflop::mtt_de::equities(&payouts, chips, &others).unwrap(),
                            _ => theta_preflop::mtt::equities(&payouts, chips, &others).unwrap(),
                        };
                        checksum += e.iter().sum::<f64>();
                    }
                }
            }
            _ => {
                let (setup, model) = spot(what, arg);
                let pool: f64 = match &model {
                    EquityModel::Fgs { payouts, .. } | EquityModel::MttIcm { payouts, .. } => payouts.iter().sum(),
                    _ => 0.0,
                };
                let solver = if what.starts_with("mtt") {
                    // A tree with a 2.2bb open and one flat call: many more ends than push or fold.
                    let sizes = vec![Some(Sizings::parse("2.2bb").unwrap()), None, None, None];
                    let rules = TreeRules::Simple(SimpleRules { sizes, flats: vec![0, 1, 0, 0, 0], ..SimpleRules::default() });
                    Solver::with_rules(setup, model, 3, AlgorithmKind::FictitiousPlay, &rules, CheckRules::default()).unwrap()
                } else {
                    // THETA_FGS_DEVICE=gpu (a build with a kernel): the batches of at least FGS_BENCH_MIN_HANDS hands on the device.
                    let min = std::env::var("FGS_BENCH_MIN_HANDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
                    let mut run = theta_preflop::fgs::gpu::Run::new(min);
                    if let Some(mb) = std::env::var("FGS_BENCH_BATCH_MB").ok().and_then(|v| v.parse::<usize>().ok()) {
                        run.batch_bytes = mb << 20;
                    }
                    let run = std::sync::Arc::new(run);
                    let build = || Solver::new(setup, model, 3, AlgorithmKind::FictitiousPlay).unwrap();
                    if std::env::var("THETA_FGS_DEVICE").as_deref() == Ok("gpu") {
                        let s = theta_preflop::fgs::gpu::with(&run, build);
                        println!("  device: {:?}", run.stats());
                        // A device that failed left the work to the CPU: no timing of the device.
                        assert_eq!(run.stats().failed, None, "the device failed: this would time the CPU");
                        s
                    } else {
                        build()
                    }
                };
                checksum = 0.0;
                let mut ends = 0;
                let mut dump = format!("pool {pool:.17e}\n");
                for node in &solver.nodes {
                    if let NodeKind::End(end) = &node.kind {
                        ends += 1;
                        for (p, row) in end.equity.iter().enumerate() {
                            for (o, e) in row.iter().enumerate() {
                                checksum += e * (1.0 + 0.001 * p as f64 + 0.0001 * o as f64);
                                dump.push_str(&format!("{e:.17e}\n"));
                            }
                        }
                    }
                }
                if let Ok(path) = std::env::var("FGS_BENCH_DUMP") {
                    std::fs::write(&path, dump).expect("FGS_BENCH_DUMP: cannot write");
                }
                detail = format!("ends {ends}");
            }
        }
        times.push(start.elapsed().as_secs_f64());
    }
    println!(
        "{what} {arg} mode={mode} threads={} median {:.3}s min {:.3}s max {:.3}s (n={repeats}) checksum {checksum:.12e} {detail}",
        theta_preflop::resources::threads(),
        median(times.clone()),
        times.iter().cloned().fold(f64::MAX, f64::min),
        times.iter().cloned().fold(0.0, f64::max),
    );
}
