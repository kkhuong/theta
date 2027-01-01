//! `/api/update` over a real socket. The updater is one over temporary local git repositories
//! with a version file that is a string in this test: nothing here touches the network, a
//! real remote, or this repository. (These tests share the server's update state, so they
//! are one test, in their own test program.)

use theta_server::http::HttpServer;
use theta_update::{seal, Fetched, Release, Updater};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const KEY: &str = "5555555555555555555555555555555555555555555555555555555555555555";

fn send(addr: SocketAddr, method: &str, path: &str, host: &str, extra: &[(&str, &str)], body: &[u8]) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("end of headers");
    let status = std::str::from_utf8(&raw[..split]).unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_slice(&raw[split + 4..]).expect("JSON body"))
}

fn get(addr: SocketAddr, path: &str) -> (u16, Value) {
    send(addr, "GET", path, &addr.to_string(), &[], b"")
}

fn post(addr: SocketAddr, path: &str, body: &Value) -> (u16, Value) {
    send(addr, "POST", path, &addr.to_string(), &[("Content-Type", "application/json")], body.to_string().as_bytes())
}

fn sh(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").output().expect("git");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Set by `settled` once it has seen the build step that names a crate (set before the fake build waits); the fake build waits for it, so a slow runner's polls
/// cannot miss a build that ends within one poll (the nightly x86 failure of 2026-12-21).
static BUILDING_SEEN: AtomicBool = AtomicBool::new(false);

/// Waits until `GET /api/update` is no longer "updating"; returns what it says then, and the steps seen.
fn settled(addr: SocketAddr) -> (Value, Vec<String>) {
    let started = Instant::now();
    let mut steps = Vec::new();
    loop {
        let (code, status) = get(addr, "/api/update");
        assert_eq!(code, 200);
        if status["state"] != "updating" {
            return (status, steps);
        }
        let step = status["step"].as_str().unwrap_or("").to_string();
        if step.starts_with("Building… ") {
            BUILDING_SEEN.store(true, Ordering::SeqCst);
        }
        if steps.last() != Some(&step) {
            steps.push(step);
        }
        assert!(started.elapsed() < Duration::from_secs(60), "the update does not end: {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_update_endpoints() {
    let guard = theta_runtime::tempdir::TempDir::new("server-update");
    let root = theta_update::canonical(&guard).unwrap();
    let (github, author, install) = (root.join("github.git"), root.join("author"), root.join("install"));
    let text = |path: &Path| path.to_str().unwrap().to_string();

    // "GitHub", the author's copy with version 1 released, and an install of it.
    sh(&root, &["init", "--quiet", "--bare", "--initial-branch=main", &text(&github)]);
    sh(&root, &["clone", "--quiet", "-c", "core.autocrlf=false", &text(&github), &text(&author)]);
    for (name, value) in [("user.email", "test@example.com"), ("user.name", "Test"), ("commit.gpgsign", "false")] {
        sh(&author, &["config", name, value]);
    }
    let online: Arc<Mutex<Option<String>>> = Arc::default();
    let release = |version: u64, title: &str| {
        std::fs::write(author.join("version.txt"), format!("{version}\n")).unwrap();
        sh(&author, &["add", "."]);
        sh(&author, &["commit", "--quiet", "-m", title]);
        sh(&author, &["push", "--quiet", "origin", "main"]);
        *online.lock().unwrap() = Some(seal(&Release { version, at: "2026-11-14T15:00:00Z".into(), title: title.into() }, KEY).unwrap());
    };
    release(1, "First version");
    sh(&root, &["clone", "--quiet", "-c", "core.autocrlf=false", &text(&github), &text(&install)]);

    // The program "running" was built from version 1; its build is a closure that can be made to fail.
    let build_fails: Arc<Mutex<Option<String>>> = Arc::default();
    let fetch_fails: Arc<Mutex<Option<String>>> = Arc::default();
    let make_updater = |manual: bool| {
    let mut updater = Updater::new(&install, "https://example.test/pie-rs-version.txt", theta_update::code::public_key_of(KEY).unwrap());
    updater.manual = manual;
    updater.built = Some(1);
    updater.fetch = Box::new({
        let (online, fails) = (Arc::clone(&online), Arc::clone(&fetch_fails));
        move |_| match fails.lock().unwrap().clone() {
            Some(error) => Err(theta_runtime::error::Error::new(error)),
            None => Ok(online.lock().unwrap().clone().map_or(Fetched::Missing, Fetched::Text)),
        }
    });
    updater.build = Box::new({
        let fails = Arc::clone(&build_fails);
        move |_, line| {
            // The test can have seen the build before this one again after its flag was taken (seen on a slow Windows machine).
            BUILDING_SEEN.store(false, Ordering::SeqCst);
            line("   Compiling theta-preflop v0.1.0 (/somewhere)");
            // Wait until the test has seen the step this line set (at most 30 s).
            let started = Instant::now();
            while !BUILDING_SEEN.swap(false, Ordering::SeqCst) && started.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(2));
            }
            // windows: the step lasts a little after the test has seen it; nothing waits for its end
            std::thread::sleep(Duration::from_millis(60));
            fails.lock().unwrap().clone().map_or(Ok(()), |why| Err(theta_runtime::error::Error::new(why)))
        }
    });
    updater
    };
    theta_server::update::set_updater(make_updater(false));

    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let addr = server.addr();

    // Before any check: an answer at once, nothing known, nothing claimed.
    let (code, status) = get(addr, "/api/update");
    assert_eq!(code, 200);
    assert_eq!((&status["state"], &status["checked"], &status["current"], &status["built"]), (&json!("none"), &json!(false), &json!(1), &json!(1)));
    assert_eq!(status["restarts"], false);
    assert_eq!(status["running"], 0);
    let boot = status["boot"].as_u64().expect("boot");
    assert!(boot > 0);

    // The routes are protected like the others: by Host, and POSTs by Origin.
    let evil = format!("evil.example:{}", addr.port());
    assert_eq!(send(addr, "GET", "/api/update", &evil, &[], b"").0, 403);
    assert_eq!(send(addr, "POST", "/api/update/apply", &evil, &[("Origin", &format!("http://{evil}"))], b"{}").0, 403);
    let (code, refused) = send(addr, "POST", "/api/update/apply", &addr.to_string(), &[("Origin", "http://evil.example")], b"{\"force\":true}");
    assert_eq!(code, 403);
    assert!(refused["error"].as_str().unwrap().contains("cross-origin"));
    assert_eq!(send(addr, "POST", "/api/update/check", &addr.to_string(), &[("Origin", "http://evil.example")], b"").0, 403);
    assert_eq!(send(addr, "POST", "/api/update", &addr.to_string(), &[], b"").0, 405);
    assert_eq!(get(addr, "/api/update/apply").0, 405);
    assert_eq!(get(addr, "/api/update/check").0, 405);
    assert_eq!(get(addr, "/api/update/nothing").0, 404);
    // None of that started anything.
    assert_eq!(get(addr, "/api/update").1["state"], "none");

    // Up to date.
    let (code, status) = post(addr, "/api/update/check", &json!({}));
    assert_eq!(code, 200);
    assert_eq!((&status["state"], &status["checked"], &status["latest"], &status["published"]), (&json!("none"), &json!(true), &json!(1), &json!(true)));
    let (code, refused) = post(addr, "/api/update/apply", &json!({}));
    assert_eq!(code, 202);
    assert_eq!(refused["state"], "updating");
    let (status, _) = settled(addr);
    assert_eq!(status["state"], "failed");
    assert_eq!(status["why"], "Already up to date.");

    // No version file online (404): no update, no error.
    *online.lock().unwrap() = None;
    let status = post(addr, "/api/update/check", &json!({})).1;
    assert_eq!((&status["published"], &status["error"], &status["latest"]), (&json!(false), &Value::Null, &Value::Null));

    // The file cannot be reached: an error of the check, and what was known stays.
    *fetch_fails.lock().unwrap() = Some("The version file couldn't be reached (offline).".into());
    let status = post(addr, "/api/update/check", &json!({})).1;
    assert_eq!(status["error"], "The version file couldn't be reached (offline).");
    assert_eq!(status["published"], false);
    *fetch_fails.lock().unwrap() = None;

    // A release: available, with its title. The failure of before is no longer what there is to say.
    release(2, "Bounties in the replayer");
    let status = post(addr, "/api/update/check", &json!({})).1;
    assert_eq!(
        (&status["state"], &status["current"], &status["latest"], &status["behind"], &status["title"], &status["error"]),
        (&json!("available"), &json!(1), &json!(2), &json!(1), &json!("Bounties in the replayer"), &Value::Null)
    );
    assert_eq!(get(addr, "/api/update").1["state"], "available");

    // An edited tracked file blocks it; applying says why and changes nothing.
    std::fs::write(install.join("version.txt"), "1\nmine\n").unwrap();
    let status = post(addr, "/api/update/check", &json!({})).1;
    assert_eq!(status["state"], "blocked");
    assert!(status["why"].as_str().unwrap().contains("changes of its own"));
    assert_eq!(post(addr, "/api/update/apply", &json!({})).0, 202);
    let (status, _) = settled(addr);
    assert_eq!(status["state"], "failed");
    assert!(status["why"].as_str().unwrap().contains("Can't update automatically"), "{status}");
    assert_eq!(std::fs::read_to_string(install.join("version.txt")).unwrap(), "1\nmine\n");
    sh(&install, &["checkout", "--quiet", "--", "version.txt"]);

    // The build fails after the pull: the files are new, the program is not, and it says how to go on.
    *build_fails.lock().unwrap() = Some("error[E0308]: mismatched types".into());
    assert_eq!(post(addr, "/api/update/check", &json!({})).1["state"], "available");
    assert_eq!(post(addr, "/api/update/apply", &json!({})).0, 202);
    let (status, steps) = settled(addr);
    assert_eq!(status["state"], "failed", "{status}");
    assert!(status["why"].as_str().unwrap().contains("Version 2 was downloaded, but it didn't build: error[E0308]"), "{status}");
    assert!(status["recover"].as_str().unwrap().contains("cargo build --release"), "{status}");
    assert!(steps.iter().any(|s| s.starts_with("Building")), "{steps:?}");
    assert_eq!(std::fs::read_to_string(install.join("version.txt")).unwrap(), "2\n");
    // A check does not hide the failure, and knows that a build is all that is missing.
    let status = post(addr, "/api/update/check", &json!({})).1;
    assert_eq!((&status["state"], &status["rebuild"], &status["current"], &status["built"]), (&json!("failed"), &json!(true), &json!(2), &json!(1)));

    // "Try again" builds, without a restart of its own here: the caller is told to restart.
    *build_fails.lock().unwrap() = None;
    assert_eq!(post(addr, "/api/update/apply", &json!({})).0, 202);
    // A second request while it runs is refused.
    let (code, refused) = post(addr, "/api/update/apply", &json!({"force": true}));
    assert_eq!(code, 409, "{refused}");
    let (status, steps) = settled(addr);
    assert_eq!(status["state"], "updated", "{status}");
    // The build's progress line is reported; on a slow machine (GitHub's Intel macOS runner) another step can follow it.
    assert!(steps.iter().any(|s| s == "Building… theta-preflop v0.1.0"), "{steps:?}");
    assert_eq!(status["boot"], boot);

    // With a restart configured, the update ends in it.
    release(3, "PaddleOCR reads the tables");
    let restarted = Arc::new(Mutex::new(0));
    theta_server::update::configure(Box::new({
        let restarted = Arc::clone(&restarted);
        move || {
            *restarted.lock().unwrap() += 1;
            "this test has no program to restart".to_string()
        }
    }));
    let status = post(addr, "/api/update/check", &json!({})).1;
    assert_eq!((&status["state"], &status["restarts"], &status["latest"]), (&json!("available"), &json!(true), &json!(3)));
    assert_eq!(post(addr, "/api/update/apply", &json!({})).0, 202);
    let started = Instant::now();
    let mut seen_restarting = false;
    let status = loop {
        let status = get(addr, "/api/update").1;
        seen_restarting |= status["state"] == "restarting";
        if status["state"] != "updating" && status["state"] != "restarting" {
            break status;
        }
        assert!(started.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(seen_restarting);
    assert_eq!(*restarted.lock().unwrap(), 1);
    assert_eq!(std::fs::read_to_string(install.join("version.txt")).unwrap(), "3\n");
    // (A restart that comes back is a failure of its own.)
    assert!(status["why"].as_str().unwrap().contains("couldn't restart itself: this test has no program to restart"), "{status}");

    // The page's own version figure.
    let (code, about) = get(addr, "/api/server");
    assert_eq!(code, 200);
    assert_eq!(about["release"], json!(theta_update::built_version()));

    // A copy updated by hand (forced here): the update is reported, with what to do by hand, and not installed.
    release(4, "Fourth");
    theta_server::update::set_updater(make_updater(true));
    let status = post(addr, "/api/update/check", &json!({})).1;
    assert_eq!((&status["state"], &status["manual"], &status["latest"]), (&json!("available"), &json!(true), &json!(4)), "{status}");
    let instructions = status["instructions"].as_str().unwrap().to_string();
    assert!(instructions.contains("git pull") && instructions.contains("cargo build --release") && instructions.contains("close theta"), "{instructions}");
    let (code, refused) = post(addr, "/api/update/apply", &json!({"force": true}));
    assert_eq!((code, &refused["manual"], &refused["instructions"]), (409, &json!(true), &json!(instructions)), "{refused}");
    assert_eq!(get(addr, "/api/update").1["state"], "available");
    assert_eq!(std::fs::read_to_string(install.join("version.txt")).unwrap(), "3\n");
}
