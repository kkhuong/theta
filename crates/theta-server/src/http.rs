//! HTTP/JSON API plus the web GUI, which is embedded in the binary.
//!
//! - `GET /api/operations` lists the operations with the JSON schema of their arguments; `GET /api/operations/<name>`
//!   gives one of them, `GET /api/operations/<name>.<argument>` one argument, as schema and as text.
//! - `POST /api/<operation>` with a JSON object returns `{"result": .., "text": ..}`,
//!   or `{"error": ".."}` with a 4xx status. Beside the text, where theta knows more: `"code"` (stable), `"plain"` (the same
//!   for a person), `"fix"` (what to do) and `"field"` (the argument at fault); theta-runtime `fault`.
//! - `POST /api/jobs/<operation>` and `GET /api/jobs/<n>` run an operation in the background.
//! - `/api/live/..` keeps hands of the enumerated engine in memory between requests ([`crate::live`]).
//! - `/api/fs/..` lists, reads and writes files for the GUI's file dialogs ([`crate::files`]).
//! - `GET /api/server` says what the server process uses of the machine ([`crate::system`]).
//! - `/api/update` checks for a newer version of the program and installs it ([`crate::update`]).
//! - Everything else is a static file of the GUI.
//!
//! The server reads and writes files of the user who started it, so it must only answer
//! pages that it served itself. Two checks on every `/api` request see to that:
//!
//! - the `Host` header must name the server by a name it knows ([`Options::allow_hosts`]:
//!   `localhost`, `127.0.0.1`, `[::1]`, the address it was bound to, and the names given
//!   with `--allow-host`). A page of another site that was pointed at this server by DNS
//!   rebinding still sends its own name there, and is refused;
//! - a request that changes something must not carry the `Origin` of another site.
//!
//! The server is a small HTTP/1.1 implementation on `std::net`: one thread per
//! connection, so a long solve on one connection never delays another. (An
//! earlier version used `tiny_http` 0.12; its connection pool has a race that
//! leaves some of a browser's simultaneous connections unanswered for many
//! seconds. `tests/http.rs` has the test that showed it.)

use theta_runtime::error::Error;
use theta_runtime::err;
use crate::{run_operation, Failure};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const DEFAULT_ADDR: &str = "127.0.0.1:8787";

/// Largest request body accepted. Arguments are small; this only bounds memory.
pub const MAX_BODY_BYTES: usize = 1 << 20;

/// Largest request line plus headers accepted.
const MAX_HEAD_BYTES: u64 = 16 << 10;
/// Connections served at once; more are refused, which bounds the number of threads.
const MAX_CONNECTIONS: usize = 256;
/// How long a connection may sit idle, or stall in the middle of a request.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

struct Asset {
    path: &'static str,
    content_type: &'static str,
    body: &'static [u8],
}

macro_rules! asset {
    ($path:literal, $content_type:literal) => {
        Asset { path: $path, content_type: $content_type, body: include_bytes!(concat!("../web/", $path)) }
    };
}

