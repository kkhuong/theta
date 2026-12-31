//! The one place that commits a Metal command buffer and waits for it (`scripts/check-arch.sh` section 9 keeps it so),
//! for every Metal kernel (theta-postflop's, theta-preflop's; moved here from theta-postflop `gpu_submit` on 2026-12-22
//! so both engines share it). Feature `metal`, macOS.
//! `waitUntilCompleted` returns for a failed command too (timeout, out of memory, page fault, or skipped after an
//! earlier fault), so [`Submitted::wait`] reads the status and the error and returns them. See `crate::gpu_fault`.

use crate::error::Error;
use crate::err;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandQueue};

use crate::gpu_fault::{Fault, INJECTED};

pub type CommandBuffer = Retained<ProtocolObject<dyn MTLCommandBuffer>>;

/// A new command buffer; Metal returns none when it cannot make one (out of memory, a lost device).
pub fn command_buffer(
    queue: &ProtocolObject<dyn MTLCommandQueue>,
) -> Result<CommandBuffer, Error> {
    queue.commandBuffer().ok_or_else(|| {
        "Metal: no command buffer (out of memory, or the device is gone)".to_string()
    })
}

/// A committed command buffer. Dropped without [`wait`](Submitted::wait), it is still waited for: its commands may
/// write the game's own memory (no-copy buffers), which must not be read or freed before they end.
#[must_use = "a GPU step's failure is only known by waiting for it"]
pub struct Submitted {
    cb: CommandBuffer,
    fault: Option<Fault>,
    waited: bool,
}

/// Commits `cb` (its encoders ended).
pub fn commit(cb: CommandBuffer) -> Submitted {
    let fault = crate::gpu_fault::next();
    let skipped = matches!(fault, Some(Fault::Error | Fault::Silent));
    if !skipped {
        cb.commit();
    }
    Submitted {
        cb,
        fault,
        waited: skipped,
    }
}

impl Submitted {
    /// Waits for the commands to end; an error says how they failed. What they wrote is then not to be used.
    pub fn wait(&mut self) -> Result<(), Error> {
        if !self.waited {
            self.cb.waitUntilCompleted();
            self.waited = true;
        }
        match self.fault {
            Some(Fault::Silent) => return Ok(()),
            Some(Fault::Error | Fault::LateError) => return Err(err!("Metal: {INJECTED}")),
            // `CopyBack` is not a step's failure (`gpu_fault::next` never gives it).
            Some(Fault::CopyBack) | None => {}
        }
        verdict(
            self.cb.status(),
            self.cb
                .error()
                .map(|e| format!("{} (code {})", e.localizedDescription(), e.code())),
        )
    }

    /// The command buffer (its GPU times, once waited for).
    pub fn buffer(&self) -> &ProtocolObject<dyn MTLCommandBuffer> {
        &self.cb
    }
}

impl Drop for Submitted {
    fn drop(&mut self) {
        if !self.waited {
            self.cb.waitUntilCompleted();
        }
    }
}

/// Only `Completed` without an error is success.
fn verdict(status: MTLCommandBufferStatus, error: Option<String>) -> Result<(), Error> {
    match error {
        Some(e) => Err(err!("Metal: a GPU command failed: {e}")),
        None if status == MTLCommandBufferStatus::Completed => Ok(()),
        None => Err(err!(
            "Metal: a GPU command ended in status {} (4: completed, 5: error)",
            status.0
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};

    #[test]
    fn only_completed_without_an_error_is_success() {
        use MTLCommandBufferStatus as S;
        assert!(verdict(S::Completed, None).is_ok());
        for s in [
            S::NotEnqueued,
            S::Enqueued,
            S::Committed,
            S::Scheduled,
            S::Error,
        ] {
            assert!(verdict(s, None).is_err(), "{s:?}");
        }
        assert!(verdict(S::Completed, Some("late".into()))
            .unwrap_err().to_string()
            .contains("late"));
        assert!(verdict(S::Error, Some("Insufficient Memory".into()))
            .unwrap_err().to_string()
            .contains("Insufficient Memory"));
    }

    /// A real command buffer: a good one passes, one whose commit is skipped does not pass unless it lies.
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn a_real_command_buffer_reports_completion() {
        let Some(dev) = MTLCreateSystemDefaultDevice() else {
            return;
        };
        let queue = dev.newCommandQueue().unwrap();
        assert!(commit(command_buffer(&queue).unwrap()).wait().is_ok());
        for (f, ok) in [
            (Fault::Error, false),
            (Fault::LateError, false),
            (Fault::Silent, true),
        ] {
            crate::gpu_fault::inject(Some((0, f)));
            assert_eq!(
                commit(command_buffer(&queue).unwrap()).wait().is_ok(),
                ok,
                "{f:?}"
            );
        }
    }
}
