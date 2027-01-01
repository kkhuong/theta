//! Which classes of work `theta tune` measures, in which profile, and which it does not, with the reason: the one list behind
//! `run.device_note`, `theta tune --show`, the background measurement and the test that no class `auto` can meet is left out
//! (the owner 2026-12-25: nodelocked and 3-way solves stayed on the CPU by a fixed rule although each machine is measured).
//!
//! **A new feature that runs on a GPU**: its class first goes into [`AXES`] (a class outside them fails the debug assertion in
//! [`crate::device::decide`]); then `every_class_is_measured_or_listed` fails until a profile measures it ([`MEASURED`], held
//! against the tuner's real spots by theta-api's `the_plan_is_what_the_profiles_measure`) or [`REFUSED`] or
//! [`UNTIMED`] says why not; and `docs/devices.json` needs a row for what is new in it (`tests/device_table.rs`).

use crate::error::Error;
use crate::device::{Class, SIZES};

/// Raised when a profile measures more classes than before: a file of an older plan stays valid (its choices stand), its missing
/// classes count as not measured, and the first solve that meets one has the profile run again in the background.
/// 3 (2026-12-25): nodelocked and 3-way solves, the two together, marginal bunching, reports against a player model, low memory and compact under ICM, ICM flops.
/// 4 (2026-12-26): no new class; a tree's size no longer counts the threads and the system (`estimate::size_bytes`), so on Linux the small turns are small.
/// A file's medium turns from before count as not measured there (`tuning::another_size`).
pub const VERSION: u64 = 4;

/// The profiles, shortest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Quick,
    Default,
    Thorough,
}

impl Level {
    pub fn parse(s: &str) -> Option<Level> {
        crate::choice::Choice::read(s).ok()
    }
    pub fn name(self) -> &'static str {
        match self {
            Level::Quick => "quick",
            Level::Default => "default",
            Level::Thorough => "thorough",
        }
    }
    /// The command that runs it.
    pub fn command(self) -> &'static str {
        match self {
            Level::Quick => "theta tune --quick",
            Level::Default => "theta tune",
            Level::Thorough => "theta tune --thorough",
        }
    }
}

impl crate::choice::Choice for Level {
    const ALL: &'static [Self] = &[Level::Quick, Level::Default, Level::Thorough];

    fn name(self) -> &'static str {
        Level::name(self)
    }

    fn unknown(_: &str) -> Error {
        "quick, default or thorough".into()
    }
}

/// The classes of one path: every combination of the fields. An extra ending in `=` stands for any value.
pub struct Axes {
    pub path: &'static str,
    pub players: &'static [u8],
    pub streets: &'static [&'static str],
    pub payoffs: &'static [&'static str],
    pub bunchings: &'static [&'static str],
    pub storages: &'static [&'static str],
    pub extras: &'static [&'static [&'static str]],
}

const STREETS: &[&str] = &["flop", "turn", "river"];
const PAYOFFS: &[&str] = &["chipev", "icm"];
/// The table sizes the preflop engines take.
const TABLES: &[u8] = &[2, 3, 4, 5, 6, 7, 8, 9, 10];

