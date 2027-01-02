//! Stopping `theta-website http` with a signal writes the live Monte Carlo hands with changes to
//! their working files before it exits.
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn send(addr: SocketAddr, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .unwrap();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("end of headers");
    let status = std::str::from_utf8(&raw[..split])
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (
        status,
        serde_json::from_slice(&raw[split + 4..]).expect("JSON body"),
    )
}

struct Server {
    child: Child,
    addr: SocketAddr,
    dir: theta_runtime::tempdir::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(name: &str) -> Server {
    // (Without the word `http`: what it is when nothing is said.)
    let dir = theta_runtime::tempdir::TempDir::new(&format!("shutdown-{name}"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_theta-website"))
        .args([
            "--addr",
            "127.0.0.1:0",
            "--workspace",
            dir.to_str().unwrap(),
        ])
        .env("THETA_NO_UPDATE_CHECK", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start theta-website");
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let url = line
        .trim()
        .strip_prefix("listening on http://")
        .unwrap_or_else(|| panic!("{line}"))
        .trim_end_matches('/');
    let addr = url.parse().unwrap();
    Server { child, addr, dir }
}

/// Starts a Monte Carlo session with its working file and waits until its hand is built.
fn session(server: &Server) -> (String, String) {
    let work = server.dir.join("work.hrcz").to_str().unwrap().to_string();
    let hand = json!({"stacks": [1500, 1200], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                      "iterations": 0, "work": work, "autosave_seconds": 300});
    let (status, started) = send(server.addr, "POST", "/api/live", &hand);
    assert_eq!(status, 202, "{started}");
    let id = started["session"].as_str().unwrap().to_string();
    let (_, state) = send(
        server.addr,
        "GET",
        &format!("/api/live/{id}/wait"),
        &Value::Null,
    );
    assert_eq!(state["state"], "idle", "{state}");
    (id, work)
}

fn signal(server: &mut Server, name: &str) -> String {
    // kill by its absolute path: under load a spawn by name failed once with NotFound (the PATH search), 2026-12-22.
    let kill = ["/bin/kill", "/usr/bin/kill"]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
        .unwrap_or("kill");
    let killed = Command::new(kill)
        .args([&format!("-{name}"), &server.child.id().to_string()])
        .status()
        .unwrap_or_else(|e| panic!("{kill} -{name}: {e}"));
    assert!(killed.success());
    let started = Instant::now();
    let status = loop {
        if let Some(status) = server.child.try_wait().unwrap() {
            break status;
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the server did not stop"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut stderr = String::new();
    server
        .child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(status.success(), "{status:?}: {stderr}");
    stderr
}

fn load(work: &str) -> Value {
    let mut json = theta_api::call("load", &json!({"path": work, "detail": ["evs"]}))
        .expect("the working file loads")
        .json;
    // (What a file says of itself, a session has no file for.)
    json.as_object_mut().unwrap().remove("file_info").unwrap();
    plain(json)
}

/// Without how good it is: an .hrcz has no place for that.
fn plain(mut answer: Value) -> Value {
    theta_runtime::quality::Quality::take_out(&mut answer);
    answer
}

/// A hand with a finished run that is not written yet: the signal writes it.
fn idle_hand_is_written(name: &str) {
    let mut server = start(&name.to_lowercase());
    let (id, work) = session(&server);
    let before = std::fs::read(&work).unwrap();
    let run = json!({"iterations": 20000, "threads": 1, "rng_state": [1, 2, 3, 4], "wait": true});
    let (status, ran) = send(server.addr, "POST", &format!("/api/live/{id}/run"), &run);
    assert_eq!(status, 200, "{ran}");
    assert_eq!(ran["dirty"], true);
    assert_eq!(
        std::fs::read(&work).unwrap(),
        before,
        "not written before the signal"
    );
    let (_, shown) = send(
        server.addr,
        "POST",
        &format!("/api/live/{id}/result"),
        &json!({"detail": ["evs"]}),
    );
    let stderr = signal(&mut server, name);
    assert!(
        stderr.contains(&format!("stopping ({name}): wrote {work}")),
        "{stderr}"
    );
    assert_eq!(
        load(&work),
        plain(shown["result"].clone()),
        "the working file holds the run"
    );
}

#[test]
fn sigterm_writes_the_hands_with_changes() {
    idle_hand_is_written("SIGTERM");
}

#[test]
fn sigint_writes_the_hands_with_changes() {
    idle_hand_is_written("SIGINT");
}

/// A hand being sampled is written as it is between two chunks of deals.
#[test]
fn a_running_hand_is_written_too() {
    let mut server = start("running");
    let (id, work) = session(&server);
    // The deals through the first decision.
    let deals = |file: &Value| file["nodes"][0]["visits"].as_u64().unwrap_or(0);
    let at_start = deals(&load(&work));
    let run = json!({"iterations": 1_000_000_000u64, "threads": 1, "rng_state": [1, 2, 3, 4]});
    let (status, ran) = send(server.addr, "POST", &format!("/api/live/{id}/run"), &run);
    assert_eq!(status, 202, "{ran}");
    let started = Instant::now();
    loop {
        let (_, state) = send(server.addr, "GET", &format!("/api/live/{id}"), &Value::Null);
        if state["iterations"].as_u64().unwrap_or(0) > 0 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{state}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let stderr = signal(&mut server, "SIGTERM");
    assert!(stderr.contains(&format!("wrote {work}")), "{stderr}");
    let file = load(&work);
    assert!(
        deals(&file) > at_start,
        "{} deals, {at_start} at the start",
        deals(&file)
    );
}

/// Seconds within which a closing server has written its hands. (It takes under one; Windows ends a closing console's program after about 5. The rest is for a busy machine.)
const SOON_S: u64 = 20;

/// A solve whose rare spots are being solved, in one run and without autosaves: nothing of it is in a file yet. In the middle of a group of spots the hand cannot be
/// written, and the group can take longer than a closing program has.
#[test]
fn a_solve_in_the_middle_of_its_rare_spots_is_not_lost() {
    let mut server = start("rare-spots");
    let work = server.dir.join("work.theta").to_str().unwrap().to_string();
    let tree = json!({"type": "simple", "preflop_sizes": ["2.2bb", "2.5x", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0]});
    let satellite = json!({"model": "icm", "payouts": [250, 250, 250, 250]});
    let hand = json!({"stacks": [4550, 1000, 1250, 367, 927, 163, 1255, 740], "big_blind": 100, "small_blind": 50, "ante": 12.5, "ante_type": "regular",
                      "engine": "monte_carlo", "equity": satellite, "tree": tree, "iterations": 0, "work": work, "autosave_seconds": 0});
    let (_, started) = send(server.addr, "POST", "/api/live", &hand);
    let id = started["session"].as_str().unwrap().to_string();
    let wait = format!("/api/live/{id}/wait");
    let (_, state) = send(server.addr, "GET", &wait, &Value::Null);
    assert_eq!(state["state"], "idle", "{state}");
    let deals = 200_000;
    let run = json!({"iterations": deals, "threads": 1, "seed": 1, "rare_spots": "all"});
    let (status, ran) = send(server.addr, "POST", &format!("/api/live/{id}/run"), &run);
    assert_eq!(status, 202, "{ran}");
    let asked = Instant::now();
    loop {
        let (_, state) = send(server.addr, "GET", &format!("/api/live/{id}"), &Value::Null);
        if state["progress"]["phase"] == "rare_spots" {
            break;
        }
        assert!(asked.elapsed() < Duration::from_secs(60), "{state}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let asked = Instant::now();
    let stderr = signal(&mut server, "SIGTERM");
    let took = asked.elapsed();
    assert!(stderr.contains(&format!("wrote {work}")), "{stderr}");
    assert!(took < Duration::from_secs(SOON_S), "{took:?}");
    let file = load(&work);
    assert!(
        file["nodes"][0]["visits"].as_u64().unwrap() >= deals,
        "the solve"
    );
    assert!(
        file["rare_pass"]["left"]
            .as_u64()
            .is_none_or(|left| left > 0),
        "stopped: {}",
        file["rare_pass"]
    );
}

/// The restart after an update writes the hands first; when it fails, the server goes on taking runs.
#[test]
fn the_restart_after_an_update_writes_first() {
    use theta_api::live;
    let dir = theta_runtime::tempdir::TempDir::new("shutdown-reexec");
    let work = dir.join("work.hrcz").to_str().unwrap().to_string();
    let id = live::create(&json!({"stacks": [1500, 1200], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                                  "iterations": 0, "work": work, "autosave_seconds": 300}))
    .unwrap();
    assert_eq!(live::wait(&id).unwrap()["state"], "idle");
    let run = json!({"iterations": 20000, "threads": 1, "rng_state": [1, 2, 3, 4]});
    live::run(&id, &run, true).unwrap();
    let shown = live::result(&id, Some(&json!({"detail": ["evs"]}))).unwrap();
    let why = theta_server::update::reexec(&dir.join("no-such-program"), &[], &[]);
    assert!(!why.is_empty());
    assert_eq!(load(&work), plain(shown["result"].clone()));
    assert_eq!(live::status(&id).unwrap()["dirty"], false);
    // The restart did not happen: runs are taken again.
    live::run(&id, &run, true).unwrap();
}
