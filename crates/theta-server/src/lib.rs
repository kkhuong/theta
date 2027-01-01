//! The calculator as a server: an MCP server over stdio ([`mcp`]) and an HTTP/JSON
//! API that also serves the web GUI ([`http`]).
//!
//! Nothing is computed here. Both front ends list [`theta_api::operations`] and
//! forward to [`theta_api::call`], so a new operation or argument appears in both
//! without a change to this crate.

pub mod files;
pub mod http;
pub mod live;
pub mod mcp;
pub mod shutdown;
pub mod system;
pub mod update;

use theta_runtime::error::Error;
use theta_runtime::fault::said;
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use theta_api::control::Waited;

/// Runs an operation whose caller waits for the answer, turning a panic in the engine into an error so one bad
/// request cannot take the server down. `Err(Failure::Internal)` is a bug. It is on the list of running work
/// (`GET /api/jobs`) meanwhile. `gone` is set when the caller waits no more: it stops at its next look.
pub(crate) fn run_operation(name: &str, args: &Value, gone: &Arc<AtomicBool>) -> Result<theta_api::Output, Failure> {
    let args = files::confine_operation(name, args.clone()).map_err(Failure::Rejected)?;
    let waited = Waited::new(name, &args, gone);
    guarded(name, std::panic::AssertUnwindSafe(|| waited.run()))
}

fn guarded(
    name: &str,
    operation: impl FnOnce() -> Result<theta_api::Output, Error> + std::panic::UnwindSafe,
) -> Result<theta_api::Output, Failure> {
    match std::panic::catch_unwind(operation) {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(error)) => Err(Failure::Rejected(error)),
        Err(panic) => {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("no message");
            Err(Failure::Internal(said::internal().error(format!("internal error in \"{name}\": {detail}"))))
        }
    }
}

#[derive(Debug)]
pub(crate) enum Failure {
    /// The operation refused its arguments.
    Rejected(Error),
    /// The operation panicked.
    Internal(Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panicking_operation_is_an_internal_failure() {
        let failure = guarded("boom", || panic!("index {} out of range", 7)).unwrap_err();
        assert!(
            matches!(&failure, Failure::Internal(m) if m.is(theta_runtime::fault::Code::Internal) && m.to_string() == "internal error in \"boom\": index 7 out of range"),
            "{failure:?}"
        );
        let failure = guarded("boom", || panic!("plain message")).unwrap_err();
        assert!(
            matches!(&failure, Failure::Internal(m) if m.to_string().ends_with("plain message")),
            "{failure:?}"
        );
        let failure = guarded("refuses", || Err("no".into())).unwrap_err();
        assert!(
            matches!(&failure, Failure::Rejected(m) if m.to_string() == "no"),
            "{failure:?}"
        );
    }
}
