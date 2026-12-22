//! Temporary folders that clean up after themselves (refactor phase 6).
//!
//! Tests used to make `$TMPDIR/<name>-<pid>` folders by hand and remove them at the end, so a failing test (a panic
//! before the clean-up line) or one that never removed its folder left it behind: 33 GB had piled up by
//! 2026-12-17. [`TempDir`] is the one way theta's tests make a temporary folder: every name starts with
//! [`PREFIX`] (`theta-test-`), and the folder with everything in it is removed when the guard is dropped, which
//! also happens when the test panics (the stack unwinds). `scripts/integrate.sh` still prunes old `theta-test-*`
//! folders as a backstop (a test killed by a signal or a timeout does not unwind).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The start of every temporary folder's name.
pub const PREFIX: &str = "theta-test-";

static COUNT: AtomicU64 = AtomicU64::new(0);

/// `path` with symbolic links resolved (`canonicalize`; on macOS `/var` becomes `/private/var`), without Windows'
/// verbatim prefix: `\\?\C:\...` becomes `C:\...`, which other programs (git) and paths joined with `/` accept
/// (2026-12-18: the public CI's first Windows run failed in the goldens and the update tests on `\\?\` paths).
/// theta-update has the same function (`theta_update::canonical`; it depends on no theta crate).
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let p = path.canonicalize()?;
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{rest}")));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            if rest.as_bytes().get(1) == Some(&b':') {
                return Ok(PathBuf::from(rest));
            }
        }
    }
    Ok(p)
}

/// A new, empty folder `$TMPDIR/theta-test-<tag>-<pid>-<n>`, removed with its contents on drop.
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Creates the folder (panics if it cannot: it is meant for tests). `tag` names what it is for.
    pub fn new(tag: &str) -> TempDir {
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{PREFIX}{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("cannot create {}: {e}", path.display()));
        TempDir { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `path/name`.
    pub fn join(&self, name: impl AsRef<Path>) -> PathBuf {
        self.path.join(name)
    }

    /// `path/name` as text (many of theta's operations take a path as a string).
    pub fn file(&self, name: &str) -> String {
        self.path.join(name).to_string_lossy().into_owned()
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_on_drop() {
        let d = TempDir::new("tempdir");
        assert!(d.file_name().unwrap().to_str().unwrap().starts_with(PREFIX));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/c.txt"), "x").unwrap();
        let p = d.path().to_path_buf();
        drop(d);
        assert!(!p.exists());
    }

    #[test]
    fn removed_on_panic() {
        let p = std::sync::Mutex::new(PathBuf::new());
        let r = std::panic::catch_unwind(|| {
            let d = TempDir::new("tempdir-panic");
            *p.lock().unwrap() = d.path().to_path_buf();
            std::fs::write(d.join("f"), "x").unwrap();
            panic!("test failure");
        });
        assert!(r.is_err());
        let p = p.into_inner().unwrap();
        assert!(!p.as_os_str().is_empty() && !p.exists());
    }

    #[test]
    fn distinct_names() {
        let (a, b) = (TempDir::new("same"), TempDir::new("same"));
        assert_ne!(a.path(), b.path());
    }
}
