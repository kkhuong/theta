//! `theta-upi`: a UPI command interpreter (one command per line on stdin, replies on stdout).

use std::io::{self, BufRead, Write};

use theta_pio::{Outcome, Session};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // x86_64: the x86-64-v3 build beside this one, if any (on by default; THETA_X86_LEVEL=baseline: off).
    theta_runtime::x86_level::select_build();
    theta_runtime::environment::start();
    let mut session = Session::new();
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    // Some commands reproduce PioSOLVER's own crashes (a `panic!` where Pio reads a null pointer). Pio exits
    // there; theta reports the error and keeps the session, so a script or agent is never left hanging.
    std::panic::set_hook(Box::new(|_| {}));
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.execute(&line)));
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(panic) => {
                let why = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "no message".into());
                let first = line.split_whitespace().next().unwrap_or("");
                // The internal detail (Pio's address) only with THETA_DEBUG; users get a plain message.
                let detail = if theta_runtime::environment::DEBUG.on() {
                    format!(" [{why}]")
                } else {
                    String::new()
                };
                // Nothing the failed command may have half changed survives: start from a fresh session, so a
                // later command can never read a corrupt tree (it answers "no tree" until one is built again).
                session = Session::new();
                Outcome::Reply(format!(
                    "ERROR: {first} is not supported in the current state (PioSOLVER itself crashes here). \
                     The session was reset: set the ranges, board and sizes and build the tree again.{detail}\n"
                ))
            }
        };
        match outcome {
            Outcome::Silent => continue,
            Outcome::Reply(text) => {
                // A redirect already received this text. Printing it again would
                // write it to the console, which `stdoutredi` has left behind.
                if !session.stdout_redirected() {
                    let _ = write!(out, "{text}");
                }
            }
            Outcome::Exit => break,
        }
        let _ = out.flush();
    }
}
