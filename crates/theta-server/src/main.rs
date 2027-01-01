//! `theta-website mcp` and `theta-website http`: the calculator for agents and for the web GUI.

use std::io::Write;
use std::process::ExitCode;
use theta_server::http::{HttpServer, Options, DEFAULT_ADDR};

/// mimalloc: faster than the system allocator for the many small allocations of tree
/// building and reports; what is computed does not depend on it.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const USAGE: &str = "\
Theta, the poker solver, as a web page on this computer.

Usage:
  theta-website                      the app: prints its address (http://127.0.0.1:8787/) to open in a browser
  theta-website mcp [--root DIR]      MCP server on stdin/stdout (JSON-RPC 2.0, one message per line)
  theta-website http [--addr ADDR] [--root DIR] [--allow-host NAME].. [--compat fixed|hrc]
                                   the same with options: the app and its HTTP/JSON API (default 127.0.0.1:8787; port 0 picks a free one).
                                   --compat hrc reproduces HRC's own bugs (as THETA_COMPAT=hrc does; README
                                   \"Known bugs and differences\"); the default is the fixed behaviour.
                                   Every file the server reads or writes is in DIR (default ~/theta; --workspace
                                   is the old name): the file dialogs cannot leave it, requests naming a
                                   file elsewhere are refused, unsaved hands go to DIR/work and temporary
                                   files to DIR/tmp.
                                   The API reads and writes this user's files and has no authentication:
                                   keep ADDR on the loopback interface unless everyone who can reach the
                                   port may do that. Requests must be addressed to localhost, 127.0.0.1,
                                   [::1] or ADDR's own address; --allow-host adds a name (repeatable), for
                                   a server reached under a name of its machine or through a proxy

HTTP API:
  GET  /api/operations             operations and the JSON schema of their arguments
  POST /api/<operation>            JSON arguments in, {\"result\": .., \"text\": ..} or {\"error\": ..} out
  POST /api/jobs/<operation>       the same in the background: {\"job\": n}; GET /api/jobs/<n>, POST /api/jobs/<n>/cancel
  POST /api/live                   a hand kept in memory: {\"session\": id}; GET /api/live/<id>, POST /api/live/<id>/steps
                                   (enumerated) or /run and /save (Monte Carlo), /result, /cancel, DELETE /api/live/<id>.
                                   At most THETA_LIVE_SESSIONS (8) are kept, each for THETA_LIVE_IDLE_SECONDS (3600) after
                                   its last use, their trees in THETA_LIVE_MEMORY_PERCENT (50) of the machine's memory; a
                                   Monte Carlo hand with changes is written every THETA_LIVE_AUTOSAVE_SECONDS (300)
  GET  /api/fs/list?path=DIR       files for the GUI (also info, stat, download, upload, mkdir, remove)
  GET  /api/server                 memory of the server process and of the machine, the compatibility mode
  GET  /api/update                 whether a newer version of the program was released; POST /api/update/check asks
                                   now, POST /api/update/apply installs it (git pull --ff-only, cargo build --release)
                                   and restarts the server. The public version file is read after the start and every
                                   ten minutes; not with THETA_NO_UPDATE_CHECK=1
  GET  /                           the GUI
";

/// Every file of the server in one directory: `dir`, or `~/theta`.
fn confine(dir: Option<&str>, announce: bool) -> Result<(), String> {
    let root = theta_server::files::confine_to(
        dir.map_or_else(theta_server::files::default_root, std::path::PathBuf::from),
    )?;
    if announce {
        eprintln!(
            "{}: files in {}",
            theta_runtime::programs::WEBSITE,
            root.display()
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    // x86_64: the x86-64-v3 build beside this one, if any (on by default; THETA_X86_LEVEL=baseline: off).
    theta_runtime::x86_level::select_build();
    theta_runtime::environment::start();
    theta_server::system::mark_started();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["mcp", rest @ ..] => {
            let root = match rest {
                [] => None,
                ["--root" | "--workspace", dir] => Some(*dir),
                _ => {
                    eprint!("{USAGE}");
                    return ExitCode::from(2);
                }
            };
            confine(root, false).and_then(|_| {
                theta_server::mcp::serve(std::io::stdin().lock(), std::io::stdout())
                    .map_err(|e| e.to_string())
            })
        }
        // Without a word, and with an option first, it is the app.
        [] | ["http" | "--addr" | "--root" | "--workspace" | "--allow-host" | "--compat", ..] => match http_options(args.strip_prefix(&["http"]).unwrap_or(&args)) {
            Some(options) => {
                // Before anything asks for the mode.
                if let Some(mode) = options.compat {
                    theta_preflop::compat::set(mode);
                }
                if let Err(message) = confine(options.workspace, true) {
                    eprintln!("{}: {message}", theta_runtime::programs::WEBSITE);
                    return ExitCode::FAILURE;
                }
                theta_server::system::limit_live_memory();
                http(
                    options.addr,
                    options.workspace,
                    options.allow_hosts,
                    options.compat,
                )
            }
            None => {
                eprint!("{USAGE}");
                return ExitCode::from(2);
            }
        },
        ["-h" | "--help" | "help"] => {
            print!("{USAGE}");
            Ok(())
        }
        ["-V" | "--version"] => {
            let release = theta_server::update::built_version()
                .map_or(String::new(), |v| format!(" (version {v})"));
            println!(
                "{} {}{release}",
                theta_runtime::programs::WEBSITE,
                env!("CARGO_PKG_VERSION")
            );
            Ok(())
        }
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{}: {message}", theta_runtime::programs::WEBSITE);
            ExitCode::FAILURE
        }
    }
}

struct HttpOptions<'a> {
    addr: &'a str,
    workspace: Option<&'a str>,
    allow_hosts: Vec<String>,
    compat: Option<theta_preflop::compat::Compat>,
}

/// `--addr ADDR`, `--root DIR` (or its old name `--workspace`), `--compat fixed|hrc` and any number of `--allow-host NAME`,
/// in any order.
fn http_options<'a>(mut options: &[&'a str]) -> Option<HttpOptions<'a>> {
    let mut parsed = HttpOptions {
        addr: DEFAULT_ADDR,
        workspace: None,
        allow_hosts: Vec::new(),
        compat: None,
    };
    while let [name, value, rest @ ..] = options {
        match *name {
            "--addr" => parsed.addr = value,
            "--root" | "--workspace" => parsed.workspace = Some(*value),
            "--compat" => {
                parsed.compat = Some(match value.to_ascii_lowercase().as_str() {
                    "hrc" => theta_preflop::compat::Compat::Hrc,
                    "fixed" => theta_preflop::compat::Compat::Fixed,
                    _ => return None,
                })
            }
            "--allow-host" => {
                // A name that cannot be a host would silently allow nothing.
                theta_server::http::host_name(value)?;
                parsed.allow_hosts.push(value.to_string());
            }
            _ => return None,
        }
        options = rest;
    }
    options.is_empty().then_some(parsed)
}

