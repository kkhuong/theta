//! Files written whole, and file names every system accepts: the one place for what Windows does differently
//! (2026-12-24, results/windows_kinds_2026-12-24).
//!
//! - [`write_whole`] / [`write_whole_with`]: a temporary file of its own beside the target, then [`replace`]d into
//!   place, and removed when anything fails. A reader sees the old file or the whole new one, and two writers of
//!   one path never share a temporary file.
//! - [`replace`]: a rename over a file that may be there. Windows refuses it while another program (a virus scanner,
//!   the search indexer, a cloud drive, a spreadsheet) has either file open without sharing it; most let go within
//!   moments, so it is tried again for [`PATIENCE`] there.
//! - [`name_problem`]: why a name from a person cannot be a file name on Windows. `a:b.txt` is the worst: Windows
//!   writes a hidden stream of the file `a` and reports success. [`portable_name`] makes one it accepts.
//!
//! `scripts/check-windows.sh` finds `fs::rename` elsewhere (theta-update and theta-ledger use no theta crate).

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long [`replace`] tries again on Windows while another program holds a file.
pub const PATIENCE: Duration = Duration::from_secs(2);

/// Windows' errors for a file another program holds for now: access denied (5: also a file being deleted), sharing
/// violation (32), lock violation (33), a file with a mapped section (1224).
pub fn held_by_another(error: &std::io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33 | 1224))
}

/// `step` again, while `held` says its error passes, until `patience` is over.
fn patiently<T>(
    patience: Duration,
    held: impl Fn(&std::io::Error) -> bool,
    mut step: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let start = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        match step() {
            Err(e) if held(&e) && start.elapsed() < patience => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Renames `from` to `to`, replacing `to`. A folder at `to` fails at once: no wait makes a file replace it.
pub fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    patiently(
        PATIENCE,
        |e| held_by_another(e) && !to.is_dir(),
        || std::fs::rename(from, to),
    )
}

/// A name beside `path` that no other writer uses at the same time (this process, this call): `path.<pid>-<n>.tmp`.
pub fn temporary_beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut name = path.as_os_str().to_owned();
    name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    PathBuf::from(name)
}

/// Tests: a disk that is full when a file is written, though [`check_writable`] found it fit a moment before.
#[doc(hidden)]
pub mod full {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    static ANY: AtomicBool = AtomicBool::new(false);
    static PATHS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// Writing `path` fails from now on (`on`), or no more.
    pub fn set(path: &Path, on: bool) {
        let mut paths = PATHS.lock().unwrap_or_else(|e| e.into_inner());
        paths.retain(|p| p != path);
        if on {
            paths.push(path.to_path_buf());
        }
        ANY.store(!paths.is_empty(), Ordering::Release);
    }

    pub(super) fn is(path: &Path) -> bool {
        ANY.load(Ordering::Acquire)
            && PATHS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|p| p == path)
    }
}

/// Writes `path` whole through [`temporary_beside`]. `write`'s own error comes back as it is; the file system's go
/// through `io`. `durable`: on the disk before it replaces `path` (a person's save; it costs tens of milliseconds, so
/// not for caches and the like).
pub fn write_whole_with<E>(
    path: &Path,
    durable: bool,
    io: impl Fn(std::io::Error) -> E,
    write: impl FnOnce(&mut BufWriter<std::fs::File>) -> Result<(), E>,
) -> Result<(), E> {
    if full::is(path) {
        return Err(io(std::io::Error::new(
            std::io::ErrorKind::StorageFull,
            "No space left on device",
        )));
    }
    let temporary = temporary_beside(path);
    let written = (|| {
        let mut out =
            BufWriter::with_capacity(1 << 20, std::fs::File::create(&temporary).map_err(&io)?);
        write(&mut out)?;
        // The handle is closed before the rename: Windows would refuse it.
        let file = out.into_inner().map_err(|e| io(e.into_error()))?;
        if durable {
            file.sync_all().map_err(&io)?;
        }
        drop(file);
        replace(&temporary, path).map_err(&io)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// Whether [`write_whole_with`] could write `path` now: its folder is there and takes a new file, and no folder has its name. Asked
/// before a long solve that ends in a save.
pub fn check_writable(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::IsADirectory, "is a folder"));
    }
    let temporary = temporary_beside(path);
    std::fs::File::create(&temporary)?;
    let _ = std::fs::remove_file(&temporary);
    Ok(())
}

/// Writes `path` whole ([`write_whole_with`], not durable).
pub fn write_whole(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_whole_with(path, false, |e| e, |out| out.write_all(bytes.as_ref()))
}

/// Why `name` (one part of a path, with or without an extension) cannot be a file on Windows; None when it can.
pub fn name_problem(name: &str) -> Option<&'static str> {
    // Windows ignores the extension: CON.json is the console too.
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |s: &str| {
        s.strip_prefix("COM")
            .or_else(|| s.strip_prefix("LPT"))
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    if name.contains(|c: char| {
        c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    }) {
        Some("none of < > : \" / \\ | ? * in a file name")
    } else if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered(&stem) {
        Some("Windows keeps this name for a device")
    } else if name.ends_with(['.', ' ']) {
        Some("a file name cannot end with a dot or a space")
    } else {
        None
    }
}

