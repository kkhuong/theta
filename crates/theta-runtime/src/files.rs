//! Files written whole, and file names every system accepts: the one place for what Windows does differently
//! (2026-12-24, results/windows_kinds_2026-12-24).
//!
//! - [`write_whole`] / [`write_whole_with`]: a temporary file of its own beside the target, then [`replace`]d into
//!   place, and removed when anything fails. A reader sees the old file or the whole new one, and two writers of
//!   one path never share a temporary file.
//! - [`copy_whole`] / [`write_over`]: the same over a file a person chose, which may be a link, a device, or in a folder that takes no
//!   new file. The older file stays whole when the disk is full, so for a moment both need room.
//! - [`change`]: a file that is read, changed and written back (a list of ranges, structures, favourites, the report queue): one change at a time,
//!   whichever program makes it, so that none is lost.
//! - [`replace`]: a rename over a file that may be there. Windows refuses it while another program (a virus scanner,
//!   the search indexer, a cloud drive, a spreadsheet) has either file open without sharing it; most let go within
//!   moments, so it is tried again for [`PATIENCE`] there.
//! - [`name_problem`]: why a name from a person cannot be a file name on Windows. `a:b.txt` is the worst: Windows
//!   writes a hidden stream of the file `a` and reports success. [`portable_name`] makes one it accepts.
//!
//! `scripts/check-windows.sh` finds `fs::rename` elsewhere (theta-update uses no theta crate).

use crate::error::Error;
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

/// The name beside `file` under which one that cannot be read is kept, before another is written in its place: `x.unreadable-1.json` of `x.json`, the first
/// that nothing has yet.
pub fn beside_unreadable(file: &Path) -> PathBuf {
    (1..).map(|n| file.with_extension(format!("unreadable-{n}.json"))).find(|p| !p.exists()).expect("a free name")
}

/// Keeps what a file of Theta's own holds and Theta cannot read, before the file is written anew; where it is kept ([`beside_unreadable`]).
pub fn put_aside(file: &Path, held: &[u8]) -> std::io::Result<PathBuf> {
    let aside = beside_unreadable(file);
    write_whole(&aside, held)?;
    Ok(aside)
}

/// Renames `from` to `to`, replacing `to`. A folder at `to` fails at once: no wait makes a file replace it.
pub fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    patiently(
        PATIENCE,
        |e| held_by_another(e) && !to.is_dir(),
        || std::fs::rename(from, to),
    )
}

/// The longest file name the systems take, in bytes.
const LONGEST_NAME: usize = 255;

/// A name beside `path` that no other writer uses at the same time (this process, this call): `path.<pid>-<n>.tmp`, with the
/// file's own name cut where the whole would be too long for one.
pub fn temporary_beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let end = format!(
        ".{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    named_beside(path, &end)
}

/// `path` with `end` after its name, which is cut where the whole would be too long for one.
fn named_beside(path: &Path, end: &str) -> PathBuf {
    if let Some(name) = path.file_name().map(|n| n.to_string_lossy()) {
        let room = LONGEST_NAME - end.len();
        if name.len() > room {
            let cut = (0..=room).rev().find(|&k| name.is_char_boundary(k)).unwrap_or(0);
            return path.with_file_name(format!("{}{end}", &name[..cut]));
        }
    }
    let mut name = path.as_os_str().to_owned();
    name.push(end);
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

    pub(super) fn error() -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::StorageFull, "No space left on device")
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
        return Err(io(full::error()));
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
        grant(&temporary, path);
        replace(&temporary, path).map_err(&io)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// A file written beside `path`, not yet in its place: what takes room is done, and what is at `path` is untouched until [`place`].
/// Dropped instead, it is removed.
///
/// [`place`]: Staged::place
pub struct Staged {
    temporary: PathBuf,
    path: PathBuf,
}

impl Staged {
    pub fn new(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<Staged> {
        if full::is(path) {
            return Err(full::error());
        }
        let staged = Staged { temporary: temporary_beside(path), path: path.to_path_buf() };
        std::fs::write(&staged.temporary, bytes)?;
        Ok(staged)
    }

    /// A file made elsewhere on the same disk, for `path`.
    pub fn made(temporary: PathBuf, path: &Path) -> Staged {
        Staged { temporary, path: path.to_path_buf() }
    }

    pub fn file(&self) -> &Path {
        &self.temporary
    }

    pub fn place(self) -> std::io::Result<()> {
        replace(&self.temporary, &self.path)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temporary);
    }
}