/// The GUI: the theta app (web/app/). `tests::every_web_file_is_embedded` fails if a file in
/// `web/` is missing here.
static ASSETS: &[Asset] = &[
    asset!("favicon.ico", "image/x-icon"),
    asset!("favicon.svg", "image/svg+xml"),
    asset!("app/index.html", "text/html; charset=utf-8"),
    asset!("app/app.css", "text/css; charset=utf-8"),
    asset!("app/js/about.js", "text/javascript; charset=utf-8"),
    asset!("app/js/actions.js", "text/javascript; charset=utf-8"),
    asset!("app/js/advanced.js", "text/javascript; charset=utf-8"),
    asset!("app/js/advancedmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/amounts.js", "text/javascript; charset=utf-8"),
    asset!("app/js/amountswitch.js", "text/javascript; charset=utf-8"),
    asset!("app/js/answerunit.js", "text/javascript; charset=utf-8"),
    asset!("app/js/api.js", "text/javascript; charset=utf-8"),
    asset!("app/js/autosizing.js", "text/javascript; charset=utf-8"),
    asset!(
        "app/js/autosizingmodel.js",
        "text/javascript; charset=utf-8"
    ),
    asset!("app/js/badugitool.js", "text/javascript; charset=utf-8"),
    asset!("app/js/badugimodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/badugistudy.js", "text/javascript; charset=utf-8"),
    asset!("app/js/badugitables.js", "text/javascript; charset=utf-8"),
    asset!("app/js/betsizeform.js", "text/javascript; charset=utf-8"),
    asset!("app/js/betsizes.js", "text/javascript; charset=utf-8"),
    asset!("app/js/bunchingform.js", "text/javascript; charset=utf-8"),
    asset!("app/js/incentives.js", "text/javascript; charset=utf-8"),
    asset!("app/js/pageadvanced.js", "text/javascript; charset=utf-8"),
    asset!("app/js/pagesettings.js", "text/javascript; charset=utf-8"),
    asset!("app/js/patterns.js", "text/javascript; charset=utf-8"),
    asset!("app/js/patternsmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/paused.js", "text/javascript; charset=utf-8"),
    asset!("app/js/preflopadvanced.js", "text/javascript; charset=utf-8"),
    asset!("app/js/preflopsettings.js", "text/javascript; charset=utf-8"),
    asset!("app/js/reportsettings.js", "text/javascript; charset=utf-8"),
    asset!("app/js/tunesection.js", "text/javascript; charset=utf-8"),
    asset!("app/js/devicelabel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/multiway.js", "text/javascript; charset=utf-8"),
    asset!("app/js/multiwaymodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/multiwaysettings.js", "text/javascript; charset=utf-8"),
    asset!("app/js/payoutform.js", "text/javascript; charset=utf-8"),
    asset!("app/js/payouts.js", "text/javascript; charset=utf-8"),
    asset!("app/js/rangetext.js", "text/javascript; charset=utf-8"),
    asset!("app/js/reportqueue.js", "text/javascript; charset=utf-8"),
    asset!("app/js/refusals.js", "text/javascript; charset=utf-8"),
    asset!("app/js/running.js", "text/javascript; charset=utf-8"),
    asset!("app/js/formandsolve.js", "text/javascript; charset=utf-8"),
    asset!("app/js/follower.js", "text/javascript; charset=utf-8"),
    asset!("app/js/solvestate.js", "text/javascript; charset=utf-8"),
    asset!("app/js/typed.js", "text/javascript; charset=utf-8"),
    asset!("app/js/defaults.js", "text/javascript; charset=utf-8"),
    asset!("app/js/positions.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflopsettings.js", "text/javascript; charset=utf-8"),
    asset!("app/js/slowquestions.js", "text/javascript; charset=utf-8"),
    asset!("app/js/spotparts.js", "text/javascript; charset=utf-8"),
    asset!("app/js/usedmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/usedsettings.js", "text/javascript; charset=utf-8"),
    asset!("app/js/apiconsole.js", "text/javascript; charset=utf-8"),
    asset!("app/js/ask.js", "text/javascript; charset=utf-8"),
    asset!("app/js/boardtext.js", "text/javascript; charset=utf-8"),
    asset!("app/js/boardview.js", "text/javascript; charset=utf-8"),
    asset!("app/js/branches.js", "text/javascript; charset=utf-8"),
    asset!("app/js/brand.js", "text/javascript; charset=utf-8"),
    asset!("app/js/bubble.js", "text/javascript; charset=utf-8"),
    asset!("app/js/cash.js", "text/javascript; charset=utf-8"),
    asset!("app/js/cashgames.js", "text/javascript; charset=utf-8"),
    asset!("app/js/desktop.js", "text/javascript; charset=utf-8"),
    asset!("app/js/editor.js", "text/javascript; charset=utf-8"),
    asset!("app/js/equitytool.js", "text/javascript; charset=utf-8"),
    asset!("app/js/exploit.js", "text/javascript; charset=utf-8"),
    asset!("app/js/ladder.js", "text/javascript; charset=utf-8"),
    asset!("app/js/nodelock.js", "text/javascript; charset=utf-8"),
    asset!("app/js/laddermodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/exports.js", "text/javascript; charset=utf-8"),
    asset!("app/js/filebrowser.js", "text/javascript; charset=utf-8"),
    asset!("app/js/files.js", "text/javascript; charset=utf-8"),
    asset!("app/js/fit.js", "text/javascript; charset=utf-8"),
    asset!("app/js/frequencies.js", "text/javascript; charset=utf-8"),
    asset!("app/js/holders.js", "text/javascript; charset=utf-8"),
    asset!("app/js/gridnumber.js", "text/javascript; charset=utf-8"),
    asset!("app/js/gridpng.js", "text/javascript; charset=utf-8"),
    asset!("app/js/hand.js", "text/javascript; charset=utf-8"),
    asset!("app/js/handdata.js", "text/javascript; charset=utf-8"),
    asset!("app/js/handcells.js", "text/javascript; charset=utf-8"),
    asset!("app/js/handkit.js", "text/javascript; charset=utf-8"),
    asset!("app/js/handtools.js", "text/javascript; charset=utf-8"),
    asset!("app/js/heat.js", "text/javascript; charset=utf-8"),
    asset!("app/js/help.js", "text/javascript; charset=utf-8"),
    asset!("app/js/home.js", "text/javascript; charset=utf-8"),
    asset!("app/js/icm.js", "text/javascript; charset=utf-8"),
    asset!("app/js/importer.js", "text/javascript; charset=utf-8"),
    asset!("app/js/libmanager.js", "text/javascript; charset=utf-8"),
    asset!("app/js/library.js", "text/javascript; charset=utf-8"),
    asset!("app/js/librarymodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/linechart.js", "text/javascript; charset=utf-8"),
    asset!("app/js/main.js", "text/javascript; charset=utf-8"),
    asset!("app/js/menu.js", "text/javascript; charset=utf-8"),
    asset!("app/js/models.js", "text/javascript; charset=utf-8"),
    asset!("app/js/mttstacks.js", "text/javascript; charset=utf-8"),
    asset!("app/js/myhands.js", "text/javascript; charset=utf-8"),
    asset!("app/js/nodecmds.js", "text/javascript; charset=utf-8"),
    asset!("app/js/pftree.js", "text/javascript; charset=utf-8"),
    asset!("app/js/play.js", "text/javascript; charset=utf-8"),
    asset!("app/js/playmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/plots.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/bestresponse.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/common.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/decision.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/files.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/ladder.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/nodelocks.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/setup.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/side.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/sims.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/solving.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflop/values.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflopform.js", "text/javascript; charset=utf-8"),
    asset!("app/js/postflopcalc.js", "text/javascript; charset=utf-8"),
    asset!("app/js/practice.js", "text/javascript; charset=utf-8"),
    asset!("app/js/practicemodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/problem.js", "text/javascript; charset=utf-8"),
    asset!("app/js/preflop.js", "text/javascript; charset=utf-8"),
    asset!("app/js/range.js", "text/javascript; charset=utf-8"),
    asset!("app/js/rangeviewer.js", "text/javascript; charset=utf-8"),
    asset!("app/js/rarenote.js", "text/javascript; charset=utf-8"),
    asset!("app/js/qualitymodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/qualitynote.js", "text/javascript; charset=utf-8"),
    asset!("app/js/fromhere.js", "text/javascript; charset=utf-8"),
    asset!("app/js/fromheremodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/othersizes.js", "text/javascript; charset=utf-8"),
    asset!("app/js/othersizesmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/rarespots.js", "text/javascript; charset=utf-8"),
    asset!("app/js/hatch.js", "text/javascript; charset=utf-8"),
    asset!("app/js/report.js", "text/javascript; charset=utf-8"),
    asset!("app/js/samplers.js", "text/javascript; charset=utf-8"),
    asset!("app/js/seats.js", "text/javascript; charset=utf-8"),
    asset!("app/js/settings.js", "text/javascript; charset=utf-8"),
    asset!("app/js/stoprule.js", "text/javascript; charset=utf-8"),
    asset!("app/js/settingsdialog.js", "text/javascript; charset=utf-8"),
    asset!("app/js/sidebyside.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simscreen.js", "text/javascript; charset=utf-8"),
    asset!("app/js/strip.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simsmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/blockersmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/foldmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simspost.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simspre.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simspremodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simsreport.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simsreportmodel.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simslibrary.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simsstore.js", "text/javascript; charset=utf-8"),
    asset!("app/js/simstourney.js", "text/javascript; charset=utf-8"),
    asset!("app/js/solve.js", "text/javascript; charset=utf-8"),
    asset!("app/js/spot.js", "text/javascript; charset=utf-8"),
    asset!("app/js/spotform.js", "text/javascript; charset=utf-8"),
    asset!("app/js/stale.js", "text/javascript; charset=utf-8"),
    asset!("app/js/structpick.js", "text/javascript; charset=utf-8"),
    asset!("app/js/structures.js", "text/javascript; charset=utf-8"),
    asset!("app/js/study.js", "text/javascript; charset=utf-8"),
    asset!("app/js/tools.js", "text/javascript; charset=utf-8"),
    asset!("app/js/tourney.js", "text/javascript; charset=utf-8"),
    asset!("app/js/tourneyform.js", "text/javascript; charset=utf-8"),
    asset!("app/js/tracker.js", "text/javascript; charset=utf-8"),
    asset!("app/js/trainer.js", "text/javascript; charset=utf-8"),
    asset!("app/js/treeform.js", "text/javascript; charset=utf-8"),
    asset!("app/js/turncards.js", "text/javascript; charset=utf-8"),
    asset!("app/js/ui.js", "text/javascript; charset=utf-8"),
    asset!("app/js/update.js", "text/javascript; charset=utf-8"),
    asset!("app/js/whymodel.js", "text/javascript; charset=utf-8"),
];

