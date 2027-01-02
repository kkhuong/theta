//! What a study service asks of the program it runs in: the other operations it builds on (a range fill, the import
//! and review of hands, My Hands' solves and a queued report through the solve cache) and the line of a saved or live
//! Monte Carlo hand (`bunching.from_preflop`). theta-api provides it (`theta_api` installs its host before the first
//! operation runs).
//!
//! The 2-way postflop sessions themselves are theta-study's ([`crate::spots`], refactor phase 6): a flop report,
//! the turn cards and the reports' villain model solve on them directly and need no host.
//!
//! [`call`] runs an operation as `theta_api::call` does (solve cache, model names inlined, thread budget).

use crate::Output;
use serde_json::Value;
use std::sync::OnceLock;

/// The program a study service runs in (see the module documentation).
pub trait Host: Send + Sync {
    /// An operation, as the program's `call` runs it.
    fn call(&self, operation: &str, args: &Value) -> Result<Output, String>;
    /// Whether an operation takes these arguments, without running it: for work that is put off ([`crate::report_queue`], [`crate::packs`]), so that what
    /// is wrong is said at once and not hours later.
    fn check(&self, operation: &str, args: &Value) -> Result<(), theta_runtime::error::Error>;
    /// The preflop line to a node of a solved Monte Carlo hand (`file` a saved hand or `"live:<id>"`, `node` a
    /// decision, `action` one of its actions), for `postflop_solve`'s `bunching.from_preflop`: the line's steps,
    /// the players' seat names and the line as text.
    fn preflop_line(&self, file: &str, node: &str, action: Option<usize>) -> Result<PreflopLine, String>;
    /// Whether the solve cache has a current answer to this call (fast packs, [`crate::packs`]).
    fn cached(&self, _operation: &str, _args: &Value) -> bool {
        false
    }
    /// Keeps the answer the solve cache has to this call for a fast pack, without solving.
    fn pin(&self, _operation: &str, _args: &Value, _pack: &str) -> Result<(), String> {
        Err("no solve cache".into())
    }
    /// Removes a fast pack's pinned answers from the solve cache; returns how many.
    fn unpin(&self, _pack: &str) -> usize {
        0
    }
    /// The fast packs pinned in the solve cache: `[{pack, entries, bytes}]`.
    fn pinned(&self) -> Value {
        Value::Array(Vec::new())
    }
}

/// See [`Host::preflop_line`].
pub type PreflopLine = (theta_preflop::mc::bunching::Bunching, Vec<String>, String);

static HOST: OnceLock<&'static dyn Host> = OnceLock::new();

/// Installs the host (once per process; later calls are ignored).
pub fn install(host: &'static dyn Host) {
    let _ = HOST.set(host);
}

fn host() -> Result<&'static dyn Host, String> {
    HOST.get().copied().ok_or_else(|| "this needs theta-study's host (theta-api: other operations, saved and live Monte Carlo hands), and none is installed".to_string())
}

/// Whether a host is installed (theta-api installs itself before its first operation).
pub fn installed() -> bool {
    HOST.get().is_some()
}

/// See [`Host::call`].
pub fn call(operation: &str, args: &Value) -> Result<Output, String> {
    host()?.call(operation, args)
}

/// See [`Host::check`].
pub fn check(operation: &str, args: &Value) -> Result<(), theta_runtime::error::Error> {
    host()?.check(operation, args)
}

/// See [`Host::cached`] (false without a host).
pub fn cached(operation: &str, args: &Value) -> bool {
    host().is_ok_and(|h| h.cached(operation, args))
}

/// See [`Host::pin`].
pub fn pin(operation: &str, args: &Value, pack: &str) -> Result<(), String> {
    host()?.pin(operation, args, pack)
}

/// See [`Host::unpin`].
pub fn unpin(pack: &str) -> usize {
    host().map_or(0, |h| h.unpin(pack))
}

/// See [`Host::pinned`].
pub fn pinned() -> Value {
    host().map_or(Value::Array(Vec::new()), |h| h.pinned())
}

/// See [`Host::preflop_line`].
pub fn preflop_line(file: &str, node: &str, action: Option<usize>) -> Result<PreflopLine, String> {
    host()?.preflop_line(file, node, action)
}