/// Copies `from` over `to` ([`over`]); the bytes copied.
pub fn copy_whole(from: &Path, to: &Path) -> std::io::Result<u64> {
    let mut bytes = 0;
    over(to, |at| {
        bytes = std::fs::copy(from, at)?;
        Ok(())
    })?;
    Ok(bytes)
}

/// Writes `bytes` over `to` ([`over`]).
pub fn write_over(to: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    over(to, |at| std::fs::write(at, bytes.as_ref()))
}

/// What a plain write to `to` does, but a file that is there stays whole until the new one is: `make` writes a temporary file beside it,
/// which is put on the disk (a loss of power leaves one of the two whole; where no file was there, nothing can be lost and nothing waits
/// for the disk) and takes its place and its permissions. Not kept, as a plain write would: the owner and the group, access lists and
/// other attributes, and other names of the same file (hard links), which go on naming the older one.
///
/// As a plain write: through a link to the file it names; a file that may not be written is an error; a device, a pipe or an open file by
/// its number (`/dev/fd/3`) is written itself. So is a file that nothing can take the place of: its folder takes no new file or is on a
/// disk that is only read, it is another user's in a folder where each may replace only their own, or it is a file system of its own (a
/// single file mounted into a container). A full disk is never a reason to write the older file itself.
fn over(to: &Path, mut make: impl FnMut(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    use std::io::ErrorKind::{CrossesDevices, PermissionDenied, ReadOnlyFilesystem, ResourceBusy};
    if full::is(to) {
        return Err(full::error());
    }
    // Asked of the path itself, before its links are read: `/dev/fd/3` on a pipe is a link to a name that is no file.
    let old = std::fs::metadata(to).ok();
    let to = &match linked(to) {
        Some(file) if old.as_ref().is_none_or(|m| m.is_file()) => file,
        _ => return make(to),
    };
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(PermissionDenied.into());
    }
    let temporary = temporary_beside(to);
    let new = make(&temporary).and_then(|()| if old.is_some() { on_disk(&temporary) } else { Ok(()) });
    // (made, error): whether the new file was whole.
    let done = match new {
        Err(e) => Err((false, e)),
        Ok(()) => {
            if let Some(m) = &old {
                let _ = std::fs::set_permissions(&temporary, m.permissions());
            }
            grant(&temporary, to);
            replace(&temporary, to).map_err(|e| (true, e))
        }
    };
    let Err((made, e)) = done else { return Ok(()) };
    let _ = std::fs::remove_file(&temporary);
    let itself = if made {
        matches!(e.kind(), CrossesDevices | ResourceBusy | PermissionDenied)
    } else {
        matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem)
    };
    if old.is_some() && itself {
        return make(to);
    }
    Err(e)
}

/// Waits until what was written to `path` is on the disk. A file system that cannot say so is no error.
fn on_disk(path: &Path) -> std::io::Result<()> {
    // (Windows asks for the right to write.)
    match std::fs::File::options().read(true).write(cfg!(windows)).open(path)?.sync_all() {
        Err(e) if matches!(e.kind(), std::io::ErrorKind::InvalidInput | std::io::ErrorKind::Unsupported) => Ok(()),
        done => done,
    }
}

/// The file a link names, link after link (also one that is not there yet); else `path` itself. None: it leads to a file some
/// program has open (`/dev/stdout`, `/dev/fd/3`, `/proc/self/fd/3`), which goes on with that file whatever takes its name.
fn linked(path: &Path) -> Option<PathBuf> {
    let mut at = path.to_path_buf();
    for _ in 0..40 {
        let open = at.starts_with("/proc") || at.starts_with("/dev/fd") || ["/dev/stdin", "/dev/stdout", "/dev/stderr"].iter().any(|p| at == Path::new(p));
        if cfg!(unix) && open {
            return None;
        }
        let Ok(next) = std::fs::read_link(&at) else {
            return Some(at);
        };
        at = at.parent().unwrap_or(Path::new("")).join(next);
    }
    Some(path.to_path_buf())
}

/// How the person at a program says that it may write over a file: what a refusal tells them to do.
#[derive(Clone, Copy, PartialEq)]
pub enum WayToReplace {
    /// An argument of the call.
    Argument,
    /// The command line's flag.
    Flag,
}

