//! Temporary directories and local git repositories for the tests. Nothing here touches the
//! network or a real remote: "GitHub" is a bare repository in a temporary directory.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A directory that is removed when the test ends.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new(name: &str) -> Temp {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "theta-test-update-{}-{}-{name}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Symbolic links resolved (/tmp on macOS), as git prints paths.
        Temp(theta_update::canonical(&dir).unwrap())
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `git ARGS` in `dir`; panics with what git said if it fails.
pub fn sh(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?} in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A bare repository: a stand-in for one on GitHub.
pub fn bare(dir: &Path) {
    sh(
        dir.parent().unwrap(),
        &[
            "init",
            "--quiet",
            "--bare",
            "--initial-branch=main",
            text(dir),
        ],
    );
}

/// A clone of `from` at `to` with the files as they are stored, whatever git is set to on this machine (Git for Windows
/// turns `\n` into `\r\n` unless told otherwise).
pub fn copy(from: &Path, to: &Path) {
    sh(
        to.parent().unwrap(),
        &["clone", "--quiet", "-c", "core.autocrlf=false", text(from), text(to)],
    );
}

/// A `copy` that can commit.
pub fn clone(from: &Path, to: &Path) {
    copy(from, to);
    who(to);
}

pub fn who(repo: &Path) {
    sh(repo, &["config", "user.email", "test@example.com"]);
    sh(repo, &["config", "user.name", "Test"]);
    sh(repo, &["config", "commit.gpgsign", "false"]);
    sh(repo, &["config", "core.autocrlf", "false"]);
}

pub fn write(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap();
}

pub fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The files of a directory, without `.git`, sorted.
pub fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n != ".git")
        .collect();
    names.sort();
    names
}