/// Every class `auto` can meet.
pub const AXES: &[Axes] = &[
    Axes { path: "solve", players: &[2], streets: STREETS, payoffs: PAYOFFS, bunchings: &["none", "marginal", "exact", "separable"], storages: &["f32", "16bit", "lowmem", "compact"], extras: &[&[], &["locked"]] },
    Axes { path: "solve", players: &[3, 4], streets: STREETS, payoffs: PAYOFFS, bunchings: &["none", "marginal"], storages: &["f32", "16bit", "lowmem"], extras: &[&[], &["locked"]] },
    Axes { path: "report", players: &[2], streets: &["flop"], payoffs: PAYOFFS, bunchings: &["none"], storages: &["f32"], extras: &[&[], &["locked"]] },
    Axes { path: "realize", players: &[2], streets: &["flop"], payoffs: PAYOFFS, bunchings: &["none"], storages: &["f32"], extras: &[&["target="]] },
    Axes { path: "label", players: &[2], streets: &["flop"], payoffs: PAYOFFS, bunchings: &["none"], storages: &["f32"], extras: &[&["target="]] },
    Axes { path: "preflop.mc", players: TABLES, streets: &["preflop"], payoffs: PAYOFFS, bunchings: &["none"], storages: &["f32"], extras: &[&["tree=pushfold"], &["tree=raise"], &["locked", "tree=pushfold"], &["locked", "tree=raise"]] },
    Axes { path: "preflop.nash", players: TABLES, streets: &["preflop"], payoffs: PAYOFFS, bunchings: &["none", "folded"], storages: &["f32"],
           extras: &[&["alg=cfrplus", "tree=pushfold"], &["alg=cfrplus", "tree=raise"], &["alg=fp", "tree=pushfold"], &["alg=fp", "tree=raise"]] },
    Axes { path: "preflop.fgs", players: TABLES, streets: &["preflop"], payoffs: &["icm"], bunchings: &["none"], storages: &["f32"], extras: &[&["depth=1"], &["depth=2"], &["depth=3"]] },
];

fn extra_matches(pattern: &str, extra: &str) -> bool {
    pattern == extra || pattern.ends_with('=') && extra.starts_with(pattern)
}

/// Whether [`AXES`] have the class (any size).
pub fn known(c: &Class) -> bool {
    AXES.iter().any(|a| {
        a.path == c.path && a.players.contains(&c.players) && a.streets.contains(&c.street.as_str()) && a.payoffs.contains(&c.payoff.as_str())
            && a.bunchings.contains(&c.bunching.as_str()) && a.storages.contains(&c.storage.as_str()) && SIZES.contains(&c.size.as_str())
            && a.extras.iter().any(|x| x.len() == c.extras.len() && x.iter().zip(&c.extras).all(|(p, e)| extra_matches(p, e)))
    })
}

/// Every class of [`AXES`] at every size (`target=`: the rounds' 2 % and the labels' 0.05 %).
pub fn every_class() -> Vec<Class> {
    let mut out = Vec::new();
    for a in AXES {
        for (&players, &street) in a.players.iter().flat_map(|p| a.streets.iter().map(move |s| (p, s))) {
            for (&payoff, &bunching) in a.payoffs.iter().flat_map(|p| a.bunchings.iter().map(move |b| (p, b))) {
                for (&storage, &extras) in a.storages.iter().flat_map(|s| a.extras.iter().map(move |e| (s, e))) {
                    for size in SIZES {
                        let targets: &[&str] = if extras.contains(&"target=") { &["target=0.05", "target=2"] } else { &[""] };
                        for t in targets {
                            let mut c = Class { path: a.path.into(), players, street: street.into(), size: size.into(), payoff: payoff.into(), bunching: bunching.into(), storage: storage.into(), extras: vec![] };
                            for e in extras {
                                c = c.with_extra(if e.ends_with('=') { t } else { e });
                            }
                            out.push(c);
                        }
                    }
                }
            }
        }
    }
    out
}