/// How a server is started.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// One line per request on stderr.
    pub log_requests: bool,
    /// Host names (without port) that requests may be addressed to, besides `localhost`,
    /// `127.0.0.1`, `[::1]` and the address the server is bound to. For a server that is
    /// reached under a name of its machine or through a proxy.
    pub allow_hosts: Vec<String>,
}

/// The host names a server answers to, in the form [`host_name`] gives them.
struct Hosts(Vec<String>);

impl Hosts {
    fn new(bound: &SocketAddr, extra: &[String]) -> Hosts {
        let mut names = vec!["localhost".to_string(), "127.0.0.1".to_string(), "[::1]".to_string()];
        // A server bound to every interface (0.0.0.0) has no address of its own to add.
        if !bound.ip().is_unspecified() {
            names.push(match bound.ip() {
                std::net::IpAddr::V4(ip) => ip.to_string(),
                std::net::IpAddr::V6(ip) => format!("[{ip}]"),
            });
        }
        names.extend(extra.iter().filter_map(|name| host_name(name)));
        names.sort();
        names.dedup();
        Hosts(names)
    }

    fn allows(&self, host_header: Option<&str>) -> bool {
        host_header.and_then(host_name).is_some_and(|name| self.0.contains(&name))
    }
}

/// The host of a `Host` header or of an `--allow-host` value: without port, in lower case,
/// without the dot that may end a full name, IPv6 in brackets. `None` if it is not one.
pub fn host_name(text: &str) -> Option<String> {
    let text = text.trim();
    let host = if text.starts_with('[') {
        let end = text.find(']')?;
        let rest = &text[end + 1..];
        if !(rest.is_empty() || rest.strip_prefix(':').is_some_and(|port| port.bytes().all(|b| b.is_ascii_digit()))) {
            return None;
        }
        &text[..=end]
    } else {
        match text.rsplit_once(':') {
            // A bare IPv6 address, as `--allow-host ::1` may give it.
            Some((before, _)) if before.contains(':') => return text.parse::<Ipv6Addr>().ok().map(|ip| format!("[{ip}]")),
            Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
            Some(_) => return None,
            None => text,
        }
    };
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._[]:".contains(&b));
    plain.then_some(host)
}

/// A running HTTP server. Dropping it stops accepting connections; requests
/// already being served finish on their own threads.
pub struct HttpServer {
    addr: SocketAddr,
    stopping: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    allowed_hosts: Vec<String>,
}

impl HttpServer {
    /// Binds `addr` (for example `127.0.0.1:8787`, or port 0 for any free port) and starts serving.
    pub fn bind(addr: &str, log_requests: bool) -> io::Result<HttpServer> {
        HttpServer::bind_with(addr, Options { log_requests, ..Options::default() })
    }

    /// Like [`HttpServer::bind`], with every option.
    pub fn bind_with(addr: &str, options: Options) -> io::Result<HttpServer> {
        HttpServer::start_with(TcpListener::bind(addr)?, options)
    }

