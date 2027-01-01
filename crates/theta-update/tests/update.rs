//! The update check and the update, as VAULT's `electron/updater.test.ts` tests them: a bare
//! repository stands in for GitHub, with the author's copy and someone's install cloned from
//! it, and a string stands in for the public version file. No network, no real remote.

mod common;

use theta_runtime::error::Error;
use common::*;
use theta_update::code::public_key_of;
use theta_update::{parse_version, seal, Fetched, Release, State, Updater};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

fn sealed(version: u64, title: &str) -> String {
    seal(&Release { version, at: "2026-11-14T15:00:00Z".into(), title: title.into() }, KEY).unwrap()
}

struct World {
    _temp: Temp,
    install: PathBuf,
    author: PathBuf,
    /// What the public version file says; `None`: there is no such file.
    online: Arc<Mutex<Option<String>>>,
    /// What ran after a pull.
    ran: Arc<Mutex<Vec<String>>>,
    /// What the next build answers.
    build_fails: Arc<Mutex<Option<String>>>,
}

impl World {
    /// Version 1 released and installed.
    fn new(name: &str) -> World {
        let temp = Temp::new(name);
        let (github, install, author) = (temp.path("github.git"), temp.path("install"), temp.path("author"));
        bare(&github);
        clone(&github, &author);
        let world = World { _temp: temp, install, author, online: Arc::default(), ran: Arc::default(), build_fails: Arc::default() };
        world.release(1, "First version", &[("app.txt", "v1\n")], true);
        clone(&github, &world.install);
        world
    }

    /// The author commits a version and pushes it; `publish` puts it in the public version file.
    fn release(&self, version: u64, title: &str, files: &[(&str, &str)], publish: bool) {
        write(&self.author.join("version.txt"), &format!("{version}\n"));
        for (file, contents) in files {
            write(&self.author.join(file), contents);
        }
        sh(&self.author, &["add", "."]);
        sh(&self.author, &["commit", "--quiet", "-m", title]);
        sh(&self.author, &["push", "--quiet", "origin", "main"]);
        if publish {
            *self.online.lock().unwrap() = Some(sealed(version, title));
        }
    }

    fn updater(&self) -> Updater {
        self.updater_at(&self.install, &public_key_of(KEY).unwrap())
    }

    fn updater_at(&self, root: &std::path::Path, key: &str) -> Updater {
        let mut updater = Updater::new(root, "https://example.test/pie-rs-version.txt", key);
        // Not by hand, whatever THETA_UPDATE_MANUAL says; `manual` has a test of its own.
        updater.manual = false;
        let online = Arc::clone(&self.online);
        updater.fetch = Box::new(move |url| {
            assert_eq!(url, "https://example.test/pie-rs-version.txt");
            Ok(online.lock().unwrap().clone().map_or(Fetched::Missing, Fetched::Text))
        });
        let (ran, fails) = (Arc::clone(&self.ran), Arc::clone(&self.build_fails));
        updater.build = Box::new(move |_root, line| {
            line("   Compiling theta-preflop v0.1.0 (/somewhere)");
            ran.lock().unwrap().push("build".into());
            fails.lock().unwrap().clone().map_or(Ok(()), |why| Err(Error::new(why)))
        });
        updater
    }

    fn ran(&self) -> Vec<String> {
        std::mem::take(&mut self.ran.lock().unwrap())
    }
}

#[test]
fn reads_this_copys_version() {
    assert_eq!(parse_version("12\n"), Some(12));
    assert_eq!(parse_version("12\r\nsomething else\n"), Some(12));
    assert_eq!(parse_version("not a version"), None);
    assert_eq!(parse_version("0\n"), None);
    assert_eq!(parse_version("-3\n"), None);
    assert_eq!(parse_version(""), None);
}

