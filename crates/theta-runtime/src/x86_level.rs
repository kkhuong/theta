//! x86_64 builds per microarchitecture level, and the switch that starts the faster one (docs/PLATFORMS.md,
//! "x86_64: AVX2 and FMA"; cross-platform efficiency, phase 1, 2026-12-18).
//!
//! A portable x86_64 build targets the baseline (x86-64-v1: SSE2; macOS: SSE4.1), so LLVM vectorises theta's
//! loops four floats wide and every `f32::mul_add` (theta-pio's Pio arithmetic) is a call into the C library's
//! `fmaf`. A build with `-C target-cpu=x86-64-v3` (AVX, AVX2, BMI1, BMI2, F16C, FMA, LZCNT, MOVBE; Intel Haswell
//! 2013 and later, AMD Excavator 2015 and Zen) vectorises eight wide and fuses in hardware. Rust neither
//! contracts `a * b + c` into a fused multiply-add nor reorders float sums, and `mul_add` is exactly rounded in
//! hardware and in the library alike, so both builds compute the same bits (`scripts/same-bits.sh` compares two
//! builds' answers byte for byte; the test suites pass on both).
//!
//! Two programs side by side instead of run-time dispatch (`is_x86_feature_detected!` and `#[target_feature]`
//! copies of the hot loops): no `unsafe`, every loop of every crate is compiled for the level (the solver
//! kernels, theta-pio's `mul_add` walk, the storage codecs, the preflop engine), and a v3 build is the upper
//! bound of what dispatch could gain. `scripts/build-x86-v3.sh` puts the v3 programs in an [`V3_DIR`] folder
//! next to the baseline ones; [`select_build`], first in each program's `main`, starts that sibling in place of
//! itself when the processor has every v3 feature (unless `THETA_X86_LEVEL=baseline`).
//!
//! **On by default since 2026-12-20**: phase 2 (docs/ROADMAP.md, `scripts/x86-ab.sh`) measured the v3 build faster
//! than the baseline, with the same answers, on real x86_64 machines (results/cpu_x86_2026-12-20). Without a v3
//! sibling (a plain `cargo build`) nothing changes.
//!
//! - `THETA_X86_LEVEL` unset, empty or `auto`: a baseline build starts `x86-64-v3/<its own file name>` next to it
//!   when that file exists and the processor (and the OS: AVX state saved) has every x86-64-v3 feature; otherwise,
//!   and for `baseline`, `v1` or `off`, the program runs itself. Unix replaces the process (`exec`: same process
//!   id, signals and exit code go straight to the v3 program); Windows starts the v3 program with the same
//!   console and arguments, waits for it and exits with its code (a Ctrl+C reaches both; this one ignores it).
//! - A v3 build started on a processor without those features stops with a message (exit code 1), unless
//!   `THETA_X86_UNCHECKED=1`: for an emulator that runs AVX2 without reporting it (Rosetta 2 on macOS 26 does: its
//!   CPUID shows SSE4.2 and no AVX, yet AVX2 and FMA code runs). Best effort: the check is itself compiled for v3,
//!   so a processor without AVX may stop on an illegal instruction before the message; `auto` never starts a v3
//!   build there.

use std::path::{Path, PathBuf};

/// The folder next to the baseline programs that holds their x86-64-v3 builds, under the same file names.
pub const V3_DIR: &str = "x86-64-v3";

/// The x86-64 level this program was compiled for: 3 when the x86-64-v3 features were enabled at compile time
/// (`-C target-cpu=x86-64-v3` or a newer CPU), 2 for x86-64-v2, 1 for the baseline; `None` off x86_64.
pub fn build_level() -> Option<u8> {
    if !cfg!(target_arch = "x86_64") {
        return None;
    }
    let v2 = cfg!(all(
        target_feature = "cmpxchg16b",
        target_feature = "popcnt",
        target_feature = "sse3",
        target_feature = "sse4.1",
        target_feature = "sse4.2",
        target_feature = "ssse3"
    ));
    let v3 = v2
        && cfg!(all(
            target_feature = "avx",
            target_feature = "avx2",
            target_feature = "bmi1",
            target_feature = "bmi2",
            target_feature = "f16c",
            target_feature = "fma",
            target_feature = "lzcnt",
            target_feature = "movbe",
            target_feature = "xsave"
        ));
    Some(if v3 {
        3
    } else if v2 {
        2
    } else {
        1
    })
}

/// The x86-64-v3 features, by the names of `is_x86_feature_detected!` / `target_feature`, each with whether
/// this program was compiled with it and whether the processor reports it. Empty off x86_64.
pub fn v3_features() -> Vec<(&'static str, bool, bool)> {
    #[cfg(target_arch = "x86_64")]
    {
        macro_rules! features {
            ($($f:tt),* $(,)?) => {
                vec![$(($f, cfg!(target_feature = $f), std::arch::is_x86_feature_detected!($f))),*]
            };
        }
        features!(
            "cmpxchg16b", "popcnt", "sse3", "sse4.1", "sse4.2", "ssse3", "avx", "avx2", "bmi1", "bmi2", "f16c", "fma", "lzcnt",
            "movbe", "xsave",
        )
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        Vec::new()
    }
}

/// The x86-64-v3 features this processor lacks (empty: it runs a v3 build). Empty off x86_64.
pub fn missing_v3_features() -> Vec<&'static str> {
    v3_features().into_iter().filter(|&(_, _, detected)| !detected).map(|(name, _, _)| name).collect()
}

/// Features this program was compiled with that the processor does not report (empty for a baseline build).
pub fn missing_compiled_features() -> Vec<&'static str> {
    v3_features().into_iter().filter(|&(_, compiled, detected)| compiled && !detected).map(|(name, _, _)| name).collect()
}