    /// Starts serving on a listener. With `log_requests`, one line per request goes to stderr.
    pub fn start(listener: TcpListener, log_requests: bool) -> io::Result<HttpServer> {
        HttpServer::start_with(listener, Options { log_requests, ..Options::default() })
    }

    pub fn start_with(listener: TcpListener, options: Options) -> io::Result<HttpServer> {
        let addr = listener.local_addr()?;
        crate::update::boot();
        let stopping = Arc::new(AtomicBool::new(false));
        let hosts = Arc::new(Hosts::new(&addr, &options.allow_hosts));
        let allowed_hosts = hosts.0.clone();
        let accept = {
            let stopping = Arc::clone(&stopping);
            thread::Builder::new()
                .name("theta-http-accept".into())
                .spawn(move || accept_loop(listener, &stopping, options.log_requests, hosts))?
        };
        Ok(HttpServer { addr, stopping, accept: Some(accept), allowed_hosts })
    }

    /// The host names (without port) that `/api` requests may be addressed to.
    pub fn allowed_hosts(&self) -> &[String] {
        &self.allowed_hosts
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Address of the GUI.
    pub fn url(&self) -> String {
        format!("http://{}/", self.addr)
    }

    /// Blocks for as long as the server runs.
    pub fn wait(mut self) {
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // The accept loop only looks at the flag when a connection arrives: make one.
        let mut wake = self.addr;
        if wake.ip().is_unspecified() {
            wake.set_ip(if wake.is_ipv4() { Ipv4Addr::LOCALHOST.into() } else { Ipv6Addr::LOCALHOST.into() });
        }
        let woken = TcpStream::connect_timeout(&wake, Duration::from_secs(1)).is_ok();
        if let Some(accept) = self.accept.take() {
            if woken {
                let _ = accept.join();
            }
        }
    }
}

fn accept_loop(listener: TcpListener, stopping: &AtomicBool, log_requests: bool, hosts: Arc<Hosts>) {
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        if stopping.load(Ordering::SeqCst) {
            break;
        }
        let stream = match stream {
            Ok(stream) => stream,
            Err(_) => {
                // Usually the process is out of file descriptors; wait for some to be closed.
                thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        if open.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            let _ = send(&stream, &Reply::error(503, "too many connections"), false, false);
            continue;
        }
        open.fetch_add(1, Ordering::SeqCst);
        let slot = Slot(Arc::clone(&open));
        let hosts = Arc::clone(&hosts);
        let spawned = thread::Builder::new().name("theta-http-connection".into()).spawn(move || {
            let _slot = slot;
            // An error here is a client that went away or stalled; there is nobody to tell.
            let _ = serve_connection(stream, log_requests, &hosts);
        });
        if let Err(e) = spawned {
            eprintln!("{}: could not start a connection thread: {e}", theta_runtime::programs::WEBSITE);
        }
    }
}

/// One of the `MAX_CONNECTIONS` places, given back when the connection's thread ends.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Request {
    method: String,
    /// The request target as sent, with any query string.
    target: String,
    /// Header names in lower case.
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Whether the client wants the connection kept open afterwards.
    keep_alive: bool,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn path(&self) -> &str {
        self.target.split(['?', '#']).next().unwrap_or("")
    }
}

struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    /// Value of an `Allow` header, for 405.
    allow: Option<&'static str>,
    /// File name of a `Content-Disposition: attachment` header, for downloads.
    attachment: Option<String>,
    /// Value of a `Location` header, for redirects.
    location: Option<&'static str>,
}

impl Reply {
    /// Every JSON answer goes through here, so this is where an error's fault (code, field, plain, fix) joins its text.
    fn json(status: u16, value: &Value) -> Reply {
        let mut told;
        let value = if theta_runtime::fault::has_error(value) {
            told = value.clone();
            theta_runtime::fault::annotate(&mut told);
            &told
        } else {
            value
        };
        Reply { status, content_type: "application/json", body: value.to_string().into_bytes(), allow: None, attachment: None, location: None }
    }

    fn error(status: u16, error: impl Into<Error>) -> Reply {
        let error = error.into();
        error.log();
        Reply::json(status, &error.json())
    }

    fn method_not_allowed(allow: &'static str) -> Reply {
        Reply { allow: Some(allow), ..Reply::error(405, err!("method not allowed; use {allow}")) }
    }

    /// 302 to `to` (a path on this server). A browser keeps the address's #fragment.
    fn redirect(to: &'static str) -> Reply {
        Reply {
            status: 302,
            content_type: "text/plain; charset=utf-8",
            body: format!("moved to {to}").into_bytes(),
            allow: None,
            attachment: None,
            location: Some(to),
        }
    }
}

/// What reading from a connection produced.
enum Incoming {
    Request(Request),
    /// The client closed the connection between requests.
    Closed,
    /// Not a request we can serve; the rest of it may still be on the wire.
    Refused(Reply),
}

