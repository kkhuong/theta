//! A server confined to its root (`theta-website http --root DIR`, default `~/pie`): every file it
//! reads or writes is inside. A test file of its own, since the root is set for the process.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;
use theta_server::http::HttpServer;

fn send(addr: SocketAddr, method: &str, path: &str, body: &[u8]) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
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

fn get(addr: SocketAddr, path: &str) -> (u16, Value) {
    send(addr, "GET", path, b"")
}

fn post(addr: SocketAddr, path: &str, body: &Value) -> (u16, Value) {
    send(addr, "POST", path, body.to_string().as_bytes())
}

fn q(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .replace('%', "%25")
        .replace(' ', "%20")
        .replace('/', "%2F")
}

#[test]
fn every_file_of_the_server_is_inside_its_root() {
    let base = theta_runtime::tempdir::TempDir::new("confine");
    let outside = base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "x").unwrap();

    let root = theta_server::files::confine_to(base.join("pie")).unwrap();
    assert!(root.join("work").is_dir() && root.join("tmp").is_dir());
    assert_eq!(
        // windows: what the server makes of the setting is what is tested
        std::env::temp_dir(),
        root.join("tmp"),
        "temporary files go to the root's tmp"
    );
    std::fs::write(root.join("mine.txt"), "mine").unwrap();

    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let addr = server.addr();

    // The file dialogs: start in the root, cannot go up from it or anywhere else.
    let (_, info) = get(addr, "/api/fs/info");
    assert_eq!(info["workspace"], json!(root.to_string_lossy()));
    assert_eq!(info["home"], json!(root.to_string_lossy()));
    assert_eq!(info["work"], json!(root.join("work").to_string_lossy()));
    // The pages' own folder: a page's new file, never a person's, nor one in place of a page's.
    let open = root.join("work").join("open");
    assert_eq!(info["open"], json!(open.to_string_lossy()));
    let saved = |at: std::path::PathBuf| theta_server::files::confine_operation("postflop_load_multiway", json!({"file": "a.theta", "save": at}));
    let own = open.join("3way-1798272000000-ab12cd.theta");
    assert!(saved(own.clone()).is_ok(), "a page's own new file");
    assert!(saved(open.join("3way-Kh7d2c5s9h.theta")).unwrap_err().to_string().contains("another folder"));
    assert!(saved(root.join("3way-Kh7d2c5s9h.theta")).is_ok());
    std::fs::create_dir_all(&open).unwrap();
    std::fs::write(&own, "a page's").unwrap();
    assert!(saved(own.clone()).unwrap_err().to_string().contains("another folder"), "Replace");
    assert!(saved(root.join("work/../work/open").join(own.file_name().unwrap())).is_err());
    assert!(theta_server::files::confine_operation("postflop_save", json!({"handle": "x", "path": own})).is_err());
    assert!(theta_server::files::confine_operation("postflop_load_multiway", json!({"file": own})).is_ok(), "reading it is no matter");
    let put = |at: &std::path::Path| send(addr, "POST", &format!("/api/fs/upload?overwrite=1&path={}", q(at)), b"x").0;
    assert_eq!(put(&own), 400, "a downloaded work file put back");
    assert_eq!(put(&open.join("3way-1798272000001-ab12cd.theta")), 400, "an upload is a person's, whatever its name");
    std::fs::remove_file(&own).unwrap();
    // The name of a table to fetch is no place in the root.
    let table = json!({"table": "3max-10bb.bin"});
    assert_eq!(theta_server::files::confine_operation("badugi_table_get", table.clone()).unwrap(), table);
    // PioSOLVER's own command for a save.
    let (status, solved) = post(
        addr,
        "/api/postflop_solve",
        &json!({"board": "Kh7d2c5s9h", "pot": 10, "stack": 10, "oop_range": "AA", "ip_range": "KK", "max_iterations": 10, "handle": "upi"}),
    );
    assert_eq!(status, 200, "{solved}");
    let dump = |at: &std::path::Path| post(addr, "/api/upi", &json!({"handle": "upi", "commands": [format!("dump_tree {}", at.display())]})).1.to_string();
    let answer = dump(&open.join("mine.cfr"));
    assert!(answer.contains("another folder") && !open.join("mine.cfr").exists(), "{answer}");
    let answer = dump(&root.join("mine.cfr"));
    // (Inside the folder it gets past that question, to the one that .cfr files are parked.)
    assert!(answer.contains("does not open or save .cfr files for now") && !answer.contains("another folder") && !root.join("mine.cfr").exists(), "{answer}");
    // The folder as a link to another one, and by a second link: it is the same folder.
    #[cfg(unix)]
    {
        std::fs::remove_dir(&open).unwrap();
        let big = root.join("big");
        std::fs::create_dir(&big).unwrap();
        std::os::unix::fs::symlink(&big, &open).unwrap();
        std::os::unix::fs::symlink(&big, root.join("again")).unwrap();
        let name = own.file_name().unwrap();
        assert!(saved(own.clone()).is_ok(), "a page's own new file");
        std::fs::write(&own, "a page's").unwrap();
        std::os::unix::fs::symlink(&own, root.join("mine.theta")).unwrap();
        for at in [own.clone(), root.join("again").join(name), big.join(name), root.join("mine.theta"), big.join("mine.theta")] {
            assert!(saved(at.clone()).is_err(), "{}", at.display());
            assert_eq!(put(&at), 400, "{}", at.display());
        }
        assert_eq!(std::fs::read_to_string(&own).unwrap(), "a page's");
        // The page has removed its file: the links to it lead nowhere, and a save through one would make it again, in the page's name.
        std::fs::remove_file(&own).unwrap();
        std::os::unix::fs::symlink(std::path::Path::new("work/../work/open").join(name), root.join("by-hand.theta")).unwrap();
        for at in [root.join("mine.theta"), root.join("by-hand.theta")] {
            assert!(saved(at.clone()).unwrap_err().to_string().contains("another folder"), "{}", at.display());
            assert_eq!(put(&at), 400, "{}", at.display());
        }
        assert!(!own.exists());
        // Nor does such a link lead out of the root; a ring of links is no way in or out, and ends.
        std::os::unix::fs::symlink(outside.join("new.theta"), root.join("out.theta")).unwrap();
        assert!(saved(root.join("out.theta")).unwrap_err().to_string().contains("outside"));
        assert_eq!(put(&root.join("out.theta")), 403);
        assert!(!outside.join("new.theta").exists());
        std::os::unix::fs::symlink(root.join("ring"), root.join("ring")).unwrap();
        let _ = saved(root.join("ring"));
        for link in ["by-hand.theta", "out.theta", "ring"] {
            std::fs::remove_file(root.join(link)).unwrap();
        }
        for link in [root.join("mine.theta"), root.join("again"), open.clone()] {
            std::fs::remove_file(link).unwrap();
        }
        std::fs::remove_dir_all(&big).unwrap();
    }
    let (status, listing) = get(addr, "/api/fs/list");
    assert_eq!(status, 200);
    assert_eq!(listing["path"], json!(root.to_string_lossy()));
    assert_eq!(listing["parent"], Value::Null, "no way up from the root");
    assert_eq!(
        get(addr, &format!("/api/fs/list?path={}", q(&outside))).0,
        403
    );
    assert_eq!(get(addr, "/api/fs/list?path=%2F").0, 403);
    assert_eq!(
        get(addr, &format!("/api/fs/list?path={}", q(&root.join("..")))).0,
        403
    );
    assert_eq!(
        get(
            addr,
            &format!("/api/fs/download?path={}", q(&outside.join("secret.txt")))
        )
        .0,
        403
    );
    assert_eq!(
        get(
            addr,
            &format!("/api/fs/stat?path={}", q(&root.join("mine.txt")))
        )
        .1["exists"],
        true
    );
    assert_eq!(
        get(addr, "/api/fs/stat?path=mine.txt").1["exists"],
        true,
        "relative paths are taken from the root"
    );
    assert_eq!(
        send(
            addr,
            "POST",
            &format!("/api/fs/upload?path={}", q(&outside.join("new.txt"))),
            b"x"
        )
        .0,
        403
    );
    assert!(!outside.join("new.txt").exists());
    assert_eq!(
        send(
            addr,
            "POST",
            &format!("/api/fs/upload?path={}", q(&root.join("sub/../new.txt"))),
            b"x"
        )
        .0,
        200
    );
    assert_eq!(
        post(
            addr,
            "/api/fs/mkdir",
            &json!({"path": outside.join("made")})
        )
        .0,
        403
    );

    // What a person renames, moves and deletes stays in the root too, overwrites nothing, and is never a folder with files or one of Theta's own.
    let at = |name: &str| root.join(name);
    for name in ["a.theta", "b.theta"] {
        std::fs::write(at(name), name).unwrap();
    }
    std::fs::create_dir(at("sims")).unwrap();
    let take = |from: PathBuf, to: PathBuf| post(addr, "/api/fs/move", &json!({"path": from, "to": to})).0;
    let delete = |path: PathBuf| post(addr, "/api/fs/delete", &json!({ "path": path })).0;
    assert_eq!(take(at("a.theta"), at("b.theta")), 409);
    assert_eq!(take(at("a.theta"), outside.join("a.theta")), 403);
    assert_eq!(take(outside.join("secret.txt"), at("s.txt")), 403);
    assert_eq!(take(at("a.theta"), at("sims/a 12.5bb.theta")), 200);
    assert_eq!(std::fs::read(at("sims/a 12.5bb.theta")).unwrap(), b"a.theta");
    assert_eq!(std::fs::read(at("b.theta")).unwrap(), b"b.theta");
    assert_eq!(delete(at("sims")), 400, "not empty");
    assert_eq!(delete(at("sims/a 12.5bb.theta")), 200);
    assert_eq!(delete(at("sims")), 200);
    assert_eq!(delete(at("work")), 400);
    assert_eq!(take(at("work"), at("elsewhere")), 400);
    assert_eq!(delete(root.clone()), 400);
    assert_eq!(delete(outside.join("secret.txt")), 403);
    assert_eq!(delete(at("nothing.theta")), 404);
    std::fs::remove_file(at("b.theta")).unwrap();

    // A link inside the root that leads out does not get out.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        assert_eq!(
            get(
                addr,
                &format!("/api/fs/list?path={}", q(&root.join("link")))
            )
            .0,
            403
        );
        assert_eq!(
            get(
                addr,
                &format!("/api/fs/download?path={}", q(&root.join("link/secret.txt")))
            )
            .0,
            403
        );
    }

    // Operations, background jobs and live sessions refuse files outside.
    let spot = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0});
    let (status, answer) = post(
        addr,
        "/api/hand_config",
        &json!({"nash": spot, "save": outside.join("spot.json")}),
    );
    assert_eq!(status, 400, "{answer}");
    assert!(
        answer["error"].as_str().unwrap().contains("outside"),
        "{answer}"
    );
    assert!(!outside.join("spot.json").exists());
    let (status, answer) = post(
        addr,
        "/api/hand_config",
        &json!({"nash": spot, "save": root.join("spot.json")}),
    );
    assert_eq!(status, 200, "{answer}");
    assert!(root.join("spot.json").exists());
    assert_eq!(
        post(
            addr,
            "/api/jobs/hand_config",
            &json!({"nash": spot, "save": outside.join("job.json")})
        )
        .0,
        400
    );
    assert_eq!(
        post(
            addr,
            "/api/import_hands",
            &json!({"path": outside.join("secret.txt")})
        )
        .0,
        400
    );
    let (status, _) = post(
        addr,
        "/api/live",
        &json!({"stacks": [1000, 1000], "big_blind": 100, "ante": 0, "engine": "monte_carlo", "work": outside.join("w.hrcz")}),
    );
    // The same refusal as the operation's (it was 403 for jobs and live sessions, 400 for operations).
    assert_eq!(status, 400);
    // Files under other names were not confined: a models folder (written), a hand to convert, a VAULT database,
    // a fast pack, a realization cache folder, the files a library imports.
    let profile = json!({"description": "x", "preflop": {}});
    let (status, answer) = post(
        addr,
        "/api/model_save",
        &json!({"name": "x", "profile": profile, "dir": outside.join("models")}),
    );
    assert_eq!(status, 400, "{answer}");
    assert!(!outside.join("models/x.json").exists());
    for (op, args) in [
        (
            "convert",
            json!({"input": outside.join("secret.txt"), "output": "copy.theta"}),
        ),
        (
            "model_from_vault",
            json!({"db": outside.join("secret.txt")}),
        ),
        ("fast_pack", json!({"pack": outside.join("pack.json")})),
        (
            "library_edit",
            json!({"file": "lib.json", "kind": "ranges", "action": "import", "from": [outside.join("secret.txt")]}),
        ),
        (
            "nash",
            json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "postflop": {"type": "realization", "cache_dir": outside}}),
        ),
    ] {
        let (status, answer) = post(addr, &format!("/api/{op}"), &args);
        assert_eq!(status, 400, "{op}: {answer}");
        assert!(
            answer["error"].as_str().unwrap().contains("outside"),
            "{op}: {answer}"
        );
    }
    // ... while a model's name under a key that is a file elsewhere stays a name.
    let (status, answer) = post(
        addr,
        "/api/model_copy",
        &json!({"from": "nit", "to": "mine", "dir": "models"}),
    );
    assert_eq!(status, 200, "{answer}");

    // A relative path is taken from the root, not from the process's current directory: for
    // operations and for jobs alike, the file is written inside the root.
    let cwd = std::env::current_dir().unwrap();
    let (status, answer) = post(
        addr,
        "/api/hand_config",
        &json!({"nash": spot, "save": "relative.json"}),
    );
    assert_eq!(status, 200, "{answer}");
    assert!(
        root.join("relative.json").exists(),
        "a relative save lands in the root"
    );
    assert!(
        !cwd.join("relative.json").exists(),
        "and not in the current directory"
    );
    let (status, answer) = post(
        addr,
        "/api/jobs/hand_config",
        &json!({"nash": spot, "save": "sub/../job.json"}),
    );
    assert_eq!(status, 202, "{answer}");
    let job = answer["job"].as_u64().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while get(addr, &format!("/api/jobs/{job}")).1["state"] == "running" {
        assert!(std::time::Instant::now() < deadline, "job did not finish");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(get(addr, &format!("/api/jobs/{job}")).1["state"], "done");
    assert!(
        root.join("job.json").exists(),
        "a job's relative save lands in the root"
    );
    assert!(!cwd.join("job.json").exists());

    // The desktop app's grants (crates/theta-desktop): its Sims folder, and each file the user picked in
    // the system's panels, dropped on the window or opened from Finder. Nothing else outside opens.
    let sims = base.join("Documents/Theta Poker/Sims");
    std::fs::create_dir_all(&sims).unwrap();
    assert!(
        theta_server::files::grant_dir("relative/dir").is_err(),
        "grants are absolute paths"
    );
    theta_server::files::grant_dir(&sims).unwrap();
    let (status, answer) = post(
        addr,
        "/api/hand_config",
        &json!({"nash": spot, "save": sims.join("first.json")}),
    );
    assert_eq!(status, 200, "{answer}");
    assert!(sims.join("first.json").exists());
    assert_eq!(get(addr, &format!("/api/fs/list?path={}", q(&sims))).0, 200);
    let picked = outside.join("picked.json");
    assert_eq!(
        post(
            addr,
            "/api/hand_config",
            &json!({"nash": spot, "save": &picked})
        )
        .0,
        400
    );
    theta_server::files::grant_file(&picked).unwrap();
    let (status, answer) = post(
        addr,
        "/api/hand_config",
        &json!({"nash": spot, "save": &picked}),
    );
    assert_eq!(status, 200, "{answer}");
    // The files written beside a granted file (FILE.*: a Pio export's FILE.theta.json) are covered, its neighbours are not.
    assert!(theta_server::files::allowed(outside.join("picked.json.theta.json")).is_ok());
    assert!(theta_server::files::allowed(outside.join("picked.jsonx")).is_err());
    assert!(theta_server::files::allowed(outside.join("secret.txt")).is_err());
    assert!(
        theta_server::files::allowed(sims.join("../../escape.json")).is_err(),
        "no way up from a granted folder"
    );
    assert_eq!(
        get(
            addr,
            &format!("/api/fs/download?path={}", q(&outside.join("secret.txt")))
        )
        .0,
        403
    );

    drop(server);
}
