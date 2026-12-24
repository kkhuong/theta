//! Shipping a release: everything is production, so a commit to main goes to every copy.
//!
//! 1. checks: `cargo build --release` and `cargo test --release` must pass;
//! 2. the version of the release: one higher than the highest of this copy's `version.txt`,
//!    the last commit's and the one that is published;
//! 3. commits everything with the message given;
//! 4. pushes to main. In the ~/Code monorepo (the git top level is above the program's folder)
//!    it stages and commits only the program's folder, pushes the monorepo's main, then
//!    `git subtree split --prefix=<folder>` to the release mirror (remote `mirrorRemote` in release.json,
//!    `mirrorUrl`), whose commits equal the old repository's, so every copy's
//!    `git pull --ff-only` keeps working;
//! 5. publishes the new version to the public version file, sealed ([`crate::code`]).
//!
//! The version is published only after the push: no copy is told about a version its
//! repository does not have.

use crate::code::{now_iso, open, seal, Release};
use crate::publish::{publish_version, Publish};
use crate::run::{git, Run};
use crate::updater::{local_version, parse_version, Fetched};
use crate::Config;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Ship<'a> {
    /// The copy to release from: a clone on `main` with a remote `origin`.
    pub root: &'a Path,
    /// The commit message; its first line is the release's title.
    pub message: &'a str,
    /// Run the build and the tests first.
    pub checks: bool,
    /// Where the clone of the public repository is kept.
    pub release_dir: &'a Path,
    /// Reads the public version file (to learn the version that is published).
    pub fetch: &'a (dyn Fn(&str) -> Result<Fetched, String> + 'a),
    /// Told each step.
    pub step: &'a mut dyn FnMut(&str),
    /// The private release signing key, 64 hex digits ([`crate::code::signing_key_from_env`]).
    pub signing_key: &'a str,
    /// The public key copies check releases with ([`crate::code::PUBLIC_KEY`]).
    pub public_key: &'a str,
}

/// `~/.theta-release`, or `THETA_RELEASE_DIR`.
pub fn release_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("THETA_RELEASE_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    home.join(".theta-release")
}

/// Runs a command of the checks with its output on the terminal.
fn shown(root: &Path, program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("{program} could not be started: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} {} failed: nothing was committed.", args.join(" ")))
    }
}

/// The version that is published now: 0 when there is none, or when the file is not signed with this key.
fn published_version(config: &Config, public_key: &str, fetch: &dyn Fn(&str) -> Result<Fetched, String>) -> Result<u64, String> {
    match fetch(&config.version_url)? {
        Fetched::Missing => Ok(0),
        Fetched::Text(text) => Ok(open(&text, public_key).map_or(0, |release| release.version)),
    }
}

/// `root`'s folder inside the git top level `top` ("pie-rs"), or None when `root` is the top level
/// (a repository of its own, as in every installed copy).
fn monorepo_prefix(root: &Path, top: &Path) -> Option<String> {
    let (root, top) = (crate::canonical(root).ok()?, crate::canonical(top).ok()?);
    if root == top {
        return None;
    }
    let rel = root.strip_prefix(&top).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
}

