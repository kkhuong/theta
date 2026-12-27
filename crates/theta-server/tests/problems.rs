//! Errors as a person meets them: the answers of the HTTP API carry `code`, `plain`, `fix` and `field` beside the text
//! (theta-runtime `fault`) wherever an error can come from (an operation, a job, a live session, the report queue), the
//! text stays what it was, and the app's model of an error (`web/app/js/problem.js`) shows them, run in node.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use theta_server::http::HttpServer;

fn ask(addr: SocketAddr, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(body.as_bytes()).unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap())
}

/// An error's text without the memory free at that moment ("13667 MB available"), which moves between two calls.
fn steady(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let free = |i: usize| {
        words[i + 1..]
            .iter()
            .take(2)
            .eq(["MB", "available;"].iter())
    };
    let kept = (0..words.len()).filter(|&i| !free(i)).map(|i| words[i]);
    let text = kept.collect::<Vec<_>>().join(" ");
    match text.split_once("\"available_memory\":") {
        Some((a, b)) => format!("{a}{}", b.trim_start_matches(|c: char| c.is_ascii_digit())),
        None => text,
    }
}

/// Whole sentences without a trace of code.
fn readable(e: &Value) {
    for k in ["plain", "fix"] {
        let s = e[k].as_str().unwrap_or_else(|| panic!("no {k}: {e}"));
        assert!(s.ends_with('.'), "{s}");
        for code in ["NaN", "undefined", "null", "{", "_", "::", "panicked"] {
            assert!(!s.contains(code), "{code} in {k}: {s}");
        }
    }
}

fn river() -> Value {
    json!({"board": "Kh7d2c5s9h", "pot": 6, "stack": 97, "oop_range": "AK,QQ,88", "ip_range": "KQ,JJ,99", "threads": 2,
           "max_iterations": 20, "bets": {"river": {"bet": "75"}}})
}

fn with(key: &str, value: Value) -> Value {
    let mut v = river();
    v[key] = value;
    v
}