fn serve_connection(stream: TcpStream, log_requests: bool, hosts: &Hosts) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    loop {
        match read_request(&mut reader, &stream, hosts)? {
            Incoming::Closed => return Ok(()),
            Incoming::Refused(reply) => {
                send(&stream, &reply, false, false)?;
                // We lost the framing, so the connection ends here. Closing it with part of the
                // request unread would reset it and could cost the client the reply: say that
                // we are done, then take what it is still sending, within reason.
                stream.shutdown(Shutdown::Write)?;
                stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                let _ = io::copy(&mut reader.by_ref().take(8 * MAX_BODY_BYTES as u64), &mut io::sink());
                return Ok(());
            }
            Incoming::Request(request) => {
                let started = Instant::now();
                let reply = route(&request, &stream, hosts);
                let sent = send(&stream, &reply, request.keep_alive, request.method == "HEAD");
                if log_requests {
                    let note = sent.as_ref().err().map(|e| format!(" (not delivered: {e})")).unwrap_or_default();
                    let seconds = started.elapsed().as_secs_f64();
                    eprintln!("{} {} {} {seconds:.3}s{note}", request.method, request.target, reply.status);
                }
                sent?;
                if !request.keep_alive {
                    // A graceful end: say we are done (FIN), then take what the client may still send until it
                    // closes. Windows resets a socket closed with input unread, and the reset can throw away the
                    // reply before the client has read it (public CI, Windows, 2026-12-18: os error 10054 in
                    // theta-server's update test). Each connection has its own thread, so the short wait costs none.
                    let _ = stream.shutdown(Shutdown::Write);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = io::copy(&mut reader.by_ref().take(64 * 1024), &mut io::sink());
                    return Ok(());
                }
            }
        }
    }
}

/// Reads one line of the request head, without its line ending. `budget` is what is left of `MAX_HEAD_BYTES`.
fn read_head_line(reader: &mut BufReader<TcpStream>, budget: &mut u64) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    let read = reader.by_ref().take(*budget).read_until(b'\n', &mut line)? as u64;
    *budget -= read;
    if line.last() != Some(&b'\n') {
        // End of stream, or the budget ran out in the middle of a line.
        return Ok(None);
    }
    line.pop();
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(String::from_utf8(line).ok())
}

fn read_request(reader: &mut BufReader<TcpStream>, stream: &TcpStream, hosts: &Hosts) -> io::Result<Incoming> {
    let refuse = |status: u16, message: &str| Incoming::Refused(Reply::error(status, Error::new(message)));
    let mut budget = MAX_HEAD_BYTES;

    if reader.fill_buf()?.is_empty() {
        return Ok(Incoming::Closed);
    }
    let Some(request_line) = read_head_line(reader, &mut budget)? else {
        return Ok(refuse(400, "malformed request line"));
    };
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Ok(refuse(400, "malformed request line"));
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Ok(refuse(400, "only HTTP/1.0 and HTTP/1.1 are supported"));
    }

    let mut headers = Vec::new();
    loop {
        let Some(line) = read_head_line(reader, &mut budget)? else {
            return Ok(if budget == 0 {
                refuse(431, "request headers are too large")
            } else {
                refuse(400, "malformed headers")
            });
        };
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Ok(refuse(400, "malformed header"));
        };
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());

    if header("transfer-encoding").is_some() {
        return Ok(refuse(501, "send the body with Content-Length; transfer encodings are not supported"));
    }
    let length = match header("content-length").map(str::parse::<u64>) {
        None => 0,
        Some(Ok(length)) => length,
        Some(Err(_)) => return Ok(refuse(400, "malformed Content-Length")),
    };
    // Arguments are small; only a file that is uploaded may be large, and only by a request that `route` will
    // take (a known host, no other site's origin): the body is read into memory before `route` sees it, so another
    // web page could otherwise make the server hold 512 MiB per request.
    let same_site = header("origin").is_none_or(|origin| {
        origin.split_once("://").is_some_and(|(_, authority)| authority.eq_ignore_ascii_case(header("host").unwrap_or("")))
    });
    let upload = target.split('?').next() == Some("/api/fs/upload") && hosts.allows(header("host")) && same_site;
    let limit = if upload { crate::files::MAX_UPLOAD_BYTES } else { MAX_BODY_BYTES };
    if length > limit as u64 {
        return Ok(refuse(413, &format!("request body is larger than {limit} bytes")));
    }
    if header("expect").is_some_and(|v| v.eq_ignore_ascii_case("100-continue")) {
        let mut out = stream;
        out.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = vec![0; length as usize];
    reader.read_exact(&mut body)?;

    let connection = header("connection").unwrap_or("").to_ascii_lowercase();
    let keep_alive = if version == "HTTP/1.1" { connection != "close" } else { connection == "keep-alive" };
    Ok(Incoming::Request(Request { method: method.to_string(), target: target.to_string(), headers, body, keep_alive }))
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        302 => "Found",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "",
    }
}

fn send(mut stream: &TcpStream, reply: &Reply, keep_alive: bool, head_only: bool) -> io::Result<()> {
    let mut message = format!(
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Connection: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'self'; img-src 'self' blob:; frame-ancestors 'none'\r\n",
        reply.status,
        reason(reply.status),
        reply.content_type,
        reply.body.len(),
        if keep_alive { "keep-alive" } else { "close" },
    )
    .into_bytes();
    if let Some(allow) = reply.allow {
        message.extend_from_slice(format!("Allow: {allow}\r\n").as_bytes());
    }
    if let Some(location) = reply.location {
        message.extend_from_slice(format!("Location: {location}\r\n").as_bytes());
    }
    if let Some(name) = &reply.attachment {
        // The plain name for old clients, the exact one (RFC 5987) for the rest.
        let plain: String =
            name.chars().map(|c| if (c.is_ascii_graphic() && c != '"' && c != '\\') || c == ' ' { c } else { '_' }).collect();
        let mut exact = String::new();
        for byte in name.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                exact.push(byte as char);
            } else {
                exact.push_str(&format!("%{byte:02X}"));
            }
        }
        let header = format!("Content-Disposition: attachment; filename=\"{plain}\"; filename*=UTF-8''{exact}\r\n");
        message.extend_from_slice(header.as_bytes());
    }
    message.extend_from_slice(b"\r\n");
    if !head_only {
        message.extend_from_slice(&reply.body);
    }
    stream.write_all(&message)?;
    stream.flush()
}

