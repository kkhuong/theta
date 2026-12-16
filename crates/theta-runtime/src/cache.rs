//! theta's cache directory, shared by the solve cache (theta-api) and the preflop table cache
//! (theta-preflop `native::mapped`).

use std::path::PathBuf;

/// theta's cache directory: `THETA_CACHE_DIR`, else `~/Library/Caches/theta` (macOS),
/// `%LOCALAPPDATA%\theta\cache` (Windows), `$XDG_CACHE_HOME/theta` or `~/.cache/theta` (Linux
/// and other Unix). The solve cache (theta-api) and the table cache share it.
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("THETA_CACHE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    if cfg!(target_os = "macos") {
        return std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Caches/theta"));
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("theta").join("cache"));
    }
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(x).join("theta"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/theta"))
}

/// `THETA_CACHE=off` (or 0, false, no): the solve cache is off (theta-api, theta-study's report queue).
pub fn disabled_by_env() -> bool {
    std::env::var("THETA_CACHE").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false" | "no"))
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
        if std::fs::rename(entry.path(), &to).is_err() {
            std::fs::copy(entry.path(), &to)?;
            std::fs::remove_file(entry.path())?;
        }
        n += 1;
    }
    let _ = std::fs::remove_dir(old);
    Ok(n)
}

/// Equity realization's table cache: `realize` in [`cache_dir`]; the tables of `~/.cache/theta/realize`, where
/// theta kept them on every system before, move there on first use.
pub fn realize_dir() -> Option<PathBuf> {
    let legacy = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".cache/theta/realize"));
    subdir("realize", legacy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_moves_files_once_and_keeps_newer() {
        let base = std::env::temp_dir().join(format!("theta-cache-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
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
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn subdir_migrates_its_legacy_folder() {
        let base = std::env::temp_dir().join(format!("theta-cache-subdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let legacy = base.join("legacy");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("t1"), b"x").unwrap();
        std::env::set_var("THETA_CACHE_DIR", base.join("cache"));
        let d = subdir("realize_test", Some(legacy.clone())).unwrap();
        assert_eq!(d, base.join("cache/realize_test"));
        assert_eq!(std::fs::read(d.join("t1")).unwrap(), b"x");
        assert!(!legacy.exists(), "the emptied old folder is removed");
        let _ = std::fs::remove_dir_all(&base);
    }
}
