//! Whose turn it is at a file that is read, changed and written back: one at a time over all programs of the machine, whoever runs them.

use super::{linked, named_beside};
use std::fs::File;
use std::path::Path;

/// A turn at a file: nobody else has one at the same file while it lives. It is a file beside that one, held open by the system's own means, so it ends
/// with the program that had it; the file itself is not touched, and nothing stays once the turn is given back.
pub struct Turn {
    /// None: there is nobody to take turns with.
    _held: Option<Held>,
}

enum Held {
    Beside { _file: BesideFile },
    Itself { _file: File },
}

impl Turn {
    /// Waits for a turn at `path`.
    pub fn at(path: &Path) -> std::io::Result<Turn> {
        let file = linked(path).unwrap_or_else(|| path.to_path_buf());
        let in_a_folder = |folder: &Path| folder == Path::new("") || folder.is_dir();
        if !file.parent().is_some_and(in_a_folder) {
            // No folder, so no file to take turns at; whoever writes it says so.
            return Ok(Turn { _held: None });
        }
        let held = match BesideFile::wait_for(&named_beside(&file, ".turn")) {
            Ok(file) => Some(Held::Beside { _file: file }),
            Err(e) => wait_for_itself(&file, e)?.map(|file| Held::Itself { _file: file }),
        };
        Ok(Turn { _held: held })
    }
}

/// A turn in a folder that takes no new file (`why`): nothing takes the file's own place there either (`over`), so it is at the file itself.
#[cfg(unix)]
fn wait_for_itself(file: &Path, why: std::io::Error) -> std::io::Result<Option<File>> {
    let held = File::open(file).map_err(|_| why)?;
    held.lock()?;
    Ok(Some(held))
}

/// Windows keeps everybody from reading a locked file, whoever locked it to change it too: there are no turns in such a folder.
#[cfg(windows)]
fn wait_for_itself(file: &Path, why: std::io::Error) -> std::io::Result<Option<File>> {
    if file.is_file() {
        Ok(None)
    } else {
        Err(why)
    }
}

/// The file beside, locked. It is taken away before it is given back, so the next ones wait at a new one.
#[cfg(unix)]
struct BesideFile {
    _locked: File,
    at: std::path::PathBuf,
}

#[cfg(unix)]
impl BesideFile {
    fn wait_for(at: &Path) -> std::io::Result<BesideFile> {
        loop {
            let made = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(at);
            // (Another user's can be waited for, not written.)
            let file = made.or_else(|e| File::open(at).map_err(|_| e))?;
            file.lock()?;
            if is_still_at(&file, at) {
                return Ok(BesideFile {
                    _locked: file,
                    at: at.to_path_buf(),
                });
            }
        }
    }
}

#[cfg(unix)]
impl Drop for BesideFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.at);
    }
}

/// Whether the open `file` is the one at `path` now.
#[cfg(unix)]
fn is_still_at(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let of = |m: std::io::Result<std::fs::Metadata>| m.ok().map(|m| (m.dev(), m.ino()));
    let open = of(file.metadata());
    open.is_some() && open == of(std::fs::metadata(path))
}

/// The file beside, open for nobody else. The system takes it away when it is closed, also where the program was killed.
#[cfg(windows)]
struct BesideFile {
    _open: File,
}

#[cfg(windows)]
impl BesideFile {
    fn wait_for(at: &Path) -> std::io::Result<BesideFile> {
        use std::os::windows::fs::OpenOptionsExt;
        use std::time::{Duration, Instant};
        // winnt.h, winbase.h
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const DELETE: u32 = 0x0001_0000;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        const SHARED_WITH_NOBODY: u32 = 0;
        // winerror.h
        const ERROR_ACCESS_DENIED: i32 = 5;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        const ERROR_DELETE_PENDING: i32 = 303;
        /// A file that is going is gone in a moment; refused for longer than this, it is another refusal.
        const LONGEST_GOING: Duration = Duration::from_secs(5);
        const LONGEST_PAUSE: Duration = Duration::from_millis(100);

        let mut pause = Duration::from_millis(1);
        let mut refused_since = None;
        loop {
            let opened = File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .access_mode(GENERIC_WRITE | DELETE)
                .share_mode(SHARED_WITH_NOBODY)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
                .open(at);
            let e = match opened {
                Ok(file) => return Ok(BesideFile { _open: file }),
                Err(e) => e,
            };
            match e.raw_os_error() {
                // Somebody has the turn, for as long as it takes.
                Some(ERROR_SHARING_VIOLATION) => refused_since = None,
                // Somebody has just given it back, or nobody may make a file here.
                Some(ERROR_ACCESS_DENIED | ERROR_DELETE_PENDING) => {
                    let since = *refused_since.get_or_insert_with(Instant::now);
                    if since.elapsed() > LONGEST_GOING || !takes_a_file(at) {
                        return Err(e);
                    }
                }
                _ => return Err(e),
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(LONGEST_PAUSE);
        }
    }
}

/// Whether a new file can be made in the folder of `at`.
#[cfg(windows)]
fn takes_a_file(at: &Path) -> bool {
    let probe = super::temporary_beside(at);
    let made = File::create_new(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    made
}