/// To a caller that closed its side of the connection and reads on: from here it looks as one that has gone.
const HUNG_UP: &str = "stopped: your side of the connection was closed before the answer was there; keep it open until it is, or run it in the background (POST /api/jobs/<operation>)";

/// How often it is looked whether a caller is still there. (A look is one system call. A page gives a count up by hanging up, and its next question
/// to the same spot waits until that was seen: no longer than a person notices.)
const STILL_THERE: Duration = Duration::from_millis(20);

/// Does `work` while its caller waits at the other end of `caller`, and sets its flag when nobody is there any more: a program that gave up (its own
/// time limit, a closed page) would else leave a solve on every core that nobody reads. Returns what came of it, and whether the caller had left.
fn while_connected<R>(caller: &TcpStream, work: impl FnOnce(&Arc<AtomicBool>) -> R) -> (R, bool) {
    let gone = Arc::<AtomicBool>::default();
    let Ok(()) = caller.set_nonblocking(true) else { return (work(&gone), false) };
    let (over, ended) = std::sync::mpsc::channel::<()>();
    let (out, left) = std::thread::scope(|scope| {
        let gone = &gone;
        let watch = scope.spawn(move || {
            // (The next request of the same connection, sent early, is no end.)
            let left = || match caller.peek(&mut [0]) {
                Ok(read) => read == 0,
                Err(e) => !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted),
            };
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = ended.recv_timeout(STILL_THERE) {
                if left() {
                    gone.store(true, Ordering::Relaxed);
                    return true;
                }
            }
            false
        });
        let out = work(gone);
        drop(over);
        (out, watch.join().unwrap_or(false))
    });
    let _ = caller.set_nonblocking(false);
    (out, left)
}

fn route(request: &Request, caller: &TcpStream, hosts: &Hosts) -> Reply {
    let path = request.path();
    let reading = request.method == "GET" || request.method == "HEAD";

    // Before anything else, also for requests that only read: see the head of this file.
    if (path == "/api" || path.starts_with("/api/")) && !hosts.allows(request.header("host")) {
        let host = request.header("host").unwrap_or("");
        return Reply::error(
            403,
            format!(
                "requests addressed to the host \"{host}\" are refused; this server answers to {}. \
                 Start it with --allow-host NAME to add a name",
                hosts.0.join(", ")
            ),
        );
    }
    if path == "/api/server" {
        return if reading { Reply::json(200, &crate::system::status()) } else { Reply::method_not_allowed("GET, HEAD") };
    }

    if path == "/api/operations" {
        return if reading { Reply::json(200, &operations_json()) } else { Reply::method_not_allowed("GET, HEAD") };
    }
    if path == "/api/jobs" {
        return if reading { Reply::json(200, &theta_api::control::list()) } else { Reply::method_not_allowed("GET, HEAD") };
    }
    if let Some(topic) = path.strip_prefix("/api/operations/") {
        if !reading {
            return Reply::method_not_allowed("GET, HEAD");
        }
        return match theta_api::reference::topic(topic) {
            Ok(output) => Reply::json(200, &json!({"result": output.json, "text": output.text})),
            Err(message) => Reply::error(404, message),
        };
    }
    if let Some(rest) = path.strip_prefix("/api/jobs/") {
        return jobs(request, rest);
    }
    if let Some(rest) = path.strip_prefix("/api/live").filter(|rest| rest.is_empty() || rest.starts_with('/')) {
        if !reading {
            if let Some(origin) = foreign_origin(request) {
                return Reply::error(403, err!("cross-origin request from {origin} refused"));
            }
        }
        return match crate::live::handle(&request.method, rest.trim_start_matches('/'), &request.body) {
            crate::live::Answer::Json(status, value) => Reply::json(status, &value),
            crate::live::Answer::MethodNotAllowed(allow) => Reply::method_not_allowed(allow),
        };
    }
    if let Some(rest) = path.strip_prefix("/api/update").filter(|rest| rest.is_empty() || rest.starts_with('/')) {
        if !reading {
            if let Some(origin) = foreign_origin(request) {
                return Reply::error(403, err!("cross-origin request from {origin} refused"));
            }
        }
        return match crate::update::handle(&request.method, rest.trim_start_matches('/'), &request.body) {
            crate::update::Answer::Json(status, value) => Reply::json(status, &value),
            crate::update::Answer::MethodNotAllowed(allow) => Reply::method_not_allowed(allow),
        };
    }
    if let Some(what) = path.strip_prefix("/api/fs/") {
        if !reading {
            if let Some(origin) = foreign_origin(request) {
                return Reply::error(403, err!("cross-origin request from {origin} refused"));
            }
        }
        let query = request.target.split_once('?').map_or("", |(_, q)| q.split('#').next().unwrap_or(""));
        return match crate::files::handle(&request.method, what, query, &request.body) {
            crate::files::Answer::Json(status, value) => Reply::json(status, &value),
            crate::files::Answer::File(name, body) => {
                Reply { status: 200, content_type: "application/octet-stream", body, allow: None, attachment: Some(name), location: None }
            }
            crate::files::Answer::MethodNotAllowed(allow) => Reply::method_not_allowed(allow),
        };
    }
    if let Some(name) = path.strip_prefix("/api/") {
        if theta_api::operation(name).is_none() {
            return Reply::error(404, err!("unknown operation \"{name}\"; GET /api/operations lists them"));
        }
        if request.method != "POST" {
            return Reply::method_not_allowed("POST");
        }
        if let Some(origin) = foreign_origin(request) {
            return Reply::error(403, err!("cross-origin request from {origin} refused"));
        }
        // No body means no arguments.
        let args = if request.body.iter().all(u8::is_ascii_whitespace) {
            json!({})
        } else {
            match serde_json::from_slice(&request.body) {
                Ok(args) => args,
                Err(e) => return Reply::error(400, Error::from(e).context("the request body is not valid JSON")),
            }
        };
        let (done, left) = while_connected(caller, |gone| run_operation(name, &args, gone));
        return match done {
            // (Who closed only its sending side still reads: it asked for a whole answer, and this is none.)
            Ok(output) if left && output.was_stopped() => Reply::error(400, err!("{HUNG_UP}")),
            Ok(output) => Reply::json(200, &json!({"result": output.json, "text": output.text})),
            Err(Failure::Rejected(message)) => Reply::error(400, message),
            Err(Failure::Internal(message)) => Reply::error(500, message),
        };
    }

    // The GUI is the app (/app/). "/" and the pages of the interfaces it replaced (Classic at "/",
    // Studio, Lab, the first postflop page) send the browser to the matching page of the app.
    if let Some(to) = legacy_page(path) {
        return if reading { Reply::redirect(to) } else { Reply::method_not_allowed("GET, HEAD") };
    }

    // A directory's page is its index.html ("/app/" the app).
    let index;
    let file = if path.ends_with('/') {
        index = format!("{}index.html", path.trim_start_matches('/'));
        index.as_str()
    } else {
        path.trim_start_matches('/')
    };
    if let Some(reply) = development_file(file, reading) {
        return reply;
    }
    match ASSETS.iter().find(|asset| asset.path == file) {
        Some(_) if !reading => Reply::method_not_allowed("GET, HEAD"),
        Some(asset) => Reply { status: 200, content_type: asset.content_type, body: asset.body.to_vec(), allow: None, attachment: None, location: None },
        None => Reply::error(404, err!("nothing at {path}")),
    }
}

