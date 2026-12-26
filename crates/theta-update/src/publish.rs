//! The public version file, replaced.
//!
//! The public repository always holds a single commit: every release makes a fresh one (an
//! orphan branch, message "Update", author "release", force-pushed as `main`), so the
//! repository's history does not count releases.
//!
//! The repository is shared with other programs (VAULT keeps `vault-version.txt` there), so
//! that commit carries **every file the repository holds at that moment**, unchanged, and only
//! this program's own file is replaced. The push goes through only if the repository is
//! still as it was read (`--force-with-lease`); if another program published in between, it
//! is read again and the commit is made anew.

use crate::run::{git, Run};
use std::path::Path;

pub struct Publish<'a> {
    /// The public repository (`release.json`: `versionRepo`).
    pub repo_url: &'a str,
    /// Where its clone is kept between releases (`~/.theta-release/software-version`).
    pub repo_dir: &'a Path,
    /// The file to replace (`pie-rs-version.txt`).
    pub file: &'a str,
    /// Its new contents: one sealed line.
    pub sealed: &'a str,
}

/// Puts `sealed` in `file` of the repository and pushes that as its only commit.
pub fn publish_version(publish: &Publish) -> Result<(), String> {
    let Publish {
        repo_url,
        repo_dir,
        file,
        sealed,
    } = *publish;
    if file.is_empty() || file.contains(['/', '\\']) || file.starts_with('.') {
        return Err(format!("\"{file}\" is not the name of a version file"));
    }
    if !repo_dir.join(".git").exists() {
        if let Some(parent) = repo_dir.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let dir = repo_dir.to_string_lossy();
        Run::new("git", &["clone", "--quiet", repo_url, &dir])
            .timeout(300)
            .output()
            .map_err(|e| format!("The public repository couldn't be cloned: {e}"))?;
    }
    let git = |args: &[&str]| git(repo_dir, args);
    // The clone follows the address of release.json, should that ever change.
    git(&["remote", "set-url", "origin", repo_url])?;

    let mut last = String::new();
    for _attempt in 0..3 {
        // What the repository holds now: another program may have published since last time.
        git(&["fetch", "--quiet", "--prune", "origin"])
            .map_err(|e| format!("The public repository couldn't be read: {e}"))?;
        let remote = git(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "refs/remotes/origin/main",
        ])
        .ok()
        .filter(|sha| !sha.is_empty());
        match &remote {
            Some(sha) => {
                git(&["checkout", "--quiet", "--force", "--detach", sha])?;
            }
            // An empty repository, as created: nothing to keep.
            None => {
                let _ = git(&[
                    "checkout",
                    "--quiet",
                    "--force",
                    "--orphan",
                    "release-empty",
                ]);
                let _ = git(&["rm", "-r", "--quiet", "--cached", "--ignore-unmatch", "."]);
            }
        }
        // Nothing of an earlier run stays: the commit holds what the repository holds, and the file.
        git(&["clean", "-d", "--force", "--quiet", "-x"])?;
        let _ = git(&["branch", "--quiet", "-D", "release-tmp"]);
        git(&["checkout", "--quiet", "--orphan", "release-tmp"])?;
        std::fs::write(repo_dir.join(file), format!("{sealed}\n"))
            .map_err(|e| format!("{file}: {e}"))?;
        git(&["add", "--", file])?;
        git(&[
            "-c",
            "user.name=release",
            "-c",
            "user.email=release@localhost",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "--no-verify",
            "-m",
            "Update",
        ])?;
        git(&["branch", "--quiet", "-M", "main"])?;
        // Every other file must be the very object the repository held: this program's file
        // is the only thing that may differ. Anything else is not pushed.
        if let Some(sha) = &remote {
            let changed = git(&["diff", "--name-only", "--no-renames", sha, "HEAD"])?;
            if changed
                .lines()
                .map(str::trim)
                .any(|l| !l.is_empty() && l != file)
            {
                return Err(format!(
                    "The version wasn't published: the commit would change more than {file} ({})",
                    changed.replace('\n', ", ")
                ));
            }
        }
        // Only if the repository is still what was read; "main:" alone means "there is no main yet".
        let lease = format!(
            "--force-with-lease=main:{}",
            remote.as_deref().unwrap_or("")
        );
        match Run::new("git", &["push", "--quiet", &lease, "-u", "origin", "main"])
            .in_dir(repo_dir)
            .timeout(300)
            .output()
        {
            Ok(_) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(format!("The version couldn't be published: {last}"))
}
