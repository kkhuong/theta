//! The randomised search (results/reference_fuzz_2026-12-23), at length:
//!
//!   cargo run -p theta-postflop --profile fast-test --features reference --example reference_fuzz -- \
//!       [--players 2|3|all] [--from 0] [--to 10000] [--seconds 600] [--shrink 1] [--one SEED]
//!
//! `--one` runs one seed and prints its spot. A failing seed is shrunk and printed. Exits 1 on any mismatch.

use theta_postflop::reference::fuzz::{shrink, spot2, spot3, sweep, Report, Tally};

fn show(r: &Report, small: String, again: Report) {
    println!("SEED {}", r.seed);
    for b in r.bad.iter().take(4) {
        println!("  {b}");
    }
    println!("  shrunk to: {small}");
    for b in again.bad.iter().take(3) {
        println!("    {b}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str, d: &str| -> String {
        args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned().unwrap_or(d.into())
    };
    let players = get("--players", "all");
    let from: u64 = get("--from", "0").parse().unwrap();
    let to: u64 = get("--to", "2000").parse().unwrap();
    // `--edge 1`: the edge cases (`gen::EDGE_NAMES`), whose seeds start at `gen::EDGE`.
    let shift = if get("--edge", "0") == "1" { theta_postflop::reference::fuzz::gen::EDGE } else { 0 };
    let (from, to) = (from + shift, to + shift);
    let seconds: f64 = get("--seconds", "600").parse().unwrap();
    let max_shrink: usize = get("--shrink", "5").parse().unwrap();
    if let Ok(k) = get("--slow", "").parse::<u64>() {
        // Which seeds take longest (one thread).
        let mut v: Vec<(f64, u64)> = (from..from + k)
            .map(|s| {
                let t = std::time::Instant::now();
                let _ = if players == "3" { spot3::check(s) } else { spot2::check(s) };
                (t.elapsed().as_secs_f64(), s)
            })
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("total {:.1} s", v.iter().map(|x| x.0).sum::<f64>());
        for (t, s) in v.iter().take(14) {
            println!("{t:.2} s seed {s}");
        }
        return;
    }
    if get("--family", "") == "prune" {
        // How far regret-based pruning gets, per variant: river spots, the exploitability after N iterations.
        prune(from..to);
        return;
    }
    if get("--family", "") == "wide" {
        wide();
        return;
    }
    if get("--family", "") == "twins" {
        // What a reduced tree reports against the same strategies on the full tree.
        twins(from..to, &get("--variant", "dcfr,dcfr+"));
        return;
    }
    if get("--family", "") == "variants" {
        // How far every CFR variant gets on small turns and rivers.
        variants(from..to, &get("--variant", ""));
        return;
    }
    if let Ok(seed) = get("--one", "").parse::<u64>() {
        let (text, r) = if players == "3" {
            (spot3::Spec3::random(seed).text(), spot3::check(seed))
        } else {
            (spot2::Spec2::random(seed).text(), spot2::check(seed))
        };
        println!("{text}\n{:#?}", r.bad);
        if !r.bad.is_empty() {
            let (small, again) = if players == "3" {
                let s = shrink(&spot3::Spec3::random(seed), |s| s.smaller(), spot3::run);
                (s.text(), spot3::run(&s))
            } else {
                let s = shrink(&spot2::Spec2::random(seed), |s| s.smaller(), spot2::run);
                (s.text(), spot2::run(&s))
            };
            show(&r, small, again);
        }
        return;
    }
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = 0;
    let mut done = |name: &str, (t, bad): (Tally, Vec<Report>), secs: f64| {
        println!("== {name}: {} spots, {} with mismatches, {secs:.0} s", t.counts.get("spots").unwrap_or(&0), bad.len());
        for (k, v) in &t.counts {
            println!("  {k}: {v}");
        }
        for (k, (v, s)) in &t.worst {
            println!("  worst {k}: {v:.3} of its bar (seed {s})");
        }
        let mut kinds = std::collections::BTreeMap::<String, Vec<u64>>::new();
        for r in &bad {
            for k in r.kinds() {
                kinds.entry(k).or_default().push(r.seed);
            }
        }
        for (k, v) in &kinds {
            println!("  MISMATCH {k}: {} seeds, first {:?}", v.len(), &v[..v.len().min(8)]);
        }
        failures += bad.len();
    };
    if players != "3" {
        let t0 = std::time::Instant::now();
        let out = sweep(from..to, spot2::check, seconds);
        let mut kinds = std::collections::HashSet::new();
        for r in out.1.iter().filter(|r| kinds.insert(r.kinds())).take(max_shrink) {
            let s = shrink(&spot2::Spec2::random(r.seed), |s| s.smaller(), spot2::run);
            show(r, s.text(), spot2::run(&s));
        }
        done("2-way", out, t0.elapsed().as_secs_f64());
    }
    if players != "2" {
        let t0 = std::time::Instant::now();
        let out = sweep(from..to, spot3::check, seconds);
        let mut kinds = std::collections::HashSet::new();
        for r in out.1.iter().filter(|r| kinds.insert(r.kinds())).take(max_shrink) {
            let s = shrink(&spot3::Spec3::random(r.seed), |s| s.smaller(), spot3::run);
            show(r, s.text(), spot3::run(&s));
        }
        done("multiway", out, t0.elapsed().as_secs_f64());
    }
    std::process::exit(i32::from(failures > 0));
}

fn prune(seeds: std::ops::Range<u64>) {
    use theta_postflop::kernel::{CfrVariant, KernelOptions, Pruning};
    use theta_postflop::reference::fuzz::spot2::{Extra, Money, Spec2, Storage};
    for variant in [CfrVariant::Dcfr, CfrVariant::Linear, CfrVariant::DcfrPlus, CfrVariant::PcfrPlus] {
        for prune in [None, Some(Pruning::default())] {
            let mut over = vec![];
            let mut n = 0;
            for seed in seeds.clone() {
                let mut s = Spec2::random(seed);
                if s.cfg.board.len() < 5 {
                    continue;
                }
                (s.rake, s.money, s.folded, s.locks) = (None, Money::Chips, None, vec![]);
                (s.storage, s.fast_iso, s.extra) = (Storage::F32, false, Extra::None);
                let Ok(mut g) = s.game(true) else { continue };
                g.set_kernel_options(KernelOptions { variant, prune, last_iterate: false });
                // Linear drops prune by itself: here the mix is what is measured.
                if let Some(p) = prune {
                    g.prune_all_the_same(p);
                }
                for _ in 0..3000 {
                    g.iterate();
                }
                n += 1;
                let x = 100.0 * g.exploitability_fast().0 / s.cfg.pot;
                if x > 0.3 {
                    over.push((x, seed));
                }
            }
            over.sort_by(|a, b| b.0.total_cmp(&a.0));
            println!("{} prune {}: {} of {n} rivers over 0.3 % of the pot after 3000 iterations, worst {:?}", variant.name(), prune.is_some(), over.len(), &over[..over.len().min(4)]);
        }
    }
}

/// Chip EV, no rake, f32, no nodelocks: the exploitability after 1000, 4000 and 16000 iterations.
fn variants(seeds: std::ops::Range<u64>, only: &str) {
    use rayon::prelude::*;
    use theta_postflop::kernel::{CfrVariant, KernelOptions};
    use theta_postflop::reference::fuzz::spot2::{Extra, Money, Spec2, Storage};
    for cards in [5, 4] {
        for variant in theta_postflop::support::variants(theta_postflop::support::Solver::Cpu) {
            if !only.is_empty() && !only.split(',').any(|v| v == variant.name()) {
                continue;
            }
            let runs: Vec<(u64, [f64; 3])> = seeds
                .clone()
                .into_par_iter()
                .filter_map(|seed| {
                    let mut s = Spec2::random(seed);
                    if s.cfg.board.len() != cards {
                        return None;
                    }
                    (s.rake, s.money, s.folded, s.locks) = (None, Money::Chips, None, vec![]);
                    (s.storage, s.fast_iso, s.extra) = (Storage::F32, false, Extra::None);
                    let mut g = s.game(true).ok()?;
                    g.set_kernel_options(KernelOptions { variant, prune: None, last_iterate: false });
                    let mut done = 0;
                    let at = [1000, 4000, 16000].map(|n| {
                        while done < n {
                            g.iterate();
                            done += 1;
                        }
                        100.0 * g.exploitability_fast().0 / s.cfg.pot
                    });
                    Some((seed, at))
                })
                .collect();
            let over = |k: usize| runs.iter().filter(|r| r.1[k] > 0.3).count();
            let worst = runs.iter().max_by(|a, b| a.1[2].total_cmp(&b.1[2]));
            println!("{cards} cards, {}: {} spots, over 0.3 % of the pot after 1000 / 4000 / 16000 iterations: {} / {} / {}, worst at the end {worst:?}", variant.name(), runs.len(), over(0), over(1), over(2));
        }
    }
}

/// Reduced turns and flops, no nodelocks: the exploitability a reduced tree reports against the same strategies' on the
/// full tree (which takes nothing for granted about suit twins), in % of the money at stake, after 40, 200 and 1000
/// iterations.
fn twins(seeds: std::ops::Range<u64>, only: &str) {
    use rayon::prelude::*;
    use theta_postflop::kernel::{CfrVariant, KernelOptions};
    use theta_postflop::reference::fuzz::spot2::{Extra, Spec2, Storage};
    let storages = std::env::var("THETA_FUZZ_STORAGE").unwrap_or_default();
    for storage in [Storage::F32, Storage::Bits16, Storage::LowMemory, Storage::Compact(true), Storage::CompactAvg] {
        if !format!("{storage:?}").starts_with(&storages) {
            continue;
        }
        for variant in theta_postflop::support::variants(theta_postflop::support::Solver::Cpu) {
            if !only.split(',').any(|v| v == variant.name()) {
                continue;
            }
            for iterations in [40, 200, 1000] {
                let runs: Vec<(u64, f64, f64)> = seeds
                    .clone()
                    .into_par_iter()
                    .filter_map(|seed| {
                        let mut s = Spec2::random(seed);
                        if s.cfg.board.len() == 5 {
                            return None;
                        }
                        (s.folded, s.locks, s.iso) = (None, vec![], true);
                        (s.storage, s.variant, s.prune, s.fast_iso, s.extra) = (storage, variant, false, false, Extra::None);
                        let mut g = s.game(true).ok()?;
                        if !g.is_isomorphic() {
                            return None;
                        }
                        let last = matches!(storage, Storage::LowMemory | Storage::Compact(_));
                        g.set_kernel_options(KernelOptions { variant, prune: None, last_iterate: last });
                        for _ in 0..iterations {
                            g.iterate();
                        }
                        let ev = g.ev_fast();
                        let stake = (ev[0] + ev[1]).abs().max(1e-9);
                        let said = 100.0 * g.exploitability_fast().0 / stake;
                        g.expand_isomorphic();
                        Some((seed, said, 100.0 * g.exploitability_fast().0 / stake))
                    })
                    .collect();
                let off = |x: f64| runs.iter().filter(|r| (r.1 - r.2).abs() > x).count();
                let worst = runs.iter().max_by(|a, b| (a.1 - a.2).abs().total_cmp(&(b.1 - b.2).abs()));
                println!("{storage:?} {} {iterations} iterations: {} reduced spots, off by over 0.01 % / 0.1 %: {} / {}, worst (seed, said, true) {worst:?}", variant.name(), runs.len(), off(0.01), off(0.1));
            }
        }
    }
}

/// The compact storage on wide ranges: the exploitability (true: on the full tree) as the iterations go.
fn wide() {
    use theta_postflop::kernel::{CfrVariant, KernelOptions};
    use theta_postflop::range::Range;
    use theta_postflop::solver::BuildOptions;
    use theta_postflop::tree::{build_compact_with, CompactLevers, TreeConfig};
    let r = [Range::parse("22+,A2s+,K9s+,QTs+,J9s+,T9s,98s,87s,76s,ATo+,KJo+,QJo").unwrap(), Range::parse("22-JJ,A2s-AQs,K8s+,Q9s+,J8s+,T8s+,97s+,86s+,75s+,A9o-AJo,KTo+,QTo+").unwrap()];
    for board in ["Ks7d2c5s", "QhJhTc2s", "QsQd5c8h", "6h5h4cKd", "Qs8s3s7d"] {
        let mut cfg = TreeConfig { board: theta_postflop::cards::parse_board(board).unwrap(), pot: 610.0, eff_stack: 3770.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 1..3 {
                cfg.sizes[p][st].bet = vec![33.0, 75.0];
                cfg.sizes[p][st].raise = vec![60.0];
            }
        }
        let mut g = build_compact_with(CompactLevers::default(), || theta_postflop::Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions::default())).unwrap();
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        let t = std::time::Instant::now();
        let mut line = String::new();
        let mut secs = 0.0;
        for n in 1..=400 {
            let t1 = std::time::Instant::now();
            g.iterate();
            secs += t1.elapsed().as_secs_f64();
            if [50, 100, 150, 200, 250, 300, 350, 400].contains(&n) {
                line += &format!(" {:.4}", 100.0 * g.exploitability_fast().0 / 610.0);
            }
        }
        let said = 100.0 * g.exploitability_fast().0 / 610.0;
        g.expand_isomorphic();
        println!("{board} % of the pot after 50, 100 .. 400:{line}; at the end said {said:.4} true {:.4}; {secs:.1} s of iterations ({:.0?})", 100.0 * g.exploitability_fast().0 / 610.0, t.elapsed());
    }
}
