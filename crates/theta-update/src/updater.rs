//! The update check and the update itself, for a copy of the program at `root`.
//!
//! * [`Updater::check`] reads the public version file (a plain web request: no git and no
//!   GitHub account needed), opens it with the key and compares its number with this copy's
//!   `version.txt`: higher online, there is an update.
//! * [`Updater::apply`] pulls the program's repository (this copy was cloned with git; fast
//!   forward only), checks that the version arrived, rebuilds (`cargo build --release`) and
//!   leaves the restart to the caller.
//!
//! A copy with changes of its own (tracked files edited) is not updated: that is someone
//! working on the program, who updates by hand. Files git does not track (HRC's data files,
//! save files, `target/`) do not count and are never touched.
//!
//! Every system updates the same way. Windows cannot overwrite a program that runs, but it can
//! rename one: before the build, the programs of the target directory that run are renamed
//! aside ([`set_aside_running`]), the build writes new ones in their place, and the old files go
//! at the next build or the next start ([`remove_set_aside`]).

use crate::code::{open, Release};
use crate::run::{git, Run};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// What reading the public version file gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// The file's text.
    Text(String),
    /// There is no such file (404): nothing was published yet, or it was removed.
    Missing,
}

pub type Fetch = dyn Fn(&str) -> Result<Fetched, String> + Send + Sync;
/// Builds the program at a root; it is told the lines the build writes.
pub type Build = dyn Fn(&Path, &mut dyn FnMut(&str)) -> Result<(), String> + Send + Sync;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing newer online (or nothing published at all).
    None,
    /// A newer version that [`Updater::apply`] can install.
    Available,
    /// A newer version, but this copy has changes of its own or is not on a branch.
    Blocked,
    /// A newer version, but this copy cannot pull it (not a git clone, no remote).
    Unsupported,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::None => "none",
            State::Available => "available",
            State::Blocked => "blocked",
            State::Unsupported => "unsupported",
        }
    }
}

/// The result of a check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// This copy's version (`version.txt`).
    pub current: Option<u64>,
    /// The version online; `None` when nothing is published.
    pub latest: Option<u64>,
    /// How many versions this copy is behind.
    pub behind: u64,
    /// The title of the release online.
    pub title: String,
    /// When it was released.
    pub at: String,
    /// Why the update cannot be installed here (blocked, unsupported).
    pub why: Option<String>,
    /// The branch that would be pulled (available).
    pub branch: Option<String>,
    /// Whether the public version file exists.
    pub published: bool,
    /// The version the running program was built from, if the caller said.
    pub built: Option<u64>,
    /// This copy's files are newer than the running program: it was pulled but not built
    /// (a build that failed after an update, or a `git pull` by hand).
    pub rebuild: bool,
    /// This copy is updated by hand ([`Updater::manual`]: `THETA_UPDATE_MANUAL=1`): [`Updater::apply`] refuses
    /// and [`Status::instructions`] says what to do.
    pub manual: bool,
    /// The copy's directory, for the instructions.
    pub root: PathBuf,
}

impl Status {
    pub fn to_json(&self) -> Value {
        json!({
            "state": self.state.name(),
            "current": self.current,
            "latest": self.latest,
            "behind": self.behind,
            "title": self.title,
            "at": self.at,
            "why": self.why,
            "branch": self.branch,
            "published": self.published,
            "built": self.built,
            "rebuild": self.rebuild,
            "manual": self.manual,
            "instructions": self.manual.then(|| manual_instructions(&self.root)),
        })
    }

    /// What to do by hand, for a copy that does not update itself.
    pub fn instructions(&self) -> Option<String> {
        self.manual.then(|| manual_instructions(&self.root))
    }

    /// One line for a person.
    pub fn sentence(&self) -> String {
        let have = self.current.map_or("an unknown version".to_string(), |v| format!("version {v}"));
        let online = || format!("version {}{}", self.latest.unwrap_or(0), if self.title.is_empty() { String::new() } else { format!(" ({})", self.title) });
        let rebuild = if self.rebuild {
            format!(" The running program was built from version {}: run cargo build --release and restart it.", self.built.unwrap_or(0))
        } else {
            String::new()
        };
        match self.state {
            State::None if !self.published => format!("No update information has been published yet. This copy is {have}.{rebuild}"),
            State::None => format!("Up to date: this copy is {have}, as is the version online.{rebuild}"),
            State::Available if self.manual => format!("Update available: {} (you have {have}). {}", online(), manual_instructions(&self.root)),
            State::Available => format!("Update available: {} (you have {have}).", online()),
            State::Blocked => format!(
                "Update available: {} (you have {have}), but it can't be installed automatically: {}. Update this copy with git pull, then cargo build --release.",
                online(),
                self.why.as_deref().unwrap_or("")
            ),
            State::Unsupported => {
                format!("Update available: {} (you have {have}), but {}: get the new version from its repository.", online(), self.why.as_deref().unwrap_or(""))
            }
        }
    }
}

