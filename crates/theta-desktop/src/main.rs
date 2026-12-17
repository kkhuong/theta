//! Desktop shell for the web GUI: starts the HTTP server of `theta-website` inside
//! this process on a free localhost port and opens a window on it. The page in
//! the window is the same one a browser gets, talking to the same API; nothing
//! is computed here and the window has no access to Tauri's own commands.
//!
//! What a webview does not do by itself and the shell does for it:
//!
//! * **Downloads.** A webview has no download bar, and WKWebView cancels a download
//!   nobody handles. Files go to the user's Downloads folder (never over an existing
//!   file), and the page is told where (`theta-desktop-download`, see `web/js/desktop.js`).
//! * **Links to other sites** (Help > Online Documentation ..) open in the system's
//!   browser; the window itself never leaves the server it started.
//! * **Closing the window** with unsaved results: the page is asked first
//!   (`window.pieDesktop.requestClose()`) and answers by navigating to
//!   `theta-desktop://close`. A second close within a few seconds closes regardless, so a
//!   page that has stopped answering cannot keep the window open.
//! * **Quitting** (the window closed, the application quit, or SIGINT, SIGTERM, SIGHUP): the live
//!   Monte Carlo hands with changes are written to their working files before the process ends.
//! * **Updates** (README.md, "Updates"): the banner is the page's; the shell has an update
//!   build its own workspace too and then replaces itself by the new program (`updates`).
//!
//! Environment:
//!
//! * `THETA_DESKTOP_LOG=1` prints one line per request to stderr.
//! * `THETA_DESKTOP_WORKSPACE=DIR` is where the file dialogs start (default: the home directory),
//!   like `theta-website http --workspace DIR`.
//! * `THETA_DESKTOP_SCRIPT=FILE` runs the JavaScript in FILE in the page once it has loaded.
//!   It exists for automated checks of the shell: the script drives the page as a user would.
//! * `THETA_DESKTOP_ADDR=127.0.0.1:PORT` is the address of the server inside (default: any free
//!   port). The restart after an update sets it, so the window comes back where it was.
//! * `THETA_NO_UPDATE_CHECK=1`: the public version file is read only when the user asks.

// No console window next to the application on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use theta_server::http::HttpServer;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// The address the page navigates to when the window may close.
const CLOSE_SCHEME: &str = "theta-desktop";
/// A second close request within this time closes without asking the page again.
const CLOSE_PATIENCE: Duration = Duration::from_secs(4);

/// Opens an http(s) address in the system's browser.
fn open_in_browser(url: &str) {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    #[cfg(target_os = "macos")]
    let started = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let started = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let started = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(error) = started {
        eprintln!("could not open {url} in the browser: {error}");
    }
}