#[test]
fn says_nothing_when_the_copy_has_the_version_online() {
    let world = World::new("none");
    let status = world.updater().check().unwrap();
    assert_eq!((status.state, status.current, status.latest, status.behind), (State::None, Some(1), Some(1), 0));
    assert!(status.published);
    assert!(world.updater().apply(&mut |_| {}).unwrap_err().error.to_string().contains("Already up to date"));
}

#[test]
fn a_version_file_that_does_not_exist_is_no_update_and_no_error() {
    let world = World::new("missing");
    *world.online.lock().unwrap() = None;
    let status = world.updater().check().unwrap();
    assert_eq!((status.state, status.current, status.latest, status.published), (State::None, Some(1), None, false));
    assert!(status.sentence().contains("No update information has been published yet"), "{}", status.sentence());
}

#[test]
fn sees_a_newer_version_online_with_the_releases_title() {
    let world = World::new("newer");
    world.release(2, "Bounties in the replayer", &[("app.txt", "v2\n")], true);
    world.release(3, "PaddleOCR reads the tables", &[("app.txt", "v3\n")], true);
    let status = world.updater().check().unwrap();
    assert_eq!((status.state, status.current, status.latest, status.behind), (State::Available, Some(1), Some(3), 2));
    assert_eq!(status.title, "PaddleOCR reads the tables");
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(status.to_json()["state"], "available");
    // Checking doesn't change the copy.
    assert_eq!(read(&world.install.join("app.txt")), "v1\n");
}

#[test]
fn wont_update_a_copy_with_changes_of_its_own_but_untracked_files_dont_count() {
    let world = World::new("blocked");
    world.release(2, "Second", &[("app.txt", "v2\n")], true);
    // HRC's data files, a save file: not tracked.
    write(&world.install.join("3wh.dat"), "proprietary");
    assert_eq!(world.updater().check().unwrap().state, State::Available);
    write(&world.install.join("app.txt"), "my edit\n");
    let status = world.updater().check().unwrap();
    assert_eq!(status.state, State::Blocked);
    assert!(status.why.as_deref().unwrap().contains("changes of its own"));
    let failed = world.updater().apply(&mut |_| {}).unwrap_err();
    assert!(failed.error.to_string().contains("Can't update automatically"), "{failed}");
    assert!(!failed.pulled);
    assert_eq!(read(&world.install.join("app.txt")), "my edit\n");
    assert!(world.ran().is_empty());

    // Not on a branch.
    sh(&world.install, &["checkout", "--quiet", "--", "app.txt"]);
    sh(&world.install, &["checkout", "--quiet", "--detach"]);
    let status = world.updater().check().unwrap();
    assert_eq!((status.state, status.why.as_deref()), (State::Blocked, Some("this copy isn't on a branch")));
    sh(&world.install, &["checkout", "--quiet", "main"]);
    assert_eq!(world.updater().check().unwrap().state, State::Available);
}

#[test]
fn pulls_the_update_and_rebuilds_and_leaves_untracked_files_alone() {
    let world = World::new("apply");
    world.release(2, "Bounties in the replayer", &[("app.txt", "v2\n")], true);
    world.release(3, "PaddleOCR reads the tables", &[("app.txt", "v3\n")], true);
    write(&world.install.join("3wh.dat"), "proprietary");
    let mut steps = Vec::new();
    let applied = world.updater().apply(&mut |s| steps.push(s.to_string())).unwrap();
    assert_eq!(applied.version, Some(3));
    assert_ne!(applied.from, applied.to);
    assert_eq!(read(&world.install.join("app.txt")), "v3\n");
    assert_eq!(read(&world.install.join("3wh.dat")), "proprietary");
    assert_eq!(world.ran(), ["build"]);
    assert!(steps[0].contains("Downloading"), "{steps:?}");
    assert_eq!(steps[1..], ["Building…", "Building… theta-preflop v0.1.0"]);
    assert_eq!(world.updater().check().unwrap().state, State::None);
}