/// Where a page of the GUI that was removed in December 2026 now is in the app, or "/" -> the app.
fn legacy_page(path: &str) -> Option<&'static str> {
    match path {
        "/" | "/index.html" => Some("/app/"),
        "/app" => Some("/app/"),
        _ if path == "/studio" || path.starts_with("/studio/") => Some("/app/#/preflop"),
        _ if path == "/lab" || path.starts_with("/lab/") => Some("/app/"),
        _ if path == "/postflop" || path.starts_with("/postflop/") => Some("/app/#/postflop"),
        _ => None,
    }
}

/// For work on the GUI: with `THETA_WEB_DIR` set to `crates/theta-server/web`, its files are read
/// from there on every request instead of from the binary, so an edit shows on reload.
/// Whether `file` (a request path) names a file inside THETA_WEB_DIR: no empty or dot parts, and no `\\` or `:`,
/// which Windows reads as separators and drives (`a\\..\\..\\x.md`, `C:x.md` left the folder there).
fn development_path(file: &str) -> bool {
    !file.split('/').any(|part| part.is_empty() || part.starts_with('.') || part.contains(['\\', ':']))
}

fn development_file(file: &str, reading: bool) -> Option<Reply> {
    let dir = theta_runtime::environment::WEB_DIR.get()?;
    if !development_path(file) {
        return None;
    }
    let content_type = match file.rsplit('.').next()? {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "md" => "text/markdown; charset=utf-8",
        _ => return None,
    };
    let body = std::fs::read(std::path::Path::new(&dir).join(file)).ok()?;
    Some(if reading { Reply { status: 200, content_type, body, allow: None, attachment: None, location: None } } else { Reply::method_not_allowed("GET, HEAD") })
}

/// Operations that run in the background (`theta_api::control`), so that a
/// long calculation can be watched and stopped:
///
/// * `POST /api/jobs/<operation>` with the arguments starts one: `{"job": n}`;
/// * `GET /api/jobs` lists what works here or waits to: the jobs, every operation somebody waits for the answer of
///   (`POST /api/<operation>`), the live hands and the flop reports, newest first ([`theta_runtime::running::Work`]);
/// * `GET /api/jobs/<n>/arguments` says what it was asked: `{"operation", "arguments"}`;
/// * `GET /api/jobs/<n>` says where it stands: `{"job", "operation", "state": "running" | "done" |
///   "failed", "stopping", "progress": {..} | null}` and, once it is over, `"result"` and `"text"` or `"error"`;
/// * `POST /api/jobs/<n>/cancel` stops its sampling; the job then ends as `"done"` with what it
///   has, `"cancelled": true` in its result;
/// * `DELETE /api/jobs/<n>` forgets a job that is over (a running one is only stopped).
fn jobs(request: &Request, rest: &str) -> Reply {
    let reading = request.method == "GET" || request.method == "HEAD";
    let unknown = |id: u64| Reply::error(404, theta_runtime::fault::said::job_gone().text(format!("no job {id}")));
    if !reading {
        if let Some(origin) = foreign_origin(request) {
            return Reply::error(403, err!("cross-origin request from {origin} refused"));
        }
    }
    let (first, action) = rest.split_once('/').map_or((rest, None), |(a, b)| (a, Some(b)));
    if let Ok(id) = first.parse::<u64>() {
        return match (request.method.as_str(), action) {
            ("GET" | "HEAD", None) => theta_api::control::status(id).map_or_else(|| unknown(id), |status| Reply::json(200, &status)),
            ("GET" | "HEAD", Some("arguments")) => theta_api::control::arguments(id).map_or_else(|| unknown(id), |asked| Reply::json(200, &json!(asked))),
            ("POST", Some("cancel")) if theta_api::control::cancel(id) => Reply::json(200, &json!({"job": id, "cancelling": true})),
            ("DELETE", None) if theta_api::control::forget(id) => Reply::json(200, &json!({"job": id})),
            ("POST", Some("cancel")) | ("DELETE", None) => unknown(id),
            (_, None) => Reply::method_not_allowed("GET, HEAD, DELETE"),
            (_, Some("cancel")) => Reply::method_not_allowed("POST"),
            (_, Some("arguments")) => Reply::method_not_allowed("GET, HEAD"),
            _ => Reply::error(404, err!("nothing at {}", request.path())),
        };
    }
    if action.is_some() || theta_api::operation(first).is_none() {
        return Reply::error(404, err!("unknown operation \"{first}\"; GET /api/operations lists them"));
    }
    if request.method != "POST" {
        return Reply::method_not_allowed("POST");
    }
    let args = if request.body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(&request.body) {
            Ok(args) => args,
            Err(e) => return Reply::error(400, Error::from(e).context("the request body is not valid JSON")),
        }
    };
    let args = match crate::files::confine_operation(first, args) {
        Ok(args) => args,
        // 400, as the same check gives the operation answered at once (`POST /api/<operation>`).
        Err(message) => return Reply::error(400, message),
    };
    match theta_api::control::start(first, args) {
        Ok(id) => Reply::json(202, &json!({"job": id})),
        Err(message) => Reply::error(500, message),
    }
}

