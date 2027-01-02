//! Ctrl-C while a hand before the flop is solved that has no end of its own: what is solved so far is shown and saved.
#![cfg(target_os = "linux")]

use std::process::{Child, Command, Stdio};
use std::time::Duration;
use theta_runtime::tempdir::TempDir;

/// Waits until the program catches SIGINT (bit 1 of the signals it has a handler for): before that it would just end.
fn catches_the_signal(child: &Child) -> bool {
    let status =
        std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap_or_default();
    let caught = status
        .lines()
        .find_map(|line| line.strip_prefix("SigCgt:"))
        .and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok());
    caught.is_some_and(|mask| mask & 2 != 0)
}

fn stopped(args: &[&str]) -> serde_json::Value {
    let child = Command::new(env!("CARGO_BIN_EXE_theta"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    while !catches_the_signal(&child) {
        std::thread::sleep(Duration::from_millis(20));
    }
    // (So that some hands are dealt.)
    std::thread::sleep(Duration::from_secs(2));
    assert!(Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap()
        .success());
    let out = child.wait_with_output().unwrap();
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(
        out.status.success() && said.contains("stopping: what is solved so far is kept"),
        "{:?} {said}",
        out.status
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_solve_without_an_end_keeps_what_it_has() {
    let dir = TempDir::new("cli-stopped");
    let hand = [
        "--json",
        "nash",
        "--stacks",
        "2500,2000,1800",
        "--blinds",
        "100,50,0",
        "--engine",
        "mc",
        "--tree",
        "general",
        "--threads",
        "1",
    ];
    let (first, second) = (dir.file("first.theta"), dir.file("second.theta"));
    for (file, more) in [(&first, None), (&second, Some("--progress"))] {
        let answer = stopped(&[&hand[..], &["--save", file], more.as_slice()].concat());
        assert_eq!(answer["cancelled"], true);
        assert!(
            answer["iterations"].as_u64().unwrap() > 0
                && answer["quality"]["settled"]["settled"] == false,
            "{}",
            answer["quality"]
        );
        assert!(std::path::Path::new(file).exists());
    }
    let on = stopped(&[
        "--json",
        "load",
        &first,
        "--until-settled",
        "--threads",
        "1",
        "--save",
        &dir.file("on.theta"),
    ]);
    assert_eq!(on["cancelled"], true);
    assert!(std::path::Path::new(&dir.file("on.theta")).exists());
}