impl WayToReplace {
    /// `field`: the argument that names the file; `overwrite` goes beside it.
    fn words(self, field: &str) -> String {
        match (self, field.rsplit_once('.')) {
            (WayToReplace::Argument, None) => "\"overwrite\": true".into(),
            (WayToReplace::Argument, Some((inside, _))) => format!("\"overwrite\": true in \"{inside}\""),
            (WayToReplace::Flag, _) => "--replace".into(),
        }
    }
}

static WAY_TO_REPLACE: std::sync::OnceLock<WayToReplace> = std::sync::OnceLock::new();

/// Said once, where a program starts; without it refusals name the [`WayToReplace::Argument`].
pub fn refusals_name(way: WayToReplace) {
    let _ = WAY_TO_REPLACE.set(way);
}

/// Whether writing to `path` would lose something. (An empty file has nothing to lose, and what is no file, `/dev/stdout`, is none to replace.)
pub fn is_there(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Refuses to write over a file without a word. `field`: the argument that names the file.
pub fn ask_before(path: &Path, overwrite: bool, field: &str) -> Result<(), Error> {
    if overwrite || !is_there(path) { Ok(()) } else { Err(there_already(&[path], field)) }
}

/// The refusal of a call that would write over `paths`; one `overwrite`, beside the argument `field`, is for all of them.
pub fn there_already(paths: &[&Path], field: &str) -> Error {
    let paths: Vec<_> = paths.iter().map(|path| path.to_string_lossy()).collect();
    let (exist, them) = if paths.len() == 1 { ("exists", "it") } else { ("exist", "them") };
    let way = WAY_TO_REPLACE.get().unwrap_or(&WayToReplace::Argument).words(field);
    let fault = crate::fault::said::files_there(&paths.iter().map(|path| path.as_ref()).collect::<Vec<_>>());
    fault.field(field).error(format!("{} {exist} already; give {way} to replace {them}", paths.join(" and ")))
}

/// A path that begins with `~/`, as a shell would read it: in the home folder. (None: it does not, or there is no home.)
pub fn in_home(path: &str) -> Option<String> {
    let rest = path.strip_prefix("~/")?;
    Some(crate::cache::home()?.join(rest).to_string_lossy().into_owned())
}

/// Whether a save may go to `path` now: its folder is there and takes a new file, no folder has its name, and a file that is there is not
/// marked read-only (a rename would replace it all the same). Asked before a long solve that ends in a save, and of a cached answer's copy.
pub fn check_writable(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::IsADirectory, "is a folder"));
    }
    if std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().readonly()) {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "is read-only"));
    }
    let temporary = temporary_beside(&linked(path).unwrap_or_else(|| path.to_path_buf()));
    std::fs::File::create(&temporary)?;
    let _ = std::fs::remove_file(&temporary);
    Ok(())
}

/// [`write_whole_with`] for a save a person names: through a link to the file it names, refused where that file is marked read-only, and on
/// the disk before it takes an older one's place (where none was there, nothing can be lost).
pub fn save_with<E>(path: &Path, io: impl Fn(std::io::Error) -> E, write: impl FnOnce(&mut BufWriter<std::fs::File>) -> Result<(), E>) -> Result<(), E> {
    let to = linked(path).unwrap_or_else(|| path.to_path_buf());
    let old = std::fs::metadata(&to).ok().filter(|m| m.is_file());
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "is read-only")));
    }
    if full::is(path) {
        return Err(io(full::error()));
    }
    write_whole_with(&to, old.is_some(), io, write)
}

/// Writes `path` whole ([`write_whole_with`], not durable).
pub fn write_whole(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_whole_with(path, false, |e| e, |out| out.write_all(bytes.as_ref()))
}

// ---------- a file that is read, changed and written back ----------

/// A turn at a file: nobody else has one at the same file while it lives, in this program or another of this machine, whoever runs it. (The system's own
/// lock on a file beside it, gone with the program that held it; the file itself is not touched.)
pub struct Turn {
    /// None once it is given back.
    lock: Option<std::fs::File>,
    beside: Option<PathBuf>,
}

