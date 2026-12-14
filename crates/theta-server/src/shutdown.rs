//! Stopping the program without losing Monte Carlo hands: on Ctrl+C (SIGINT), SIGTERM and SIGHUP
//! (on Windows: Ctrl+C, Ctrl+Break, the console window closing, logging off and shutting down),
//! when the desktop shell's window closes and before the restart after an update, every live
//! Monte Carlo session with changes its working file does not have yet writes it
//! ([`theta_api::live::write_before_exit`]); then the program exits.
//!
//! Unix: the signal handler only writes the signal's number to a pipe (all a handler may safely
//! do); a thread reads it and does the work. Windows runs a console handler on a thread of its
//! own, so the work is done there. Either way a second request while the hands are written exits
//! at once. Windows gives a closing console about 5 seconds and a shutdown about 20 before it
//! ends the process, whatever is still being written.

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
        eprintln!("theta-server: {why}: wrote {}", hand["path"].as_str().unwrap_or_default());
    }
    for hand in failed {
        eprintln!(
            "theta-server: {why}: could not write {}: {}",
            hand["path"].as_str().unwrap_or_default(),
            hand["error"].as_str().unwrap_or_default()
        );
    }
}

/// Catches SIGINT, SIGTERM and SIGHUP (Windows: the console's Ctrl+C, Ctrl+Break, close, log-off
/// and shutdown): the live hands are written ([`write_live_hands`]), then `then` runs (by default
/// the process exits with 0).
pub fn on_signals(then: Option<Box<dyn FnOnce() + Send>>) {
    #[cfg(unix)]
    unix::install(then);
    #[cfg(windows)]
    windows::install(then);
    #[cfg(not(any(unix, windows)))]
    drop(then);
}

#[cfg(windows)]
mod windows {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    type Bool = i32;
    type Handler = unsafe extern "system" fn(u32) -> Bool;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<Handler>, add: Bool) -> Bool;
    }

    const CTRL_C_EVENT: u32 = 0;
    const CTRL_BREAK_EVENT: u32 = 1;
    const CTRL_CLOSE_EVENT: u32 = 2;
    const CTRL_LOGOFF_EVENT: u32 = 5;
    const CTRL_SHUTDOWN_EVENT: u32 = 6;

    static CAUGHT: AtomicUsize = AtomicUsize::new(0);
    static INSTALLED: AtomicUsize = AtomicUsize::new(0);
    static THEN: Mutex<Option<Box<dyn FnOnce() + Send>>> = Mutex::new(None);

    /// What the console asked for, as the message says it.
    pub(super) fn event_name(event: u32) -> &'static str {
        match event {
            CTRL_C_EVENT => "Ctrl+C",
            CTRL_BREAK_EVENT => "Ctrl+Break",
            CTRL_CLOSE_EVENT => "the window closed",
            CTRL_LOGOFF_EVENT => "logging off",
            CTRL_SHUTDOWN_EVENT => "shutting down",
            _ => "a console event",
        }
    }

    unsafe extern "system" fn caught(event: u32) -> Bool {
        if CAUGHT.fetch_add(1, Ordering::SeqCst) > 0 {
            // Asked again while the hands are written: now (130 like Ctrl+C on Unix).
            std::process::exit(130);
        }
        super::write_live_hands(&format!("stopping ({})", event_name(event)));
        let then = THEN.lock().ok().and_then(|mut then| then.take());
        match then {
            Some(then) => then(),
            None => std::process::exit(0),
        }
        // `then` returned without ending the process: the event is handled.
        1
    }

    pub(super) fn install(then: Option<Box<dyn FnOnce() + Send>>) {
        if INSTALLED.fetch_add(1, Ordering::SeqCst) > 0 {
            return;
        }
        if let Ok(mut slot) = THEN.lock() {
            *slot = then;
        }
        if unsafe { SetConsoleCtrlHandler(Some(caught), 1) } == 0 {
            eprintln!("theta-server: cannot catch Ctrl+C: {}", std::io::Error::last_os_error());
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

    static PIPE: AtomicI32 = AtomicI32::new(-1);
    static CAUGHT: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn caught(signal: libc::c_int) {
        if CAUGHT.fetch_add(1, Ordering::SeqCst) > 0 {
            // Asked again while the hands are written: now.
            unsafe { libc::_exit(128 + signal) };
        }
        let byte = signal as u8;
        let fd = PIPE.load(Ordering::SeqCst);
        if fd >= 0 {
            unsafe { libc::write(fd, (&byte as *const u8).cast(), 1) };
        }
    }

    pub(super) fn install(then: Option<Box<dyn FnOnce() + Send>>) {
        let mut fds = [0 as libc::c_int; 2];
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            eprintln!("theta-server: cannot catch signals: {}", std::io::Error::last_os_error());
            return;
        }
        let (read, write) = (fds[0], fds[1]);
        // Not handed to the programs started from here (the restart after an update, builds).
        unsafe {
            libc::fcntl(read, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(write, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        if PIPE.compare_exchange(-1, write, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            // Installed already.
            unsafe {
                libc::close(read);
                libc::close(write);
            }
            return;
        }
        let spawned = std::thread::Builder::new().name("theta-signals".into()).spawn(move || {
            let mut byte = 0u8;
            loop {
                let n = unsafe { libc::read(read, (&mut byte as *mut u8).cast(), 1) };
                if n == 1 {
                    break;
                }
                if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            let name = match byte as libc::c_int {
                libc::SIGINT => "SIGINT",
                libc::SIGTERM => "SIGTERM",
                libc::SIGHUP => "SIGHUP",
                _ => "a signal",
            };
            super::write_live_hands(&format!("stopping ({name})"));
            match then {
                Some(then) => then(),
                None => std::process::exit(0),
            }
        });
        if let Err(error) = spawned {
            eprintln!("theta-server: cannot catch signals: {error}");
            return;
        }
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            unsafe {
                // A signal the program was started to ignore (nohup, a background job) stays ignored.
                let mut before: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, std::ptr::null(), &mut before) == 0 && before.sa_sigaction == libc::SIG_IGN {
                    continue;
                }
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = caught as extern "C" fn(libc::c_int) as libc::sighandler_t;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
    }
}