/// What an update did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The commit before and after.
    pub from: String,
    pub to: String,
    pub version: Option<u64>,
}

/// An update that did not go through. `pulled` says whether the new files are already here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub message: String,
    /// The new version was downloaded and only the build failed: the old program keeps
    /// running, and `recover` says what to do.
    pub pulled: bool,
    pub recover: Option<String>,
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)?;
        if let Some(recover) = &self.recover {
            write!(f, " {recover}")?;
        }
        Ok(())
    }
}

impl From<String> for Failed {
    fn from(message: String) -> Failed {
        Failed { message, pulled: false, recover: None }
    }
}

/// Whether a copy updates by hand: only when `THETA_UPDATE_MANUAL=1` says so (a copy someone
/// wants to update by hand, and the tests). Every system updates itself otherwise.
pub fn manual_by_default() -> bool {
    matches!(std::env::var("THETA_UPDATE_MANUAL").ok().as_deref().map(str::trim), Some("1" | "true" | "yes"))
}

/// The steps of an update by hand.
pub fn manual_instructions(root: &Path) -> String {
    format!(
        "This copy doesn't update itself: close theta, run git pull and then cargo build --release in {}, and start it again.",
        root.display()
    )
}

/// The ending of a program renamed aside for a build: `theta-website.exe.1.theta-old`.
const SET_ASIDE: &str = "theta-old";

