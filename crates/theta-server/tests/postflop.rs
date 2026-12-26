//! The postflop operations through the HTTP API (as a job with progress, as the GUI runs them)
//! and through the MCP server's tools.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;
use theta_server::http::HttpServer;

fn send(addr: SocketAddr, method: &str, path: &str, body: &[u8]) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let status = std::str::from_utf8(&raw[..split])
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (
        status,
        serde_json::from_slice(&raw[split + 4..]).unwrap_or(Value::Null),
    )
}

fn river() -> Value {
    json!({"board": "KcQd7h4s2c", "pot": 100, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ",
           "bets": {"river": {"bet": "100", "raise": ""}}, "threads": 1, "accuracy": 0, "max_iterations": 200})
}

#[test]
fn http_solve_as_a_job_then_read_nodes() {
    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let addr = server.addr();
    let (_, ops) = send(addr, "GET", "/api/operations", b"");
    let names: Vec<&str> = ops["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    for op in [
        "postflop_solve",
        "postflop_node",
        "postflop_lock",
        "postflop_save",
        "postflop_load",
        "postflop_close",
        "upi",
    ] {
        assert!(names.contains(&op), "{op} missing from {names:?}");
    }
    let mut args = river();
    args["handle"] = json!("http-river");
    let (status, started) = send(
        addr,
        "POST",
        "/api/jobs/postflop_solve",
        args.to_string().as_bytes(),
    );
    assert_eq!(status, 202, "{started}");
    let job = started["job"].as_u64().unwrap();
    let begun = std::time::Instant::now();
    let done = loop {
        let (_, s) = send(addr, "GET", &format!("/api/jobs/{job}"), b"");
        if s["state"] != "running" {
            break s;
        }
        assert!(begun.elapsed().as_secs() < 120);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["result"]["handle"], "http-river");
    assert_eq!(done["result"]["iterations"], 200);
    assert_eq!(done["progress"]["phase"], "postflop");
    assert_eq!(done["progress"]["iterations"], 200);

    let (status, node) = send(
        addr,
        "POST",
        "/api/postflop_node",
        json!({"handle": "http-river", "line": "bet"})
            .to_string()
            .as_bytes(),
    );
    assert_eq!(status, 200, "{node}");
    assert_eq!(node["result"]["player"], "IP");
    assert!(node["text"].as_str().unwrap().contains("Call 100"));
    let (status, err) = send(
        addr,
        "POST",
        "/api/postflop_node",
        json!({"handle": "nope", "line": ""}).to_string().as_bytes(),
    );
    assert_eq!(status, 400, "{err}");
    send(
        addr,
        "POST",
        "/api/postflop_close",
        json!({"handle": "http-river"}).to_string().as_bytes(),
    );

    // The first postflop page is now the app's Postflop page.
    let (status, _) = send(addr, "GET", "/postflop/", b"");
    assert_eq!(status, 302);
}

#[test]
fn mcp_lists_and_runs_postflop_tools() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_theta-website"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut request = |id: i64, method: &str, params: Value| -> Value {
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )
        .unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(v["id"], id);
        v["result"].clone()
    };
    let init = request(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}),
    );
    assert_eq!(init["serverInfo"]["title"], "theta poker solver");
    let tools = request(2, "tools/list", json!({}));
    let names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"postflop_solve") && names.contains(&"upi"));
    let solved = request(
        3,
        "tools/call",
        json!({"name": "postflop_solve", "arguments": river()}),
    );
    assert_eq!(solved["isError"], false, "{solved}");
    let handle = solved["structuredContent"]["handle"]
        .as_str()
        .unwrap()
        .to_string();
    let node = request(
        4,
        "tools/call",
        json!({"name": "postflop_node", "arguments": {"handle": handle, "line": "check"}}),
    );
    assert_eq!(node["structuredContent"]["player"], "IP");
    let upi = request(
        5,
        "tools/call",
        json!({"name": "upi", "arguments": {"handle": handle, "commands": "show_children r:0"}}),
    );
    assert!(upi["structuredContent"]["replies"][0]["reply"]
        .as_str()
        .unwrap()
        .contains("r:0:c"));
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

/// A server that was started again has other spots: the name of one from before is unknown there, not another spot. (Every run counted
/// from pf1 until 2026-12-26: a page left open showed the spot somebody solved since.)
#[test]
fn a_spots_name_does_not_outlive_its_server() {
    // One run of the server: solves the river, and asks for the first decision of `other`.
    let run = |other: Option<&str>| -> (String, Value) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_theta-website"))
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut call = |name: &str, args: Value| -> Value {
            writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}})).unwrap();
            stdin.flush().unwrap();
            let mut line = String::new();
            stdout.read_line(&mut line).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()["result"].clone()
        };
        let solved = call("postflop_solve", river());
        let handle = solved["structuredContent"]["handle"].as_str().unwrap().to_string();
        let node = other.map_or(Value::Null, |h| call("postflop_node", json!({"handle": h, "line": ""})));
        drop(stdin);
        child.wait().unwrap();
        (handle, node)
    };
    let (first, _) = run(None);
    let (second, node) = run(Some(&first));
    assert!(first.starts_with("pf1") && second.starts_with("pf1") && first != second, "{first} {second}");
    assert_eq!(node["isError"], true, "{node}");
    assert!(node.to_string().contains("is open"), "{node}");
}