fn operations_json() -> Value {
    let operations: Vec<Value> = theta_api::operations()
        .iter()
        .map(|op| json!({"name": op.name, "description": op.description, "input_schema": op.input_schema}))
        .collect();
    json!({"operations": operations})
}

/// A browser sends `Origin` with every cross-site POST. Refusing those keeps other
/// web pages from running calculations on this machine. Returns the offending origin.
fn foreign_origin(request: &Request) -> Option<String> {
    let origin = request.header("origin")?;
    let host = request.header("host").unwrap_or("");
    let same = origin.split_once("://").is_some_and(|(_, authority)| authority.eq_ignore_ascii_case(host));
    (!same).then(|| origin.to_string())
}

#[cfg(test)]
mod tests {
    use super::{development_path, host_name, Hosts, ASSETS};

    #[test]
    fn development_files_stay_in_their_folder() {
        for ok in ["app/index.html", "app/js/api.js"] {
            assert!(development_path(ok), "{ok}");
        }
        for bad in ["../x.md", "app/../x.md", "a\\..\\..\\x.md", "C:x.md", "app/C:\\x.md", ".git/x", "app//x.js", ""] {
            assert!(!development_path(bad), "{bad}");
        }
    }
    use std::path::Path;

    #[test]
    fn host_names_are_read_without_port() {
        assert_eq!(host_name("localhost:8787").as_deref(), Some("localhost"));
        assert_eq!(host_name("LocalHost").as_deref(), Some("localhost"));
        assert_eq!(host_name("127.0.0.1:1").as_deref(), Some("127.0.0.1"));
        assert_eq!(host_name("[::1]:8787").as_deref(), Some("[::1]"));
        assert_eq!(host_name("[::1]").as_deref(), Some("[::1]"));
        assert_eq!(host_name("::1").as_deref(), Some("[::1]"));
        assert_eq!(host_name("solver.lan.:80").as_deref(), Some("solver.lan"));
        assert_eq!(host_name(""), None);
        assert_eq!(host_name("a b"), None);
        assert_eq!(host_name("host:port"), None);
        assert_eq!(host_name("[::1]x"), None);
        assert_eq!(host_name("evil.example/127.0.0.1"), None);
    }

    #[test]
    fn only_known_hosts_are_allowed() {
        let loopback = Hosts::new(&"127.0.0.1:8787".parse().unwrap(), &[]);
        for host in ["localhost", "localhost:8787", "LOCALHOST:1", "127.0.0.1:8787", "[::1]:8787", "localhost."] {
            assert!(loopback.allows(Some(host)), "{host}");
        }
        for host in
            ["evil.example", "evil.example:8787", "127.0.0.1.evil.example", "localhost.evil.example", "192.168.1.5", "", "127.0.0.2"]
        {
            assert!(!loopback.allows(Some(host)), "{host}");
        }
        assert!(!loopback.allows(None));

        // The address the server is bound to, and names given on the command line.
        let extra = ["Solver.lan".to_string(), "10.0.0.7:8787".to_string(), "not a host".to_string()];
        let lan = Hosts::new(&"192.168.1.5:80".parse().unwrap(), &extra);
        for host in ["192.168.1.5", "192.168.1.5:80", "solver.lan:80", "10.0.0.7", "localhost"] {
            assert!(lan.allows(Some(host)), "{host}");
        }
        assert!(!lan.allows(Some("192.168.1.6")));

        // Bound to every interface: no address of its own.
        let any = Hosts::new(&"0.0.0.0:80".parse().unwrap(), &[]);
        assert!(any.allows(Some("localhost:80")));
        assert!(!any.allows(Some("0.0.0.0:80")));
        assert!(!any.allows(Some("192.168.1.5:80")));
        let v6 = Hosts::new(&"[fe80::1]:80".parse().unwrap(), &[]);
        assert!(v6.allows(Some("[fe80::1]:80")));
    }

    fn files_under(dir: &Path, root: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files_under(&path, root, found);
            } else {
                found.push(path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/"));
            }
        }
    }

    #[test]
    fn every_web_file_is_embedded() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
        let mut on_disk = Vec::new();
        files_under(&root, &root, &mut on_disk);
        on_disk.retain(|f| !f.ends_with(".DS_Store"));
        on_disk.sort();
        let mut embedded: Vec<String> = ASSETS.iter().map(|a| a.path.to_string()).collect();
        embedded.sort();
        assert_eq!(on_disk, embedded, "web/ and the ASSETS table differ");
    }
}