/// The classes each profile adds to the shorter ones, at the size its spot has; bigger trees of the class follow it
/// ([`crate::tuning::tuned`]). `report/...`: one race stands for every report of flops.
pub const MEASURED: &[(Level, &[&str])] = &[
    (Level::Quick, &[
        "solve/2/river/small/chipev/none/f32",
        "solve/2/river/small/icm/none/f32",
        "solve/2/river/small/chipev/exact/f32",
        "solve/2/river/small/icm/exact/f32",
        "solve/2/turn/small/chipev/exact/f32",
        "solve/2/turn/small/icm/exact/f32",
        "solve/2/river/small/chipev/none/f32+locked",
        "solve/2/turn/small/chipev/none/f32+locked",
        "solve/2/river/small/chipev/marginal/f32",
        "solve/2/turn/small/chipev/marginal/f32",
    ]),
    (Level::Default, &[
        "label/2/flop/medium/icm/none/f32+target=2",
        "preflop.fgs/4/preflop/small/icm/none/f32+depth=3",
        "preflop.fgs/6/preflop/small/icm/none/f32+depth=2",
        "preflop.fgs/6/preflop/small/icm/none/f32+depth=3",
        "preflop.fgs/9/preflop/small/icm/none/f32+depth=2",
        "preflop.mc/6/preflop/small/chipev/none/f32+tree=pushfold",
        "preflop.mc/6/preflop/small/icm/none/f32+tree=pushfold",
        "preflop.nash/6/preflop/small/chipev/folded/f32+alg=cfrplus+tree=raise",
        "preflop.nash/6/preflop/small/chipev/folded/f32+alg=fp+tree=pushfold",
        "preflop.nash/6/preflop/small/icm/folded/f32+alg=fp+tree=pushfold",
        "realize/2/flop/medium/chipev/none/f32+target=2",
        "report/2/flop/*",
        "solve/2/flop/medium/chipev/none/f32",
        "solve/2/river/small/chipev/exact/compact",
        "solve/2/river/small/chipev/exact/lowmem",
        "solve/2/river/small/chipev/none/16bit",
        "solve/2/river/small/chipev/none/compact",
        "solve/2/river/small/chipev/none/lowmem",
        "solve/2/river/small/icm/exact/compact",
        "solve/2/river/small/icm/exact/lowmem",
        "solve/2/river/small/icm/none/16bit",
        "solve/2/river/small/icm/none/f32+locked",
        "solve/2/turn/medium/chipev/marginal/f32",
        "solve/2/turn/medium/chipev/none/f32",
        "solve/2/turn/medium/chipev/none/f32+locked",
        "solve/2/turn/small/chipev/exact/compact",
        "solve/2/turn/small/chipev/exact/lowmem",
        "solve/2/turn/small/chipev/none/16bit",
        "solve/2/turn/small/chipev/none/compact",
        "solve/2/turn/small/chipev/none/f32",
        "solve/2/turn/small/chipev/none/lowmem",
        "solve/2/turn/small/chipev/marginal/f32+locked",
        "solve/2/turn/small/icm/marginal/f32",
        "solve/2/turn/small/icm/exact/compact",
        "solve/2/turn/small/icm/exact/lowmem",
        "solve/2/turn/small/icm/none/16bit",
        "solve/2/turn/small/icm/none/f32",
        "solve/2/turn/small/icm/none/f32+locked",
        "solve/3/river/small/chipev/none/16bit",
        "solve/3/river/small/icm/none/16bit",
        "solve/3/turn/large/chipev/none/16bit",
        "solve/3/turn/large/icm/none/16bit",
        "solve/3/turn/large/chipev/marginal/16bit",
        "solve/3/turn/large/chipev/none/16bit+locked",
        "solve/3/turn/medium/chipev/none/16bit",
        "solve/3/turn/medium/icm/none/16bit",
    ]),
    (Level::Thorough, &[
        "label/2/flop/medium/chipev/none/f32+target=2",
        "preflop.fgs/5/preflop/small/icm/none/f32+depth=2",
        "preflop.fgs/7/preflop/small/icm/none/f32+depth=2",
        "preflop.mc/3/preflop/small/chipev/none/f32+tree=raise",
        "preflop.mc/9/preflop/small/icm/none/f32+tree=pushfold",
        "preflop.nash/3/preflop/small/chipev/folded/f32+alg=fp+tree=pushfold",
        "preflop.nash/6/preflop/small/chipev/folded/f32+alg=cfrplus+tree=pushfold",
        "preflop.nash/9/preflop/small/icm/folded/f32+alg=fp+tree=pushfold",
        "realize/2/flop/medium/icm/none/f32+target=2",
        "report/2/flop/*+locked",
        "solve/2/flop/medium/chipev/none/f32+locked",
        "solve/2/flop/medium/chipev/marginal/f32",
        "solve/2/flop/medium/chipev/none/lowmem",
        "solve/2/flop/medium/icm/none/f32",
        "solve/2/river/small/chipev/exact/f32+locked",
        "solve/2/river/small/chipev/none/lowmem+locked",
        "solve/2/river/small/icm/exact/f32+locked",
        "solve/2/river/small/icm/none/compact",
        "solve/2/river/small/icm/none/lowmem",
        "solve/2/turn/medium/icm/none/f32",
        "solve/2/turn/medium/icm/none/f32+locked",
        "solve/2/turn/small/chipev/exact/f32+locked",
        "solve/2/turn/small/chipev/none/lowmem+locked",
        "solve/2/turn/small/icm/exact/f32+locked",
        "solve/2/turn/small/icm/none/compact",
        "solve/2/turn/small/icm/none/lowmem",
        "solve/3/flop/large/chipev/none/16bit",
        "solve/3/turn/large/icm/marginal/16bit",
        "solve/3/flop/large/icm/none/16bit",
        "solve/3/river/large/chipev/none/16bit",
        "solve/3/river/large/icm/none/16bit",
        "solve/3/river/medium/chipev/none/16bit",
        "solve/3/river/medium/icm/none/16bit",
        "solve/3/turn/small/chipev/none/16bit",
        "solve/3/turn/small/icm/none/16bit",
    ]),
];