/// Binds `addr`. The restart after an update may find the port still held by the program it
/// replaces (where one process cannot simply become the other): it waits a little.
fn bind_patiently(addr: &str, options: Options) -> std::io::Result<HttpServer> {
    let patience = if theta_server::update::restarted() {
        50
    } else {
        1
    };
    let mut tries = 0;
    loop {
        tries += 1;
        match HttpServer::bind_with(addr, options.clone()) {
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && tries < patience => {
                std::thread::sleep(std::time::Duration::from_millis(100))
            }
            result => return result,
        }
    }
}

fn http(
    addr: &str,
    workspace: Option<&str>,
    allow_hosts: Vec<String>,
    compat: Option<theta_preflop::compat::Compat>,
) -> Result<(), String> {
    // Asked for now: once an update has replaced the file, its path can no longer be asked for.
    let exe = theta_server::update::own_exe();
    let server = bind_patiently(
        addr,
        Options {
            log_requests: true,
            allow_hosts: allow_hosts.clone(),
        },
    )
    .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    // Restarted by an update only where the update's build replaces this program (else the banner asks for it).
    let target = std::env::var_os("CARGO_TARGET_DIR").map(std::path::PathBuf::from);
    let rebuilt = |exe: &std::path::PathBuf| {
        theta_update::find_root().is_some_and(|root| {
            theta_server::update::update_rebuilds(exe, &root, target.as_deref())
        })
    };
    if let Some(exe) = exe.filter(rebuilt) {
        // After an update: the same server again, on the port it has (also when that was "any").
        let mut args: Vec<std::ffi::OsString> = vec![
            "http".into(),
            "--addr".into(),
            server.addr().to_string().into(),
        ];
        if let Some(dir) = workspace {
            args.extend(["--root".into(), dir.into()]);
        }
        for host in &allow_hosts {
            args.extend(["--allow-host".into(), host.into()]);
        }
        // The restarted server keeps the mode it was given (THETA_COMPAT is inherited anyway).
        if compat.is_some() {
            args.extend(["--compat".into(), theta_preflop::compat::name().into()]);
        }
        theta_server::update::configure(Box::new(move || {
            theta_server::update::reexec(&exe, &args, &[])
        }));
    }
    theta_server::update::start_checking();
    // Ctrl+C, SIGTERM, SIGHUP: the Monte Carlo hands with changes are written, then the server exits.
    theta_server::shutdown::on_signals(None);
    if !server.addr().ip().is_loopback() {
        eprintln!(
            "{}: WARNING: {} is not a loopback address. There is no authentication: anyone who can \
             reach this port can read and write the files of this user and run calculations on this machine.",
            theta_runtime::programs::WEBSITE,
            server.addr()
        );
        eprintln!(
            "{}: requests are answered only when addressed to one of: {} (add names with --allow-host NAME)",
            theta_runtime::programs::WEBSITE,
            server.allowed_hosts().join(", ")
        );
    }
    // On stdout and flushed, so a parent process can read where the server is.
    println!("listening on {}", server.url());
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    server.wait();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::http_options;

    #[test]
    fn reads_the_http_options() {
        let options = http_options(&[
            "--allow-host",
            "solver.lan",
            "--addr",
            "0.0.0.0:80",
            "--allow-host",
            "10.0.0.7",
        ])
        .unwrap();
        assert_eq!(options.addr, "0.0.0.0:80");
        assert_eq!(options.workspace, None);
        assert_eq!(options.allow_hosts, ["solver.lan", "10.0.0.7"]);
        assert_eq!(http_options(&[]).unwrap().addr, super::DEFAULT_ADDR);
        assert!(http_options(&["--allow-host", "not a host"]).is_none());
        assert!(http_options(&["--allow-host"]).is_none());
        assert!(http_options(&["--port", "1"]).is_none());
        assert_eq!(
            http_options(&["--compat", "HRC"]).unwrap().compat,
            Some(theta_preflop::compat::Compat::Hrc)
        );
        assert_eq!(
            http_options(&["--compat", "fixed"]).unwrap().compat,
            Some(theta_preflop::compat::Compat::Fixed)
        );
        assert_eq!(http_options(&[]).unwrap().compat, None);
        assert!(http_options(&["--compat", "java"]).is_none());
    }
}
