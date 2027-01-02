//! A GPU step that failed must never pass for one that ran (2026-12-21; found by review: Metal's `waitUntilCompleted`
//! also returns when a command failed, and nothing read its status). Two independent checks, on every kernel:
//!
//! 1. **The device's own report**: a Metal command buffer's status and error (`gpu_submit`), CubeCL's sync and read
//!    results and its panics. It goes up as an error; the caller solves again from scratch on the CPU
//!    (`Game::restart_solve`), never from the half-updated regrets.
//! 2. **Proof of work**, which trusts no report: before each step the host overwrites the values the step must end by
//!    writing (the root's; the subtree kernels' unit roots' too) with [`UNWRITTEN`], a NaN no kernel produces, and
//!    after it reads them back ([`written`]). A command that was skipped leaves the mark; a broken one leaves a value
//!    that is not finite.
//!
//! "Exploitability is exactly 0" is not used as a sign of failure: it is a possible answer (a decision with one action,
//! a solve that settled on pure strategies), and 2-way the CPU computes it from the strategy in f64, not the GPU.
//!
//! [`inject`] makes a chosen step fail, for the tests of this crate and of the layers above.

use crate::err;
use crate::error::Error;
use std::cell::Cell;

/// The mark: a quiet NaN with a payload.
pub const UNWRITTEN: f32 = f32::from_bits(0x7FC0_DEAD);

/// Checks values a step must have written (`what`: whose, for the message).
pub fn written(values: &[f32], what: &str) -> Result<(), Error> {
    match values.iter().find(|x| !x.is_finite()) {
        None => Ok(()),
        Some(x) if x.to_bits() == UNWRITTEN.to_bits() => Err(err!(
            "the GPU did not run its work: {what} were never written"
        )),
        Some(x) => Err(err!("the GPU gave {what} that are not numbers ({x})")),
    }
}

/// Words behind a buffer a kernel writes, filled with [`GUARD_WORD`]: a barrier behind the host's proof that no index leaves its
/// buffer. No device checks one (CubeCL's "checked" launch checks nothing on CUDA and SPIR-V: results/no_wgsl_2026-12-24), so a
/// kernel that writes a little past its buffer would change its neighbour in silence.
pub const GUARD: usize = 64;
pub const GUARD_WORD: u32 = 0x5AFE_C0DE;

/// Checks the guard words behind the buffer `what` after a launch.
pub fn guard_holds(guard: &[u32], what: &str) -> Result<(), DeviceError> {
    if guard.len() == GUARD && guard.iter().all(|&w| w == GUARD_WORD) {
        return Ok(());
    }
    Err(DeviceError::PastEnd(err!(
        "the kernel wrote past the end of its buffer `{what}`"
    )))
}

/// Why a device gave no answer, told apart where a caller goes on differently; each with its error. A function that only passes it on
/// gives an [`Error`]: `?` makes one of it.
#[derive(Clone, Debug, PartialEq)]
pub enum DeviceError {
    /// The device has no room ([`DeviceError::no_memory`]): it passes when others give theirs back.
    NoMemory(Error),
    /// [`guard_holds`]: the device ran the work and did something else with it, which trying again does not cure.
    PastEnd(Error),
    /// Anything else: lost, refused, a panic of its runtime.
    Other(Error),
}

/// The words for a device without room.
pub const NO_MEMORY: &str = "not enough memory on the GPU";

impl DeviceError {
    /// `said`: the device's own words.
    pub fn no_memory(said: &str) -> DeviceError {
        DeviceError::NoMemory(err!("CubeCL: {NO_MEMORY} ({said})"))
    }

    /// The same error with `more` behind its text.
    pub fn and(self, more: &str) -> DeviceError {
        let longer = |e: Error| e.reworded(|e| format!("{e}{more}"));
        match self {
            DeviceError::NoMemory(e) => DeviceError::NoMemory(longer(e)),
            DeviceError::PastEnd(e) => DeviceError::PastEnd(longer(e)),
            DeviceError::Other(e) => DeviceError::Other(longer(e)),
        }
    }
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (DeviceError::NoMemory(e) | DeviceError::PastEnd(e) | DeviceError::Other(e)) = self;
        write!(f, "{e}")
    }
}

impl From<Error> for DeviceError {
    fn from(e: Error) -> DeviceError {
        DeviceError::Other(e)
    }
}

impl From<&'static str> for DeviceError {
    #[track_caller]
    fn from(e: &'static str) -> DeviceError {
        DeviceError::Other(e.into())
    }
}