/// What auto never puts on a GPU, so nothing is timed: a pattern (each field `*` or `a|b`; the extras exactly, `alg=*` for any
/// value) and the reason.
pub const REFUSED: &[(&str, &str)] = &[
    ("solve/4/*/*/*/*/*", "no GPU kernel solves four players"),
    ("solve/4/*/*/*/*/*+locked", "no GPU kernel solves four players"),
    ("solve/2/*/*/*/*/16bit+locked", "16-bit storage takes no nodelocks on any device"),
    ("solve/2/*/*/*/separable/*", "separable bunching has no GPU kernel"),
    ("solve/2/*/*/*/separable/f32|lowmem|compact+locked", "separable bunching has no GPU kernel"),
    ("solve/2/*/*/*/exact/16bit", "the GPU kernels take exact bunching in the other storages only"),
    ("preflop.nash/*/*/*/*/*/f32+alg=fp+tree=raise", "fictitious play on a raise tree: the GPU's rounding can break a near tie the other way, so auto keeps the CPU"),
];

/// What a GPU runs and no profile times, a race costing more than it tells: patterns as in [`REFUSED`]. Such a class runs on the CPU,
/// or where the caller has a stated default on that, and the note says so.
pub const UNTIMED: &[(&str, &str)] = &[
    ("solve/2/*/*/*/marginal/*", "marginal bunching is timed on rivers and turns in f32 storage, and on flops of 64 MB and more in chip EV; else the tree without bunching stands in"),
    ("solve/2/*/*/*/marginal/f32|lowmem|compact+locked", "nodelocks with marginal bunching are timed on turns in chip EV; else the tree without one of the two stands in"),
    ("solve/3/*/*/*/*/*+locked", "3-way nodelocks are timed on turns of 3,000 decisions and more in chip EV; else the tree without them stands in"),
    ("preflop.mc/*/*/*/*/none/f32+locked+tree=*", "Monte Carlo is timed without nodelocks: the hand without them stands in"),
    ("solve/3/*/*/*/marginal/*", "3-way bunching is timed on turns of 3,000 decisions and more; else the tree without bunching stands in"),
    ("solve/3/*/*/*/none/f32|lowmem", "3-way solves are timed in 16-bit storage, the default one"),
    ("solve/3/flop/small|medium/*/none/16bit", "a 3-way flop has more decisions than this"),
    ("solve/2/flop/small/*/none/f32|lowmem", "a flop tree under 64 MB: a solve too short to matter"),
    ("solve/2/flop/small/*/none/f32+locked", "a flop tree under 64 MB: a solve too short to matter"),
    ("solve/2/flop/*/icm/none/f32+locked", "a flop takes minutes to time: nodelocked ones are timed in chip EV"),
    ("solve/2/flop/*/icm/none/lowmem", "a flop takes minutes to time: low memory is timed in chip EV"),
    ("solve/2/flop/*/*/none/16bit|compact", "a flop takes minutes to time: 16-bit and compact storage are timed on rivers and turns"),
    ("solve/2/flop/*/*/exact/*", "a flop takes minutes to time: exact bunching is timed on rivers and turns"),
    ("solve/2/flop/*/*/exact/*+locked", "a flop takes minutes to time: exact bunching is timed on rivers and turns"),
    ("solve/2/flop/*/*/none/lowmem|compact+locked", "a flop takes minutes to time: nodelocks in these storages are timed on rivers and turns, or not at all"),
    ("solve/2/river|turn/*/icm/none/lowmem+locked", "nodelocks in low memory are timed in chip EV"),
    ("solve/2/river|turn/*/*/none/compact+locked", "compact storage takes nodelocks before the river only"),
    ("solve/2/river|turn/*/*/exact/lowmem|compact+locked", "nodelocks with exact bunching are timed in f32 storage"),
    ("realize|label/2/flop/small/*/none/f32+target=2", "the timed flops are trees of 64 MB and more"),
    ("realize|label/2/flop/*/*/none/f32+target=*", "timed at the rounds' 2 % of the pot only: flops solved further take minutes each"),
    ("preflop.mc/*/*/*/*/none/f32+tree=*", "Monte Carlo is timed for 6 players push/fold, 3 on a raise tree and 9 under ICM"),
    ("preflop.nash/*/*/*/*/none|folded/f32+alg=cfrplus+tree=*", "the enumerated engine is timed for 3, 6 and 9 players with the default bunching"),
    ("preflop.nash/*/*/*/*/none|folded/f32+alg=fp+tree=pushfold", "the enumerated engine is timed for 3, 6 and 9 players with the default bunching"),
    ("preflop.fgs/*/*/*/icm/none/f32+depth=1", "depth 1 has batches too small for a GPU"),
    ("preflop.fgs/*/*/*/icm/none/f32+depth=*", "FGS is timed at the automatic depths and for 6 players at depth 3"),
];