/// The address of the window before an update, once the program that held it is gone.
fn bind_again(addr: &str, log_requests: bool) -> Option<HttpServer> {
    let loopback = addr.parse::<std::net::SocketAddr>().is_ok_and(|addr| addr.ip().is_loopback());
    for _ in 0..50 {
        if !loopback {
            break;
        }
        match HttpServer::bind(addr, log_requests) {
            Ok(server) => return Some(server),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    None
}

/// Updates of the program (README.md, "Updates"): the banner in the window is the page's.
/// The shell is not a member of the main workspace, so an update builds it as well, and
/// then replaces this process by the new program, which opens its window again.
///
/// That works where the shell runs from its build directory (`cargo run --release`,
/// `target/release/theta-desktop`). An app bundle made by `cargo tauri build` is a copy that a
/// build does not replace: there the update is pulled and built, and the banner asks for the
/// bundle to be made again.
fn updates(exe: Option<PathBuf>, server: &HttpServer) {
    let Ok(root) = theta_server::update::also_build("crates/theta-desktop/Cargo.toml") else {
        return;
    };
    let built_here = |exe: &PathBuf| match (exe.canonicalize(), root.join("crates/theta-desktop/target").canonicalize()) {
        (Ok(exe), Ok(target)) => exe.starts_with(target),
        _ => false,
    };
    if let Some(exe) = exe.filter(built_here) {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let addr = server.addr().to_string();
        theta_server::update::configure(Box::new(move || theta_server::update::reexec(&exe, &args, &[("THETA_DESKTOP_ADDR", addr.clone())])));
    }
    theta_server::update::start_checking();
}

fn main() {
    let log_requests = std::env::var_os("THETA_DESKTOP_LOG").is_some();
    // Every file in one directory, as for theta-website: ~/pie, or THETA_DESKTOP_WORKSPACE.
    let root = std::env::var_os("THETA_DESKTOP_WORKSPACE").map_or_else(theta_server::files::default_root, PathBuf::from);
    if let Err(message) = theta_server::files::confine_to(root) {
        eprintln!("theta-desktop: {message}");
        std::process::exit(1);
    }
    let script = std::env::var_os("THETA_DESKTOP_SCRIPT").map(|file| {
        std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("THETA_DESKTOP_SCRIPT {}: {error}", PathBuf::from(&file).display()))
    });
    // Asked for before anything else: an update replaces the file, and its path could then no longer be asked for.
    let exe = theta_server::update::own_exe();
    // After an update the window comes back on the address it had (`THETA_DESKTOP_ADDR`, set by
    // the restart below), so that the page finds what it keeps in the webview for that address:
    // its preferences and the open hands.
    let server = std::env::var("THETA_DESKTOP_ADDR")
        .ok()
        .and_then(|addr| bind_again(&addr, log_requests))
        .unwrap_or_else(|| HttpServer::bind("127.0.0.1:0", log_requests).expect("no free port on 127.0.0.1"));
    updates(exe, &server);
    // Ctrl+C in the terminal, SIGTERM, SIGHUP: the same, then the process ends.
    theta_server::shutdown::on_signals(None);
    let origin = server.url();
    let url: tauri::Url = origin.parse().expect("the server's own address is a URL");

    tauri::Builder::default()
        .setup(move |app| {
            let handle = app.handle().clone();
            let own = url.clone();
            // Where each running download goes: WKWebView does not say it again when it is done.
            let destinations: Arc<Mutex<HashMap<String, PathBuf>>> = Arc::default();
            let script_ran = AtomicBool::new(false);

            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
                .title("theta")
                .inner_size(1400.0, 900.0)
                .min_inner_size(720.0, 480.0)
                // The app has one light theme: the window (title bar, and the webview's system colours) stays
                // light when macOS is in dark mode.
                .theme(Some(tauri::Theme::Light))
                .on_navigation(move |target| {
                    if target.scheme() == CLOSE_SCHEME {
                        // The page agrees to close (see web/js/desktop.js).
                        if let Some(window) = handle.get_webview_window("main") {
                            let _ = window.destroy();
                        }
                        return false;
                    }
                    // The window stays with its own server; any other site belongs in a browser.
                    let same = target.scheme() == own.scheme() && target.host_str() == own.host_str() && target.port() == own.port();
                    if !same && matches!(target.scheme(), "http" | "https") {
                        open_in_browser(target.as_str());
                    }
                    same || matches!(target.scheme(), "blob" | "about" | "data")
                })
                .on_new_window(|target, _features| {
                    open_in_browser(target.as_str());
                    NewWindowResponse::Deny
                })
                .on_download(move |webview, event| {
                    match event {
                        DownloadEvent::Requested { url, destination } => {
                            destinations.lock().unwrap().insert(url.to_string(), destination.clone());
                        }
                        DownloadEvent::Finished { url, path, success } => {
                            let known = destinations.lock().unwrap().remove(url.as_str());
                            let path = path.or(known);
                            let name = path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                            let detail = serde_json::json!({
                                "name": name,
                                "path": path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                                "success": success,
                            });
                            let _ = webview.eval(format!("window.dispatchEvent(new CustomEvent('theta-desktop-download', {{ detail: {detail} }}))"));
                        }
                        _ => {}
                    }
                    true
                })
                .on_page_load(move |window, payload| {
                    if payload.event() != PageLoadEvent::Finished {
                        return;
                    }
                    if let Some(script) = &script {
                        if !script_ran.swap(true, Ordering::SeqCst) {
                            let _ = window.eval(script.clone());
                        }
                    }
                })
                .build()?;

            let asked: Mutex<Option<Instant>> = Mutex::new(None);
            let page = window.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let mut asked = asked.lock().unwrap();
                    if asked.is_some_and(|at| at.elapsed() < CLOSE_PATIENCE) {
                        return;
                    }
                    *asked = Some(Instant::now());
                    api.prevent_close();
                    // A page without the hook (an error page, say) just closes.
                    let _ = page.eval(format!(
                        "window.pieDesktop && window.pieDesktop.requestClose ? window.pieDesktop.requestClose() : (window.location.href = '{CLOSE_SCHEME}://close')"
                    ));
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("could not start the window")
        .run(move |_, event| {
            // The window closed or the application quits: the server stops with the process, and
            // the Monte Carlo hands with changes go to their working files first.
            if let tauri::RunEvent::Exit = event {
                theta_server::shutdown::write_live_hands("closing");
            }
        });

    // The server stops with the process; this keeps it alive until then.
    drop(server);
}
