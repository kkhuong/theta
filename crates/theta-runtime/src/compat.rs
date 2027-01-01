//! Whether to reproduce HRC's own bugs.
//!
//! The port was built by comparing it with HRC 4.1.0 run headlessly, result for result, and
//! where HRC is wrong it was wrong in the same way (README, "HRC bugs reproduced on purpose").
//! Those bugs are now fixed, and the fix is what runs by default. **HRC mode** brings back
//! HRC's behaviour exactly, so that the comparisons with HRC keep working.
//!
//! **HRC mode is an explicit option of each calculation** (refactor phase 6): the engines and
//! foundations (theta-preflop, theta-postflop, theta-cards, theta-payout, theta-save) take a
//! [`Compat`] value from their caller (a field of the hand's setup, of a solver's settings, or
//! an argument) and never read the process-wide mode; `scripts/check-arch.sh` enforces this.
//! Two calculations in one process can so run in different modes, even at the same time.
//!
//! The process-wide mode below is what the **edges** turn into that value: the programs, the
//! server, the API's operations, the services and compatibility crates. It is HRC mode when the
//! environment variable `THETA_COMPAT` is `hrc` when the mode is first asked for, or after
//! [`set`]`(Compat::Hrc)`. The comparison scripts under `re/harness` set the variable for every
//! program they start, and `.cargo/config.toml` sets it for `cargo test` and `cargo run`, since
//! most tests compare with recorded HRC results.
//!
//! At each bug site in an engine:
//!
//! ```ignore
//! if setup.compat.is_hrc() { /* HRC's behaviour, as before */ } else { /* the fix */ }
//! ```

use crate::error::Error;
use std::sync::atomic::{AtomicU8, Ordering};

/// Which behaviour to follow where HRC has a bug.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Compat {
    /// HRC's bugs fixed (the default).
    #[default]
    Fixed,
    /// HRC's behaviour exactly, bugs included.
    Hrc,
}

impl Compat {
    /// Whether HRC's bugs are reproduced.
    #[inline]
    pub fn is_hrc(self) -> bool {
        self == Compat::Hrc
    }

    /// HRC mode when `hrc` is true.
    pub fn from_hrc(hrc: bool) -> Self {
        if hrc {
            Compat::Hrc
        } else {
            Compat::Fixed
        }
    }

    /// The mode's name, as reported by the programs: `"fixed"` or `"hrc"`.
    pub fn name(self) -> &'static str {
        match self {
            Compat::Fixed => "fixed",
            Compat::Hrc => "hrc",
        }
    }
}

impl crate::choice::Choice for Compat {
    const ALL: &'static [Self] = &[Compat::Fixed, Compat::Hrc];

    fn name(self) -> &'static str {
        Compat::name(self)
    }

    fn unknown(_: &str) -> Error {
        "fixed, or hrc: HRC's own bugs reproduced".into()
    }
}

const UNSET: u8 = 0;
const FIXED: u8 = 1;
const HRC: u8 = 2;

static MODE: AtomicU8 = AtomicU8::new(UNSET);

/// The process-wide mode (for the edges only; engines take a [`Compat`] from their caller).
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

/// The mode `THETA_COMPAT` asks for; not set: fixed.
pub fn from_env() -> Compat {
    crate::environment::COMPAT.or(Compat::Fixed)
}

/// The mode's name, as reported by the programs: `"fixed"` or `"hrc"`.
pub fn name() -> &'static str {
    mode().name()
}