fn field(pattern: &str, value: &str) -> bool {
    pattern == "*" || pattern.split('|').any(|p| p == value)
}

/// Whether a pattern of [`REFUSED`] and [`UNTIMED`] stands for `c`.
pub fn matches(pattern: &str, c: &Class) -> bool {
    let mut parts = pattern.split('+');
    let head: Vec<&str> = parts.next().unwrap_or("").split('/').collect();
    let extras: Vec<&str> = parts.collect();
    let players = c.players.to_string();
    let values = [c.path.as_str(), &players, &c.street, &c.size, &c.payoff, &c.bunching, &c.storage];
    head.len() == values.len()
        && head.iter().zip(values).all(|(p, v)| field(p, v))
        && extras.len() == c.extras.len()
        && extras.iter().zip(&c.extras).all(|(p, e)| p.strip_suffix('*').map_or(p == e, |start| e.starts_with(start)))
}

/// The shortest profile that measures `c`, itself or at a smaller size. None: none does ([`not_tuned`]).
pub fn measured_by(c: &Class) -> Option<Level> {
    let at = SIZES.iter().position(|s| *s == c.size).unwrap_or(0);
    let mut keys: Vec<String> = SIZES[..=at].iter().map(|s| c.at_size(s).key()).collect();
    keys.push(c.wildcard());
    MEASURED.iter().find(|(_, classes)| classes.iter().any(|m| keys.iter().any(|k| k == m))).map(|(l, _)| *l)
}

/// The shortest profile that measures `c` at its own size. A CPU that won on a smaller tree does not say that it wins on this one
/// (off the Mac a GPU gains with the size), so auto asks for this race where the file has the smaller one only.
pub fn measured_at(c: &Class) -> Option<Level> {
    MEASURED.iter().find(|(_, classes)| classes.contains(&c.key().as_str())).map(|(l, _)| *l)
}

/// Why auto never puts `c` on a GPU ([`REFUSED`]).
pub fn refused(c: &Class) -> Option<&'static str> {
    REFUSED.iter().find(|(p, _)| matches(p, c)).map(|(_, why)| *why)
}

/// Why no profile measures `c` ([`REFUSED`], [`UNTIMED`]).
pub fn not_tuned(c: &Class) -> Option<&'static str> {
    if measured_by(c).is_some() {
        return None;
    }
    refused(c).or_else(|| UNTIMED.iter().find(|(p, _)| matches(p, c)).map(|(_, why)| *why))
}