fn wait(addr: SocketAddr, path: &str, busy: &[&str]) -> Value {
    for _ in 0..600 {
        let v = ask(addr, "GET", path, &Value::Null).1;
        if !busy.contains(&v["state"].as_str().unwrap()) {
            return v;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{path} never ended");
}

#[test]
fn answers_say_what_is_wrong_beside_the_text() {
    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let addr = server.addr();
    let nash = |extra: Value| {
        let mut v = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    let three = json!({"board": "Kh7d2c5s9h", "pot": 30, "equity": {"model": "fgs", "payouts": [50, 30, 20]}, "ante": 0, "players": [
        {"stack": 60, "range": "AK"}, {"stack": 60, "range": "QQ"}, {"stack": 60, "range": "88"}]});
    let mut empty = three.clone();
    empty["equity"] = Value::Null;
    empty["players"][1] = json!({"name": "BB", "stack": 60, "range": "77"});
    empty["board"] = json!("7h7d7c5s9h");
    // (operation, arguments, code, field, a piece of the text as it was)
    let cases: Vec<(&str, Value, &str, &str, &str)> = vec![
        (
            "postflop_solve",
            with("oop_range", json!("")),
            "range_empty",
            "oop_range",
            "the OOP range is empty",
        ),
        (
            "postflop_solve",
            with("ip_range", json!("KQ,zz")),
            "range_text",
            "ip_range",
            "neither Pio nor HRC notation",
        ),
        (
            "postflop_solve",
            with("storage", json!("32")),
            "bad_request",
            "storage",
            "auto, f32, 16bit, compact_avg or compact",
        ),
        (
            "postflop_solve",
            with("equity", json!({"model": "icm", "payouts": "fifty"})),
            "bad_request",
            "",
            "equity: invalid arguments",
        ),
        (
            "postflop_report",
            json!({"spot": {"pot": 6, "stack": 97, "oop_range": "AA", "ip_range": "KK"}, "flops": []}),
            "board",
            "flops",
            "no flops",
        ),
        (
            "nash",
            nash(json!({"estimate_only": true})),
            "bad_request",
            "estimate_only",
            "needs the monte_carlo engine",
        ),
        (
            "postflop_solve",
            with("oop_range", json!("KhKs:abc")),
            "range_text",
            "oop_range",
            "has no hands",
        ),
        (
            "postflop_solve",
            with("oop_range", json!("9h9c")),
            "range_off_board",
            "oop_range",
            "no hands left on this board",
        ),
        (
            "postflop_solve",
            {
                let mut v = with("oop_range", json!("KK"));
                v["ip_range"] = json!("KK");
                v
            },
            "no_deal",
            "ranges",
            "no pair of live hands can be dealt",
        ),
        (
            "postflop_solve",
            {
                let mut v = with(
                    "bunching",
                    json!({"folded": [{"seat": "CO", "range": "KK"}]}),
                );
                v["oop_range"] = json!("AK");
                v["ip_range"] = json!("KQ");
                v
            },
            "no_deal",
            "bunching",
            "no pair of live hands can be dealt",
        ),
        (
            "postflop_solve",
            with(
                "bunching",
                json!({"folded": [{"seat": "CO", "range": "zz"}]}),
            ),
            "bunching",
            "bunching",
            "bunching.folded[0]",
        ),
        (
            "postflop_solve",
            with("board", json!("Kh7dKh")),
            "board",
            "board",
            "duplicate card",
        ),
        (
            "postflop_solve",
            with("pot", json!(-1)),
            "stacks",
            "pot",
            "pot must be positive",
        ),
        (
            "postflop_solve",
            with("stack", json!(0)),
            "stacks",
            "stack",
            "stack must be positive",
        ),
        (
            "postflop_solve",
            with("bets", json!({"river": {"bet": "abc"}})),
            "bet_size",
            "bets.river.bet",
            "is not a size",
        ),
        (
            "postflop_solve",
            with("rake", json!({"fraction": 1.5})),
            "rake",
            "rake",
            "fraction in [0, 1)",
        ),
        (
            "postflop_solve",
            with("memory_mb", json!(1)),
            "memory",
            "bets",
            "more than the memory limit",
        ),
        (
            "postflop_solve",
            with("equity", json!({"model": "icm", "payouts": []})),
            "payouts",
            "equity.payouts",
            "non-negative numbers",
        ),
        (
            "postflop_solve",
            {
                let mut v = with("equity", json!({"model": "icm", "payouts": [50, 30]}));
                v["table"] = json!({"stacks": [97, 20]});
                v
            },
            "stacks",
            "table.stacks",
            "smaller than the effective stack",
        ),
        (
            "postflop_solve",
            with("cap", json!(-1)),
            "bad_request",
            "",
            "invalid arguments",
        ),
        (
            "postflop_solve_multiway",
            three,
            "seating",
            "equity",
            "needs the seating",
        ),
        (
            "postflop_solve_multiway",
            empty,
            "range_off_board",
            "players.1.range",
            "BB's range has no hands left",
        ),
        (
            "postflop_node",
            json!({"handle": "nope", "line": "r:0"}),
            "gone",
            "",
            "no postflop spot",
        ),
        (
            "postflop_load",
            json!({"file": "/nowhere/spot.theta"}),
            "file_missing",
            "path",
            "/nowhere/spot.theta",
        ),
        (
            "load",
            json!({"path": "/nowhere/hand.theta"}),
            "file_missing",
            "path",
            "/nowhere/hand.theta",
        ),
        (
            "play_state",
            json!({"session": "p0"}),
            "gone",
            "",
            "no session",
        ),
        (
            "model_get",
            json!({"name": "nope"}),
            "model",
            "model",
            "no player model",
        ),
        (
            "model_delete",
            json!({"name": "nit"}),
            "model",
            "name",
            "is a preset",
        ),
        (
            "nash",
            nash(json!({"stacks": [1000]})),
            "stacks",
            "stacks",
            "Enter two or more stacks",
        ),
        (
            "nash",
            nash(json!({"stacks": [1000, 0, 1000]})),
            "stacks",
            "stacks",
            "must be a positive number of chips",
        ),
        (
            "nash",
            nash(json!({"ante": -5})),
            "blinds",
            "ante",
            "ante must be a finite number of chips, 0 or more",
        ),
        (
            "nash",
            nash(json!({"ante": 5000, "ante_type": "regular"})),
            "stacks",
            "stacks",
            "nobody has a decision",
        ),
        (
            "nash",
            nash(json!({"ante": null})),
            "blinds",
            "ante",
            "say the ante",
        ),
        (
            "nash",
            nash(json!({"ante": 5})),
            "blinds",
            "ante_type",
            "say who posts it",
        ),
        (
            "nash",
            nash(json!({"equity": {"model": "fgs", "payouts": [50, 30], "next_level": {"at_depth": 1, "big_blind": 200, "small_blind": 100}}})),
            "blinds",
            "equity.next_level.ante",
            "raised level",
        ),
        (
            "nash",
            nash(json!({"equity": {"model": "fgs", "payouts": [50, 30], "depth": 99}})),
            "fgs_depth",
            "equity.depth",
            "FGS depth",
        ),
        (
            "nash",
            nash(json!({"tree": {"type": "general", "sizes_open_others": "abc"}})),
            "bet_size",
            "tree",
            "not a valid preflop sizing",
        ),
        (
            "nash",
            nash(
                json!({"engine": "monte_carlo", "tree": {"type": "general"}, "postflop": {"type": "basic"}, "iterations": 100, "memory_mb": 1}),
            ),
            "memory",
            "tree",
            "above the memory limit",
        ),
        (
            // (A variant no GPU kernel has: refused on a machine with a GPU too.)
            "postflop_solve",
            {
                let mut v = with("device", json!("gpu_only"));
                v["cfr_variant"] = json!("pcfr+");
                v
            },
            "gpu",
            "device",
            "device refused",
        ),
    ];
    for (op, args, code, field, text) in cases {
        let (status, e) = ask(addr, "POST", &format!("/api/{op}"), &args);
        assert_eq!(status, 400, "{op} {args}: {e}");
        assert!(
            e["error"].as_str().unwrap().contains(text),
            "{op} {args}: {e}"
        );
        assert_eq!(
            (e["code"].as_str(), e["field"].as_str().unwrap_or("")),
            (Some(code), field),
            "{op} {args}: {e}"
        );
        readable(&e);
        // The text is the operation's own: whoever reads only it (the command line, MCP) sees no difference.
        let own = theta_api::call(op, &args).unwrap_err();
        assert_eq!(steady(e["error"].as_str().unwrap()), steady(&own));
    }
    // An error without a fault is answered as before.
    let (_, e) = ask(addr, "POST", "/api/no_such_operation", &json!({}));
    assert!(e["error"].is_string() && e.get("code").is_none(), "{e}");

    // A nodelock on a storage that cannot hold one.
    ask(addr, "POST", "/api/postflop_solve", &{
        let mut v = with("storage", json!("16bit"));
        v["handle"] = json!("p16");
        v
    });
    let lock =
        json!({"handle": "p16", "line": "r:0", "frequency": {"action": "c", "frequency": 0.5}});
    let (_, e) = ask(addr, "POST", "/api/postflop_lock", &lock);
    assert_eq!(e["code"], "storage_lock", "{e}");

    // A job, a live session, the report queue: the same beside the error they keep.
    let (_, j) = ask(
        addr,
        "POST",
        "/api/jobs/postflop_solve",
        &with("oop_range", json!("")),
    );
    let s = wait(addr, &format!("/api/jobs/{}", j["job"]), &["running"]);
    assert_eq!(
        (&s["state"], &s["code"]),
        (&json!("failed"), &json!("range_empty")),
        "{s}"
    );
    let (_, l) = ask(
        addr,
        "POST",
        "/api/live",
        &nash(json!({"stacks": [1000, 0, 1000]})),
    );
    let s = wait(
        addr,
        &format!("/api/live/{}", l["session"].as_str().unwrap()),
        &["building", "running"],
    );
    assert_eq!(
        (&s["state"], &s["code"]),
        (&json!("failed"), &json!("stacks")),
        "{s}"
    );
}

/// Every code is in the table of docs/reference/server-and-gui.md.
#[test]
fn every_code_is_documented() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference/server-and-gui.md");
    let docs = std::fs::read_to_string(docs).unwrap();
    for c in theta_runtime::fault::Code::ALL {
        assert!(
            docs.contains(&format!("| `{}` |", c.as_str())),
            "{} is not documented",
            c.as_str()
        );
    }
}

#[test]
fn the_app_shows_them() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node")
        .arg(here.join("tests/problems.mjs"))
        .arg(here.join("web/app/js"))
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// No screen reads an error's text to find out what happened, and none puts the bare text of an error in a toast: that is
/// what `code` and `problem.js` are for.
#[test]
fn no_screen_matches_error_texts() {
    let js = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/app/js");
    let mut bad = vec![];
    for f in std::fs::read_dir(js).unwrap().map(|e| e.unwrap().path()) {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        for (i, line) in std::fs::read_to_string(&f).unwrap().lines().enumerate() {
            let matched = [
                ".test(e.message",
                ".test(err.message",
                ".exec(e.message",
                "e.message ===",
                "toast(e.message,",
            ]
            .iter()
            .any(|p| line.contains(p));
            // (Two on the app's own texts: a lazy module that did not load, a tree read in parts.)
            if matched && !line.contains("Failed to fetch") && !line.contains("/^lazy:/") {
                bad.push(format!("{name}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A failed job, live session or report read again later keeps its own explanation: after another job failed with the same text for another reason,
/// and after more errors than are kept.
#[test]
fn a_failed_job_keeps_what_was_said() {
    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let addr = server.addr();
    let failed = |args: Value| {
        let (_, v) = ask(addr, "POST", "/api/jobs/postflop_solve", &args);
        let path = format!("/api/jobs/{}", v["job"]);
        (wait(addr, &path, &["running"]), path)
    };
    let (first, path) = failed(with("pot", json!(0)));
    let (second, _) = failed(with("stack", json!(-5)));
    assert_eq!(first["error"], second["error"]);
    assert_eq!(
        (first["field"].as_str(), second["field"].as_str()),
        (Some("pot"), Some("stack"))
    );
    // Live sessions and the report queue keep theirs too.
    let hand = json!({"stacks": [1000, 0, 1000], "big_blind": 100, "small_blind": 50, "ante": 0});
    let (_, l) = ask(addr, "POST", "/api/live", &hand);
    let live = format!("/api/live/{}", l["session"].as_str().unwrap());
    let said = |v: &Value| ["error", "code", "field", "plain", "fix"].map(|k| v[k].clone());
    let live_first = said(&wait(addr, &live, &["building", "running"]));
    assert_eq!(live_first[1], "stacks");
    let queue = |v: Value| ask(addr, "POST", "/api/report_queue", &v).1["result"].clone();
    let report = |key: &str, x: i32| {
        let mut spot = with(key, json!(x));
        spot.as_object_mut().unwrap().remove("board");
        let id = queue(json!({"action": "add", "args": {"spot": spot, "flops": ["Kh7d2c"]}}))["id"]
            .clone();
        loop {
            let list = queue(json!({"action": "list"}));
            if let Some(d) = list["done"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["id"] == id)
            {
                return said(d);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let (pot, stack) = (report("pot", 0), report("stack", -5));
    assert_eq!(
        (&pot[0], &pot[2], &stack[2]),
        (&stack[0], &json!("pot"), &json!("stack"))
    );
    for i in 0..300 {
        ask(
            addr,
            "POST",
            "/api/postflop_solve",
            &with("oop_range", json!(format!("zz{i}"))),
        );
    }
    assert_eq!(ask(addr, "GET", &path, &Value::Null).1, first);
    assert_eq!(said(&ask(addr, "GET", &live, &Value::Null).1), live_first);
    let done = queue(json!({"action": "list"}))["done"].clone();
    assert_eq!([said(&done[1]), said(&done[0])], [pot, stack]);
}
