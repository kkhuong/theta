//! What a study service asks of the program it runs in: the heads-up postflop sessions it solves on and the
//! other operations it builds on (a range fill, the import and review of hands, a report through the solve
//! cache). theta-api provides it (`theta_api` installs its host before the first operation runs); the open
//! postflop spots are API sessions under the resource manager, so a flop report solves through them instead
//! of keeping solves of its own.
//!
//! [`call`] runs an operation as `theta_api::call` does (solve cache, model names inlined, thread budget);
//! [`postflop`] runs one of the postflop session operations themselves (`postflop_solve`, `postflop_node`,
//! `postflop_close`), as the report did inside theta-api before refactor phase 4: no cache, no wrapping.

use crate::Output;
use serde_json::{json, Value};
use std::sync::OnceLock;

/// The program a study service runs in (see the module documentation).
pub trait Host: Send + Sync {
    /// An operation, as the program's `call` runs it.
    fn call(&self, operation: &str, args: &Value) -> Result<Output, String>;
    /// A postflop session operation itself: `postflop_solve`, `postflop_node` or `postflop_close`; and
    /// `villain_model` ({handle, villain_model, accuracy, max_iterations}): a player model played on an open
    /// spot for a report (`postflop_report`'s `villain_model`), with trust the read below 1.
    fn postflop(&self, operation: &str, args: &Value) -> Result<Output, String>;
    /// The preflop line to a node of a solved Monte Carlo hand (`file` a saved hand or `"live:<id>"`, `node` a
    /// decision, `action` one of its actions), for `postflop_solve`'s `bunching.from_preflop`: the line's steps,
    /// the players' seat names and the line as text.
    fn preflop_line(&self, file: &str, node: &str, action: Option<usize>) -> Result<PreflopLine, String>;
}

/// See [`Host::preflop_line`].
pub type PreflopLine = (theta_preflop::mc::bunching::Bunching, Vec<String>, String);

static HOST: OnceLock<&'static dyn Host> = OnceLock::new();

/// Installs the host (once per process; later calls are ignored).
pub fn install(host: &'static dyn Host) {
    let _ = HOST.set(host);
}

fn host() -> Result<&'static dyn Host, String> {
    HOST.get().copied().ok_or_else(|| "theta-study runs postflop solves through its host (theta-api), and none is installed".to_string())
}

/// See [`Host::call`].
pub fn call(operation: &str, args: &Value) -> Result<Output, String> {
    host()?.call(operation, args)
}

/// See [`Host::postflop`].
pub fn postflop(operation: &str, args: &Value) -> Result<Output, String> {
    host()?.postflop(operation, args)
}

/// The reports' `villain_model` on the open spot `handle`: see [`Host::postflop`].
pub fn villain_model(handle: &str, v: &Value, accuracy: f64, max_iterations: u64) -> Result<Value, String> {
    let args = json!({"handle": handle, "villain_model": v, "accuracy": accuracy, "max_iterations": max_iterations});
    postflop("villain_model", &args).map(|o| o.json)
}

/// See [`Host::preflop_line`].
pub fn preflop_line(file: &str, node: &str, action: Option<usize>) -> Result<PreflopLine, String> {
    host()?.preflop_line(file, node, action)
}
