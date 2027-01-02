//! Every `Code` from where its error is made to an answer of the website. The list is a `match` over all of them: a new code has a call here, or a
//! reason why no call gives it, or this does not compile. In a program of its own: the server is confined to a folder, which holds for the process.

use serde_json::{json, Value};
use std::path::Path;
use theta_runtime::fault::Code;
use theta_runtime::stored::mangled::meta;
use theta_runtime::tempdir::TempDir;
use theta_server::http::HttpServer;

mod common;
mod spot;
use common::ask;
use spot::{wait, with};

/// How an answer with a code is had.
enum Shown {
    /// This operation refuses these arguments.
    By(&'static str, Value),
    /// A job of the operation, stopped at once.
    StoppedJob(&'static str, Value),
    /// By nothing a call can do, and why.
    ByNoCall(&'static str),
}

fn nash(more: Value) -> Value {
    let mut v = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn shown(code: Code, dir: &Path) -> Shown {
    use Shown::{By, ByNoCall, StoppedJob};
    let file = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let river = |key: &str, value: Value| By("postflop_solve", with(key, value));
    let load = |name: &str| By("postflop_load", json!({"file": file(name)}));
    match code {
        Code::RangeEmpty => river("oop_range", json!("")),
        Code::RangeText => river("ip_range", json!("KQ,zz")),
        Code::RangeOffBoard => river("oop_range", json!("9h9c")),
        Code::NoDeal => {
            let mut v = with("oop_range", json!("KK"));
            v["ip_range"] = json!("KK");
            By("postflop_solve", v)
        }
        Code::Board => river("board", json!("Kh7dKh")),
        Code::Stacks => river("pot", json!(-1)),
        Code::Blinds => By("nash", nash(json!({"ante": -5}))),
        Code::BetSize => river("bets", json!({"river": {"bet": "abc"}})),
        Code::Rake => river("rake", json!({"fraction": 1.5})),
        Code::Payouts => river("equity", json!({"model": "icm", "payouts": []})),
        Code::Seating => {
            let players = json!([{"stack": 60, "range": "AK"}, {"stack": 60, "range": "QQ"}, {"stack": 60, "range": "88"}]);
            By("postflop_solve_multiway", json!({"board": "Kh7d2c5s9h", "pot": 30, "ante": 0, "equity": {"model": "fgs", "payouts": [50, 30, 20]}, "players": players}))
        }
        Code::FgsDepth => By("nash", nash(json!({"equity": {"model": "fgs", "payouts": [50, 30], "depth": 99}}))),
        Code::Bunching => river("bunching", json!({"folded": [{"seat": "CO", "range": "zz"}]})),
        Code::Memory => river("memory_mb", json!(1)),
        Code::Gpu => {
            // (A variant no kernel has: refused with a card too.)
            let mut v = with("device", json!("gpu_only"));
            v["cfr_variant"] = json!("pcfr+");
            By("postflop_solve", v)
        }
        Code::StorageLock => By("postflop_lock", json!({"handle": "small", "line": "r:0", "frequency": {"action": "c", "frequency": 0.5}})),
        Code::StrategyOnly => By("postflop_resolve", json!({"handle": "alone"})),
        Code::Nodelock => By("postflop_lock", json!({"handle": "whole", "line": "r:0", "frequency": {"action": "c", "frequency": 5}})),
        Code::Model => By("model_get", json!({"name": "nope"})),
        Code::Gone => By("postflop_node", json!({"handle": "nope", "line": "r:0"})),
        Code::FileMissing => load("not-there.theta"),
        Code::FileUnreadable => load("cut.theta"),
        Code::FileKind => By("load", json!({"path": file("whole.theta")})),
        Code::FileVersion => load("later.theta"),
        Code::FileParked => load("tree.cfr"),
        Code::FileSettings => ByNoCall("a .cfr, which is parked before its settings are looked for"),
        Code::FileTree => load("other.theta"),
        Code::FileOutside => By("postflop_load", json!({"file": "/elsewhere/spot.theta"})),
        Code::Stopped => {
            let hand = json!({"stacks": [4000, 4000, 4000, 4000], "engine": "monte_carlo", "tree": {"type": "general"}, "postflop": {"type": "basic"}, "iterations": 1_000_000_000});
            StoppedJob("nash", nash(hand))
        }
        Code::BadRequest => river("capp", json!(1)),
        Code::Value => river("cap", json!(-1)),
        // (Within the folder the server may write to.)
        Code::FileThere => By("hand_histories", json!({"path": file("whole.theta"), "hands": 1, "output": file("later.theta")})),
        Code::BrokeDown => ByNoCall("a solve whose numbers are none: theta-runtime gains.rs has its test"),
        Code::Internal => ByNoCall("a panic: lib.rs has its test"),
    }
}

/// The files and open spots the calls above ask for.
fn prepare(addr: std::net::SocketAddr, dir: &Path) {
    let done = |op: &str, args: &Value| {
        let (status, v) = ask(addr, "POST", &format!("/api/{op}"), args);
        assert_eq!(status, 200, "{op}: {v}");
    };
    let mut spot = with("handle", json!("whole"));
    (spot["save"], spot["ante"]) = (json!(dir.join("whole.theta")), json!(0));
    done("postflop_solve", &spot);
    let mut small = with("handle", json!("small"));
    small["storage"] = json!("16bit");
    done("postflop_solve", &small);
    done("postflop_load", &json!({"file": dir.join("whole.theta"), "contents": "strategy", "handle": "alone"}));
    let whole = std::fs::read(dir.join("whole.theta")).unwrap();
    let put = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
    put("cut.theta", &whole[..whole.len() / 2]);
    put("later.theta", &meta(&whole, |m| m["needs"] = json!(["a thing of tomorrow"])));
    put("other.theta", &meta(&whole, |m| m["fingerprint"] = json!("0".repeat(64))));
    put("tree.cfr", b"");
}

#[test]
fn every_code_reaches_the_answer() {
    let made = TempDir::new("every-code");
    let dir = theta_server::files::confine_to(made.to_path_buf()).unwrap();
    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let addr = server.addr();
    prepare(addr, &dir);
    for &code in Code::ALL {
        let answer = match shown(code, &dir) {
            Shown::By(op, args) => {
                let (status, v) = ask(addr, "POST", &format!("/api/{op}"), &args);
                assert_eq!(status, 400, "{}: {op}: {v}", code.as_str());
                v
            }
            Shown::StoppedJob(op, args) => {
                let job = format!("/api/jobs/{}", ask(addr, "POST", &format!("/api/jobs/{op}"), &args).1["job"]);
                ask(addr, "POST", &format!("{job}/cancel"), &json!({}));
                wait(addr, &job, &["running"])
            }
            Shown::ByNoCall(why) => {
                println!("{}: {why}", code.as_str());
                continue;
            }
        };
        assert_eq!(answer["code"], code.as_str(), "{answer}");
        for k in ["error", "plain", "fix"] {
            assert!(answer[k].as_str().is_some_and(|s| !s.is_empty()), "{}: no {k}: {answer}", code.as_str());
        }
    }
}