impl Turn {
    /// Waits for a turn at `path`.
    pub fn at(path: &Path) -> std::io::Result<Turn> {
        let file = linked(path).unwrap_or_else(|| path.to_path_buf());
        let beside = named_beside(&file, ".turn");
        loop {
            let made = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(&beside);
            // (Another user's turn can be waited for, not written.)
            if made.is_err() && !file.parent().is_some_and(|folder| folder == Path::new("") || folder.is_dir()) {
                // No folder, so no file to take turns at; whoever writes it says so.
                return Ok(Turn { lock: None, beside: None });
            }
            let lock = match made.or_else(|e| std::fs::File::open(&beside).map_err(|_| e)) {
                Ok(lock) => lock,
                Err(e) => {
                    // A folder that takes no new file: nothing takes the file's own place there either ([`over`]), so the turn is at the file itself.
                    let lock = std::fs::File::open(&file).map_err(|_| e)?;
                    lock.lock()?;
                    return Ok(Turn { lock: Some(lock), beside: None });
                }
            };
            lock.lock()?;
            if is_at(&lock, &beside) {
                return Ok(Turn { lock: Some(lock), beside: Some(beside) });
            }
            // Whoever had the turn before took the file away: the next ones wait at a new one.
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // (Windows has no way to ask whether an open file is still the one of that name, so there it stays.)
        if let Some(beside) = self.beside.take().filter(|_| cfg!(unix)) {
            let _ = std::fs::remove_file(beside);
        }
        self.lock = None;
    }
}

/// Whether the open `file` is the one at `path` now.
#[cfg(unix)]
fn is_at(file: &std::fs::File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let of = |m: std::io::Result<std::fs::Metadata>| m.ok().map(|m| (m.dev(), m.ino()));
    let open = of(file.metadata());
    open.is_some() && open == of(std::fs::metadata(path))
}

#[cfg(not(unix))]
fn is_at(_: &std::fs::File, _: &Path) -> bool {
    true
}

/// Reads `path` (None: it is not there), has `edit` say what it holds from now on, and writes that whole; None: it stays as it is. Nobody else changes it
/// meanwhile ([`Turn`]), so two changes at once are both in it. `edit` refuses a file it does not know, and nothing is written then. It must not change
/// the same file again itself.
pub fn change<R, E: From<Error>>(path: &Path, edit: impl FnOnce(Option<&[u8]>) -> Result<(Option<Vec<u8>>, R), E>) -> Result<R, E> {
    let said = |e: std::io::Error| Error::from(e).context(path.display());
    let _turn = Turn::at(path).map_err(said)?;
    let old = match std::fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(said(e).into()),
    };
    let (new, out) = edit(old.as_deref())?;
    if let Some(new) = new {
        write_over(path, new).map_err(said)?;
    }
    Ok(out)
}

// ---------- a copy of what this call wrote ----------

/// A caller's wish for a copy of the file written to `path`, whatever takes its place afterwards.
struct Wish {
    path: PathBuf,
    copy: PathBuf,
    at_most: u64,
    done: std::sync::Mutex<Option<std::io::Result<()>>>,
}

