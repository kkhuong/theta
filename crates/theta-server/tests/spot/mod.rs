//! A spot to ask a server about, and the end of what it started.

use crate::common::ask;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::time::Duration;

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
