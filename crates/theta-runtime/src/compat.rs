//! Whether to reproduce HRC's own bugs.
//!
//! The port was built by comparing it with HRC 4.1.0 run headlessly, result for result, and
//! where HRC is wrong it was wrong in the same way (README, "HRC bugs reproduced on purpose").
//! Those bugs are now fixed, and the fix is what runs by default. **HRC mode** brings back
//! HRC's behaviour exactly, so that the comparisons with HRC keep working.
//!
//! HRC mode is on when the environment variable `THETA_COMPAT` is `hrc` when the mode is first
//! asked for, or after [`set`]`(Compat::Hrc)`. The setting is process-wide: worker threads see
//! what the thread that started them sees. The comparison scripts under `re/harness` set the
//! variable for every program they start, and `.cargo/config.toml` sets it for `cargo test`
//! and `cargo run`, since most tests compare with recorded HRC results. A test of a fixed
//! behaviour calls `set(Compat::Fixed)` first and lives in a test file of its own, because the
//! setting is shared by every test of one binary.
//!
//! At each bug site:
//!
//! ```ignore
//! if compat::hrc() { /* HRC's behaviour, as before */ } else { /* the fix */ }
//! ```

use std::sync::atomic::{AtomicU8, Ordering};

/// Which behaviour to follow where HRC has a bug.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compat {
    /// HRC's bugs fixed (the default).
    Fixed,
    /// HRC's behaviour exactly, bugs included.
    Hrc,
}

const UNSET: u8 = 0;
const FIXED: u8 = 1;
const HRC: u8 = 2;

static MODE: AtomicU8 = AtomicU8::new(UNSET);

/// The mode in force.
pub fn mode() -> Compat {
    match MODE.load(Ordering::Relaxed) {
        FIXED => Compat::Fixed,
        HRC => Compat::Hrc,
        _ => {
            let from_env = from_env();
            // Another thread may have set it in between; keep what it set.
            let code = if from_env == Compat::Hrc { HRC } else { FIXED };
            match MODE.compare_exchange(UNSET, code, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => from_env,
                Err(set) => {
                    if set == HRC {
                        Compat::Hrc
                    } else {
                        Compat::Fixed
                    }
                }
            }
        }
    }
}

/// Whether HRC's bugs are reproduced.
pub fn hrc() -> bool {
    mode() == Compat::Hrc
}

/// Sets the mode for the whole process.
pub fn set(mode: Compat) {
    MODE.store(if mode == Compat::Hrc { HRC } else { FIXED }, Ordering::Relaxed);
}

/// The mode `THETA_COMPAT` asks for: `hrc` (any case) for HRC mode, anything else for fixed.
pub fn from_env() -> Compat {
    match std::env::var("THETA_COMPAT") {
        Ok(v) if v.trim().eq_ignore_ascii_case("hrc") => Compat::Hrc,
        _ => Compat::Fixed,
    }
}

/// The mode's name, as reported by the programs: `"fixed"` or `"hrc"`.
pub fn name() -> &'static str {
    match mode() {
        Compat::Fixed => "fixed",
        Compat::Hrc => "hrc",
    }
}