/// Ships a release from `root`; returns what was published.
pub fn ship(ship: Ship) -> Result<Release, String> {
    let Ship { root, message, checks, release_dir, fetch, step, signing_key, public_key } = ship;
    // The key is checked before anything is committed or pushed: a release that cannot be signed stops here.
    if !crate::code::public_key_of(signing_key)?.eq_ignore_ascii_case(public_key.trim()) {
        return Err("The signing key is not the key the program checks releases with: nothing was committed.".to_string());
    }
    let message = message.trim();
    if message.is_empty() {
        return Err("Give the commit message on standard input: scripts/ship.sh < message.txt".to_string());
    }
    let title = message.lines().next().unwrap_or("").trim().to_string();
    let config = Config::load(Some(root))?;
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch != "main" {
        return Err(format!("On {branch}: releases go from main."));
    }
    if git(root, &["remote", "get-url", "origin"]).is_err() {
        return Err("This copy has no remote \"origin\" to push to. Create the program's repository on GitHub and add it: \
                    git remote add origin <address> (README.md, \"Updates\")."
            .to_string());
    }
    if git(root, &["config", "core.hooksPath"]).ok().as_deref() != Some(".githooks") {
        git(root, &["config", "core.hooksPath", ".githooks"])?;
    }
    // The ~/Code monorepo: the program is one folder of a bigger repository.
    let top = PathBuf::from(git(root, &["rev-parse", "--show-toplevel"])?);
    let prefix = monorepo_prefix(root, &top);
    if let Some(prefix) = &prefix {
        if git(root, &["remote", "get-url", &config.mirror_remote]).is_err() {
            return Err(format!("No release mirror: git remote add {} {}", config.mirror_remote, config.mirror_url));
        }
        // Another project's staged files would ride along in the release commit.
        let exclude = format!(":(top,exclude){prefix}");
        let others = git(root, &["diff", "--cached", "--name-only", "--", ":(top)", &exclude])?;
        if !others.is_empty() {
            return Err(format!("Staged files outside {prefix}/ (commit or unstage them first):\n{others}"));
        }
    }

    if checks {
        step("Checks: build and tests");
        shown(root, "cargo", &["build", "--release"])?;
        shown(root, "cargo", &["test", "--release"])?;
        // The lock files of the workspaces the build above does not cover (the desktop shell's)
        // must be current as well: a copy that builds a release whose lock file is stale gets
        // it rewritten, which is an edited tracked file, and its next update would be blocked.
        for lock in git(root, &["ls-files", "crates/*/Cargo.lock"])?.lines() {
            let manifest = lock.trim_end_matches("Cargo.lock").to_string() + "Cargo.toml";
            // (What a build would write, and nothing else: the other packages stay as they are locked.)
            Run::new("cargo", &["update", "--workspace", "--manifest-path", &manifest])
                .in_dir(root)
                .timeout(600)
                .output()
                .map_err(|e| format!("{lock} could not be brought up to date: {e} Nothing was committed."))?;
        }
    }

    step("Commit");
    // Higher than everything a copy can have seen: this copy's number (the hook raises it with
    // commits on main, merges leave it), the last commit's, and the published one.
    let committed = git(root, &["show", "HEAD:./version.txt"]).ok().and_then(|text| parse_version(&text)).unwrap_or(0);
    let published = published_version(&config, public_key, fetch).map_err(|e| format!("{e} The published version must be known before a release: nothing was committed."))?;
    let version = local_version(root).unwrap_or(0).max(committed).max(published) + 1;
    std::fs::write(root.join("version.txt"), format!("{version}\n")).map_err(|e| format!("version.txt: {e}"))?;
    // This folder only (in the monorepo, the other projects aren't the program's).
    git(root, &["add", "-A", "--", "."])?;
    let mut commit = Command::new("git")
        .args(["commit", "--quiet", "-F", "-"])
        .current_dir(root)
        // The number is set; the hook must not raise it again.
        .env("THETA_SKIP_VERSION_BUMP", "1")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    {
        use std::io::Write;
        let mut stdin = commit.stdin.take().expect("piped");
        stdin.write_all(message.as_bytes()).and_then(|()| stdin.write_all(b"\n")).map_err(|e| e.to_string())?;
    }
    if !commit.wait().map_err(|e| e.to_string())?.success() {
        return Err("git commit failed: nothing was pushed or published.".to_string());
    }
    step(&format!("version {version}: {title}"));

    step("Push to main");
    Run::new("git", &["push", "--quiet", "origin", "main"])
        .in_dir(root)
        .timeout(600)
        .output()
        .map_err(|e| format!("The push failed: {e}. The release is committed here but not published: push it, then run theta-release publish."))?;
    if let Some(prefix) = &prefix {
        step(&format!("Push {prefix}/ to the release mirror ({})", config.mirror_remote));
        let split = git(&top, &["subtree", "split", "-q", &format!("--prefix={prefix}"), "HEAD"])?;
        Run::new("git", &["push", "--quiet", &config.mirror_remote, &format!("{split}:refs/heads/main")])
            .in_dir(&top)
            .timeout(600)
            .output()
            .map_err(|e| format!("The push to {} failed: {e}. Copies update from it: push it (git push {} $(git subtree split --prefix={prefix} HEAD):main), then run theta-release publish.", config.mirror_remote, config.mirror_remote))?;
    }

    step("Publish the version");
    publish(root, &config, release_dir, version, &title, signing_key)
}

/// Publishes `version` of the copy at `root` (it must be pushed already).
pub fn publish(root: &Path, config: &Config, release_dir: &Path, version: u64, title: &str, signing_key: &str) -> Result<Release, String> {
    // Never a version the program's repository does not have.
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let pushed = git(root, &["show", &format!("refs/remotes/origin/{branch}:./version.txt")]).ok().and_then(|text| parse_version(&text));
    if pushed.is_none_or(|pushed| pushed < version) {
        return Err(format!(
            "Version {version} is not pushed (origin/{branch} has {}): push first.",
            pushed.map_or("no version".to_string(), |v| v.to_string())
        ));
    }
    let release = Release { version, at: now_iso(), title: title.to_string() };
    publish_version(&Publish {
        repo_url: &config.version_repo,
        repo_dir: &release_dir.join("software-version"),
        file: config.file_name(),
        sealed: &seal(&release, signing_key)?,
    })?;
    // TRANSITION ONLY (remove after 2027-03-31): the old sealed file, for installs from before signatures.
    if let Some(legacy) = &config.legacy {
        publish_version(&Publish {
            repo_url: &config.version_repo,
            repo_dir: &release_dir.join("software-version"),
            file: &legacy.file,
            sealed: &crate::legacy::seal_legacy(&release, &legacy.key)?,
        })?;
    }
    Ok(release)
}
