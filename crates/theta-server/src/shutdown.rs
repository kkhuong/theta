//! Stopping the program without losing Monte Carlo hands: on Ctrl+C (SIGINT), SIGTERM and SIGHUP
//! (on Windows: Ctrl+C, Ctrl+Break, the console window closing, logging off and shutting down),
//! when the desktop shell's window closes and before the restart after an update, every live
//! Monte Carlo session with changes its working file does not have yet writes it
//! ([`theta_api::live::write_before_exit`]); then the program exits.
//!
//! Catching the signals is theta-runtime's ([`theta_runtime::os::on_stop`]): on Unix the signal
//! handler only writes the signal's number to a pipe (all a handler may safely do) and a thread
//! does the work; Windows runs a console handler on a thread of its own, so the work is done
//! there. Either way a second request while the hands are written exits at once. Windows gives a
//! closing console about 5 seconds and a shutdown about 20 before it ends the process, whatever is
//! still being written.

use std::time::Duration;

/// How long the hands may take to be written: a chunk of deals to end and the files to be written.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// Writes the working files of the live Monte Carlo hands with changes, saying on stderr what was
/// written; `why` says why the program stops.
pub fn write_live_hands(why: &str) {
    let outcome = theta_api::live::write_before_exit(PATIENCE);
    let empty = Vec::new();
    let written = outcome["written"].as_array().unwrap_or(&empty);
    let failed = outcome["failed"].as_array().unwrap_or(&empty);
    if written.is_empty() && failed.is_empty() {
        return;
    }
    for hand in written {
        eprintln!(
            "{}: {why}: wrote {}",
            theta_runtime::programs::WEBSITE,
            hand["path"].as_str().unwrap_or_default()
        );
    }
    for hand in failed {
        eprintln!(
            "{}: {why}: could not write {}: {}",
            theta_runtime::programs::WEBSITE,
            hand["path"].as_str().unwrap_or_default(),
            hand["error"].as_str().unwrap_or_default()
        );
    }
}

/// Catches SIGINT, SIGTERM and SIGHUP (Windows: the console's Ctrl+C, Ctrl+Break, close, log-off
/// and shutdown): the live hands are written ([`write_live_hands`]), then `then` runs (by default
/// the process exits with 0). The OS side is [`theta_runtime::os::on_stop`].
pub fn on_signals(then: Option<Box<dyn FnOnce() + Send>>) {
    let handler = Box::new(move |name: &'static str| {
        write_live_hands(&format!("stopping ({name})"));
        match then {
            Some(then) => then(),
            None => std::process::exit(0),
        }
    });
    if let Err(error) = theta_runtime::os::on_stop(handler) {
        eprintln!("{}: {error}", theta_runtime::programs::WEBSITE);
    }
}