/// A copy updated by hand (`manual`, forced here): the check still reports the update; applying it pulls
/// nothing, builds nothing and says what to do by hand.
#[test]
fn a_copy_that_updates_by_hand_is_told_how() {
    let world = World::new("manual");
    world.release(2, "Second", &[("app.txt", "v2\n")], true);
    let mut updater = world.updater();
    updater.manual = true;
    let status = updater.check().unwrap();
    assert_eq!((status.state, status.latest, status.manual), (State::Available, Some(2), true));
    let json = status.to_json();
    assert_eq!((&json["state"], &json["manual"]), (&serde_json::json!("available"), &serde_json::json!(true)));
    let instructions = json["instructions"].as_str().unwrap();
    for part in ["close theta", "git pull", "cargo build --release", "start it again", &world.install.display().to_string()] {
        assert!(instructions.contains(part), "{instructions}");
    }
    assert!(status.sentence().starts_with("Update available: version 2 (Second) (you have version 1). This copy doesn't update itself"), "{}", status.sentence());
    let failed = updater.apply(&mut |_| panic!("no step")).unwrap_err();
    assert!(failed.error.to_string().contains("An update is available: version 2 (you have 1)"), "{failed}");
    assert_eq!(failed.recover.as_deref(), Some(instructions));
    assert!(!failed.pulled);
    assert_eq!(read(&world.install.join("app.txt")), "v1\n");
    assert!(world.ran().is_empty());
    // Pulled by hand but not built: no build either.
    sh(&world.install, &["pull", "--quiet", "origin", "main"]);
    updater.built = Some(1);
    let failed = updater.apply(&mut |_| {}).unwrap_err();
    assert!(failed.error.to_string().contains("files are version 2, but the program running is version 1"), "{failed}");
    assert!(world.ran().is_empty());
    // Not manual: no instructions.
    let json = world.updater().check().unwrap().to_json();
    assert_eq!((&json["manual"], &json["instructions"]), (&serde_json::json!(false), &serde_json::Value::Null));
}

#[test]
fn says_so_when_the_version_online_isnt_on_github_yet() {
    // Published before the push.
    let world = World::new("early");
    *world.online.lock().unwrap() = Some(sealed(6, "Not pushed yet"));
    world.release(5, "Pushed", &[], false);
    let failed = world.updater().apply(&mut |_| {}).unwrap_err();
    assert!(failed.error.to_string().contains("Version 6 isn't on GitHub yet (this copy is now at 5)"), "{failed}");
    assert!(world.ran().is_empty());
}

#[test]
fn ignores_a_version_file_that_wasnt_made_with_its_key() {
    let world = World::new("key");
    *world.online.lock().unwrap() = Some(sealed(99, ""));
    let other = world.updater_at(&world.install, &"33".repeat(32));
    assert!(other.check().unwrap_err().to_string().contains("isn't signed with this copy's release key"));
    assert!(other.apply(&mut |_| {}).unwrap_err().error.to_string().contains("isn't signed with this copy's release key"));
    // Nor one that is no sealed line at all (an error page, say).
    *world.online.lock().unwrap() = Some("<html>Not here</html>".into());
    assert!(world.updater().check().unwrap_err().to_string().contains("isn't signed with this copy's release key"));
}

