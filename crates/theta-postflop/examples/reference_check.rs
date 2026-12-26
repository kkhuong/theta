//! Heavy sweeps of the reference solver's checks (results/reference_solver_2026-12-23): random spots, every CPU walk,
//! judged by the reference's own best response. The CI-sized subset is `cargo test -p theta-postflop --features reference
//! reference::`.
//!
//!   cargo run -p theta-postflop --profile fast-test --features reference --example reference_check -- \
//!       [--family river|turn|narrow|repro|three|values|all] [--from 1] [--to 40] [--target 0.002]
//!
//! Prints one line per spot and walk; exits 1 when any check fails (the strategy must equal the engine's own exploitability
//! to the documented bars and reach the target).

use theta_postflop::kernel::CfrVariant;
use theta_postflop::reference::checks::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str, d: &str| -> String {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or(d.into())
    };
    let family = get("--family", "all");
    let from: u64 = get("--from", "1").parse().unwrap();
    let to: u64 = get("--to", "20").parse().unwrap();
    let target: f64 = get("--target", "0.002").parse().unwrap();
    let walks = [
        Walk::FastDcfr,
        Walk::F64Reference,
        Walk::Isomorphic,
        Walk::Variant(CfrVariant::Linear),
        Walk::Variant(CfrVariant::DcfrPlus),
        Walk::Variant(CfrVariant::PcfrPlus),
        Walk::Variant(CfrVariant::PdcfrPlus),
    ];
    let mut spots: Vec<(String, Spot)> = vec![];
    for seed in from..=to {
        if family == "river" || family == "all" {
            spots.push((
                format!("river {seed}"),
                Spot::random(seed, Street::River, Lock::None),
            ));
            spots.push((
                format!("river fold-lock {seed}"),
                Spot::random(seed, Street::River, Lock::FoldAtStart),
            ));
            spots.push((
                format!("river big-bet mid {seed}"),
                Spot::random(seed, Street::River, Lock::BigBetMidSolve),
            ));
        }
        if family == "turn" || family == "all" {
            spots.push((
                format!("turn {seed}"),
                Spot::random(seed, Street::Turn, Lock::None),
            ));
            spots.push((
                format!("turn fold-lock mid {seed}"),
                Spot::random(seed, Street::Turn, Lock::FoldMidSolve),
            ));
            spots.push((
                format!("turn big-bet {seed}"),
                Spot::random(seed, Street::Turn, Lock::BigBetAtStart),
            ));
        }
        if family == "narrow" || family == "all" {
            spots.push((
                format!("narrow low-SPR turn {seed}"),
                Spot::random_narrow(seed, Lock::ReproRow),
            ));
        }
    }
    if family == "repro" || family == "all" {
        spots.push((
            "nodelock repro (tests/nodelock_unreached.rs)".into(),
            Spot::repro(Lock::ReproRow),
        ));
    }
    let mut failures = 0;
    let t0 = std::time::Instant::now();
    for (name, spot) in &spots {
        for w in walks {
            // The engine's f64 reference walk ignores strategy locks (documented): only unlocked spots.
            if w == Walk::F64Reference && spot.lock != Lock::None {
                continue;
            }
            let o = run_walk(spot, w, target, 1500);
            let verdict = o.verdict(target);
            println!(
                "{:<34} {:<32} iters {:>4}  ref {:>10.5}  engine {:>10.5}  f32 {:>10.5}  {:>7.4} % pot  {}",
                name,
                w.name(),
                o.iterations,
                o.reference,
                o.engine,
                o.engine_fast,
                o.reference / o.pot * 100.0,
                if verdict.is_ok() { "ok" } else { "FAIL" }
            );
            if let Err(e) = verdict {
                failures += 1;
                println!("    {e}");
            }
        }
    }
    if family == "three" || family == "all" {
        use theta_postflop::multiway::showdown::Kind;
        use theta_postflop::multiway::solver::Algorithm;
        use theta_postflop::reference::checks3::*;
        for seed in from..=to {
            for (street, lock, name) in [
                (Street3::River, Lock3::None, "river"),
                (Street3::River, Lock3::BigBetAtStart, "river big-bet lock"),
                (Street3::Turn, Lock3::None, "turn"),
            ] {
                let spot = Spot3::random(seed, street, lock);
                for kind in [Kind::Fast, Kind::General] {
                    for algorithm in [
                        Algorithm::Dcfr,
                        Algorithm::CfrPlus,
                        Algorithm::Linear,
                        Algorithm::Vanilla,
                        Algorithm::DcfrPlus,
                        Algorithm::PcfrPlus,
                    ] {
                        let path = Path3 { algorithm, kind };
                        let (t3, iters3) = if lock == Lock3::None {
                            (0.01, 800)
                        } else {
                            (0.02, 200)
                        };
                        match run3(&spot, path, t3, iters3) {
                            Ok(o) => {
                                let v = o.verdict(t3);
                                println!("3-way {name} {seed:<3} {:<30} iters {:>4}  gains ref {:.3?} engine {:.3?}  {}", path.name(), o.iterations, o.gain_reference, o.gain_engine, if v.is_ok() { "ok" } else { "FAIL" });
                                if let Err(e) = v {
                                    failures += 1;
                                    println!("    {e}");
                                }
                            }
                            Err(e) => {
                                failures += 1;
                                println!("3-way {name} {seed}: FAIL, did not run ({e})");
                            }
                        }
                    }
                }
            }
        }
    }
    if family == "values" || family == "all" {
        for seed in from..=to.min(from + 9) {
            let spot = Spot::random(seed, Street::River, Lock::None);
            match value_agreement(&spot, 0.001) {
                Ok(s) => println!("values seed {seed}: ok  {s}"),
                Err(e) => {
                    failures += 1;
                    println!("values seed {seed}: FAIL {e}");
                }
            }
        }
    }
    println!(
        "{} spots, {} failures, {:.1}s",
        spots.len(),
        failures,
        t0.elapsed().as_secs_f64()
    );
    std::process::exit(if failures == 0 { 0 } else { 1 });
}
