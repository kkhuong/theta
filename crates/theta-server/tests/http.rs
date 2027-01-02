//! The HTTP API and the embedded GUI, over a real socket on a free port.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use theta_server::http::{HttpServer, MAX_BODY_BYTES};

#[path = "common/module_path.rs"]
mod module_path;
use module_path::resolve;

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        assert_eq!(self.header("Content-Type"), Some("application/json"));
        serde_json::from_slice(&self.body).expect("JSON body")
    }

    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).unwrap()
    }
}

fn start() -> HttpServer {
    HttpServer::bind("127.0.0.1:0", false).expect("bind a free port")
}

fn connect(addr: SocketAddr) -> TcpStream {
    let stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .unwrap();
    stream
}

fn read_reply(mut stream: TcpStream) -> Reply {
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("end of headers");
    let head = std::str::from_utf8(&raw[..split]).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .map(|l| l.split_once(": ").unwrap())
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let reply = Reply {
        status,
        headers,
        body: raw[split + 4..].to_vec(),
    };
    let length: usize = reply
        .header("Content-Length")
        .expect("Content-Length")
        .parse()
        .unwrap();
    assert!(
        reply.body.len() == length || reply.body.is_empty(),
        "body does not match Content-Length"
    );
    reply
}

fn send(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) -> Reply {
    let mut stream = connect(addr);
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in extra_headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    read_reply(stream)
}

/// `value` after a trip through JSON text, as a client sees it.
fn reparsed(value: &Value) -> Value {
    serde_json::from_str(&value.to_string()).unwrap()
}

fn get(addr: SocketAddr, path: &str) -> Reply {
    send(addr, "GET", path, &[], b"")
}

fn post(addr: SocketAddr, path: &str, body: &Value) -> Reply {
    send(
        addr,
        "POST",
        path,
        &[("Content-Type", "application/json")],
        body.to_string().as_bytes(),
    )
}

/// The module paths a script imports: `import .. from './x.js'`, `} from './x.js'`,
/// `export { .. } from './x.js'` and `import('./x.js')` (the pages load lazily).
fn imports_of(script: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in script.lines() {
        let line = line.trim();
        if let Some((_, rest)) = line.split_once(" from '") {
            if line.starts_with("import ")
                || line.starts_with("} from ")
                || line.starts_with("export ")
            {
                found.push(rest.split('\'').next().unwrap().to_string());
            }
        }
        let mut rest = line;
        while let Some(at) = rest.find("import('.") {
            let tail = &rest[at + "import('".len()..];
            let spec = tail.split('\'').next().unwrap();
            if spec.ends_with(".js") {
                found.push(spec.to_string());
            }
            rest = tail;
        }
    }
    found
}

/// The addresses a module makes from its own (`new URL('../../api/server', import.meta.url)`): one moved to another folder asks at another.
fn addresses_of(script: &str) -> Vec<&str> {
    let found = script.split("new URL('").skip(1);
    found
        .filter_map(|rest| rest.split_once("', import.meta.url)"))
        .map(|(address, _)| address)
        .filter(|address| !address.contains('\''))
        .collect()
}

#[test]
fn serves_the_app_and_every_module_it_imports() {
    let server = start();
    let addr = server.addr();

    let page = get(addr, "/app/");
    assert_eq!(page.status, 200);
    assert_eq!(
        page.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    assert!(page.text().starts_with("<!doctype html>"));
    assert!(page.header("Content-Security-Policy").is_some());
    assert_eq!(get(addr, "/app/index.html").body, page.body);
    assert_eq!(get(addr, "/no-such-dir/").status, 404);

    // Every stylesheet and classic script the page links, and the favicon.
    for piece in page.text().split(['"', '\'']) {
        let wanted = if piece.ends_with(".css") || piece.ends_with(".js") || piece.ends_with(".svg")
        {
            resolve("/app/index.html", piece)
        } else {
            continue;
        };
        let reply = get(addr, &wanted);
        assert_eq!(reply.status, 200, "{wanted}");
        let expected = match wanted.rsplit('.').next().unwrap() {
            "css" => "text/css; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            _ => "image/svg+xml",
        };
        assert_eq!(reply.header("Content-Type"), Some(expected), "{wanted}");
        assert!(!reply.body.is_empty(), "{wanted}");
    }

    // Every module reachable from main.js, the pages it loads lazily included.
    let mut todo = vec!["/app/js/main.js".to_string()];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(path) = todo.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let reply = get(addr, &path);
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(
            reply.header("Content-Type"),
            Some("text/javascript; charset=utf-8"),
            "{path}"
        );
        for spec in imports_of(reply.text()) {
            todo.push(resolve(&path, &spec));
        }
        for address in addresses_of(reply.text()) {
            let asked = resolve(&path, address);
            assert!(
                ["/", "/api", "/api/server"].contains(&asked.as_str()),
                "{path} asks the server at {asked} ({address})"
            );
        }
    }
    assert!(
        seen.len() > 40,
        "main.js reaches the app's modules: {seen:?}"
    );
    for page in [
        "preflop", "postflop", "editor", "play", "myhands", "models", "tools", "library",
        "importer", "help", "api",
    ] {
        assert!(
            seen.contains(&format!("/app/js/{page}.js")),
            "{page}.js is reached: {seen:?}"
        );
    }
    assert!(
        seen.iter().all(|p| p.starts_with("/app/js/")),
        "the app uses only its own modules: {seen:?}"
    );
}

#[test]
fn serves_the_gui() {
    let server = start();
    let addr = server.addr();

    // "/" is the app; the pages of the interfaces it replaced lead to the matching page of the app.
    for (path, to) in [
        ("/", "/app/"),
        ("/index.html", "/app/"),
        ("/?classic", "/app/"),
        ("/app", "/app/"),
        ("/studio/", "/app/#/preflop"),
        ("/studio/index.html", "/app/#/preflop"),
        ("/lab/", "/app/"),
        ("/postflop/", "/app/#/postflop"),
    ] {
        let reply = get(addr, path);
        assert_eq!(reply.status, 302, "{path}");
        assert_eq!(reply.header("Location"), Some(to), "{path}");
    }
    let head = send(addr, "HEAD", "/", &[], b"");
    assert_eq!(head.status, 302);
    assert!(head.body.is_empty());
    assert_eq!(send(addr, "POST", "/", &[], b"").status, 405);

    // The older interfaces' files are gone.
    for path in [
        "/js/main.js",
        "/js/api.js",
        "/style.css",
        "/js/ui-choice.js",
    ] {
        assert_eq!(get(addr, path).status, 404, "{path}");
    }
    assert_eq!(
        get(addr, "/favicon.svg").header("Content-Type"),
        Some("image/svg+xml")
    );
    let ico = get(addr, "/favicon.ico");
    assert_eq!(ico.header("Content-Type"), Some("image/x-icon"));
    assert!(ico.body.starts_with(&[0, 0, 1, 0]), "an ICO file");

    let missing = get(addr, "/no-such-file.js");
    assert_eq!(missing.status, 404);
    assert!(missing.json()["error"].is_string());
    assert_eq!(get(addr, "/../Cargo.toml").status, 404);
}

#[test]
fn shows_one_operation_or_one_argument() {
    let server = start();
    let operation = get(server.addr(), "/api/operations/icm").json();
    assert_eq!(operation["result"]["name"], "icm");
    assert!(operation["text"].as_str().unwrap().contains("payouts (array of number, required)"));
    let argument = get(server.addr(), "/api/operations/nash.equity.bounty").json();
    assert!(argument["result"]["schema"].is_object());
    assert_eq!(get(server.addr(), "/api/operations/nash.equty").status, 404);
    assert_eq!(post(server.addr(), "/api/operations/icm", &json!({})).status, 405);
}

#[test]
fn lists_the_operations_of_the_api_crate() {
    let server = start();
    let reply = get(server.addr(), "/api/operations");
    assert_eq!(reply.status, 200);
    let listed = reply.json();
    let listed = listed["operations"].as_array().unwrap();
    let expected = theta_api::operations();
    assert_eq!(listed.len(), expected.len());
    for (got, want) in listed.iter().zip(expected) {
        assert_eq!(got["name"], want.name);
        assert_eq!(got["description"], want.description);
        assert_eq!(got["input_schema"], want.input_schema);
    }
    let wrong_method = post(server.addr(), "/api/operations", &json!({}));
    assert_eq!(wrong_method.status, 405);
    assert_eq!(wrong_method.header("Allow"), Some("GET, HEAD"));
}

#[test]
fn runs_operations() {
    let server = start();
    let addr = server.addr();

    let range = post(addr, "/api/range", &json!({"range": "AA, AKs"}));
    assert_eq!(range.status, 200);
    let range = range.json();
    assert!((range["result"]["combos"].as_f64().unwrap() - 10.0).abs() < 1e-4);
    assert_eq!(range["result"]["notation"], "AA, AKs");
    assert!(range["text"].as_str().unwrap().contains("10 combos"));

    let icm = post(
        addr,
        "/api/icm",
        &json!({"stacks": [5000, 3000, 2000], "payouts": [50, 30, 20]}),
    )
    .json();
    let total: f64 = icm["result"]["equities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e.as_f64().unwrap())
        .sum();
    assert!((total - 100.0).abs() < 1e-9);

    // The same answer as calling the API crate directly: the server adds nothing.
    let args = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20, "full": true});
    let nash = post(addr, "/api/nash", &args);
    assert_eq!(nash.status, 200);
    let nash = nash.json();
    let direct = theta_api::call("nash", &args).unwrap();
    // Compared as text: parsing a float back can differ from the original in the last bit.
    assert_eq!(
        nash["result"].to_string(),
        reparsed(&direct.json).to_string()
    );
    assert_eq!(nash["text"], direct.text);
    assert_eq!(
        nash["result"]["nodes"][0]["actions"][1]["strategy"]
            .as_array()
            .unwrap()
            .len(),
        169
    );
}