/// For a note about a class the tuning file lacks: what measures the class at its size, or that a smaller tree or nothing of it is. Why not is in `theta tune --show`
/// ([`not_tuned`]).
pub fn how(c: &Class) -> String {
    match measured_at(c).or_else(|| measured_by(c).filter(|_| MEASURED.iter().any(|(_, k)| k.contains(&c.wildcard().as_str())))) {
        Some(l) => format!("`{}` measures it", crate::tuning::to_run(l).command()),
        // (A debug build stops there: [`crate::device::decide`].)
        None if !known(c) => "`theta tune` does not know this kind of solve, a fault of Theta".into(),
        None if measured_by(c).is_some() => "`theta tune` measures smaller trees only".into(),
        None => "`theta tune` does not measure it".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's fault of 2026-12-25 cannot come back: a class `auto` can meet is measured by some profile, or it is on the
    /// written list with its reason. A new street, payoff, storage or extra in [`AXES`] fails here until it is one of the two.
    #[test]
    fn every_class_is_measured_or_listed() {
        let left: Vec<String> = every_class().iter().filter(|c| measured_by(c).is_none() && not_tuned(c).is_none()).map(Class::key).collect();
        assert!(left.is_empty(), "{} classes neither measured nor listed, such as {:#?}", left.len(), &left[..left.len().min(12)]);
    }

    /// Every class made here is known, every measured key and every listed pattern stands for a class that exists, and no pattern
    /// is written for classes that are all measured.
    #[test]
    fn the_lists_name_real_classes() {
        let all = every_class();
        assert!(all.iter().all(known));
        for (_, keys) in MEASURED {
            for k in *keys {
                assert!(all.iter().any(|c| c.key() == *k || c.wildcard() == *k), "{k}: no such class");
            }
        }
        for (p, why) in REFUSED.iter().chain(UNTIMED) {
            assert!(all.iter().any(|c| matches(p, c) && not_tuned(c) == Some(why)), "{p}: names no class, or only measured ones");
            assert!(why.len() > 15, "{p}: no reason");
        }
        assert!(!known(&Class::postflop("solve", 2, 5, 0, "chipev", "none", "f32").with_extra("new-feature")));
        assert!(!known(&Class::postflop("solve", 2, 5, 0, "chipev", "none", "8bit")));
    }

    /// Every rule of `auto` goes through `device::decide` and its classes: a note that `auto` chose, written anywhere else, is a rule
    /// beside the measurements, as the one that kept nodelocked solves on the CPU was. The places left are listed with what they are.
    #[test]
    #[cfg_attr(miri, ignore = "reads the source tree")]
    fn no_rule_of_auto_is_written_beside_the_decision() {
        const PLACES: &[(&str, usize)] = &[
            // The decision itself.
            ("theta-runtime/src/device.rs", usize::MAX),
            // This test.
            ("theta-runtime/src/tuning_plan.rs", usize::MAX),
            // A refusal: the storage has no GPU kernel (16-bit with exact bunching, compact_avg), or the model's nodelocks do not fit.
            ("theta-study/src/spots.rs", 1),
            // A refusal: fictitious play on a raise tree, whose answers differ (`nash_gpu::exact`).
            ("theta-preflop/src/nash_gpu.rs", 1),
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
        let mut all = Vec::new();
        for c in std::fs::read_dir(&crates).into_iter().flatten().flatten() {
            files(&c.path().join("src"), &mut all);
        }
        if all.is_empty() {
            eprintln!("no source tree here: skipped");
            return;
        }
        for p in all {
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let name = p.strip_prefix(&crates).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            let said = text.matches("\"auto chose ").count() + text.matches("\"auto: ").count();
            let allowed = PLACES.iter().find(|(f, _)| *f == name).map_or(0, |x| x.1);
            // "auto:" of the storage and of the bunching pot, and a report's of its measured worker.
            let other = matches!(name.as_str(), "theta-study/src/spots/storage.rs" | "theta-study/src/spots/bunching.rs" | "theta-study/src/postflop.rs");
            assert!(said <= allowed || other, "{name}: {said} notes that auto chose something; a rule of auto belongs in device::decide with a class of tuning_plan");
        }
    }
}