#[test]
fn tells_a_copy_not_installed_with_git_clone() {
    let world = World::new("plain");
    *world.online.lock().unwrap() = Some(sealed(6, "Sixth"));
    let plain = world._temp.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    write(&plain.join("version.txt"), "1\n");
    let status = world.updater_at(&plain, &public_key_of(KEY).unwrap()).check().unwrap();
    assert_eq!((status.state, status.behind), (State::Unsupported, 5));
    assert!(status.why.as_deref().unwrap().contains("wasn't installed with git clone"));

    // A copy that merely lies inside another repository is not a clone either.
    let inside = world.install.join("copy");
    std::fs::create_dir_all(&inside).unwrap();
    write(&inside.join("version.txt"), "1\n");
    assert_eq!(world.updater_at(&inside, &public_key_of(KEY).unwrap()).check().unwrap().state, State::Unsupported);

    // A copy without a version is behind whatever is online.
    let empty = world._temp.path("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let status = world.updater_at(&empty, &public_key_of(KEY).unwrap()).check().unwrap();
    assert_eq!((status.state, status.current, status.behind), (State::Unsupported, None, 1));
}

#[test]
fn a_repository_without_a_remote_has_nowhere_to_pull_from() {
    // As pie-rs is today: a git repository that was never pushed anywhere.
    let world = World::new("noremote");
    *world.online.lock().unwrap() = Some(sealed(2, "Second"));
    sh(&world.install, &["remote", "remove", "origin"]);
    let status = world.updater().check().unwrap();
    assert_eq!(status.state, State::Unsupported);
    assert!(status.why.as_deref().unwrap().contains("no repository to pull from"), "{:?}", status.why);
    assert!(world.updater().apply(&mut |_| {}).unwrap_err().error.to_string().contains("Can't update automatically"));
}

#[test]
fn never_merges_a_copy_with_commits_of_its_own() {
    let world = World::new("diverged");
    write(&world.install.join("mine.txt"), "mine\n");
    sh(&world.install, &["add", "mine.txt"]);
    sh(&world.install, &["commit", "--quiet", "-m", "My own commit"]);
    let before = sh(&world.install, &["rev-parse", "HEAD"]);
    world.release(2, "Second", &[("app.txt", "v2\n")], true);
    let failed = world.updater().apply(&mut |_| {}).unwrap_err();
    assert!(failed.error.to_string().contains("couldn't be downloaded"), "{failed}");
    assert!(!failed.pulled);
    assert_eq!(sh(&world.install, &["rev-parse", "HEAD"]), before);
    assert_eq!(read(&world.install.join("app.txt")), "v1\n");
    assert!(world.ran().is_empty());
}

#[test]
fn a_build_that_fails_leaves_the_old_program_and_can_be_tried_again() {
    let world = World::new("buildfail");
    world.release(2, "Second", &[("app.txt", "v2\n")], true);
    // The running program was built from version 1.
    let mut updater = world.updater();
    updater.built = Some(1);
    assert!(!updater.check().unwrap().rebuild);
    *world.build_fails.lock().unwrap() = Some("error[E0308]: mismatched types".into());
    let failed = updater.apply(&mut |_| {}).unwrap_err();
    assert!(failed.pulled);
    assert!(failed.error.to_string().contains("Version 2 was downloaded, but it didn't build: error[E0308]"), "{failed}");
    assert!(failed.recover.as_deref().unwrap().contains("cargo build --release"));
    assert_eq!(world.ran(), ["build"]);

    // The files are version 2 now, the program is not: nothing to download, a build to do.
    let status = updater.check().unwrap();
    assert_eq!((status.state, status.current, status.built, status.rebuild), (State::None, Some(2), Some(1), true));
    *world.build_fails.lock().unwrap() = None;
    let mut steps = Vec::new();
    let applied = updater.apply(&mut |s| steps.push(s.to_string())).unwrap();
    assert_eq!((applied.version, applied.from == applied.to), (Some(2), true));
    assert_eq!(steps[0], "Building…");
    assert_eq!(world.ran(), ["build"]);
}

#[test]
fn reads_a_version_file_from_disk() {
    // file:// is how the tests of the whole program stand in for the public file.
    let temp = Temp::new("file");
    let file = temp.path("pie-rs-version.txt");
    let url = format!("file://{}", text(&file));
    assert_eq!(theta_update::fetch_url(&url).unwrap(), Fetched::Missing);
    write(&file, "a line\n");
    assert_eq!(theta_update::fetch_url(&url).unwrap(), Fetched::Text("a line\n".into()));
    assert!(theta_update::fetch_url("ftp://example.test/x").is_err());
}
