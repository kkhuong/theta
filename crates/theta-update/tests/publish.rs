//! Publishing the version and shipping a release, against local bare repositories that stand
//! in for github.com/kkhuong/software-version and for the program's own repository. No
//! network, no real remote.

mod common;

use theta_runtime::error::Error;
use common::*;
use theta_update::publish::{publish_version, Publish};
use theta_update::release::{ship, Ship};
use theta_update::{open, Fetched, State, Updater};
use std::path::Path;

/// VAULT's file as it lies in the shared repository: bytes that must survive exactly
/// (no line end at the end, a carriage return in the middle).
const VAULT_FILE: &[u8] = b"vault-sealed-line-AbC_-123\r\nsecond line without end";

/// The public repository as a fresh clone shows it.
fn look(temp: &Temp, remote: &Path) -> std::path::PathBuf {
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = temp.path(&format!("check-{}", COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    copy(remote, &dir);
    dir
}

/// Another program publishes its file the way VAULT does: a new single commit, forced.
fn other_program_publishes(temp: &Temp, remote: &Path, files: &[(&str, &[u8])]) {
    // A folder of its own each time: one that could not be removed (git's files are read-only) would publish its old files too.
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = temp.path(&format!("other-program-{}", COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).unwrap();
    sh(&dir, &["init", "--quiet", "--initial-branch=main"]);
    who(&dir);
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    sh(&dir, &["add", "."]);
    sh(&dir, &["commit", "--quiet", "-m", "Update"]);
    sh(&dir, &["push", "--quiet", "--force", text(remote), "main"]);
}

#[test]
fn puts_the_sealed_line_in_the_public_file_as_the_repositorys_only_commit_every_time() {
    // The repository empty, as created.
    let temp = Temp::new("publish-empty");
    let remote = temp.path("software-version.git");
    bare(&remote);
    let repo_dir = temp.path("release").join("software-version");
    for sealed in ["first-sealed-line", "second-sealed-line", "third-sealed-line"] {
        publish_version(&Publish { repo_url: text(&remote), repo_dir: &repo_dir, file: "pie-rs-version.txt", sealed }).unwrap();
        let c = look(&temp, &remote);
        assert_eq!(read(&c.join("pie-rs-version.txt")), format!("{sealed}\n"));
        assert_eq!(files(&c), ["pie-rs-version.txt"]);
        // One commit, a plain message: nothing to count releases by.
        assert_eq!(sh(&c, &["rev-list", "--count", "HEAD"]), "1");
        assert_eq!(sh(&c, &["log", "--format=%s|%an|%ae|%cn|%ce"]), "Update|release|release@localhost|release|release@localhost");
    }
}

#[test]
fn keeps_every_other_file_of_the_shared_repository_byte_for_byte() {
    let temp = Temp::new("publish-shared");
    let remote = temp.path("software-version.git");
    bare(&remote);
    other_program_publishes(&temp, &remote, &[("vault-version.txt", VAULT_FILE), ("README", b"shared\n")]);
    let their_blob = sh(&remote, &["rev-parse", "main:vault-version.txt"]);
    let repo_dir = temp.path("release").join("software-version");
    let publish = |sealed: &str| publish_version(&Publish { repo_url: text(&remote), repo_dir: &repo_dir, file: "pie-rs-version.txt", sealed }).unwrap();

    for sealed in ["first-sealed-line", "second-sealed-line"] {
        publish(sealed);
        let c = look(&temp, &remote);
        assert_eq!(files(&c), ["README", "pie-rs-version.txt", "vault-version.txt"]);
        assert_eq!(std::fs::read(c.join("vault-version.txt")).unwrap(), VAULT_FILE);
        assert_eq!(read(&c.join("README")), "shared\n");
        // The same stored object as the other program committed, not merely equal bytes.
        assert_eq!(sh(&c, &["rev-parse", "HEAD:vault-version.txt"]), their_blob);
        assert_eq!(read(&c.join("pie-rs-version.txt")), format!("{sealed}\n"));
        assert_eq!(sh(&c, &["rev-list", "--count", "HEAD"]), "1");
        assert_eq!(sh(&c, &["log", "--format=%s"]), "Update");
    }

    // VAULT releases in between, with a file changed and one gone: the clone kept from the last
    // time is stale, and what is published is what the repository holds now.
    let newer: &[u8] = b"vault-newer-line";
    other_program_publishes(&temp, &remote, &[("vault-version.txt", newer), ("pie-rs-version.txt", b"second-sealed-line\n")]);
    // Something left behind in the kept clone must not get published.
    write(&repo_dir.join("stray.txt"), "left behind");
    publish("third-sealed-line");
    let c = look(&temp, &remote);
    assert_eq!(files(&c), ["pie-rs-version.txt", "vault-version.txt"]);
    assert_eq!(std::fs::read(c.join("vault-version.txt")).unwrap(), newer);
    assert_eq!(read(&c.join("pie-rs-version.txt")), "third-sealed-line\n");
    assert_eq!(sh(&c, &["rev-list", "--count", "HEAD"]), "1");

    // VAULT's publisher as it is today removes every other file; the next release here puts
    // this program's file back beside VAULT's.
    other_program_publishes(&temp, &remote, &[("vault-version.txt", newer)]);
    assert_eq!(files(&look(&temp, &remote)), ["vault-version.txt"]);
    publish("fourth-sealed-line");
    let c = look(&temp, &remote);
    assert_eq!(files(&c), ["pie-rs-version.txt", "vault-version.txt"]);
    assert_eq!(std::fs::read(c.join("vault-version.txt")).unwrap(), newer);
}

#[test]
fn refuses_a_file_name_that_is_a_path() {
    let temp = Temp::new("publish-name");
    for file in ["", "../x", "a/b", ".git"] {
        let result = publish_version(&Publish { repo_url: "nowhere", repo_dir: &temp.path("r"), file, sealed: "x" });
        assert!(result.unwrap_err().to_string().contains("not the name of a version file"));
    }
}

const KEY: &str = "4444444444444444444444444444444444444444444444444444444444444444";
const OLD_KEY: &str = "5555555555555555555555555555555555555555555555555555555555555555";

fn public() -> String {
    theta_update::code::public_key_of(KEY).unwrap()
}

struct Shop {
    temp: Temp,
    author: std::path::PathBuf,
    github: std::path::PathBuf,
    public: std::path::PathBuf,
}

/// The author's copy with `version.txt` at `version`, pushed to "GitHub", and the public repository.
fn shop(name: &str, version: u64) -> Shop {
    let temp = Temp::new(name);
    let (github, public, author) = (temp.path("github.git"), temp.path("software-version.git"), temp.path("author"));
    bare(&github);
    bare(&public);
    clone(&github, &author);
    write(
        &author.join("release.json"),
        &serde_json::json!({"versionUrl": "https://example.test/pie-rs-version.txt", "versionRepo": text(&public), "legacyVersionFile": "pie-rs-version-old.txt", "legacyVersionKey": OLD_KEY}).to_string(),
    );
    write(&author.join("version.txt"), &format!("{version}\n"));
    std::fs::create_dir_all(author.join(".githooks")).unwrap();
    let hook = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.githooks/pre-commit");
    std::fs::copy(hook, author.join(".githooks/pre-commit")).unwrap();
    sh(&author, &["add", "."]);
    sh(&author, &["commit", "--quiet", "-m", "First"]);
    sh(&author, &["push", "--quiet", "origin", "main"]);
    Shop { temp, author, github, public }
}

impl Shop {
    /// What the public file says now.
    fn online(&self) -> Result<Fetched, Error> {
        let output = std::process::Command::new("git").args(["show", "main:pie-rs-version.txt"]).current_dir(&self.public).output().unwrap();
        Ok(if output.status.success() { Fetched::Text(String::from_utf8(output.stdout).unwrap()) } else { Fetched::Missing })
    }

    fn ship(&self, message: &str) -> Result<theta_update::Release, Error> {
        let mut steps = Vec::new();
        ship(Ship {
            root: &self.author,
            message,
            checks: false,
            release_dir: &self.temp.path("release"),
            fetch: &|url| {
                assert_eq!(url, "https://example.test/pie-rs-version.txt");
                self.online()
            },
            step: &mut |s| steps.push(s.to_string()),
            signing_key: KEY,
            public_key: &public(),
        })
    }

    fn published(&self) -> theta_update::Release {
        match self.online().unwrap() {
            Fetched::Text(text) => open(&text, &public()).expect("signed with the key"),
            Fetched::Missing => panic!("nothing published"),
        }
    }
}

#[test]
fn ship_commits_pushes_and_then_publishes_a_version_higher_than_the_last() {
    let shop = shop("ship", 1);
    write(&shop.author.join("app.txt"), "new work\n");
    let released = shop.ship("Bounties in the replayer\n\nMore about it.\n").unwrap();
    assert_eq!((released.version, released.title.as_str()), (2, "Bounties in the replayer"));
    // Committed whole, with the message; the hook is set and did not raise the number a second time.
    assert_eq!(sh(&shop.author, &["log", "-1", "--format=%B"]), "Bounties in the replayer\n\nMore about it.");
    assert_eq!(sh(&shop.author, &["status", "--porcelain"]), "");
    assert_eq!(sh(&shop.author, &["config", "core.hooksPath"]), ".githooks");
    // Pushed.
    assert_eq!(sh(&shop.github, &["show", "main:version.txt"]), "2");
    assert_eq!(sh(&shop.github, &["show", "main:app.txt"]), "new work");
    // Published, sealed.
    let published = shop.published();
    assert_eq!((published.version, published.title.as_str()), (2, "Bounties in the replayer"));
    assert!(published.at.ends_with('Z') && published.at.len() == 24, "{}", published.at);
    assert_eq!(sh(&shop.public, &["rev-list", "--count", "main"]), "1");
    // TRANSITION (until 2027-03-31): the old sealed file is written next to it for old installs,
    // and the new program refuses it.
    let old = sh(&shop.public, &["show", "main:pie-rs-version-old.txt"]);
    assert!(!old.is_empty() && !old.starts_with("theta1."));
    assert_eq!(open(&old, &public()), None);

    // An install sees it and pulls it.
    let install = shop.temp.path("install");
    copy(&shop.github, &install);
    sh(&install, &["reset", "--quiet", "--hard", "HEAD~1"]);
    let mut updater = Updater::new(&install, "x", public());
    updater.fetch = Box::new({
        let public = shop.public.clone();
        move |_| Ok(Fetched::Text(sh(&public, &["show", "main:pie-rs-version.txt"])))
    });
    updater.build = Box::new(|_, _| Ok(()));
    assert_eq!(updater.check().unwrap().state, State::Available);
    assert_eq!(updater.apply(&mut |_| {}).unwrap().version, Some(2));

    // The next release, with nothing but the version changed, is still a release.
    assert_eq!(shop.ship("Third").unwrap().version, 3);
    assert_eq!(shop.published().version, 3);
}

#[test]
fn the_hook_raises_the_version_on_main_only_and_ship_makes_up_for_it() {
    let shop = shop("hook", 5);
    let version = || read(&shop.author.join("version.txt"));
    sh(&shop.author, &["config", "core.hooksPath", ".githooks"]);

    // A commit on main: one higher.
    write(&shop.author.join("a.txt"), "a\n");
    sh(&shop.author, &["add", "a.txt"]);
    sh(&shop.author, &["commit", "--quiet", "-m", "On main"]);
    assert_eq!(version(), "6\n");
    assert_eq!(sh(&shop.author, &["show", "HEAD:version.txt"]), "6");

    // Commits on a branch (an agent's worktree) leave it, and so does merging them.
    sh(&shop.author, &["checkout", "--quiet", "-b", "work"]);
    for name in ["b.txt", "c.txt"] {
        write(&shop.author.join(name), "x\n");
        sh(&shop.author, &["add", name]);
        sh(&shop.author, &["commit", "--quiet", "-m", name]);
    }
    assert_eq!(version(), "6\n");
    sh(&shop.author, &["checkout", "--quiet", "main"]);
    sh(&shop.author, &["merge", "--quiet", "--no-ff", "-m", "Merge branch 'work'", "work"]);
    assert_eq!(version(), "6\n");
    // A commit with no branch leaves it too.
    sh(&shop.author, &["checkout", "--quiet", "--detach"]);
    write(&shop.author.join("d.txt"), "d\n");
    sh(&shop.author, &["add", "d.txt"]);
    sh(&shop.author, &["commit", "--quiet", "-m", "Detached"]);
    assert_eq!(version(), "6\n");
    sh(&shop.author, &["checkout", "--quiet", "main"]);

    // The release after merges only: the hook had nothing to say, ship raises the number itself.
    assert_eq!(shop.ship("After the merge").unwrap().version, 7);
    assert_eq!(sh(&shop.author, &["show", "HEAD:version.txt"]), "7");

    // A version file online that is ahead of this copy (released from another machine, the
    // number lost in a merge): the release goes above it.
    sh(&shop.author, &["config", "--unset", "core.hooksPath"]);
    write(&shop.author.join("version.txt"), "3\n");
    sh(&shop.author, &["commit", "--quiet", "-am", "The number went back"]);
    assert_eq!(shop.ship("Above what is published").unwrap().version, 8);
    assert_eq!(shop.published().version, 8);
}

#[test]
fn ship_refuses_what_is_not_a_release() {
    let shop = shop("refuse", 1);
    assert!(shop.ship("  \n").unwrap_err().to_string().contains("commit message"));
    sh(&shop.author, &["checkout", "--quiet", "-b", "work"]);
    assert!(shop.ship("From a branch").unwrap_err().to_string().contains("releases go from main"));
    sh(&shop.author, &["checkout", "--quiet", "main"]);
    sh(&shop.author, &["remote", "remove", "origin"]);
    assert!(shop.ship("Nowhere to push").unwrap_err().to_string().contains("no remote \"origin\""));
    // Nothing was committed or published by any of these.
    assert_eq!(sh(&shop.author, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(shop.online().unwrap(), Fetched::Missing);
}

#[test]
fn nothing_is_published_when_the_push_fails() {
    let shop = shop("pushfail", 1);
    // Someone else pushed in between: the push is refused.
    let other = shop.temp.path("other");
    clone(&shop.github, &other);
    write(&other.join("theirs.txt"), "x\n");
    sh(&other, &["add", "."]);
    sh(&other, &["commit", "--quiet", "-m", "Theirs"]);
    sh(&other, &["push", "--quiet", "origin", "main"]);
    let error = shop.ship("Mine").unwrap_err();
    assert!(error.to_string().contains("The push failed"), "{error}");
    assert_eq!(shop.online().unwrap(), Fetched::Missing);
}
