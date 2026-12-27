//! Old generator, its lines are refused by the trainers; use `theta datagen` (datagen/README.md, "To remove").
//!
//! Measures the leaf-net generator's opt-in speed-ups (results/leafnet_fast_2026-12-21) against the cold solve, the
//! reference: for each of `leafnet_data`'s spots FIRST..FIRST+COUNT (chip spots, taken like LEAFNET_WARM takes them:
//! by flop, then stack-to-pot ratio), every variant of VARIANTS solves the same spot one after the other on the same
//! machine, and a tight solve gives the truth. One JSON line per spot: per variant the iterations, the warm start's
//! own iterations, CPU and wall seconds, exploitability and the 2 x 169 class deltas (postflop minus check-down,
//! share of the pot) with their weights, and `curve` (iterations, exploitability % of the pot at every check); with `subs` the turn subgames' count, kept / dropped and own exploitability.
//!
//!   THETA_THREADS=8 cargo run --release -p theta-api --example leafnet_fast_bench -- OUT.jsonl FIRST COUNT
//!
//! Env: LEAFNET_BENCH_VARIANTS (comma-separated; default `cold20,cold10,ws2_20,ws2_10,ws5_10,wr3_10,subs2`):
//! `coldC` cold, a check every C iterations; `wsK_C` strategy warm start worth K iterations, checks every C;
//! `wrW_C` regret warm start of weight W/10; `waW_C` strategy-as-regrets (`Method::StrategyAsRegrets`), clock W/10 of the seed's; `subsK` cold20 reading K turn cards per flop line. LEAFNET_TRUTH_TARGET
//! (% pot, 0.2) and LEAFNET_TRUTH_MAXIT (400): the truth (a cold solve); LEAFNET_TRUTH_WARM=1 adds the same tight
//! solve from a strategy warm start (`truth_warm`). LEAFNET_TARGET / LEAFNET_MAXIT / LEAFNET_SPR_MAX as
//! leafnet_data (2, 60, 15). Each warm variant keeps its own chain of seeds (its last solve on the flop).

use std::io::Write;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::{aggregate, equity_vs, solve_flops, FlopRequest, Settings, Spot};

#[path = "leafnet_spots/mod.rs"]
mod spots;

struct Variant {
    name: String,
    gen: spots::Gen,
}