/// However it is asked for, a sampled solve that stops by itself is the one of a call for as many hands: a plain request, a job somebody watches, and a hand kept
/// in memory as the app does. (On one thread: several never deal alike.)
#[test]
fn a_solve_that_stops_by_itself_is_the_one_asked_for_as_many_hands() {
    let server = start();
    let addr = server.addr();
    let hand = |more: Value| {
        let mut args = json!({"stacks": [1000, 1000], "small_blind": 50, "big_blind": 100, "ante": 0, "engine": "monte_carlo", "threads": 1, "cache": false});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    let until_idle = |path: String, busy: &[&str]| loop {
        let status = get(addr, &path).json();
        if !busy.iter().any(|b| status["state"] == *b) {
            break status;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let asked = || theta_api::call("nash", &hand(json!({"iterations": theta_preflop::mc::settled::MIN_DEALS}))).unwrap().json;
    let plain = || post(addr, "/api/nash", &hand(json!({}))).json()["result"].clone();
    let watched = || {
        let job = post(addr, "/api/jobs/nash", &hand(json!({}))).json()["job"].as_u64().unwrap();
        until_idle(format!("/api/jobs/{job}"), &["running"])["result"].clone()
    };
    let in_memory = || {
        let mut built = hand(json!({"iterations": 0}));
        built.as_object_mut().unwrap().remove("cache");
        let made = post(addr, "/api/live", &built);
        let id = made.json()["session"].as_str().unwrap_or_else(|| panic!("{}", made.text())).to_string();
        until_idle(format!("/api/live/{id}"), &["building", "running"]);
        let run = post(addr, &format!("/api/live/{id}/run"), &json!({"until_settled": true, "threads": 1, "wait": true}));
        assert_eq!(run.status, 200, "{}", run.text());
        run.json()["result"].clone()
    };
    let [asked, plain, watched, in_memory] = std::thread::scope(|s| {
        let ways: [Box<dyn Fn() -> Value + Send>; 4] = [Box::new(asked), Box::new(plain), Box::new(watched), Box::new(in_memory)];
        ways.map(|way| s.spawn(way)).map(|way| way.join().unwrap())
    });
    let asked = reparsed(&asked);
    assert_eq!(asked["quality"]["settled"]["settled"], true);
    for (way, answer) in [("plain", plain), ("a job", watched), ("in memory", in_memory)] {
        for part in ["nodes", "ev", "quality"] {
            assert_eq!(answer[part].to_string(), asked[part].to_string(), "{way}: {part}");
        }
    }
}

/// A long calculation as a job: started, watched, stopped, forgotten.
#[test]
fn jobs_report_progress_and_can_be_cancelled() {
    let server = start();
    let addr = server.addr();
    let args = json!({
        "stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 2,
        "iterations": 4_000_000_000u64, "target_ci": 0.0001,
    });
    let started = post(addr, "/api/jobs/nash", &args);
    assert_eq!(started.status, 202);
    let job = started.json()["job"].as_u64().unwrap();
    let path = format!("/api/jobs/{job}");

    let begun = std::time::Instant::now();
    let wait_for = |wanted: &dyn Fn(&Value) -> bool| loop {
        let reply = get(addr, &path);
        assert_eq!(reply.status, 200);
        let status = reply.json();
        if wanted(&status) {
            break status;
        }
        assert!(begun.elapsed().as_secs() < 120, "{status}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let running = wait_for(&|s| s["progress"]["deals"].as_u64().is_some_and(|d| d > 0));
    assert_eq!(running["state"], "running");
    assert_eq!(running["operation"], "nash");
    assert_eq!(running["progress"]["target_ci"], 0.0001);
    assert!(running["progress"]["status"]
        .as_str()
        .unwrap()
        .starts_with("CI: "));

    // Stopping is a POST, refused from another site like every other one.
    let cancel = format!("{path}/cancel");
    assert_eq!(
        send(
            addr,
            "POST",
            &cancel,
            &[("Origin", "http://evil.example")],
            b""
        )
        .status,
        403
    );
    assert_eq!(get(addr, &cancel).status, 405);
    let stopping = send(addr, "POST", &cancel, &[], b"");
    assert_eq!(stopping.status, 200);
    assert_eq!(stopping.json(), json!({"job": job, "cancelling": true}));
    let done = wait_for(&|s| s["state"] != "running");
    assert_eq!(done["state"], "done");
    assert_eq!(done["result"]["cancelled"], true);
    assert!(done["result"]["iterations"].as_u64().unwrap() > 0);
    assert!(done["text"].is_string());

    assert_eq!(send(addr, "DELETE", &path, &[], b"").status, 200);
    assert_eq!(get(addr, &path).status, 404);
    assert_eq!(send(addr, "DELETE", &path, &[], b"").status, 404);
    assert_eq!(send(addr, "POST", &cancel, &[], b"").status, 404);

    // What cannot be started.
    assert_eq!(
        post(addr, "/api/jobs/no_such_operation", &json!({})).status,
        404
    );
    assert_eq!(get(addr, "/api/jobs/nash").status, 405);
    assert_eq!(
        send(addr, "POST", "/api/jobs/nash", &[], b"{not json").status,
        400
    );
    // Refused arguments show when the job is asked for.
    let bad = post(addr, "/api/jobs/icm", &json!({"stacks": "many"})).json()["job"]
        .as_u64()
        .unwrap();
    let begun = std::time::Instant::now();
    loop {
        let status = get(addr, &format!("/api/jobs/{bad}")).json();
        if status["state"] == "failed" {
            assert_eq!(status["error"], "stacks must be a list, not the text \"many\"");
            break;
        }
        assert!(begun.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A plain call is on the list of what runs while its caller waits, with what it was asked, and stops when the caller goes away: a program with a time
/// limit of its own left a solve on every core that nobody could see or stop.
#[test]
fn a_plain_call_is_listed_and_ends_with_its_caller() {
    let server = start();
    let addr = server.addr();
    // (Other tests of this program have work of their own on the list.)
    let pot = 4321;
    let solve = json!({"board": "KcQd7h4s2c", "pot": pot, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ", "ante": 0, "accuracy": 0,
        "max_iterations": 2_000_000_000u64, "cache": false});
    let mine = || {
        let all = get(addr, "/api/jobs").json();
        let of = |job: &Value| get(addr, &format!("/api/jobs/{}/arguments", job["id"])).json();
        all["jobs"].as_array().unwrap().iter().find(|j| j["kind"] == "job" && j["operation"] == "postflop_solve" && of(j)["arguments"]["pot"] == pot).cloned()
    };
    let wait_for = |what: &str, done: &dyn Fn() -> bool| {
        let started = std::time::Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(50));
        }
        started.elapsed()
    };
    let body = solve.to_string();
    let mut caller = connect(addr);
    write!(caller, "POST /api/postflop_solve HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    wait_for("the call is not on the list", &|| mine().is_some_and(|j| j["progress"]["fraction"].is_number()));
    let job = mine().unwrap();
    assert_eq!((&job["state"], &job["caller_waits"], &job["about"]), (&json!("running"), &json!(true), &json!("KcQd7h4s2c")));
    assert!(job["started"].as_u64().unwrap() > 1_700_000_000_000, "{job}");
    drop(caller);
    let took = wait_for("the solve goes on without its caller", &|| mine().is_none());
    assert!(took < Duration::from_secs(20), "{took:?}");

    // One that closed only its sending side reads on: a part is no answer to it.
    let mut half = connect(addr);
    write!(half, "POST /api/postflop_solve HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    wait_for("the call is not on the list", &|| mine().is_some_and(|j| j["progress"]["fraction"].is_number()));
    half.shutdown(std::net::Shutdown::Write).unwrap();
    let reply = read_reply(half);
    assert_eq!(reply.status, 400);
    assert!(reply.text().contains("your side of the connection was closed"), "{}", reply.text());

    // A job is on it too, and stays when it is over.
    let id = post(addr, "/api/jobs/range", &json!({"range": "AA"})).json()["job"].clone();
    let listed = || get(addr, "/api/jobs").json()["jobs"].as_array().unwrap().iter().find(|j| j["kind"] == "job" && j["id"] == id).cloned().expect("the job is listed");
    wait_for("the job does not end", &|| listed()["state"] == "done");
    assert_eq!((&listed()["caller_waits"], listed().get("result")), (&json!(false), None));
    assert_eq!(get(addr, &format!("/api/jobs/{id}/arguments")).json(), json!({"operation": "range", "arguments": {"range": "AA"}}));
    assert_eq!(get(addr, "/api/jobs/999999999/arguments").status, 404);

    // So are a live hand and a flop report.
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 2});
    let session = post(addr, "/api/live", &hand).json()["session"].clone();
    let asked = json!({"spot": {"pot": 10, "stack": 20, "ante": 0, "oop_range": "AA", "ip_range": "QQ", "max_iterations": 2}, "flops": ["Ks7d2c"]});
    let report = post(addr, "/api/report_queue", &json!({"action": "add", "args": asked})).json()["result"]["id"].clone();
    let state = |kind: &str, id: &Value| {
        let all = get(addr, "/api/jobs").json();
        all["jobs"].as_array().unwrap().iter().find(|j| j["kind"] == kind && j["id"] == *id).map(|j| j["state"].as_str().unwrap().to_string()).expect(kind)
    };
    wait_for("the hand is not solved", &|| state("live", &session) == "idle");
    wait_for("the report does not end", &|| state("report", &report) == "done");
    assert_eq!(get(addr, &format!("/api/live/{}/arguments", session.as_str().unwrap())).json(), json!({"operation": "nash", "arguments": hand}));
    assert_eq!(post(addr, "/api/report_queue", &json!({"action": "arguments", "id": report})).json()["result"], json!({"operation": "postflop_report", "arguments": asked}));
}

/// A job that is stopped before it has anything to show (while its tree is built, the equity
/// tables are made or a file is read) reports that phase and then fails with the one error
/// that says so.
#[test]
fn jobs_can_be_cancelled_while_they_build() {
    let server = start();
    let addr = server.addr();
    const STOPPED: &str = "stopped before there was a result";
    let wait_for = |path: &str, wanted: &dyn Fn(&Value) -> bool| {
        let begun = std::time::Instant::now();
        loop {
            let status = get(addr, path).json();
            if wanted(&status) {
                break status;
            }
            assert!(begun.elapsed().as_secs() < 300, "{status}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // Stops the job as soon as it reports the phase; returns the report and how the job ended.
    let stop_in = |operation: &str, args: &Value, phase: &str| {
        let job = post(addr, &format!("/api/jobs/{operation}"), args).json()["job"]
            .as_u64()
            .unwrap();
        let path = format!("/api/jobs/{job}");
        let reported = wait_for(&path, &|s| {
            s["progress"]["phase"] == phase || s["state"] != "running"
        });
        assert_eq!(
            reported["state"], "running",
            "{operation} was over before it reported \"{phase}\": {reported}"
        );
        assert_eq!(
            send(addr, "POST", &format!("{path}/cancel"), &[], b"").status,
            200
        );
        let stopped = std::time::Instant::now();
        let ended = wait_for(&path, &|s| s["state"] != "running");
        assert!(
            stopped.elapsed().as_secs() < 60,
            "took {:?} to stop",
            stopped.elapsed()
        );
        assert_eq!(send(addr, "DELETE", &path, &[], b"").status, 200);
        (reported["progress"].clone(), ended)
    };

    // The tree of the enumerated engine with a tournament of 160 players behind it: every end
    // node is valued under that model while the tree is built, which takes seconds.
    let others: Vec<u32> = (0..150).map(|i| 3000 + 37 * i).collect();
    let tournament = json!({
        "stacks": [4000, 4100, 4200, 4300, 4400, 4500, 4600, 4700, 4800], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular",
        "equity": {"model": "mtt_icm", "payouts": [30, 20, 15, 10, 8, 6, 4, 3, 2, 1, 1], "other_stacks": others},
        "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "all-in", "all-in", "all-in"], "allowed_flats_per_raise": [1, 0, 0, 0, 0]},
        "iterations": 5,
    });
    let (progress, ended) = stop_in("nash", &tournament, "tree");
    assert_eq!(
        (
            &progress["status"],
            &progress["building"],
            &progress["deals"]
        ),
        (&json!("Building the tree"), &json!(true), &json!(0))
    );
    assert_eq!(
        (&ended["state"], &ended["error"]),
        (&json!("failed"), &json!(STOPPED))
    );
    assert!(ended.get("result").is_none());

    // The equity tables of the enumerated engine: ten players, 15,000 nodes.
    let tables = json!({
        "stacks": [6000, 6100, 6200, 6300, 6400, 6500, 6600, 6700, 6800, 6900], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular",
        "equity": {"model": "icm", "payouts": [50, 30, 20]},
        "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "3x", "2.5x", "all-in"], "allowed_flats_per_raise": [2, 1, 1, 0, 0]},
        "iterations": 5,
    });
    let (progress, ended) = stop_in("nash", &tables, "equities");
    assert_eq!(progress["status"], "Calculating the equity tables");
    assert_eq!(
        (&ended["state"], &ended["error"]),
        (&json!("failed"), &json!(STOPPED))
    );

    // A saved hand of 30,000 decisions: read, built and then shown, which is what takes long.
    let td = theta_runtime::tempdir::TempDir::new("http-cancel");
    let file = td.join("cancel.hrcz");
    let large = json!({
        "stacks": [20000, 20000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "iterations": 0,
        "tree": {"type": "general"}, "abstraction": "classes", "save": file.to_str().unwrap(),
        "postflop": {"type": "general", "postflop_flop_bet": ["33%, 66%", "66%"], "postflop_turn_bet": ["66%", "66%"], "postflop_river_bet": ["66%", "66%"]},
    });
    // Built to be saved, and given up once the file is written and the result is being made.
    let (progress, ended) = stop_in("nash", &large, "results");
    assert_eq!(progress["status"], "Preparing the results");
    assert_eq!(
        (&ended["state"], &ended["error"]),
        (&json!("failed"), &json!(STOPPED))
    );
    assert!(file.exists());
    let load = json!({"path": file.to_str().unwrap()});
    for phase in ["tree", "results"] {
        let (_, ended) = stop_in("load", &load, phase);
        assert_eq!(ended["state"], "failed", "load stopped at {phase}");
        assert!(ended["error"].as_str().unwrap().ends_with(STOPPED));
    }
    // Stopped at once: whichever phase it is in, it ends without a result.
    let job = post(addr, "/api/jobs/load", &load).json()["job"]
        .as_u64()
        .unwrap();
    let path = format!("/api/jobs/{job}");
    assert_eq!(
        send(addr, "POST", &format!("{path}/cancel"), &[], b"").status,
        200
    );
    let ended = wait_for(&path, &|s| s["state"] != "running");
    assert_eq!(ended["state"], "failed");
    assert!(
        ended["error"].as_str().unwrap().ends_with(STOPPED),
        "{ended}"
    );
    assert!(
        ["loading", "tree", "results"].contains(&ended["progress"]["phase"].as_str().unwrap()),
        "{ended}"
    );
}

/// A job of the enumerated engine reports each iteration and stops when asked, keeping what it has.
#[test]
fn enumerated_jobs_report_iterations_and_can_be_cancelled() {
    let server = start();
    let addr = server.addr();
    let args = json!({
        "stacks": [1500, 1500, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "enumerated",
        "iterations": 50_000_000u64,
    });
    let job = post(addr, "/api/jobs/nash", &args).json()["job"]
        .as_u64()
        .unwrap();
    let path = format!("/api/jobs/{job}");
    let begun = std::time::Instant::now();
    let wait_for = |wanted: &dyn Fn(&Value) -> bool| loop {
        let status = get(addr, &path).json();
        if wanted(&status) {
            break status;
        }
        assert!(begun.elapsed().as_secs() < 120, "{status}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let running = wait_for(&|s| s["progress"]["iteration"].as_u64().is_some_and(|i| i > 1));
    assert_eq!(running["state"], "running");
    let progress = &running["progress"];
    assert_eq!(progress["phase"], "enumerated");
    assert_eq!(progress["total"], 50_000_000u64);
    let iteration = progress["iteration"].as_u64().unwrap();
    assert_eq!(
        progress["status"],
        format!("Iteration {iteration}/50000000")
    );
    assert!(progress["fraction"].as_f64().unwrap() > 0.0);
    // HRC's "Max. Exploit" while it runs, and no step: this is the first run.
    assert!(
        progress["max_exploit"].as_f64().is_some_and(|x| x >= 0.0),
        "{progress}"
    );
    assert!(progress["step"].is_null());

    assert_eq!(
        send(addr, "POST", &format!("{path}/cancel"), &[], b"").status,
        200
    );
    let done = wait_for(&|s| s["state"] != "running");
    assert_eq!(done["state"], "done");
    assert_eq!(done["result"]["cancelled"], true);
    let iterations = done["result"]["iterations"].as_u64().unwrap();
    assert!(
        iterations >= iteration && iterations < 50_000_000,
        "{iterations}"
    );
    assert!(done["result"]["nodes"]
        .as_array()
        .is_some_and(|n| !n.is_empty()));
    assert_eq!(send(addr, "DELETE", &path, &[], b"").status, 200);

    // A run that continues another (an `iterate` step) is reported and stopped the same way.
    let args = json!({
        "stacks": [1500, 1500, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "enumerated", "iterations": 3,
        "steps": [{"iterate": {"iterations": 50_000_000u64}}],
    });
    let job = post(addr, "/api/jobs/nash", &args).json()["job"]
        .as_u64()
        .unwrap();
    let path = format!("/api/jobs/{job}");
    let wait_for = |wanted: &dyn Fn(&Value) -> bool| loop {
        let status = get(addr, &path).json();
        if wanted(&status) {
            break status;
        }
        assert!(begun.elapsed().as_secs() < 120, "{status}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let running = wait_for(&|s| {
        s["progress"]["step"] == 0 && s["progress"]["iteration"].as_u64().is_some_and(|i| i > 1)
    });
    assert_eq!(running["progress"]["total"], 50_000_000u64);
    assert_eq!(
        send(addr, "POST", &format!("{path}/cancel"), &[], b"").status,
        200
    );
    let done = wait_for(&|s| s["state"] != "running");
    assert_eq!(done["result"]["cancelled"], true);
    let iterations = done["result"]["iterations"].as_u64().unwrap();
    assert!(iterations > 3 && iterations < 50_000_000, "{iterations}");
    // The last report says how many iterations of the step were done.
    assert_eq!(
        done["progress"]["iteration"].as_u64().unwrap() + 3,
        iterations
    );
    assert_eq!(send(addr, "DELETE", &path, &[], b"").status, 200);

    // Without a job the same call is not marked.
    let plain = post(
        addr,
        "/api/nash",
        &json!({"stacks": [1500, 1500], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 5}),
    );
    assert_eq!(plain.status, 200);
    assert!(plain.json()["result"].get("cancelled").is_none());
}

fn query(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The file endpoints behind the GUI's file dialogs.
#[test]
fn file_endpoints_list_read_and_write() {
    let server = start();
    let addr = server.addr();
    let dir = theta_runtime::tempdir::TempDir::new("server-fs");
    std::fs::create_dir_all(dir.join("sub dir")).unwrap();
    std::fs::write(dir.join("b hand.hrcz"), b"abc").unwrap();
    std::fs::write(dir.join("A.json"), b"{}").unwrap();
    std::fs::write(dir.join(".hidden"), b"").unwrap();
    let at = |name: &str| query(&dir.join(name).to_string_lossy());

    let info = get(addr, "/api/fs/info").json();
    for key in ["workspace", "work", "open", "separator"] {
        assert!(info[key].is_string(), "{key}");
    }
    for key in ["work", "open"] {
        assert!(std::path::Path::new(info[key].as_str().unwrap()).is_dir(), "{key}: the pages save into it");
    }

    // Directories first, then names without regard to case; hidden files on request.
    let listing = get(addr, &format!("/api/fs/list?path={}", at(""))).json();
    let names: Vec<&str> = listing["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["sub dir", "A.json", "b hand.hrcz"]);
    assert_eq!(listing["entries"][0]["dir"], true);
    assert_eq!(listing["entries"][0]["size"], Value::Null);
    assert_eq!(listing["entries"][2]["size"], 3);
    assert!(listing["entries"][2]["modified"].as_u64().unwrap() > 1_600_000_000);
    assert!(listing["entries"][2]["path"]
        .as_str()
        .unwrap()
        .ends_with("b hand.hrcz"));
    assert!(listing["parent"].is_string());
    let hidden = get(addr, &format!("/api/fs/list?path={}&hidden=1", at(""))).json();
    assert_eq!(hidden["entries"].as_array().unwrap().len(), 4);
    assert_eq!(
        get(addr, &format!("/api/fs/list?path={}", at("nowhere"))).status,
        404
    );
    assert_eq!(
        get(addr, "/api/fs/list").status,
        200,
        "without a path: the workspace"
    );

    let stat = get(addr, &format!("/api/fs/stat?path={}", at("b hand.hrcz"))).json();
    assert_eq!(
        (
            stat["exists"].clone(),
            stat["dir"].clone(),
            stat["size"].clone()
        ),
        (json!(true), json!(false), json!(3))
    );
    assert_eq!(
        get(addr, &format!("/api/fs/stat?path={}", at("sub dir"))).json()["dir"],
        true
    );
    assert_eq!(
        get(addr, &format!("/api/fs/stat?path={}", at("nothing"))).json()["exists"],
        false
    );
    assert_eq!(get(addr, "/api/fs/stat").status, 400);

    // A download is an attachment under the file's name.
    let file = get(
        addr,
        &format!("/api/fs/download?path={}", at("b hand.hrcz")),
    );
    assert_eq!(file.status, 200);
    assert_eq!(file.body, b"abc");
    assert_eq!(
        file.header("Content-Type"),
        Some("application/octet-stream")
    );
    let disposition = file.header("Content-Disposition").unwrap();
    assert!(
        disposition.contains("filename=\"b hand.hrcz\"")
            && disposition.contains("filename*=UTF-8''b%20hand.hrcz"),
        "{disposition}"
    );
    assert_eq!(
        get(addr, &format!("/api/fs/download?path={}", at("nothing"))).status,
        404
    );

    // Writing a file at a path: an existing one only with overwrite.
    let target = format!("/api/fs/upload?path={}", at("sub dir/new.json"));
    let written = send(addr, "POST", &target, &[], b"{\"a\":1}");
    assert_eq!(written.status, 200);
    assert_eq!(written.json()["size"], 7);
    assert_eq!(
        std::fs::read(dir.join("sub dir/new.json")).unwrap(),
        b"{\"a\":1}"
    );
    assert_eq!(send(addr, "POST", &target, &[], b"x").status, 409);
    // A "name" next to the "path" did not make the overwrite check skip.
    assert_eq!(
        send(
            addr,
            "POST",
            &format!("{target}&name=other.json"),
            &[],
            b"y"
        )
        .status,
        409
    );
    assert_eq!(
        std::fs::read(dir.join("sub dir/new.json")).unwrap(),
        b"{\"a\":1}"
    );
    assert_eq!(
        send(addr, "POST", &format!("{target}&overwrite=1"), &[], b"x").status,
        200
    );
    assert_eq!(std::fs::read(dir.join("sub dir/new.json")).unwrap(), b"x");
    assert_eq!(
        send(
            addr,
            "POST",
            &format!("/api/fs/upload?path={}", at("sub dir")),
            &[],
            b"x"
        )
        .status,
        400
    );
    assert_eq!(send(addr, "POST", "/api/fs/upload", &[], b"x").status, 400);
    // A body larger than an operation's arguments may be is accepted here, and only here.
    let big = vec![b'x'; MAX_BODY_BYTES + 1];
    assert_eq!(
        send(
            addr,
            "POST",
            &format!("/api/fs/upload?path={}&overwrite=1", at("big.bin")),
            &[],
            &big
        )
        .status,
        200
    );
    assert_eq!(
        std::fs::metadata(dir.join("big.bin")).unwrap().len(),
        big.len() as u64
    );
    assert_eq!(send(addr, "POST", "/api/fs/mkdir", &[], &big).status, 413);

    // An upload by name goes into the work directory, never over an earlier one, never out of it.
    let name = format!("pie-test-{}.hrcz", std::process::id());
    let first = send(
        addr,
        "POST",
        &format!("/api/fs/upload?name=..%2F..%2F{name}"),
        &[],
        b"one",
    )
    .json();
    let second = send(
        addr,
        "POST",
        &format!("/api/fs/upload?name={name}"),
        &[],
        b"two",
    )
    .json();
    let (first, second) = (
        first["path"].as_str().unwrap().to_string(),
        second["path"].as_str().unwrap().to_string(),
    );
    let uploads = std::path::Path::new(info["work"].as_str().unwrap()).join("uploads");
    assert_eq!(std::path::Path::new(&first), uploads.join(&name));
    assert_ne!(first, second);
    assert_eq!(std::fs::read(&first).unwrap(), b"one");
    assert_eq!(std::fs::read(&second).unwrap(), b"two");

    // Only files of the work directory are removed.
    for path in [&first, &second] {
        assert_eq!(
            post(addr, "/api/fs/remove", &json!({"path": path})).json()["removed"],
            true
        );
        assert!(!std::path::Path::new(path).exists());
    }
    assert_eq!(
        post(addr, "/api/fs/remove", &json!({"path": first})).json()["removed"],
        false
    );
    assert_eq!(
        post(addr, "/api/fs/remove", &json!({"path": dir.join("A.json")})).status,
        403
    );
    assert!(dir.join("A.json").exists());
    assert_eq!(post(addr, "/api/fs/remove", &json!({})).status, 400);

    let made = post(addr, "/api/fs/mkdir", &json!({"path": dir.join("x/y")}));
    assert_eq!(made.status, 200);
    assert!(dir.join("x/y").is_dir());

    // Methods, unknown names, and writes from another site.
    assert_eq!(send(addr, "POST", "/api/fs/info", &[], b"").status, 405);
    assert_eq!(get(addr, "/api/fs/mkdir").status, 405);
    assert_eq!(get(addr, "/api/fs/nothing").status, 404);
    let foreign = send(
        addr,
        "POST",
        &format!("{target}&overwrite=1"),
        &[("Origin", "http://evil.example")],
        b"y",
    );
    assert_eq!(foreign.status, 403);
    assert_eq!(std::fs::read(dir.join("sub dir/new.json")).unwrap(), b"x");
}

/// Open, save, rename and duplicate as the GUI does them: through the operations, on files.
#[test]
fn hands_are_saved_loaded_renamed_and_duplicated() {
    let server = start();
    let addr = server.addr();
    let dir = theta_runtime::tempdir::TempDir::new("server-hand-test");
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let ok = |operation: &str, args: Value| {
        let reply = post(addr, &format!("/api/{operation}"), &args);
        assert_eq!(reply.status, 200, "{operation}: {}", reply.text());
        reply.json()["result"].clone()
    };

    // The wizard's Finish: the tree without sampling, kept in a file.
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1});
    let mut build = hand.clone();
    build["iterations"] = json!(0);
    build["save"] = json!(path("work.hrcz"));
    let built = ok("nash", build);
    assert!(built["nodes"].as_array().is_some_and(|n| !n.is_empty()));
    // A run continues the file.
    let more = ok(
        "load",
        json!({"path": path("work.hrcz"), "iterations": 50_000, "threads": 1, "save": path("work.hrcz")}),
    );
    assert_eq!(more["nodes"][0]["visits"], 50_000);
    // Save As: a complete save is a copy; a viewer save and a hand config are written from it.
    ok(
        "duplicate_hand",
        json!({"path": path("work.hrcz"), "to": path("saved.hrcz"), "overwrite": true}),
    );
    ok(
        "load",
        json!({"path": path("saved.hrcz"), "save_viewer": path("view.hrcv")}),
    );
    let config = ok("hand_config", json!({"path": path("saved.hrcz")}));
    assert_eq!(config["nash"]["stacks"], json!([1000.0, 1000.0]));
    ok(
        "hand_config",
        json!({"nash": config["nash"], "save": path("config.json")}),
    );
    assert_eq!(
        ok("hand_config", json!({"path": path("config.json")}))["nash"]["big_blind"],
        config["nash"]["big_blind"]
    );
    assert_eq!(
        ok("load", json!({"path": path("view.hrcv")}))["viewer"],
        true
    );
    // Rename keeps folder and extension.
    let renamed = ok(
        "rename_hand",
        json!({"path": path("saved.hrcz"), "name": "other name"}),
    );
    assert_eq!(renamed["path"], path("other name.hrcz"));
    assert!(!dir.join("saved.hrcz").exists());
    assert_eq!(
        ok("load", json!({"path": path("other name.hrcz")}))["nodes"][0]["visits"],
        50_000
    );
}

#[test]
fn reports_errors_as_json() {
    let server = start();
    let addr = server.addr();
    let error = |reply: &Reply| {
        reply.json()["error"]
            .as_str()
            .expect("error message")
            .to_string()
    };

    let unknown = post(addr, "/api/nope", &json!({}));
    assert_eq!(unknown.status, 404);
    assert!(error(&unknown).contains("unknown operation \"nope\""));

    let not_json = send(addr, "POST", "/api/range", &[], b"{range: AA");
    assert_eq!(not_json.status, 400);
    assert!(error(&not_json).contains("not valid JSON"));

    let missing = post(addr, "/api/range", &json!({}));
    assert_eq!(missing.status, 400);
    assert!(error(&missing).contains("missing field `range`"));
    // No body at all is the same as no arguments.
    assert_eq!(
        error(&send(addr, "POST", "/api/range", &[], b"")),
        error(&missing)
    );

    let rejected = post(addr, "/api/range", &json!({"range": "not a range"}));
    assert_eq!(rejected.status, 400);
    assert_eq!(error(&rejected), "not a valid range");

    let extra = post(
        addr,
        "/api/icm",
        &json!({"stacks": [1], "payouts": [1], "bogus": true}),
    );
    assert_eq!(extra.status, 400);
    assert!(error(&extra).contains("bogus"));

    let wrong_method = get(addr, "/api/range");
    assert_eq!(wrong_method.status, 405);
    assert_eq!(wrong_method.header("Allow"), Some("POST"));

    let too_large = send(
        addr,
        "POST",
        "/api/range",
        &[],
        &vec![b' '; MAX_BODY_BYTES + 1],
    );
    assert_eq!(too_large.status, 413);
    assert!(error(&too_large).contains("larger than"));
}

#[test]
fn refuses_posts_from_other_origins() {
    let server = start();
    let addr = server.addr();
    let body = json!({"range": "AA"}).to_string();
    let with_origin = |origin: &str| {
        send(
            addr,
            "POST",
            "/api/range",
            &[("Origin", origin)],
            body.as_bytes(),
        )
    };

    assert_eq!(with_origin(&format!("http://{addr}")).status, 200);
    let foreign = with_origin("https://example.com");
    assert_eq!(foreign.status, 403);
    assert!(foreign.json()["error"]
        .as_str()
        .unwrap()
        .contains("cross-origin"));
    assert_eq!(with_origin("null").status, 403);
}

/// A request that is still in progress must not hold up another one. The first
/// request here cannot finish: its body is withheld until the second has been answered.
#[test]
fn requests_do_not_block_each_other() {
    let server = start();
    let addr = server.addr();
    let body = json!({"range": "KK+"}).to_string();

    let mut slow = connect(addr);
    let head = format!(
        "POST /api/range HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    slow.write_all(head.as_bytes()).unwrap();
    slow.write_all(&body.as_bytes()[..3]).unwrap();
    slow.flush().unwrap();
    // Let the server pick the first request up and start waiting for the rest of its body.
    // windows: when it is not enough the first request is only picked up later; the second must be answered either way
    std::thread::sleep(Duration::from_millis(200));

    let mut fast = connect(addr);
    fast.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let head = format!(
        "POST /api/range HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    fast.write_all(head.as_bytes()).unwrap();
    assert_eq!(read_reply(fast).json()["result"]["notation"], "KK+");

    slow.write_all(&body.as_bytes()[3..]).unwrap();
    assert_eq!(read_reply(slow).json()["result"]["notation"], "KK+");
}

/// Reads one reply from a connection that stays open, using its Content-Length.
fn read_one(stream: &mut TcpStream) -> (u16, Vec<u8>) {
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        // (`read_exact` goes on after a signal; `read` would end with it.)
        stream.read_exact(&mut byte).expect("reply headers");
        raw.push(byte[0]);
    }
    let head = std::str::from_utf8(&raw).unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let length: usize = head
        .lines()
        .find_map(|l| {
            l.split_once(": ")
                .filter(|(k, _)| k.eq_ignore_ascii_case("Content-Length"))
        })
        .expect("Content-Length")
        .1
        .parse()
        .unwrap();
    let mut body = vec![0; length];
    stream.read_exact(&mut body).expect("reply body");
    (status, body)
}

#[test]
fn a_connection_serves_several_requests() {
    let server = start();
    let addr = server.addr();
    let mut stream = connect(addr);
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    for range in ["AA", "KK+", "AKs"] {
        let body = json!({ "range": range }).to_string();
        write!(
            stream,
            "POST /api/range HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let (status, reply) = read_one(&mut stream);
        assert_eq!(status, 200);
        assert_eq!(
            serde_json::from_slice::<Value>(&reply).unwrap()["result"]["notation"],
            range
        );
    }
    write!(stream, "GET /app/app.css HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
    assert_eq!(read_one(&mut stream).0, 200);
}

/// A browser opens several connections at the same moment and keeps them open.
/// Every one of them must be answered promptly.
#[test]
fn simultaneous_connections_are_all_served() {
    let server = start();
    let addr = server.addr();
    for _round in 0..20 {
        let go = std::sync::Barrier::new(12);
        std::thread::scope(|scope| {
            let clients: Vec<_> = (0..12)
                .map(|_| {
                    scope.spawn(|| {
                        go.wait();
                        let mut stream = connect(addr);
                        stream
                            .set_read_timeout(Some(Duration::from_secs(5)))
                            .unwrap();
                        write!(
                            stream,
                            "GET /app/js/main.js HTTP/1.1\r\nHost: {addr}\r\n\r\n"
                        )
                        .unwrap();
                        let status = read_one(&mut stream).0;
                        // Returned still open, so the connections of a round overlap.
                        (status, stream)
                    })
                })
                .collect();
            let replies: Vec<_> = clients
                .into_iter()
                .map(|client| client.join().unwrap())
                .collect();
            assert!(replies.iter().all(|(status, _)| *status == 200));
        });
    }
}

/// Sends raw bytes and returns the status line of whatever comes back before the server closes.
fn raw(addr: SocketAddr, request: &[u8]) -> String {
    let mut stream = connect(addr);
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(request).unwrap();
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .expect("the server closes the connection after this reply");
    reply.lines().next().unwrap_or("").to_string()
}

#[test]
fn malformed_and_unsupported_requests() {
    let server = start();
    let addr = server.addr();
    assert_eq!(raw(addr, b"hello\r\n\r\n"), "HTTP/1.1 400 Bad Request");
    assert_eq!(
        raw(addr, b"GET / HTTP/2\r\n\r\n"),
        "HTTP/1.1 400 Bad Request"
    );
    assert_eq!(
        raw(addr, b"GET / HTTP/1.1\r\nno colon here\r\n\r\n"),
        "HTTP/1.1 400 Bad Request"
    );
    assert_eq!(
        raw(
            addr,
            b"POST /api/range HTTP/1.1\r\nContent-Length: many\r\n\r\n"
        ),
        "HTTP/1.1 400 Bad Request"
    );
    assert_eq!(
        raw(
            addr,
            b"POST /api/range HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
        ),
        "HTTP/1.1 501 Not Implemented"
    );
    let mut long = b"GET / HTTP/1.1\r\nX-Padding: ".to_vec();
    long.extend(std::iter::repeat_n(b'a', 64 << 10));
    long.extend(b"\r\n\r\n");
    assert_eq!(
        raw(addr, &long),
        "HTTP/1.1 431 Request Header Fields Too Large"
    );
    // HTTP/1.0 gets its reply and the connection is closed without being asked.
    assert_eq!(
        raw(addr, b"GET /app/app.css HTTP/1.0\r\n\r\n"),
        "HTTP/1.1 200 OK"
    );
    // The server is none the worse for any of it.
    assert_eq!(get(addr, "/app/").status, 200);
}

/// curl announces larger bodies with `Expect: 100-continue` and waits for the go-ahead.
#[test]
fn expect_continue() {
    let server = start();
    let addr = server.addr();
    let body = json!({"range": "QQ+"}).to_string();
    let mut stream = connect(addr);
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(stream, "POST /api/range HTTP/1.1\r\nHost: {addr}\r\nExpect: 100-continue\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len())
        .unwrap();
    let mut interim = [0u8; 25];
    stream.read_exact(&mut interim).unwrap();
    assert_eq!(&interim, b"HTTP/1.1 100 Continue\r\n\r\n");
    stream.write_all(body.as_bytes()).unwrap();
    assert_eq!(read_reply(stream).json()["result"]["notation"], "QQ+");
}

#[test]
fn stops_when_dropped() {
    let server = start();
    let addr = server.addr();
    assert_eq!(get(addr, "/api/operations").status, 200);
    drop(server);
    // The listener is closed with the server; give the OS a moment to notice.
    let refused = (0..250).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err()
    });
    assert!(
        refused,
        "the port still accepts connections after the server was dropped"
    );
}

/// One request with the `Host` header given (or none), as a page under another name sends it.
fn send_to_host(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host: Option<&str>,
    extra: &[(&str, &str)],
    body: &[u8],
) -> Reply {
    let mut stream = connect(addr);
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(host) = host {
        head.push_str(&format!("Host: {host}\r\n"));
    }
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    read_reply(stream)
}

/// DNS rebinding: a page of another site resolves its own name to 127.0.0.1 and then talks to
/// this server "same-origin". Its requests carry its name as `Host` (and as `Origin`, so the
/// origin check passes); the allow-list is what stops them, for reads as well as writes.
#[test]
fn refuses_api_requests_addressed_to_unknown_hosts() {
    let server = start();
    let addr = server.addr();
    let port = addr.port();
    let dir = theta_runtime::tempdir::TempDir::new("server-host-test");
    let secret = dir.join("secret.txt");
    std::fs::write(&secret, b"private").unwrap();
    let download = format!("/api/fs/download?path={}", query(&secret.to_string_lossy()));
    let upload = format!(
        "/api/fs/upload?path={}&overwrite=1",
        query(&secret.to_string_lossy())
    );
    let range = json!({"range": "AA"}).to_string();

    let evil = format!("evil.example:{port}");
    let evil_origin = format!("http://{evil}");
    let refused = |reply: Reply, what: &str| {
        assert_eq!(reply.status, 403, "{what}");
        let message = reply.json()["error"].as_str().unwrap().to_string();
        assert!(
            message.contains("--allow-host") && message.contains("localhost"),
            "{what}: {message}"
        );
    };
    // Reads.
    refused(
        send_to_host(addr, "GET", &download, Some(&evil), &[], b""),
        "download",
    );
    refused(
        send_to_host(addr, "GET", "/api/fs/list", Some(&evil), &[], b""),
        "list",
    );
    refused(
        send_to_host(addr, "GET", "/api/fs/info", Some(&evil), &[], b""),
        "info",
    );
    refused(
        send_to_host(addr, "GET", "/api/operations", Some(&evil), &[], b""),
        "operations",
    );
    refused(
        send_to_host(addr, "GET", "/api/jobs/1", Some(&evil), &[], b""),
        "job status",
    );
    refused(
        send_to_host(addr, "GET", "/api/server", Some(&evil), &[], b""),
        "server",
    );
    assert_eq!(
        send_to_host(addr, "HEAD", "/api/operations", Some(&evil), &[], b"").status,
        403
    );
    // Writes, with the origin a rebinding page has: the same as its host.
    refused(
        send_to_host(
            addr,
            "POST",
            &upload,
            Some(&evil),
            &[("Origin", &evil_origin)],
            b"overwritten",
        ),
        "upload",
    );
    refused(
        send_to_host(
            addr,
            "POST",
            "/api/range",
            Some(&evil),
            &[("Origin", &evil_origin)],
            range.as_bytes(),
        ),
        "operation",
    );
    refused(
        send_to_host(
            addr,
            "POST",
            "/api/jobs/range",
            Some(&evil),
            &[("Origin", &evil_origin)],
            range.as_bytes(),
        ),
        "job",
    );
    refused(
        send_to_host(
            addr,
            "POST",
            "/api/fs/mkdir",
            Some(&evil),
            &[],
            b"{\"path\":\"/tmp/x\"}",
        ),
        "mkdir",
    );
    // A large upload body is read into memory before the host and origin checks: it was accepted (up to 512 MiB) from
    // any host or site; now only a body an operation may have.
    let big = vec![b'x'; MAX_BODY_BYTES + 1];
    assert_eq!(
        send_to_host(addr, "POST", &upload, Some(&evil), &[], &big).status,
        413,
        "unknown host"
    );
    assert_eq!(
        send(
            addr,
            "POST",
            &upload,
            &[("Origin", "http://evil.example")],
            &big
        )
        .status,
        413,
        "other site"
    );
    assert_eq!(std::fs::read(&secret).unwrap(), b"private");
    // Names that only look like the server's, a missing header, an unknown operation.
    for host in [
        "127.0.0.1.evil.example",
        "localhost.evil.example",
        "127.0.0.2",
        "0.0.0.0",
        "evil.example/127.0.0.1",
        "",
    ] {
        refused(
            send_to_host(addr, "GET", "/api/operations", Some(host), &[], b""),
            host,
        );
    }
    refused(
        send_to_host(addr, "GET", "/api/operations", None, &[], b""),
        "no Host header",
    );
    refused(
        send_to_host(
            addr,
            "POST",
            "/api/no_such_operation",
            Some(&evil),
            &[],
            b"{}",
        ),
        "unknown operation",
    );

    // The names the server has.
    for host in [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        "LOCALHOST".to_string(),
        format!("[::1]:{port}"),
        "localhost.".to_string(),
    ] {
        assert_eq!(
            send_to_host(addr, "GET", "/api/operations", Some(&host), &[], b"").status,
            200,
            "{host}"
        );
        let origin = format!("http://{host}");
        let posted = send_to_host(
            addr,
            "POST",
            "/api/range",
            Some(&host),
            &[("Origin", &origin)],
            range.as_bytes(),
        );
        assert_eq!(posted.status, 200, "{host}");
    }
    let read = send_to_host(addr, "GET", &download, Some("localhost"), &[], b"");
    assert_eq!(
        (read.status, read.body.as_slice()),
        (200, b"private".as_slice())
    );
    let status = send_to_host(addr, "GET", "/api/server", Some("localhost"), &[], b"").json();
    assert_eq!(status["pid"], std::process::id());
    assert!(status["memory"].is_object());

    // The page itself holds nothing private and is served under any name, so that the
    // refusal of its first API request can say what to do.
    assert_eq!(
        send_to_host(addr, "GET", "/app/", Some(&evil), &[], b"").status,
        200
    );
}

#[test]
fn allow_host_adds_names() {
    let options = theta_server::http::Options {
        log_requests: false,
        allow_hosts: vec!["Solver.lan".into(), "10.1.2.3:99".into()],
    };
    let server = HttpServer::bind_with("127.0.0.1:0", options).expect("bind a free port");
    let addr = server.addr();
    assert_eq!(
        server.allowed_hosts(),
        ["10.1.2.3", "127.0.0.1", "[::1]", "localhost", "solver.lan"]
    );
    for host in ["solver.lan:8787", "SOLVER.LAN", "10.1.2.3", "localhost"] {
        assert_eq!(
            send_to_host(addr, "GET", "/api/operations", Some(host), &[], b"").status,
            200,
            "{host}"
        );
    }
    let body = json!({"range": "AA"}).to_string();
    let posted = send_to_host(
        addr,
        "POST",
        "/api/range",
        Some("solver.lan:8787"),
        &[("Origin", "http://solver.lan:8787")],
        body.as_bytes(),
    );
    assert_eq!(posted.status, 200);
    // An allowed host does not make another site's origin acceptable.
    let foreign = send_to_host(
        addr,
        "POST",
        "/api/range",
        Some("solver.lan:8787"),
        &[("Origin", "http://evil.example")],
        body.as_bytes(),
    );
    assert_eq!(foreign.status, 403);
    assert!(foreign.json()["error"]
        .as_str()
        .unwrap()
        .contains("cross-origin"));
    assert_eq!(
        send_to_host(addr, "GET", "/api/operations", Some("other.lan"), &[], b"").status,
        403
    );
}

/// A hand of the enumerated engine kept by the server: started, watched and looked into while it
/// runs, stopped, changed by steps, and equal to `nash` with the same steps throughout.
#[test]
fn live_sessions_keep_the_hand() {
    let server = start();
    let addr = server.addr();
    let hand = json!({"stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "ante": 0,
                      "equity": {"model": "icm", "payouts": [50, 30, 20]}});
    let with = |extra: Value| {
        let mut args = hand.clone();
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        args
    };
    let view = json!({"detail": ["evs", "reach", "locks"], "display": "table_equity"});
    let nash = |extra: Value| {
        let mut args = with(extra);
        args["detail"] = view["detail"].clone();
        args["display"] = view["display"].clone();
        let reply = post(addr, "/api/nash", &args);
        assert_eq!(reply.status, 200, "{}", reply.text());
        reply.json()
    };

    let started = post(
        addr,
        "/api/live",
        &with(json!({"iterations": 50_000_000u64})),
    );
    assert_eq!(started.status, 202, "{}", started.text());
    let id = started.json()["session"].as_str().unwrap().to_string();
    let path = format!("/api/live/{id}");
    let begun = std::time::Instant::now();
    let wait_for = |wanted: &dyn Fn(&Value) -> bool| loop {
        let reply = get(addr, &path);
        assert_eq!(reply.status, 200);
        let status = reply.json();
        if wanted(&status) {
            break status;
        }
        assert!(begun.elapsed().as_secs() < 120, "{status}");
        std::thread::sleep(Duration::from_millis(10));
    };
    // Progress as a job has it.
    let running = wait_for(&|s| s["progress"]["iteration"].as_u64().is_some_and(|i| i > 1));
    let progress = &running["progress"];
    assert_eq!(
        (&running["state"], &progress["phase"], &progress["total"]),
        (
            &json!("running"),
            &json!("enumerated"),
            &json!(50_000_000u64)
        )
    );
    assert_eq!(
        progress["status"],
        format!("Iteration {}/50000000", progress["iteration"])
    );
    assert!(
        progress["max_exploit"].as_f64().is_some_and(|x| x >= 0.0) && progress["step"].is_null(),
        "{progress}"
    );
    // A look at the hand while it runs: `nash` after that many iterations.
    let snapshot = post(addr, &format!("{path}/result"), &view);
    assert_eq!(snapshot.status, 200, "{}", snapshot.text());
    let snapshot = snapshot.json();
    let done = snapshot["iterations"].as_u64().unwrap();
    assert_eq!(
        (&snapshot["state"], &snapshot["progress"]["iteration"]),
        (&json!("running"), &json!(done))
    );
    let replay = nash(json!({"iterations": done}));
    assert!(
        snapshot["result"] == replay["result"] && snapshot["text"] == replay["text"],
        "snapshot after {done} iterations"
    );
    // Steps have to wait; the server's own report counts the session.
    assert_eq!(
        post(addr, &format!("{path}/steps"), &json!({"steps": []})).status,
        409
    );
    for wrong in [json!({"step": []}), json!({"steps": [], "wait": "yes"}), json!({"steps": null, "wait": true}), json!([[], true, null])] {
        assert_eq!(post(addr, &format!("{path}/steps"), &wrong).status, 400, "{wrong}");
    }
    let server_status = get(addr, "/api/server").json();
    assert!(
        server_status["live"]["count"].as_u64() >= Some(1)
            && server_status["live"]["bytes"].as_u64() > Some(1000),
        "{server_status}"
    );
    assert!(server_status["live"].get("sessions").is_none());
    let listed = get(addr, "/api/live").json();
    assert!(listed["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["session"] == json!(id) && s["state"] == "running"));

    // Stopping is a POST, refused from another site like every other one.
    let cancel = format!("{path}/cancel");
    assert_eq!(
        send(
            addr,
            "POST",
            &cancel,
            &[("Origin", "http://evil.example")],
            b""
        )
        .status,
        403
    );
    assert_eq!(get(addr, &cancel).status, 405);
    assert_eq!(
        send(addr, "POST", &cancel, &[], b"").json(),
        json!({"session": id, "cancelling": true})
    );
    let stopped = get(addr, &format!("{path}/wait")).json();
    let first = stopped["iterations"].as_u64().unwrap();
    assert_eq!(
        (
            &stopped["state"],
            &stopped["last"]["cancelled"],
            &stopped["revision"]
        ),
        (&json!("idle"), &json!(true), &json!(1))
    );
    assert!(first >= done && first < 50_000_000);

    // One step on the hand as it is, with the result in the same answer.
    let lock = json!({"lock": {"node": 0, "action": 1, "range": "TT+, AQs+"}});
    let locked = post(
        addr,
        &format!("{path}/steps"),
        &json!({"steps": [lock], "wait": true, "view": view}),
    );
    assert_eq!(locked.status, 200, "{}", locked.text());
    let locked = locked.json();
    assert_eq!(
        (
            &locked["state"],
            &locked["revision"],
            &locked["last"]["applied"]
        ),
        (&json!("idle"), &json!(2), &json!(1))
    );
    assert_eq!(locked["result"]["nodes"][0]["actions"][1]["locked"], true);
    assert!(locked["result"] == nash(json!({"iterations": first, "steps": [lock]}))["result"]);
    // A step that is refused changes nothing.
    let refused = post(
        addr,
        &format!("{path}/steps"),
        &json!({"steps": [{"unlock": {"node": 0, "action": 1}}, {"best_response": {"node": 0, "action": 0}}], "wait": true}),
    );
    assert_eq!(refused.status, 400);
    let refused = refused.json();
    assert!(
        refused["error"].as_str().unwrap().contains("first action"),
        "{refused}"
    );
    assert_eq!(
        (
            &refused["status"]["revision"],
            &refused["status"]["last"]["applied"]
        ),
        (&json!(2), &json!(0))
    );
    // Running on: in the background, with the step's own count of iterations.
    let more = json!({"iterate": {"iterations": 12}});
    let best = json!({"best_response": {"node": 1, "action": 1}});
    let going = post(
        addr,
        &format!("{path}/steps"),
        &json!({"steps": [more, best]}),
    );
    assert_eq!(going.status, 202, "{}", going.text());
    let settled = get(addr, &format!("{path}/wait")).json();
    assert_eq!(
        (
            &settled["state"],
            &settled["revision"],
            &settled["iterations"]
        ),
        (&json!("idle"), &json!(3), &json!(first + 12))
    );
    assert_eq!(
        (
            &settled["progress"]["step"],
            &settled["progress"]["iteration"],
            &settled["progress"]["done"]
        ),
        (&json!(0), &json!(12), &json!(true))
    );
    let after = post(addr, &format!("{path}/result"), &view).json();
    let replay = nash(json!({"iterations": first, "steps": [lock, more, best]}));
    assert!(after["result"] == replay["result"] && after["text"] == replay["text"]);
    // A plot is asked of the hand as it is and leaves it as it is.
    let mut plots = view.clone();
    plots["plots"] = json!([{"type": "hot_cold", "node": 3, "action": 1}]);
    let plotted = post(addr, &format!("{path}/result"), &plots).json();
    assert_eq!(plotted["result"]["plots"][0]["type"], "hot_cold");
    assert!(post(addr, &format!("{path}/result"), &view).json()["result"] == replay["result"]);
    // Without a body: as the session was created (no detail here).
    let plain = send(addr, "POST", &format!("{path}/result"), &[], b"").json();
    assert!(plain["result"].get("unit").is_none() && plain["result"]["iterations"] == first + 12);

    // What is refused.
    assert_eq!(
        post(addr, &format!("{path}/result"), &json!({"detail": ["all"]})).status,
        400
    );
    assert_eq!(
        post(
            addr,
            &format!("{path}/steps"),
            &json!({"steps": [{"shove": 1}]})
        )
        .status,
        400
    );
    assert_eq!(
        post(
            addr,
            &format!("{path}/steps"),
            &json!({"steps": [], "view": {}})
        )
        .status,
        400
    );
    assert_eq!(
        post(addr, &format!("{path}/steps"), &json!({"moves": []})).status,
        400
    );
    assert_eq!(
        send(addr, "POST", &format!("{path}/steps"), &[], b"{not json").status,
        400
    );
    assert_eq!(send(addr, "PUT", &path, &[], b"").status, 405);
    assert_eq!(get(addr, &format!("{path}/steps")).status, 405);
    assert_eq!(get(addr, &format!("{path}/nothing")).status, 404);
    assert_eq!(
        post(addr, "/api/live", &json!({"stacks": [1000]})).status,
        400
    );
    assert_eq!(
        post(
            addr,
            "/api/live",
            &with(json!({"engine": "monte_carlo", "save": "x.hrcz"}))
        )
        .status,
        400
    );
    assert_eq!(
        send(
            addr,
            "POST",
            "/api/live",
            &[("Origin", "http://evil.example")],
            hand.to_string().as_bytes()
        )
        .status,
        403
    );
    assert_eq!(
        send(
            addr,
            "DELETE",
            &path,
            &[("Origin", "http://evil.example")],
            b""
        )
        .status,
        403
    );
    // A session keeps its hand: a file is written by /save, and a call that names one is refused at once.
    let refused = post(addr, "/api/live", &with(json!({"save": "x.theta"})));
    assert!(refused.status == 400 && refused.json()["error"].as_str().unwrap().contains("/save"));
    // A tree that cannot be built fails the session, which says why.
    let bad = post(addr, "/api/live", &with(json!({"estimate_only": true}))).json()["session"]
        .as_str()
        .unwrap()
        .to_string();
    let failed = get(addr, &format!("/api/live/{bad}/wait")).json();
    assert_eq!(failed["state"], "failed");
    assert!(failed["error"].as_str().unwrap().contains("monte_carlo"));
    let reply = post(addr, &format!("/api/live/{bad}/result"), &view);
    assert_eq!(reply.status, 409);
    assert!(reply.json()["error"]
        .as_str()
        .unwrap()
        .contains("monte_carlo"));
    assert_eq!(
        send(addr, "DELETE", &format!("/api/live/{bad}"), &[], b"").status,
        200
    );

    // Forgotten: every route says so, as after a restart of the server.
    assert_eq!(
        send(addr, "DELETE", &path, &[], b"").json(),
        json!({"session": id})
    );
    for (method, route) in [
        ("GET", ""),
        ("GET", "/wait"),
        ("POST", "/steps"),
        ("POST", "/result"),
        ("POST", "/cancel"),
        ("DELETE", ""),
    ] {
        let body: &[u8] = if route == "/steps" {
            b"{\"steps\":[]}"
        } else {
            b""
        };
        let reply = send(addr, method, &format!("{path}{route}"), &[], body);
        assert_eq!(reply.status, 404, "{method} {route}");
        assert!(reply.json()["error"]
            .as_str()
            .unwrap()
            .contains("no such live session"));
    }
}

#[test]
fn live_monte_carlo_hands_take_runs() {
    let server = start();
    let addr = server.addr();
    let dir = theta_runtime::tempdir::TempDir::new("http-live-mc");
    let work = dir.join("work.hrcz");
    let work = work.to_str().unwrap();
    let hand = json!({"stacks": [1500, 1200], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                      "iterations": 0, "work": work, "autosave_seconds": 0});
    let started = post(addr, "/api/live", &hand);
    assert_eq!(started.status, 202, "{}", started.text());
    let id = started.json()["session"].as_str().unwrap().to_string();
    let path = format!("/api/live/{id}");
    let state = get(addr, &format!("{path}/wait")).json();
    assert_eq!(
        (&state["engine"], &state["state"], &state["dirty"]),
        (&json!("monte_carlo"), &json!("idle"), &json!(false)),
        "{state}"
    );
    // A run with wait answers what load with save answers on the working file.
    let run =
        json!({"iterations": 20000, "threads": 1, "rng_state": [1, 2, 3, 4], "detail": ["evs"]});
    let mut with_wait = run.clone();
    with_wait["wait"] = json!(true);
    let ran = post(addr, &format!("{path}/run"), &with_wait);
    assert_eq!(ran.status, 200, "{}", ran.text());
    let mut on_file = run.clone();
    on_file["path"] = json!(work);
    on_file["save"] = json!(dir.join("copy.hrcz").to_str().unwrap());
    let file = post(addr, "/api/load", &on_file);
    // (What a file says of itself, a session has no file for.)
    let mut from_file = file.json()["result"].clone();
    from_file.as_object_mut().unwrap().remove("file_info").unwrap();
    assert_eq!(ran.json()["result"], from_file);
    assert_eq!(
        (
            ran.json()["revision"].as_u64(),
            ran.json()["dirty"].as_bool()
        ),
        (Some(1), Some(true))
    );
    // Views, operations on live:<id>, and the working file written on request.
    let shown = post(addr, &format!("{path}/result"), &json!({"detail": ["evs"]}));
    assert_eq!(shown.status, 200);
    assert_eq!(
        post(addr, &format!("{path}/result"), &json!({"iterations": 5})).status,
        400
    );
    let stats = post(
        addr,
        "/api/line_stats",
        &json!({"path": format!("live:{id}"), "node": "0", "hands": 500, "threads": 1}),
    );
    assert_eq!(stats.status, 200, "{}", stats.text());
    let saved = post(addr, &format!("{path}/save"), &json!({}));
    assert_eq!(saved.status, 200, "{}", saved.text());
    assert_eq!(get(addr, &path).json()["dirty"], false);
    let read = post(addr, "/api/load", &json!({"path": work, "detail": ["evs"]}));
    let mut from_file = read.json()["result"].clone();
    from_file.as_object_mut().unwrap().remove("file_info").unwrap();
    let mut from_memory = shown.json()["result"].clone();
    [&mut from_file, &mut from_memory].into_iter().for_each(theta_runtime::quality::Quality::take_out);
    assert_eq!(from_file, from_memory);
    // Steps are for the enumerated engine; runs for this one.
    assert_eq!(
        post(addr, &format!("{path}/steps"), &json!({"steps": []})).status,
        400
    );
    assert_eq!(get(addr, &format!("{path}/run")).status, 405);
    assert_eq!(send(addr, "DELETE", &path, &[], b"").status, 200);
    assert_eq!(post(addr, &format!("{path}/run"), &run).status, 404);
}

#[test]
fn results_can_be_limited_to_some_decisions() {
    let server = start();
    let addr = server.addr();
    let dir = theta_runtime::tempdir::TempDir::new("http-nodes");
    let work = dir.join("work.hrcz");
    let work = work.to_str().unwrap();
    let hand = json!({"stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                      "iterations": 3000, "threads": 1, "rng_state": [1, 2, 3, 4],
                      "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1]}});
    let mut saving = hand.clone();
    saving["save"] = json!(work);
    let whole = post(addr, "/api/nash", &saving).json()["result"].clone();
    let by_path = |result: &Value| -> Vec<(String, Value)> {
        result["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| (n["path"].as_str().unwrap().to_string(), n.clone()))
            .collect()
    };
    let all = by_path(&whole);
    let node = |path: &str| all.iter().find(|(p, _)| p == path).unwrap().1.clone();
    let is_decision = |path: &str| all.iter().any(|(p, _)| p == path);
    let root = all[0].0.clone();
    let labels: Vec<String> = node(&root)["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["action"].as_str().unwrap().to_string())
        .collect();
    let raise = labels
        .iter()
        .find(|a| a.starts_with('R') && is_decision(&format!("[{a}]")))
        .unwrap()
        .clone();
    let first_child = labels
        .iter()
        .map(|a| format!("[{a}]"))
        .find(|p| is_decision(p) && *p != format!("[{raise}]"))
        .unwrap();
    let below_raise: Vec<String> = node(&format!("[{raise}]"))["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| format!("[{raise}, {}]", a["action"].as_str().unwrap()))
        .filter(|p| is_decision(p))
        .collect();
    // nash: the first decision, the decisions below an open one, the selected one; the summary as always.
    let mut part = hand.clone();
    part["nodes"] = json!({"open": [format!("[{raise}]")], "selected": first_child, "depth": 1});
    let answer = post(addr, "/api/nash", &part);
    assert_eq!(answer.status, 200, "{}", answer.text());
    let result = answer.json()["result"].clone();
    let mut expected: Vec<String> = vec![root.clone(), first_child.clone(), format!("[{raise}]")];
    expected.extend(below_raise);
    let got = by_path(&result);
    let mut got_paths: Vec<String> = got.iter().map(|(p, _)| p.clone()).collect();
    got_paths.sort();
    expected.sort();
    assert_eq!(got_paths, expected);
    for (path, value) in &got {
        assert_eq!(value, &node(path), "{path}");
    }
    assert_eq!(result["ev"], whole["ev"]);
    assert_eq!(result["memory"]["decisions"], whole["memory"]["decisions"]);
    assert_eq!(
        result["selection"]["decisions"].as_u64().unwrap() as usize,
        all.len()
    );
    assert_eq!(result["selection"]["root"], json!(root));
    // load and a live session's /result, and a run's result with wait.
    let loaded = post(
        addr,
        "/api/load",
        &json!({"path": work, "nodes": {"open": [], "selected": 1}}),
    )
    .json()["result"]
        .clone();
    assert_eq!(by_path(&loaded).len(), 2);
    let started = post(
        addr,
        "/api/live",
        &json!({"path": work, "autosave_seconds": 0}),
    );
    let id = started.json()["session"].as_str().unwrap().to_string();
    let path = format!("/api/live/{id}");
    assert_eq!(get(addr, &format!("{path}/wait")).json()["state"], "idle");
    let shown = post(
        addr,
        &format!("{path}/result"),
        &json!({"nodes": {"open": [0], "depth": 0}, "detail": ["evs"]}),
    );
    assert_eq!(shown.status, 200, "{}", shown.text());
    assert_eq!(by_path(&shown.json()["result"]).len(), 1);
    let ran = post(
        addr,
        &format!("{path}/run"),
        &json!({"iterations": 1000, "threads": 1, "seed": 2, "wait": true, "nodes": {"open": ["[]"]}}),
    );
    assert_eq!(ran.status, 200, "{}", ran.text());
    let children = labels
        .iter()
        .filter(|a| is_decision(&format!("[{a}]")))
        .count();
    assert_eq!(by_path(&ran.json()["result"]).len(), 1 + children);
    assert_eq!(ran.json()["result"]["selection"]["missing"], json!([]));
    // Not a selection: refused.
    assert_eq!(
        post(
            addr,
            &format!("{path}/result"),
            &json!({"nodes": {"open": "[]"}})
        )
        .status,
        400
    );
    assert_eq!(send(addr, "DELETE", &path, &[], b"").status, 200);
}

#[test]
fn live_steps_with_a_bad_view_change_nothing() {
    let server = start();
    let addr = server.addr();
    let hand =
        json!({"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 50});
    let started = post(addr, "/api/live", &hand);
    assert_eq!(started.status, 202, "{}", started.text());
    let id = started.json()["session"].as_str().unwrap().to_string();
    let before = get(addr, &format!("/api/live/{id}/wait")).json();
    assert_eq!(before["state"], "idle", "{before}");
    let steps = json!([{"lock": {"node": "", "action": 1, "range": "22+"}}, {"iterate": {"iterations": 10}}]);
    // `view` is an object of result arguments; `true` is refused before the steps are done.
    let refused = post(
        addr,
        &format!("/api/live/{id}/steps"),
        &json!({"steps": steps, "wait": true, "view": true}),
    );
    assert_eq!(refused.status, 400, "{}", refused.text());
    let after = get(addr, &format!("/api/live/{id}/wait")).json();
    assert_eq!(
        (&after["revision"], &after["iterations"]),
        (&before["revision"], &before["iterations"]),
        "{after}"
    );
    // The same steps with a good view are done and shown.
    let done = post(
        addr,
        &format!("/api/live/{id}/steps"),
        &json!({"steps": steps, "wait": true, "view": {}}),
    );
    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(
        done.json()["result"]["nodes"][0]["actions"][1]["range"],
        "22+"
    );
    assert_eq!(
        send(addr, "DELETE", &format!("/api/live/{id}"), &[], b"").status,
        200
    );
}