/// Whether a program is running, so that a build cannot overwrite it: on Windows its file
/// cannot be opened for writing (a sharing violation). Elsewhere a build replaces a running
/// program, so none needs to move.
pub fn running_program(path: &Path) -> bool {
    #[cfg(windows)]
    {
        const ERROR_SHARING_VIOLATION: i32 = 32;
        matches!(std::fs::OpenOptions::new().write(true).open(path), Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// The directories of a target directory that hold programs: `release` and `release/deps`.
fn program_dirs(target: &Path) -> [PathBuf; 2] {
    [target.join("release"), target.join("release").join("deps")]
}

/// Renames the `.exe` files of `target` (`release` and `release/deps`) for which `running`
/// says so to `<name>.<n>.theta-old`, so that a build can write new ones in their place. Returns
/// the renames, for [`restore_set_aside`].
pub fn set_aside_running(target: &Path, running: &dyn Fn(&Path) -> bool) -> Vec<(PathBuf, PathBuf)> {
    remove_set_aside(target);
    let mut moved = Vec::new();
    for dir in program_dirs(target) {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for path in entries.flatten().map(|entry| entry.path()) {
            let program = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
            if !program || !running(&path) {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let Some(aside) = (1..1000).map(|n| dir.join(format!("{name}.{n}.{SET_ASIDE}"))).find(|p| !p.exists()) else { continue };
            if std::fs::rename(&path, &aside).is_ok() {
                moved.push((path, aside));
            }
        }
    }
    moved
}

/// After a build that failed: the programs renamed aside go back where no new one was written.
pub fn restore_set_aside(moved: &[(PathBuf, PathBuf)]) {
    for (path, aside) in moved.iter().rev() {
        if !path.exists() {
            let _ = std::fs::rename(aside, path);
        }
    }
}

/// Deletes the programs an earlier build renamed aside in `target` (`release` and
/// `release/deps`); one that still runs stays until the next time.
pub fn remove_set_aside(target: &Path) {
    for dir in program_dirs(target) {
        remove_set_aside_in(&dir);
    }
}

/// The same for the directory of a program (`target/release`) and its `deps`: at the start of
/// the program that replaced them.
pub fn remove_set_aside_beside(exe: &Path) {
    if let Some(dir) = exe.parent() {
        remove_set_aside_in(dir);
        remove_set_aside_in(&dir.join("deps"));
    }
}

fn remove_set_aside_in(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_some_and(|e| e == SET_ASIDE) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `version.txt`: its number (the first line).
pub fn parse_version(text: &str) -> Option<u64> {
    text.lines().next()?.trim().parse::<u64>().ok().filter(|v| *v >= 1)
}

/// This copy's version (`version.txt` at `root`), or `None`.
pub fn local_version(root: &Path) -> Option<u64> {
    parse_version(&std::fs::read_to_string(root.join("version.txt")).ok()?)
}

/// Reads the version file at `url` with a plain GET (`curl`, which macOS, Windows 10 and
/// later and every Linux have: no TLS library in this program). A `file://` address is read
/// from disk.
pub fn fetch_url(url: &str) -> Result<Fetched, String> {
    if let Some(path) = url.strip_prefix("file://") {
        return match std::fs::read_to_string(path) {
            Ok(text) => Ok(Fetched::Text(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Fetched::Missing),
            Err(e) => Err(format!("The version file {path} can't be read: {e}.")),
        };
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("The version file's address must start with https://, http:// or file://, not \"{url}\"."));
    }
    // Past caches: GitHub's raw files are cached for minutes.
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let address = format!("{url}{}t={millis}", if url.contains('?') { '&' } else { '?' });
    let args = [
        "--silent", "--show-error", "--location", "--proto", "=https,http", "--connect-timeout", "10", "--max-time", "20", "--max-filesize", "65536",
        "--header", "Cache-Control: no-cache", "--write-out", "\n%{http_code}", &address,
    ];
    let output = Run::new("curl", &args)
        .timeout(30)
        .error_lines(1)
        .output()
        .map_err(|e| format!("The version file couldn't be reached ({}).", e.trim_start_matches("curl: ").trim_end_matches('.')))?;
    let (body, code) = output.rsplit_once('\n').unwrap_or(("", &output));
    match code.trim() {
        "200" => Ok(Fetched::Text(body.to_string())),
        "404" => Ok(Fetched::Missing),
        other => Err(format!("The version file answered {other}.")),
    }
}

/// `cargo build --release` at `root`: the build of an update.
pub fn cargo_build(root: &Path, line: &mut dyn FnMut(&str)) -> Result<(), String> {
    cargo_build_manifest(root, None, line)
}

/// The same for the workspace of another `Cargo.toml` below `root` (the desktop shell's).
pub fn cargo_build_manifest(root: &Path, manifest: Option<&Path>, line: &mut dyn FnMut(&str)) -> Result<(), String> {
    let manifest = manifest.map(|m| m.to_string_lossy().into_owned());
    let mut args = vec!["build", "--release"];
    if let Some(manifest) = &manifest {
        args.extend(["--manifest-path", manifest]);
    }
    // The directory the build writes to: where a running program must make room on Windows.
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| {
        let workspace = manifest.as_deref().and_then(|m| Path::new(m).parent()).unwrap_or(root);
        root.join(workspace).join("target")
    });
    let moved = set_aside_running(&target, &running_program);
    // What the compiler says is wrong, without the rest of its output.
    let mut errors: Vec<String> = Vec::new();
    let mut place: Option<String> = None;
    let result = Run::new("cargo", &args).in_dir(root).timeout(3600).error_lines(6).watched(&mut |text| {
        let trimmed = text.trim();
        if trimmed.starts_with("error") && errors.len() < 3 {
            errors.push(trimmed.to_string());
        } else if place.is_none() && !errors.is_empty() {
            place = trimmed.strip_prefix("--> ").map(str::to_string);
        }
        line(text);
    });
    if result.is_err() {
        restore_set_aside(&moved);
    }
    result.map(|_| ()).map_err(|e| build_error(&errors, place.as_deref()).unwrap_or(e))
}

/// The message of a build that failed: the compiler's first errors and where the first one is.
fn build_error(errors: &[String], place: Option<&str>) -> Option<String> {
    if errors.is_empty() {
        return None;
    }
    let place = place.map_or(String::new(), |place| format!(" (at {place})"));
    Some(format!("{}{place}", errors.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::build_error;

    /// A temporary folder removed with its contents when dropped, also on a panic (theta-update has no
    /// dependency on theta-runtime, whose `TempDir` this copies).
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("theta-test-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Windows' update: the programs that run are renamed aside before the build, go back if it
    /// fails, and are deleted at the next build or start. "Running" is faked by name here, so
    /// the test runs on every system.
    #[test]
    fn running_programs_make_room_for_the_build() {
        use super::{remove_set_aside, remove_set_aside_beside, restore_set_aside, set_aside_running};
        let scratch = Scratch::new("set-aside");
        let target = scratch.0.clone();
        let (release, deps) = (target.join("release"), target.join("release").join("deps"));
        std::fs::create_dir_all(&deps).unwrap();
        for (dir, name) in [(&release, "theta-website.exe"), (&release, "pie.exe"), (&deps, "theta_website-abc.exe"), (&release, "theta-website.pdb")] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        let running = |p: &std::path::Path| p.file_name().unwrap().to_string_lossy().contains("website");

        // The build failed: everything is back.
        let moved = set_aside_running(&target, &running);
        assert_eq!(moved.len(), 2, "{moved:?}");
        assert!(!release.join("theta-website.exe").exists() && release.join("theta-website.exe.1.theta-old").exists());
        assert!(release.join("pie.exe").exists() && release.join("theta-website.pdb").exists(), "only running programs move");
        restore_set_aside(&moved);
        assert_eq!(std::fs::read_to_string(release.join("theta-website.exe")).unwrap(), "theta-website.exe");
        assert_eq!(std::fs::read_to_string(deps.join("theta_website-abc.exe")).unwrap(), "theta_website-abc.exe");

        // The build wrote a new program: it stays; the old one goes at the start of the new one.
        let moved = set_aside_running(&target, &running);
        std::fs::write(release.join("theta-website.exe"), "new").unwrap();
        restore_set_aside(&moved[..1]);
        assert_eq!(std::fs::read_to_string(release.join("theta-website.exe")).unwrap(), "new");
        assert!(release.join("theta-website.exe.1.theta-old").exists());
        remove_set_aside_beside(&release.join("theta-website.exe"));
        assert!(!release.join("theta-website.exe.1.theta-old").exists() && !deps.join("theta_website-abc.exe.1.theta-old").exists());
        remove_set_aside(&target);
    }

    #[test]
    fn a_build_error_is_what_the_compiler_says_is_wrong() {
        assert_eq!(build_error(&[], None), None);
        let errors = ["error[E0308]: mismatched types".to_string(), "error: could not compile `theta-server`".to_string()];
        assert_eq!(
            build_error(&errors, Some("crates/theta-server/src/main.rs:169:1")).unwrap(),
            "error[E0308]: mismatched types; error: could not compile `theta-server` (at crates/theta-server/src/main.rs:169:1)"
        );
    }
}

pub struct Updater {
    pub root: PathBuf,
    pub version_url: String,
    /// The public key releases are checked with (64 hex digits; [`crate::code::PUBLIC_KEY`]).
    pub public_key: String,
    /// The version the running program was built from (see [`Status::rebuild`]).
    pub built: Option<u64>,
    /// The update is left to the user ([`manual_by_default`]: `THETA_UPDATE_MANUAL=1`): [`Updater::check`]
    /// still finds it, [`Updater::apply`] refuses with the steps to take.
    pub manual: bool,
    pub fetch: Box<Fetch>,
    pub build: Box<Build>,
}

impl Updater {
    /// An updater that reads the version file with [`fetch_url`] and builds with [`cargo_build`].
    pub fn new(root: impl Into<PathBuf>, version_url: impl Into<String>, public_key: impl Into<String>) -> Updater {
        Updater {
            root: root.into(),
            version_url: version_url.into(),
            public_key: public_key.into(),
            built: None,
            manual: manual_by_default(),
            fetch: Box::new(fetch_url),
            build: Box::new(cargo_build),
        }
    }

    fn git(&self, args: &[&str]) -> Result<String, String> {
        git(&self.root, args)
    }

    /// Whether there is a newer version. An error is a version file that could not be
    /// reached or read; a file that does not exist is not one (`published` is false).
    pub fn check(&self) -> Result<Status, String> {
        let current = local_version(&self.root);
        let rebuild = matches!((self.built, current), (Some(built), Some(current)) if current > built);
        let mut status = Status {
            state: State::None,
            current,
            latest: None,
            behind: 0,
            title: String::new(),
            at: String::new(),
            why: None,
            branch: None,
            published: false,
            built: self.built,
            rebuild,
            manual: self.manual,
            root: self.root.clone(),
        };
        let text = match (self.fetch)(&self.version_url)? {
            Fetched::Missing => return Ok(status),
            Fetched::Text(text) => text,
        };
        let Release { version: latest, at, title } =
            open(&text, &self.public_key).ok_or("The version file online isn't signed with this copy's release key (or is damaged).")?;
        status.published = true;
        status.latest = Some(latest);
        status.title = title;
        status.at = at;
        if current.is_some_and(|current| latest <= current) {
            return Ok(status);
        }
        status.behind = current.map_or(1, |current| latest - current);

        // Can it be pulled here?
        let unsupported = |status: &mut Status, why: &str| {
            status.state = State::Unsupported;
            status.why = Some(why.to_string());
        };
        // windows: only compared with another path resolved the same way
        let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
        // A copy that merely lies inside some other repository was not cloned either.
        let cloned = self.git(&["rev-parse", "--is-inside-work-tree"]).is_ok_and(|inside| inside == "true")
            && self.git(&["rev-parse", "--show-toplevel"]).is_ok_and(|top| same(Path::new(&top), &self.root));
        if !cloned {
            unsupported(&mut status, "this copy wasn't installed with git clone");
            return Ok(status);
        }
        if self.git(&["remote", "get-url", "origin"]).is_err() {
            unsupported(&mut status, "this copy has no repository to pull from (git has no remote \"origin\")");
            return Ok(status);
        }
        let branch = self.git(&["rev-parse", "--abbrev-ref", "HEAD"])?;
        if branch == "HEAD" {
            status.state = State::Blocked;
            status.why = Some("this copy isn't on a branch".to_string());
            return Ok(status);
        }
        if !self.git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
            status.state = State::Blocked;
            status.why = Some("this copy has changes of its own (files edited)".to_string());
            return Ok(status);
        }
        status.state = State::Available;
        status.branch = Some(branch);
        Ok(status)
    }

    /// Pulls the new version and rebuilds. `step` is told what is happening. With nothing
    /// newer online but files newer than the running program ([`Status::rebuild`]), only the
    /// build is done: that finishes an update whose build failed.
    pub fn apply(&self, step: &mut dyn FnMut(&str)) -> Result<Applied, Failed> {
        let info = self.check()?;
        if self.manual && (info.state == State::Available || (info.state == State::None && info.rebuild)) {
            // Nothing is pulled: the build could not replace the program that runs.
            let number = |v: Option<u64>| v.map_or("?".to_string(), |v| v.to_string());
            let message = if info.state == State::Available {
                format!("An update is available: version {} (you have {}).", number(info.latest), number(info.current))
            } else {
                format!("This copy's files are version {}, but the program running is version {}.", number(info.current), number(info.built))
            };
            return Err(Failed { message, pulled: false, recover: Some(manual_instructions(&self.root)) });
        }
        let head = || self.git(&["rev-parse", "HEAD"]).unwrap_or_default();
        let from = head();
        match info.state {
            State::Available => {
                step("Downloading the update…");
                let branch = info.branch.as_deref().unwrap_or("main");
                Run::new("git", &["pull", "--ff-only", "--quiet", "origin", branch]).in_dir(&self.root).timeout(300).output().map_err(|e| {
                    Failed::from(format!("The update couldn't be downloaded: {e}. Nothing was changed."))
                })?;
                let (version, latest) = (local_version(&self.root), info.latest.unwrap_or(0));
                if version.is_none_or(|version| version < latest) {
                    let now = version.map_or("?".to_string(), |v| v.to_string());
                    return Err(Failed {
                        message: format!("Version {latest} isn't on GitHub yet (this copy is now at {now}): try again in a minute."),
                        pulled: head() != from,
                        recover: None,
                    });
                }
            }
            State::None if info.rebuild => {}
            State::None => return Err("Already up to date.".to_string().into()),
            State::Blocked | State::Unsupported => {
                return Err(format!("Can't update automatically: {}.", info.why.as_deref().unwrap_or("")).into());
            }
        }
        let to = head();
        let version = local_version(&self.root);
        step("Building…");
        let mut tell = |line: &str| {
            // cargo's own progress: "   Compiling theta-preflop v0.1.0 (/path)".
            if let Some(what) = line.trim().strip_prefix("Compiling ") {
                step(&format!("Building… {}", what.split(" (").next().unwrap_or(what)));
            }
        };
        (self.build)(&self.root, &mut tell).map_err(|e| Failed {
            message: format!(
                "Version {} was downloaded, but it didn't build: {e}",
                version.map_or("?".to_string(), |v| v.to_string())
            ),
            pulled: true,
            recover: Some(format!(
                "The program that is running stays the old one and keeps working. To finish the update, run cargo build --release in {} and restart, \
                 or press Try again.",
                self.root.display()
            )),
        })?;
        Ok(Applied { from, to, version })
    }
}
