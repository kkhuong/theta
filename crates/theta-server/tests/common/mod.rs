//! A call to a server of this process, and a spot to ask about.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub fn ask(addr: SocketAddr, method: &str, path: &str, body: &Value) -> (u16, Value) {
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

pub fn river() -> Value {
    json!({"board": "Kh7d2c5s9h", "pot": 6, "stack": 97, "oop_range": "AK,QQ,88", "ip_range": "KQ,JJ,99", "threads": 2,
           "max_iterations": 20, "bets": {"river": {"bet": "75"}}})
}

pub fn with(key: &str, value: Value) -> Value {
    let mut v = river();
    v[key] = value;
    v
}

pub fn wait(addr: SocketAddr, path: &str, busy: &[&str]) -> Value {
    for _ in 0..600 {
        let v = ask(addr, "GET", path, &Value::Null).1;
        if !busy.contains(&v["state"].as_str().unwrap()) {
            return v;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{path} never ended");
}
