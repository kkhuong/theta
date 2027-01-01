//! Before the program exits (Ctrl+C, a signal to stop, the window of the desktop shell closed, the
//! restart after an update): every Monte Carlo hand with changes its working file does not have
//! yet is written there, so that stopping the server loses nothing that an autosave would have
//! kept.
//!
//! A hand between two runs is written as `/save` writes it; a hand being sampled is written
//! between two chunks of deals, as it is at that moment (also what `/save` does during a run), so
//! the wait is at most that of one chunk and the write. (In the middle of a group of rare spots it cannot be written: the pass over them is stopped,
//! the group is as it was before, and then the hand is written.) All sessions write at once; whatever has
//! not answered by the deadline is given up on. From the first call on, no session is started and
//! no run is taken ([`resume_after_failed_exit`] undoes that, for a restart that did not happen).

use super::mc::McCommand;
use super::*;

static CLOSING: AtomicBool = AtomicBool::new(false);

pub(super) const CLOSING_MESSAGE: &str = "the server is stopping";

pub(super) fn closing() -> bool {
    CLOSING.load(Ordering::SeqCst)
}

/// What [`write_before_exit`] did.
pub struct Closed {
    /// The working files written.
    pub written: Vec<String>,
    pub failed: Vec<NotWritten>,
}

pub struct NotWritten {
    pub path: String,
    pub error: String,
}

/// Writes the working file of every Monte Carlo session with unwritten changes, waiting at most
/// `patience` for all of them. Sessions stay as they are; new ones and new runs
/// are refused from now on.
pub fn write_before_exit(patience: Duration) -> Closed {
    CLOSING.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + patience;
    let targets: Vec<(Sender<Command>, String)> = {
        let registry = registry().lock().unwrap();
        registry
            .sessions
            .values()
            .filter(|session| session.hand.is_some() && !session.shared.discard.load(Ordering::Relaxed))
            .filter_map(|session| {
                let status = session.shared.status.lock().unwrap();
                let work = status.mc.as_ref()?.unwritten(status.state == State::Running)?.to_string();
                Some((session.commands.clone(), work))
            })
            .collect()
    };
    let mut pending = Vec::new();
    let mut failed = Vec::new();
    for (commands, work) in targets {
        let (reply, answer) = channel();
        match commands.send(Command::Mc(McCommand::Save(None, false, false, reply))) {
            Ok(()) => pending.push((work, answer)),
            Err(_) => failed.push(NotWritten { path: work, error: "the session has ended".into() }),
        }
    }
    let mut written = Vec::new();
    for (work, answer) in pending {
        match answer.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(_)) => written.push(work),
            Ok(Err(error)) => failed.push(NotWritten { path: work, error }),
            Err(_) => failed.push(NotWritten { path: work, error: "not written in time".into() }),
        }
    }
    // Writes already under way: autosaves, sessions dropped for the limits writing their hand.
    while mc::writing() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    Closed { written, failed }
}

/// After [`write_before_exit`], when the program did not exit after all (a restart that failed):
/// sessions and runs are taken again.
pub fn resume_after_failed_exit() {
    CLOSING.store(false, Ordering::SeqCst);
}