/// `name` changed as little as it takes to be a file on Windows: `_` for each character it refuses, and before a device's
/// name. A file from another system keeps a name a person recognises.
pub fn portable_name(name: &str) -> String {
    let refused = |c: char| name_problem(&format!("a{c}a")).is_some();
    let name: String = name
        .trim_end_matches(['.', ' '])
        .chars()
        .map(|c| if refused(c) { '_' } else { c })
        .collect();
    if name.is_empty() || name_problem(&name).is_some() {
        format!("_{name}")
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::TempDir;

    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        n.sort();
        n
    }

    #[test]
    fn writes_whole_and_leaves_nothing_behind() {
        let dir = TempDir::new("files");
        let path = dir.join("a.json");
        write_whole(&path, "one").unwrap();
        write_whole(&path, "two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        // A writer that fails keeps the old file.
        let failed = write_whole_with(
            &path,
            true,
            |e| e.to_string(),
            |out| {
                out.write_all(b"half").unwrap();
                Err("stopped".to_string())
            },
        );
        assert_eq!(failed.unwrap_err(), "stopped");
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        // So does a rename that cannot be done (a folder is in the way), without waiting.
        std::fs::create_dir(dir.join("folder")).unwrap();
        assert!(write_whole(&dir.join("folder"), "x").is_err());
        assert_eq!(names(&dir), ["a.json", "folder"]);
        assert!(write_whole(&dir.join("missing/b"), "x").is_err());
    }

    /// A reader that has the file open when it is replaced (Windows: Rust opens files so that this is allowed).
    #[test]
    fn replaces_a_file_that_is_being_read() {
        use std::io::Read;
        let dir = TempDir::new("files-open");
        let path = dir.join("a");
        write_whole(&path, "old").unwrap();
        let mut open = std::fs::File::open(&path).unwrap();
        write_whole(&path, "new").unwrap();
        let mut text = String::new();
        open.read_to_string(&mut text).unwrap();
        assert_eq!(
            (text.as_str(), std::fs::read(&path).unwrap().as_slice()),
            ("old", b"new".as_slice())
        );
    }

    #[test]
    fn tries_again_only_while_the_file_is_held() {
        let error = |code| std::io::Error::from_raw_os_error(code);
        let mut calls = 0;
        let held = |e: &std::io::Error| e.raw_os_error() == Some(32);
        let ok = patiently(Duration::from_secs(3600), held, || {
            calls += 1;
            if calls < 4 {
                Err(error(32))
            } else {
                Ok(calls)
            }
        });
        assert_eq!(ok.unwrap(), 4);
        calls = 0;
        let other = patiently(Duration::from_secs(3600), held, || {
            calls += 1;
            Err::<(), _>(error(2))
        });
        assert_eq!((other.unwrap_err().raw_os_error(), calls), (Some(2), 1));
        // No patience left: the error comes out.
        assert!(patiently(Duration::ZERO, held, || Err::<(), _>(error(32))).is_err());
        assert!(!held_by_another(&error(2)));
        assert_eq!(held_by_another(&error(32)), cfg!(windows));
    }

    /// Another program holds the file without sharing it (as a virus scanner or a spreadsheet does) and lets go a moment
    /// later: the save waits for it. A plain rename at that moment is refused.
    #[cfg(windows)]
    #[test]
    fn a_save_waits_for_a_program_that_holds_the_file() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ: u32 = 1;
        let dir = TempDir::new("files-held");
        let (path, other) = (dir.join("a"), dir.join("b"));
        std::fs::write(&path, "old").unwrap();
        std::fs::write(&other, "b").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ)
            .open(&path)
            .unwrap();
        let refused = std::fs::rename(&other, &path).unwrap_err();
        assert!(held_by_another(&refused), "{refused:?}");
        // Let go from inside the retries, so the first try is always refused.
        let mut held = Some(held);
        let mut tries = 0;
        patiently(Duration::from_secs(60), held_by_another, || {
            tries += 1;
            let done = std::fs::rename(&other, &path);
            held.take();
            done
        })
        .unwrap();
        assert!(
            tries >= 2 && std::fs::read(&path).unwrap() == b"b",
            "{tries} tries"
        );
        write_whole(&path, "new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    /// Why [`name_problem`] refuses a colon: Windows reports success and the folder shows another file.
    #[cfg(windows)]
    #[test]
    fn a_colon_hides_the_file() {
        let dir = TempDir::new("files-colon");
        std::fs::write(dir.join("10:30.hrcz"), "x").unwrap();
        assert_eq!(names(&dir), ["10"]);
        write_whole(&dir.join(portable_name("10:30.hrcz")), "x").unwrap();
        assert_eq!(names(&dir), ["10", "10_30.hrcz"]);
    }

    #[test]
    fn names_windows_refuses() {
        for good in [
            "hand.hrcz",
            "BU vs BB (3-bet pot) 40bb",
            "console.json",
            "com10",
            "K♠ 8♦",
            ".theta",
            "v1.2.json",
        ] {
            assert_eq!(name_problem(good), None, "{good}");
        }
        for bad in [
            "10:30.hrcz",
            "a/b",
            "a\\b",
            "what?",
            "a*b",
            "a|b",
            "tab\t",
            "CON",
            "nul.json",
            "Com1.theta",
            "end.",
            "end ",
        ] {
            assert!(name_problem(bad).is_some(), "{bad}");
            assert_eq!(name_problem(&portable_name(bad)), None, "{bad}");
        }
        for (name, safe) in [
            ("10:30.hrcz", "10_30.hrcz"),
            ("nul.json", "_nul.json"),
            ("end. ", "end"),
            ("K♠.hrcz", "K♠.hrcz"),
            ("...", "_"),
        ] {
            assert_eq!(portable_name(name), safe);
        }
    }
}