impl From<DeviceError> for Error {
    fn from(e: DeviceError) -> Error {
        let (DeviceError::NoMemory(e) | DeviceError::PastEnd(e) | DeviceError::Other(e)) = e;
        e
    }
}

/// Whether the note of a run that ended on the CPU says that the GPU had no memory: an answer's JSON has the text only.
pub fn says_no_memory(note: &str) -> bool {
    note.contains(NO_MEMORY)
}

/// How an injected step fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The work does not run and the device reports an error.
    Error,
    /// The work runs (the regrets are updated) and the device reports an error.
    LateError,
    /// The work does not run and the device reports nothing.
    Silent,
    /// The steps run; the next copy of the rows back into the game fails (`skip` counts the steps before it).
    CopyBack,
}

/// Which step an injected failure hits. A step is a Metal command buffer or a CubeCL `iterate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// The step after this many good ones. How many steps a solve has depends on the card's speed (theta-postflop's
    /// `gpu_commands`), so this says "not before", never which iteration.
    AfterSteps(u32),
    /// The step that runs this iteration of a 2-way run, counted from 1 (`GpuRun` says what each step runs).
    InIteration(u32),
}

thread_local! {
    static NEXT: Cell<Option<(When, Fault)>> = const { Cell::new(None) };
}

/// Tests: of the GPU steps this thread submits from now on, the one after `skip` good ones fails (once). `None` clears it.
/// Returns what was still pending.
#[doc(hidden)]
pub fn inject(fault: Option<(u32, Fault)>) -> Option<(When, Fault)> {
    inject_when(fault.map(|(skip, f)| (When::AfterSteps(skip), f)))
}

/// [`inject`] with any [`When`]; also how a failure that is pending goes on to another thread.
#[doc(hidden)]
pub fn inject_when(fault: Option<(When, Fault)>) -> Option<(When, Fault)> {
    NEXT.with(|n| n.replace(fault))
}

/// The step submitted next ends with this iteration of its run.
pub fn step_ends_with(iteration: u32) {
    NEXT.with(|n| {
        if let Some((When::InIteration(wanted), f)) = n.get() {
            if wanted <= iteration {
                n.set(Some((When::AfterSteps(0), f)));
            }
        }
    })
}

/// The fault of the step being submitted now, if one was injected.
pub fn next() -> Option<Fault> {
    NEXT.with(|n| match n.get() {
        Some((When::AfterSteps(0), Fault::CopyBack)) => None,
        Some((When::AfterSteps(0), f)) => {
            n.set(None);
            Some(f)
        }
        Some((When::AfterSteps(k), f)) => {
            n.set(Some((When::AfterSteps(k - 1), f)));
            None
        }
        Some((When::InIteration(_), _)) | None => None,
    })
}

/// The injected failure of a copy back into the game, if one is due.
pub fn copy_back() -> Result<(), Error> {
    NEXT.with(|n| match n.get() {
        Some((When::AfterSteps(0), Fault::CopyBack)) => {
            n.set(None);
            Err(err!("the GPU's rows could not be read: {INJECTED}"))
        }
        _ => Ok(()),
    })
}

/// The message of an injected error.
pub const INJECTED: &str = "injected failure (a test)";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_and_broken_values_are_told_apart() {
        assert!(written(&[0.0, -3.5, 1e30], "x").is_ok());
        assert!(written(&[], "x").is_ok());
        assert!(written(&[1.0, UNWRITTEN], "x")
            .unwrap_err().to_string()
            .contains("never written"));
        assert!(written(&[1.0, f32::NAN], "x")
            .unwrap_err().to_string()
            .contains("not numbers"));
        assert!(written(&[f32::INFINITY], "x")
            .unwrap_err().to_string()
            .contains("not numbers"));
    }

    #[test]
    fn an_injected_fault_hits_one_step() {
        inject(Some((2, Fault::Silent)));
        assert_eq!(
            [next(), next(), next(), next()],
            [None, None, Some(Fault::Silent), None]
        );
        assert_eq!(inject(Some((1, Fault::CopyBack))), None);
        assert_eq!((copy_back().is_ok(), next(), next()), (true, None, None));
        assert_eq!((copy_back().is_err(), copy_back().is_ok()), (true, true));
        assert_eq!(inject(None), None);
    }

    #[test]
    fn a_fault_in_an_iteration_hits_the_step_that_runs_it() {
        inject_when(Some((When::InIteration(40), Fault::Error)));
        // Steps of 1, 38 and 11 iterations.
        let hit = [1, 39, 50].map(|last| {
            step_ends_with(last);
            next()
        });
        assert_eq!(hit, [None, None, Some(Fault::Error)]);
        assert_eq!(inject(None), None);
    }
}
