//! Every device class the program can build is on `theta tune`'s lists: a class outside them would run on the CPU with no reason a user can act on
//! (a debug build stops there, a release build does not).

use theta_postflop::bunching::BunchingMethod;
use theta_runtime::device::Class;
use theta_runtime::tuning_plan::{known, measured_by, not_tuned};

/// What each builder can be asked for, through the builder itself.
#[test]
fn every_class_the_program_builds_is_listed() {
    let mut all: Vec<Class> = vec![];
    let sizes = [1u64 << 20, 100 << 20, 2 << 30];
    // postflop_solve, its nodelocks and player models.
    for cards in [3, 4, 5] {
        for bytes in sizes {
            for icm in [false, true] {
                for bunching in [None, Some(BunchingMethod::Marginal), Some(BunchingMethod::Exact), Some(BunchingMethod::Separable)] {
                    for storage in ["f32", "16bit", "lowmem", "compact"] {
                        all.extend([false, true].map(|locked| theta_study::spots::solve_class(cards, bytes, icm, bunching, storage, locked)));
                    }
                }
            }
        }
        // postflop_solve_multiway.
        for players in [3, 4] {
            for decisions in [10, 1_000, 10_000] {
                for payoff in ["chipev", "icm"] {
                    for storage in ["f32", "16bit", "lowmem"] {
                        for bunched in [false, true] {
                            all.extend([false, true].map(|locked| theta_postflop::gpu_multiway_route::class_of(players, cards, decisions, payoff, storage, bunched, locked)));
                        }
                    }
                }
            }
        }
    }
    // The flops of the realization and of the leaf net's labels, at the accuracy a call names.
    let bets = theta_postflop::realize::FlopBets { flop: vec![50.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 1, min_bet: None };
    let range: Vec<f32> = (0..1326).map(|i| if i % 7 == 0 { 1.0 } else { 0.0 }).collect();
    for path in ["realize", "label"] {
        for icm in [false, true] {
            for target in [0.05, 0.3, 1.0, 2.0, 5.0] {
                let c = theta_postflop::flop_device::class(path, "Kh7d2c", 6.0, 20.0, &bets, [&range, &range], icm, target).unwrap();
                all.extend(theta_runtime::device::SIZES.map(|s| c.at_size(s)));
            }
        }
    }
    // Preflop: Monte Carlo, the enumerated engine, FGS (any depth), for every table a hand may have.
    for players in 2..=10 {
        for icm in [false, true] {
            for bytes in sizes {
                for push in [false, true] {
                    all.extend([false, true].map(|locked| theta_preflop::mc_gpu::class(players, bytes, icm, push, locked)));
                    let tree = if push { theta_preflop::nash_gpu::TreeKind::PushFold } else { theta_preflop::nash_gpu::TreeKind::Raise };
                    for algorithm in [theta_preflop::nash::AlgorithmKind::FictitiousPlay, theta_preflop::nash::AlgorithmKind::CfrPlus { seed: 0 }] {
                        for bunching in [theta_preflop::bunching::Bunching::None, theta_preflop::bunching::Bunching::Folded] {
                            all.push(theta_preflop::nash_gpu::class(players, bytes as usize, icm, tree, algorithm, bunching));
                        }
                    }
                }
            }
        }
        all.extend((1..=6).map(|depth| theta_preflop::fgs::gpu::class(players, depth)));
    }
    let wrong: Vec<String> = all.iter().filter(|c| !known(c) || measured_by(c).is_none() && not_tuned(c).is_none()).map(Class::key).collect();
    assert!(wrong.is_empty(), "{} of {} classes on no list, such as {:#?}", wrong.len(), all.len(), &wrong[..wrong.len().min(12)]);
    assert!(all.len() > 1_500, "{}", all.len());
}

/// The builders above are all there are: a class made anywhere else is not asked about there, and belongs in that test first.
#[test]
fn classes_are_built_in_these_places_only() {
    const BUILDERS: &[&str] = &[
        "theta-runtime/src/device.rs",
        "theta-runtime/src/tuning.rs", // a report's race, by its wildcard
        "theta-runtime/src/tuning_plan.rs",
        "theta-postflop/src/flop_device.rs",
        "theta-postflop/src/gpu_multiway_route.rs",
        "theta-preflop/src/mc_gpu.rs",
        "theta-preflop/src/nash_gpu.rs",
        "theta-preflop/src/fgs/gpu.rs",
        "theta-study/src/spots/device.rs",
        "theta-api/src/tune/device.rs", // the tuner's own spots: `the_plan_is_what_the_profiles_measure`
    ];
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut all = vec![];
    for c in std::fs::read_dir(&crates).unwrap().flatten() {
        for part in ["src", "examples"] {
            files(&c.path().join(part), &mut all);
        }
    }
    assert!(all.len() > 100, "{}", all.len());
    let mut seen = std::collections::BTreeSet::new();
    for p in all {
        let name = p.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&p).unwrap_or_default().replace("\r\n", "\n");
        // Tests may make a class up.
        let text = text.split("#[cfg(test)]\nmod tests {").next().unwrap_or("").replace("-> theta_runtime::device::Class {", "");
        if name.contains("/tests") || name.ends_with("_tests.rs") {
            continue;
        }
        // A literal `Class { .. }`, not a definition, an `impl` or a return type; only where the file means this `Class` and has none of its own.
        let literal = text.contains("theta_runtime") && !text.contains("struct Class {") && text.match_indices("Class {").any(|(i, _)| {
            let before = &text[..i];
            !before.ends_with(|c: char| c.is_alphanumeric() || c == '_') && !["struct ", "enum ", "impl ", "for ", "-> ", "-> device::"].iter().any(|w| before.ends_with(w))
        });
        if literal || ["Class::postflop(", "Class::preflop(", "Class::multiway("].iter().any(|b| text.contains(b)) {
            assert!(BUILDERS.contains(&name.as_str()), "{name} builds a device class: add its builder to every_class_the_program_builds_is_listed");
            seen.insert(name);
        }
    }
    assert!(seen.len() >= 9, "{seen:?}");
}
