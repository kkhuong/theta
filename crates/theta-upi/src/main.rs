//! `theta-upi`: a UPI command interpreter (one command per line on stdin, replies on stdout).

use std::io::{self, BufRead, Write};

use theta_upi::{Outcome, Session};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    let mut session = Session::new();
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        match session.execute(&line) {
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