thread_local! {
    static WISH: std::cell::RefCell<Option<std::sync::Arc<Wish>>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` with `wish` on this thread; the one before comes back, also after a panic.
fn wishing<R>(wish: Option<std::sync::Arc<Wish>>, f: impl FnOnce() -> R) -> R {
    struct Back(Option<std::sync::Arc<Wish>>);
    impl Drop for Back {
        fn drop(&mut self) {
            WISH.with(|w| *w.borrow_mut() = self.0.take());
        }
    }
    let _back = Back(WISH.with(|w| w.replace(wish)));
    f()
}

/// Runs `f`; what it writes whole to `path` on this thread (and where [`carry`] takes it) is copied to `copy` before it takes its place, so
/// the copy is this call's own file even where another call, or another program, writes the same path a moment later. The last one counts.
/// A file of more than `at_most` bytes is not copied: an error, as one that could not be.
/// None: nothing was written there, as far as is known; nobody may then take what lies at `path` for this call's.
pub fn keeping<R>(path: &Path, copy: &Path, at_most: u64, f: impl FnOnce() -> R) -> (R, Option<std::io::Result<()>>) {
    let wish = std::sync::Arc::new(Wish { path: path.to_path_buf(), copy: copy.to_path_buf(), at_most, done: Default::default() });
    let out = wishing(Some(wish.clone()), f);
    let done = wish.done.lock().unwrap_or_else(|e| e.into_inner()).take();
    (out, done)
}

/// `f` for another thread (a pool's), with this thread's [`keeping`].
pub fn carry<R>(f: impl FnOnce() -> R) -> impl FnOnce() -> R {
    let wish = WISH.with(|w| w.borrow().clone());
    move || wishing(wish, f)
}

/// `temporary` is whole and about to become `to`.
fn grant(temporary: &Path, to: &Path) {
    let Some(wish) = WISH.with(|w| w.borrow().clone()) else { return };
    if wish.path == to || linked(&wish.path).is_some_and(|p| p == to) {
        let fits = std::fs::metadata(temporary).is_ok_and(|m| m.len() <= wish.at_most);
        let copied = if fits { std::fs::copy(temporary, &wish.copy).map(|_| ()) } else { Err(std::io::Error::other("larger than what is kept")) };
        if copied.is_err() {
            // Half a copy only takes the room somebody else needs.
            let _ = std::fs::remove_file(&wish.copy);
        }
        *wish.done.lock().unwrap_or_else(|e| e.into_inner()) = Some(copied);
    }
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
            // (COM¹, COM² and COM³ are ports too)
            .is_some_and(|n| n.chars().count() == 1 && n.contains(|c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')))
    };
    if name.contains(|c: char| {
        c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    }) {
        Some("none of < > : \" / \\ | ? * in a file name")
    } else if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered(&stem) {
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

/// The files under `dir`, in its folders too, whose name ends with one of `extensions`. None where there is no such folder.
#[cfg(test)]
pub(crate) fn all_under(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut found = vec![];
    for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        if path.is_dir() {
            found.extend(all_under(&path, extensions));
        } else if path.extension().is_some_and(|x| extensions.iter().any(|e| x == *e)) {
            found.push(path);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::TempDir;

    #[test]
    fn a_file_that_is_there_stays_whole_until_the_new_one_is() {
        let d = TempDir::new("files-over");
        let (from, to) = (d.join("from"), d.join("to"));
        std::fs::write(&from, "new").unwrap();
        std::fs::write(&to, "old").unwrap();
        full::set(&to, true);
        assert_eq!(copy_whole(&from, &to).unwrap_err().kind(), std::io::ErrorKind::StorageFull);
        full::set(&to, false);
        // The new one breaks off halfway.
        let half = over(&to, |at| {
            std::fs::write(at, "ne")?;
            Err(std::io::ErrorKind::StorageFull.into())
        });
        assert!(half.is_err());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "old");
        assert_eq!(names(&d), ["from", "to"]);
        assert_eq!(copy_whole(&from, &to).unwrap(), 3);
        write_over(&d.join("fresh"), "x").unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "new");
        assert!(write_over(&d.join("no/x"), "x").is_err() && write_over(&d, "x").is_err());
        assert_eq!(names(&d), ["fresh", "from", "to"]);
    }

    /// Links, permissions and devices as a plain write has them.
    #[cfg(unix)]
    #[test]
    fn over_a_link_a_locked_file_and_a_device() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let d = TempDir::new("files-over-unix");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let set = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        let (real, link) = (d.join("real"), d.join("link"));
        std::fs::write(&real, "old").unwrap();
        set(&real, 0o640);
        symlink("real", &link).unwrap();
        write_over(&link, "new").unwrap();
        assert!(link.is_symlink());
        assert_eq!((std::fs::read_to_string(&real).unwrap().as_str(), mode(&real)), ("new", 0o640));
        // A link to a file that is not there yet makes that file.
        symlink("later", d.join("early")).unwrap();
        write_over(&d.join("early"), "x").unwrap();
        assert_eq!(std::fs::read_to_string(d.join("later")).unwrap(), "x");
        set(&real, 0o440);
        assert_eq!(write_over(&real, "no").unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        // A person's save as well, and asked before the solve.
        let save = |p: &Path| save_with(p, |e| e, |out| out.write_all(b"saved"));
        assert_eq!((save(&real).unwrap_err().kind(), save(&link).unwrap_err().kind()), (std::io::ErrorKind::PermissionDenied, std::io::ErrorKind::PermissionDenied));
        assert!(check_writable(&link).is_err());
        save(&d.join("early")).unwrap();
        assert!(d.join("early").is_symlink() && std::fs::read_to_string(d.join("later")).unwrap() == "saved");
        write_over(Path::new("/dev/null"), "x").unwrap();
        // An open file by its number: a pipe, and a file another program goes on writing.
        use std::os::fd::AsRawFd;
        let (mut out, pipe) = std::io::pipe().unwrap();
        write_over(Path::new(&format!("/dev/fd/{}", pipe.as_raw_fd())), "through").unwrap();
        drop(pipe);
        let mut said = String::new();
        std::io::Read::read_to_string(&mut out, &mut said).unwrap();
        assert_eq!(said, "through");
        let open = std::fs::File::options().read(true).write(true).create_new(true).open(d.join("open")).unwrap();
        write_over(Path::new(&format!("/dev/fd/{}", open.as_raw_fd())), "in place").unwrap();
        assert_eq!(open.metadata().unwrap().len(), 8);
        // The longest name there is.
        let long = d.join("é".repeat(127));
        write_over(&long, "one").unwrap();
        write_over(&long, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&long).unwrap(), "two");
        // (Links in a circle end.)
        symlink("a", d.join("b")).unwrap();
        symlink("b", d.join("a")).unwrap();
        assert!(write_over(&d.join("a"), "x").is_err() || d.join("a").is_file());
    }

    /// Where nothing can take the older file's place it is written itself; for a full disk it never is.
    #[test]
    fn a_file_nothing_can_replace_is_written_itself() {
        use std::io::ErrorKind::*;
        let d = TempDir::new("files-itself");
        let to = d.join("to");
        for (kind, itself) in [(PermissionDenied, true), (ReadOnlyFilesystem, true), (StorageFull, false), (QuotaExceeded, false)] {
            std::fs::write(&to, "old").unwrap();
            let done = over(&to, |at| if at == to { std::fs::write(at, "new") } else { Err(kind.into()) });
            assert_eq!((done.is_ok(), std::fs::read_to_string(&to).unwrap().as_str()), (itself, if itself { "new" } else { "old" }), "{kind:?}");
        }
        assert_eq!(names(&d), ["to"]);
    }

    /// Another user's file that everyone may write, in a folder where each may replace only their own (as `/tmp`).
    #[cfg(target_os = "linux")]
    #[test]
    fn over_another_users_file_in_a_shared_folder() {
        use std::os::unix::{fs::PermissionsExt, process::CommandExt};
        let d = TempDir::new("files-sticky");
        if let Some(to) = crate::environment::TEST_STICKY.get() {
            write_over(&to, "new").unwrap();
            // Two lists of this user's own, beside one a turn of the other user's that a killed program left.
            for list in ["left", "fresh"] {
                change(&to.with_file_name(list), |old| Ok::<_, Error>((Some([old.unwrap_or_default(), b"one"].concat()), ()))).unwrap();
            }
            return;
        }
        let to = d.join("theirs");
        std::fs::write(&to, "old").unwrap();
        let set = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        set(&to, 0o666);
        drop(Turn::at(&d.join("mine")).unwrap());
        std::fs::write(d.join("left.turn"), "").unwrap();
        set(&d.join("left.turn"), 0o644);
        set(&d, 0o1777);
        // The test program where that user can run it.
        let me = d.join("me");
        std::fs::copy(std::env::current_exe().unwrap(), &me).unwrap();
        set(&me, 0o755);
        let run = std::process::Command::new(&me).args(["over_another_users_file", "--nocapture"]).current_dir(&*d).env("THETA_TEST_STICKY", &to).env("TMPDIR", std::env::temp_dir()).uid(65534).gid(65534).output();
        // (Only root can run a program as someone else.)
        let Ok(run) = run else {
            eprintln!("not root: skipped");
            return;
        };
        assert!(run.status.success(), "{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        for (file, now) in [("theirs", "new"), ("left", "one"), ("fresh", "one")] {
            assert_eq!(std::fs::read_to_string(d.join(file)).unwrap(), now);
        }
        assert_eq!(names(&d), ["fresh", "left", "left.turn", "me", "theirs"], "a turn is taken away with its holder");
    }

    /// Many changes at once are all in the file, though each takes its turn's file away.
    #[test]
    fn every_change_has_its_turn() {
        let d = TempDir::new("files-turns");
        let list = d.join("list");
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| (0..50).for_each(|_| change(&list, |old| Ok::<_, Error>((Some([old.unwrap_or_default(), b"x"].concat()), ()))).unwrap()));
            }
        });
        assert_eq!(std::fs::read(&list).unwrap().len(), 400);
        #[cfg(unix)]
        assert_eq!(names(&d), ["list"]);
    }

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
                Err("stopped".into())
            },
        );
        assert_eq!(failed.unwrap_err().to_string(), "stopped");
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
            "com².theta",
            "conin$.theta",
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