fn variant(name: &str) -> Variant {
    use theta_postflop::warm::{Method, WarmOptions};
    let mut gen = spots::Gen::from_env();
    gen.warm = None;
    gen.subs = 0;
    gen.check_every = 20;
    let num = |s: &str| s.parse::<u32>().unwrap_or_else(|_| panic!("variant {name}"));
    if let Some(c) = name.strip_prefix("cold") {
        gen.check_every = num(c);
    } else if let Some(k) = name.strip_prefix("subs") {
        gen.subs = num(k) as usize;
    } else if let Some(rest) = name.strip_prefix("ws").or_else(|| name.strip_prefix("wr")).or_else(|| name.strip_prefix("wa")) {
        let (a, c) = rest.split_once('_').unwrap_or_else(|| panic!("variant {name}"));
        gen.check_every = num(c);
        gen.warm = Some(if name.starts_with("wa") {
            WarmOptions { method: Method::StrategyAsRegrets, weight: num(a) as f64 / 10.0, ..Default::default() }
        } else if name.starts_with("ws") {
            WarmOptions { method: Method::Strategy, equivalent: num(a), ..Default::default() }
        } else {
            WarmOptions { method: Method::Regrets, weight: num(a) as f64 / 10.0, ..Default::default() }
        });
    } else {
        panic!("unknown variant {name}");
    }
    Variant { name: name.to_string(), gen }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_path = args.first().expect("OUT.jsonl").clone();
    let first: usize = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(5_000_000);
    let count: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(50);
    let envf = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let names = std::env::var("LEAFNET_BENCH_VARIANTS").unwrap_or_else(|_| "cold20,cold10,ws2_20,ws2_10,ws5_10,wr3_10,subs2".into());
    let variants: Vec<Variant> = names.split(',').filter(|s| !s.is_empty()).map(variant).collect();
    let mut settings = Settings { flops: 1, ..Default::default() };
    settings.target_pct = envf("LEAFNET_TARGET", settings.target_pct);
    settings.max_iterations = envf("LEAFNET_MAXIT", settings.max_iterations as f64) as u32;
    let truth_settings =
        Settings { target_pct: envf("LEAFNET_TRUTH_TARGET", 0.2), max_iterations: envf("LEAFNET_TRUTH_MAXIT", 400.0) as u32, ..settings.clone() };
    let spr_max = envf("LEAFNET_SPR_MAX", 15.0);
    let strength = equity_vs(&vec![1.0; NUM_CLASSES], theta_preflop::compat::mode());
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| strength[b].total_cmp(&strength[a]));
    // Resume: spots already in OUT are skipped (their seeds are lost: the next spot of a chain starts cold).
    let have: std::collections::HashSet<u64> = std::fs::read_to_string(&out_path)
        .map(|t| t.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()?["n"].as_u64()).collect())
        .unwrap_or_default();
    let mut todo: Vec<(usize, &str, f64)> = (first..first + count)
        .map(|n| {
            let d = spots::draw(n, &order, spr_max, false);
            (n, d.flop, d.spr)
        })
        .collect();
    // LEAFNET_BENCH_FLOPS=k: only the spots on the block's k most frequent flops (the generator's neighbours at its
    // block size, at a fraction of the cost: COUNT = LEAFNET_BLOCK keeps leafnet_data's spacing of seeds).
    let keep_flops = envf("LEAFNET_BENCH_FLOPS", 0.0) as usize;
    if keep_flops > 0 {
        let mut freq: std::collections::BTreeMap<&str, usize> = Default::default();
        todo.iter().for_each(|t| *freq.entry(t.1).or_default() += 1);
        let mut f: Vec<(&str, usize)> = freq.into_iter().collect();
        f.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let kept: std::collections::HashSet<&str> = f.iter().take(keep_flops).map(|x| x.0).collect();
        todo.retain(|t| kept.contains(t.1));
    }
    todo.sort_by(|a, b| a.1.cmp(b.1).then(a.2.total_cmp(&b.2)));
    eprintln!("{} spots", todo.len());
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&out_path).expect("open output");
    let truth = {
        let mut g = spots::Gen::from_env();
        g.warm = None;
        g.subs = 0;
        g.check_every = 20;
        g
    };
    let truth_warm = (envf("LEAFNET_TRUTH_WARM", 0.0) > 0.0).then(|| variant("ws2_20").gen);
    for (n, _, _) in todo {
        if have.contains(&(n as u64)) {
            continue;
        }
        let spots::Drawn { oop, ip, spr, flop, .. } = spots::draw(n, &order, spr_max, false);
        let pot = 10.0;
        let spot = Spot {
            node: 0,
            path: format!("leafnet-{n}"),
            players: vec![0, 1],
            order: vec![0, 1],
            pot,
            behind: vec![spr * pot, spr * pot],
            reach: vec![oop.clone(), ip.clone()],
            frequency: 1.0,
        };
        let flops = vec![(flop.to_string(), 1.0)];
        let run = |gen: &spots::Gen, s: &Settings| -> Result<serde_json::Value, String> {
            let cpu = theta_runtime::os::process_cpu_seconds();
            let wall = std::time::Instant::now();
            let solver = |r: &FlopRequest| gen.solve(r, n as u64, None, None);
            let solves = solve_flops(&spot, &flops, s, &solver)?;
            let (cpu, wall) = (theta_runtime::os::process_cpu_seconds() - cpu, wall.elapsed().as_secs_f64());
            let solved = aggregate(&spot, &solves, &[1.0], wall);
            let last = std::mem::take(&mut *gen.last.lock().unwrap());
            let mut v = serde_json::json!({
                "iterations": solves[0].iterations, "warm_iterations": last.warm_iterations, "warmed": last.warmed,
                "warm_seconds": last.warm_seconds, "cpu": cpu, "wall": wall, "exploitability_pct": solved.exploitability_pct,
                "label_version": spots::label_version(theta_postflop::tree::rounding_name(), s),
                "delta": solved.delta, "weight": [solves[0].weight[0].clone(), solves[0].weight[1].clone()],
            });
            v["curve"] = serde_json::json!(last.curve.iter().map(|&(i, e)| (i, e / pot * 100.0)).collect::<Vec<_>>());
            if gen.subs > 0 {
                let subs: Vec<serde_json::Value> = last
                    .samples
                    .iter()
                    .map(|x| {
                        let l = spots::sub_line(x, n as u64, flop, s);
                        serde_json::json!({"path": x.path, "pot": x.pot, "exploitability_pct": x.exploitability / x.pot * 100.0,
                            "kept": l.as_ref().is_some_and(|l| l["within_bar"].as_bool() == Some(true))})
                    })
                    .collect();
                v["subs"] = serde_json::json!(subs);
            }
            Ok(v)
        };
        let mut line = serde_json::json!({"n": n, "flop": flop, "spr": spr, "pot": pot, "oop": oop, "ip": ip, "variants": {}});
        let mut ok = true;
        for v in &variants {
            match run(&v.gen, &settings) {
                Ok(x) => line["variants"][v.name.as_str()] = x,
                Err(e) => {
                    eprintln!("{n} {}: {e}", v.name);
                    ok = false;
                }
            }
        }
        match run(&truth, &truth_settings) {
            Ok(x) => line["truth"] = x,
            Err(e) => {
                eprintln!("{n} truth: {e}");
                ok = false;
            }
        }
        // The cold truth continues the cold solve's own path, so it sits nearer to the cold labels by construction:
        // a tight solve from a warm start is the other side of the comparison.
        if let Some(g) = &truth_warm {
            match run(g, &truth_settings) {
                Ok(x) => line["truth_warm"] = x,
                Err(e) => {
                    eprintln!("{n} warm truth: {e}");
                    ok = false;
                }
            }
        }
        if !ok {
            continue;
        }
        writeln!(file, "{line}").expect("write");
        file.flush().ok();
        let its: Vec<String> = variants.iter().map(|v| format!("{} {}", v.name, line["variants"][v.name.as_str()]["iterations"])).collect();
        eprintln!("{n}: {flop} spr {spr:.2} | {} | truth {:.2}%", its.join(", "), line["truth"]["exploitability_pct"].as_f64().unwrap_or(f64::NAN));
    }
}