/// What `THETA_X86_LEVEL` asks for: `Ok(true)` for unset, empty or `auto` (the default since 2026-12-20),
/// `Ok(false)` for `baseline`, `v1` or `off`, `Err` (with the message) for anything else.
pub fn wants_v3(value: Option<&str>) -> Result<bool, String> {
    match value.map(str::trim).unwrap_or("") {
        "baseline" | "v1" | "off" => Ok(false),
        "" | "auto" => Ok(true),
        other => Err(format!("THETA_X86_LEVEL={other}: expected `auto` or `baseline`; running this build")),
    }
}

/// Where the v3 build of the program `exe` lives: `<exe's folder>/x86-64-v3/<exe's file name>`.
pub fn v3_sibling(exe: &Path) -> Option<PathBuf> {
    Some(exe.parent()?.join(V3_DIR).join(exe.file_name()?))
}

/// First thing in a program's `main`: on a baseline x86_64 build (unless `THETA_X86_LEVEL=baseline`), starts the
/// x86-64-v3 build next to it in place of this process when there is one and the processor can run it (module
/// docs); on a v3 build, stops with a message when the processor lacks a feature it was compiled with. Elsewhere
/// returns at once.
pub fn select_build() {
    if build_level().is_none() {
        return;
    }
    let missing = missing_compiled_features();
    if !missing.is_empty() {
        if std::env::var("THETA_X86_UNCHECKED").is_ok_and(|v| v.trim() == "1") {
            return;
        }
        eprintln!(
            "this theta build needs an x86-64-v3 processor (AVX2, FMA, BMI2; Intel 2013+, AMD 2015+); this one lacks {}. \
             Run the baseline build in the folder above, or set THETA_X86_UNCHECKED=1 under an emulator that runs \
             these instructions without reporting them.",
            missing.join(", ")
        );
        std::process::exit(1);
    }
    if build_level() == Some(3) {
        return;
    }
    let want = match wants_v3(std::env::var("THETA_X86_LEVEL").ok().as_deref()) {
        Ok(want) => want,
        Err(message) => {
            eprintln!("{message}");
            false
        }
    };
    if !want || !missing_v3_features().is_empty() {
        return;
    }
    let Some(sibling) = std::env::current_exe().ok().and_then(|exe| v3_sibling(&exe)).filter(|p| p.is_file()) else {
        return;
    };
    start(&sibling);
}

/// Unix: replaces this process by `program` with the same arguments (argv[0] included) and environment. Returns
/// only if that fails (then this build runs on).
#[cfg(unix)]
fn start(program: &Path) {
    use std::os::unix::process::CommandExt;
    let mut args = std::env::args_os();
    let mut command = std::process::Command::new(program);
    if let Some(arg0) = args.next() {
        command.arg0(arg0);
    }
    let error = command.args(args).exec();
    eprintln!("could not start the x86-64-v3 build {}: {error}; running this one", program.display());
}

/// Windows (no `exec`): runs `program` with the same arguments, console and environment, waits for it and exits
/// with its code. A Ctrl+C reaches both processes; this one ignores it and lets the v3 program end itself.
#[cfg(windows)]
fn start(program: &Path) {
    let _ = crate::os::on_stop(Box::new(|_| {}));
    match std::process::Command::new(program).args(std::env::args_os().skip(1)).status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => eprintln!("could not start the x86-64-v3 build {}: {error}; running this one", program.display()),
    }
}

#[cfg(not(any(unix, windows)))]
fn start(_program: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        for off in [Some("baseline"), Some(" v1 "), Some("off")] {
            assert_eq!(wants_v3(off), Ok(false), "{off:?}");
        }
        for on in [None, Some(""), Some("auto"), Some(" auto ")] {
            assert_eq!(wants_v3(on), Ok(true), "{on:?}");
        }
        assert!(wants_v3(Some("v3")).unwrap_err().contains("expected `auto`"));
    }

    #[test]
    fn the_v3_build_lives_in_a_folder_next_to_the_program() {
        let exe = Path::new("dir").join("theta");
        assert_eq!(v3_sibling(&exe), Some(Path::new("dir").join(V3_DIR).join("theta")));
        assert_eq!(v3_sibling(Path::new("")), None);
    }

    #[test]
    #[cfg_attr(miri, ignore = "is_x86_feature_detected reads CPUID")]
    fn levels_and_features_agree_with_the_build() {
        let features = v3_features();
        if !cfg!(target_arch = "x86_64") {
            assert_eq!(build_level(), None);
            assert!(features.is_empty() && missing_v3_features().is_empty() && missing_compiled_features().is_empty());
            return;
        }
        assert_eq!(features.len(), 15);
        let compiled = features.iter().filter(|f| f.1).count();
        // Every x86-64-v3 feature compiled in, or not all of them (a baseline or v2 build).
        assert_eq!(build_level() == Some(3), compiled == features.len(), "{features:?}");
        // A test that runs at all runs on a processor with what the build was compiled for (or an emulator that
        // hides it: THETA_X86_UNCHECKED).
        if std::env::var_os("THETA_X86_UNCHECKED").is_none() {
            assert!(missing_compiled_features().is_empty(), "{features:?}");
        }
        eprintln!("x86-64 build level {:?}, processor lacks {:?}", build_level(), missing_v3_features());
    }

    /// Run on an `-C target-cpu=x86-64-v3` build (scripts/build-x86-v3.sh): every feature of the level is on.
    #[test]
    #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
    fn a_v3_build_has_every_v3_feature() {
        assert_eq!(build_level(), Some(3));
        assert!(v3_features().iter().all(|f| f.1), "{:?}", v3_features());
    }
}
