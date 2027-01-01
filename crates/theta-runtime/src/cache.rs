//! theta's cache directory, shared by the solve cache (theta-api) and the preflop table cache
//! (theta-preflop `native::mapped`).

use std::path::PathBuf;

/// The person's home folder, from `HOME` (Windows, which seldom has it: `USERPROFILE`); none where it is not set or empty (a service, a container): a path made from an empty one would be a
/// folder of wherever the program was started.
pub fn home() -> Option<PathBuf> {
    let windows = || if cfg!(windows) { home_of(std::env::var_os("USERPROFILE")) } else { None };
    home_of(std::env::var_os("HOME")).or_else(windows)
}

/// Where Theta keeps what is the person's own (the tuning file, player models): `~/Library/Application Support/theta` (macOS),
/// `%APPDATA%\theta` (Windows), `$XDG_CONFIG_HOME/theta` or `~/.config/theta` (Linux and others).
pub fn config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return home().map(|h| h.join("Library/Application Support/theta"));
    }
    let named = home_of(std::env::var_os(if cfg!(windows) { "APPDATA" } else { "XDG_CONFIG_HOME" }));
    let base = if cfg!(windows) { named } else { named.or_else(|| home().map(|h| h.join(".config"))) };
    base.map(|b| b.join("theta"))
}

fn home_of(variable: Option<std::ffi::OsString>) -> Option<PathBuf> {
    variable.filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// theta's cache directory: `THETA_CACHE_DIR`, else `~/Library/Caches/theta` (macOS),
/// `%LOCALAPPDATA%\theta\cache` (Windows), `$XDG_CACHE_HOME/theta` or `~/.cache/theta` (Linux
/// and other Unix). The solve cache (theta-api) and the table cache share it.
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = crate::environment::CACHE_DIR.get() {
        return Some(d);
    }
    if cfg!(target_os = "macos") {
        return home().map(|h| h.join("Library/Caches/theta"));
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("theta").join("cache"));
    }
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(x).join("theta"));
    }
    home().map(|h| h.join(".cache/theta"))
}

/// `THETA_CACHE=off` (or 0, false, no): the solve cache is off (theta-api, theta-study's report queue).
pub fn disabled_by_env() -> bool {
    crate::environment::CACHE.off()
}

/// The folder `name` in theta's cache directory, after moving into it once per process what an older theta
/// kept in `legacy` (files only, one level; a file already there is kept). For caches that used to live
/// elsewhere: equity realization's tables were in `~/.cache/theta/realize` on every system until refactor
/// phase 4 (`realize_dir`).
pub fn subdir(name: &str, legacy: Option<PathBuf>) -> Option<PathBuf> {
    let dir = cache_dir()?.join(name);
    if let Some(old) = legacy {
        static MOVED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
        let mut moved = MOVED.lock().unwrap();
        if !moved.contains(&old) {
            moved.push(old.clone());
            let _ = migrate(&old, &dir);
        }
    }
    Some(dir)
}

/// Moves the files of `old` into `new` (made if needed): a rename, else a copy and a delete (another disk).
/// A file `new` already has stays and the old one is left. `old` is removed when it ends up empty. Returns
/// how many files moved. Nothing happens when `old` does not exist or is `new` itself.
pub fn migrate(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<usize> {
    if !old.is_dir() {
        return Ok(0);
    }
    // windows: only compared with another path resolved the same way
    if let (Ok(a), Ok(b)) = (old.canonicalize(), new.canonicalize()) {
        if a == b {
            return Ok(0);
        }
    }
    std::fs::create_dir_all(new)?;
    let mut n = 0;
    for entry in std::fs::read_dir(old)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let to = new.join(entry.file_name());
        if to.exists() {
            continue;
        }
        if crate::files::replace(&entry.path(), &to).is_err() {
            copy_whole(&entry.path(), &to)?;
            std::fs::remove_file(entry.path())?;
        }
        n += 1;
    }
    let _ = std::fs::remove_dir(old);
    Ok(n)
}

/// Copies `from` to `to`, whole or not at all: a copy that failed part way (disk full, the app closed) used to leave a cut-short `to`, which every
/// later migration then kept as "already there" and the cache read as a table. On the disk before it counts, for `from` is deleted after it.
fn copy_whole(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let mut source = std::fs::File::open(from)?;
    crate::files::write_whole_with(to, true, |e| e, |out| std::io::copy(&mut source, out).map(|_| ()))
}

/// Equity realization's table cache: `realize` in [`cache_dir`]; the tables of `~/.cache/theta/realize`, where
/// theta kept them on every system before, move there on first use.
pub fn realize_dir() -> Option<PathBuf> {
    let legacy = home().map(|h| h.join(".cache/theta/realize"));
    subdir("realize", legacy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_moves_files_once_and_keeps_newer() {
        let base = crate::tempdir::TempDir::new("cache-migrate");
        let (old, new) = (base.join("old/realize"), base.join("new/realize"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("a.bin"), b"old a").unwrap();
        std::fs::write(old.join("b.bin"), b"old b").unwrap();
        std::fs::write(new.join("b.bin"), b"new b").unwrap();
        assert_eq!(migrate(&old, &new).unwrap(), 1);
        assert_eq!(std::fs::read(new.join("a.bin")).unwrap(), b"old a");
        assert_eq!(std::fs::read(new.join("b.bin")).unwrap(), b"new b", "a file already there stays");
        assert!(old.join("b.bin").exists() && !old.join("a.bin").exists());
        // Again: nothing more to move; the same folder: nothing at all.
        assert_eq!(migrate(&old, &new).unwrap(), 0);
        assert_eq!(migrate(&new, &new).unwrap(), 0);
        assert_eq!(migrate(&base.join("none"), &new).unwrap(), 0);
    }

    /// An empty HOME made the cache a folder of wherever theta was started.
    #[test]
    fn an_empty_home_is_none() {
        assert_eq!(home_of(Some("".into())), None);
        assert_eq!(home_of(None), None);
        assert_eq!(home_of(Some("me".into())), Some(PathBuf::from("me")));
    }

    /// A copy that fails leaves nothing at the destination (a cut-short file there was kept forever).
    #[test]
    fn a_failed_copy_leaves_no_file() {
        let base = crate::tempdir::TempDir::new("cache-copy");
        std::fs::write(base.join("a.bin"), b"table").unwrap();
        // The destination's folder is missing: the copy fails.
        assert!(copy_whole(&base.join("a.bin"), &base.join("missing/a.bin")).is_err());
        // A source that is a folder: fails after the destination would have been created by a plain copy.
        std::fs::create_dir_all(base.join("dir.bin")).unwrap();
        assert!(copy_whole(&base.join("dir.bin"), &base.join("b.bin")).is_err());
        assert!(!base.join("b.bin").exists());
        copy_whole(&base.join("a.bin"), &base.join("c.bin")).unwrap();
        assert_eq!(std::fs::read(base.join("c.bin")).unwrap(), b"table");
        let names: Vec<_> = std::fs::read_dir(&*base).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 3, "no temporary file left: {names:?}");
    }

    #[test]
    fn subdir_migrates_its_legacy_folder() {
        let base = crate::tempdir::TempDir::new("cache-subdir");
        let legacy = base.join("legacy");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("t1"), b"x").unwrap();
        std::env::set_var("THETA_CACHE_DIR", base.join("cache"));
        let d = subdir("realize_test", Some(legacy.clone())).unwrap();
        assert_eq!(d, base.join("cache/realize_test"));
        assert_eq!(std::fs::read(d.join("t1")).unwrap(), b"x");
        assert!(!legacy.exists(), "the emptied old folder is removed");
    }
}
