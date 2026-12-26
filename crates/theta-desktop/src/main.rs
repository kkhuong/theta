//! Desktop shell for the web GUI: starts the HTTP server of `theta-website` inside
//! this process on a free localhost port and opens a window on it. The page in
//! the window is the same one a browser gets, talking to the same API; nothing
//! is computed here. The page reaches the shell only through a narrow bridge of a
//! few commands (`bridge`: what they are and why they are safe).
//!
//! What a desktop app does that a web page cannot, and the shell does for it:
//!
//! * **The File menu** (`menu`): New Sim, Open… ⌘O, Open Recent, Close Window, Save ⌘S, Save As…
//!   ⇧⌘S, Save Setup Only…, Save Report…, Export (HRC .hrcz, PioSOLVER .cfr), Show Sims Folder
//!   ⌥⌘R; on macOS in the screen's menu bar, on Windows and Linux in the window, with Ctrl.
//! * **The system's Open and Save panels** (Tauri's dialog plugin, from Rust): the page chooses
//!   theta's format and precision first, the panel the name and the folder (`desktop_save_panel`).
//! * **The Sims folder**: every finished solve is saved there on its own (`desktop_autosave_path`;
//!   default "Theta Poker/Sims" in the documents folder, `THETA_SIMS_DIR` or Settings to change
//!   it), and saved and opened files are the recent files (Open Recent, the Start page).
//! * **Files from outside**: a `.theta`, `.hrcz` or `.cfr` double-clicked in Finder / Explorer (the
//!   bundle's file associations, tauri.conf.json), named on the command line, or dropped on the
//!   window opens in the page.
//! * **Unsaved changes**: the dot in the close button on macOS (`edited`); the title stays "theta".
//! * **Downloads.** A webview has no download bar, and WKWebView cancels a download
//!   nobody handles. Files go to the user's Downloads folder (never over an existing
//!   file), and the page is told where (`theta-desktop-download`, see `web/app/js/main.js`).
//! * **Links to other sites** (Help > Online Documentation ..) open in the system's
//!   browser; the window itself never leaves the server it started.
//! * **Closing the window** (Close Window, Quit, the close button) with unsaved results: the page
//!   is asked first (`window.pieDesktop.requestClose()`) and answers by navigating to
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
//! * `THETA_DESKTOP_WORKSPACE=DIR` is the server's root (default `~/theta`), like `theta-website http --root DIR`.
//! * `THETA_SIMS_DIR=DIR` is the Sims folder for this run (over the one chosen in Settings).
//! * `THETA_DESKTOP_CONFIG=FILE` keeps the Sims folder and the recent files in FILE instead of
//!   `desktop.json` in the app's configuration folder (checks use it, so they leave the user's list alone).
//! * `THETA_DESKTOP_SCRIPT=FILE` runs the JavaScript in FILE in the page once it has loaded.
//!   It exists for automated checks of the shell: the script drives the page as a user would
//!   (`check.js`, `check-files.js`).
//! * `THETA_DESKTOP_PANEL_ANSWERS=FILE`: the Open, Save and folder panels are not shown; each
//!   answers the next entry of the JSON list in FILE (a path, or null for Cancel). For automated
//!   checks only, together with `THETA_DESKTOP_SCRIPT`.
//! * `THETA_DESKTOP_ADDR=127.0.0.1:PORT` is the address of the server inside (default: any free
//!   port). The restart after an update sets it, so the window comes back where it was.
//! * `THETA_NO_UPDATE_CHECK=1`: the public version file is read only when the user asks.
//!
//! Arguments: files to open (what Windows and Linux pass for a double-clicked file).

// No console window next to the application on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{DragDropEvent, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use theta_server::http::HttpServer;

mod bridge;
mod edited;
mod menu;
mod store;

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
    let started = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let started = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(error) = started {
        eprintln!("could not open {url} in the browser: {error}");
    }
}

/// Shows a folder in Finder / Explorer / the file manager.
pub(crate) fn reveal(dir: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let started = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(target_os = "windows")]
    let started = std::process::Command::new("explorer").arg(dir).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let started = std::process::Command::new("xdg-open").arg(dir).spawn();
    if let Err(error) = started {
        eprintln!("could not show {}: {error}", dir.display());
    }
}

/// A menu item: the page's items go to the page, Open Recent and Show Sims Folder are the shell's.
fn on_menu(app: &tauri::AppHandle, id: &str) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if let Some(n) = id
        .strip_prefix("recent:")
        .and_then(|n| n.parse::<usize>().ok())
    {
        if let Some(path) = menu::recent_path(app, n) {
            bridge::open_file(app, std::path::Path::new(&path));
        }
        return;
    }
    match id {
        "recent-clear" => {
            let state = app.state::<bridge::Desktop>();
            let paths: Vec<String> = state
                .kept
                .lock()
                .unwrap()
                .recent
                .iter()
                .map(|e| e.path.clone())
                .collect();
            for path in paths {
                state.kept.lock().unwrap().forget_recent(&path);
            }
            let _ = state.kept.lock().unwrap().save(&state.config_file);
            menu::set_recent(app, &[]);
            bridge::send(&window, serde_json::json!({"type": "recent"}));
        }
        "show-sims" => match app.state::<bridge::Desktop>().sims_dir() {
            Ok(dir) => reveal(&dir),
            Err(error) => bridge::send(
                &window,
                serde_json::json!({"type": "error", "message": error}),
            ),
        },
        // Quit asks the page as closing the window does.
        "quit" => {
            let _ = window.close();
        }
        "open" => bridge::send(&window, serde_json::json!({"type": "menu", "id": "open"})),
        id if menu::PAGE_ITEMS.contains(&id) => {
            bridge::send(&window, serde_json::json!({"type": "menu", "id": id}))
        }
        _ => {}
    }
}

/// The address of the window before an update, once the program that held it is gone.
fn bind_again(addr: &str, log_requests: bool) -> Option<HttpServer> {
    let loopback = addr
        .parse::<std::net::SocketAddr>()
        .is_ok_and(|addr| addr.ip().is_loopback());
    for _ in 0..50 {
        if !loopback {
            break;
        }
        match HttpServer::bind(addr, log_requests) {
            Ok(server) => return Some(server),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                std::thread::sleep(Duration::from_millis(100))
            }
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
    let built_here = |exe: &PathBuf| match (
        // windows: only compared with another path resolved the same way
        exe.canonicalize(),
        // windows: the other path of that comparison
        root.join("crates/theta-desktop/target").canonicalize(),
    ) {
        (Ok(exe), Ok(target)) => exe.starts_with(target),
        _ => false,
    };
    if let Some(exe) = exe.filter(built_here) {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let addr = server.addr().to_string();
        theta_server::update::configure(Box::new(move || {
            theta_server::update::reexec(&exe, &args, &[("THETA_DESKTOP_ADDR", addr.clone())])
        }));
    }
    theta_server::update::start_checking();
}

fn main() {
    let log_requests = std::env::var_os("THETA_DESKTOP_LOG").is_some();
    // Every file in one directory, as for theta-website: ~/pie, or THETA_DESKTOP_WORKSPACE.
    let root = std::env::var_os("THETA_DESKTOP_WORKSPACE")
        .map_or_else(theta_server::files::default_root, PathBuf::from);
    if let Err(message) = theta_server::files::confine_to(root) {
        eprintln!("theta-desktop: {message}");
        std::process::exit(1);
    }
    let script = std::env::var_os("THETA_DESKTOP_SCRIPT").map(|file| {
        std::fs::read_to_string(&file).unwrap_or_else(|error| {
            panic!(
                "THETA_DESKTOP_SCRIPT {}: {error}",
                PathBuf::from(&file).display()
            )
        })
    });
    // Asked for before anything else: an update replaces the file, and its path could then no longer be asked for.
    let exe = theta_server::update::own_exe();
    // After an update the window comes back on the address it had (`THETA_DESKTOP_ADDR`, set by
    // the restart below), so that the page finds what it keeps in the webview for that address:
    // its preferences and the open hands.
    let server = std::env::var("THETA_DESKTOP_ADDR")
        .ok()
        .and_then(|addr| bind_again(&addr, log_requests))
        .unwrap_or_else(|| {
            HttpServer::bind("127.0.0.1:0", log_requests).expect("no free port on 127.0.0.1")
        });
    updates(exe, &server);
    // Ctrl+C in the terminal, SIGTERM, SIGHUP: the same, then the process ends.
    theta_server::shutdown::on_signals(None);
    let origin = server.url();
    let url: tauri::Url = origin.parse().expect("the server's own address is a URL");
    let answers = store::PanelAnswers::from_file(
        std::env::var_os("THETA_DESKTOP_PANEL_ANSWERS")
            .map(PathBuf::from)
            .as_deref(),
    )
    .unwrap_or_else(|error| panic!("THETA_DESKTOP_PANEL_ANSWERS {error}"));
    // Files named on the command line (Windows and Linux pass a double-clicked file this way).
    let arguments: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| !p.to_string_lossy().starts_with('-'))
        .collect();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(menu::State::default())
        .menu(menu::build)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .invoke_handler(tauri::generate_handler![
            bridge::desktop_ready,
            bridge::desktop_open_panel,
            bridge::desktop_save_panel,
            bridge::desktop_autosave_path,
            bridge::desktop_set_edited,
            bridge::desktop_note_recent,
            bridge::desktop_recent,
            bridge::desktop_forget_recent,
            bridge::desktop_menu_state,
            bridge::desktop_show_sims_folder,
            bridge::desktop_choose_sims_folder,
            bridge::desktop_choose_reference_folder,
            bridge::desktop_keep_reference_folders,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let config_file = match std::env::var_os("THETA_DESKTOP_CONFIG") {
                Some(file) => PathBuf::from(file),
                None => app.path().app_config_dir()?.join("desktop.json"),
            };
            let desktop = bridge::Desktop::new(config_file, app.path().document_dir().ok(), answers);
            if let Err(error) = desktop.sims_dir() {
                eprintln!("theta-desktop: the Sims folder: {error}");
            }
            desktop.reference_dirs();
            menu::set_recent(app.handle(), &desktop.kept.lock().unwrap().existing_recent());
            app.manage(desktop);
            // The bridge: its commands, for this window at the server's address only.
            app.add_capability(bridge::capability(&url))?;
            for path in &arguments {
                bridge::open_file(app.handle(), path);
            }
            let ready_handle = app.handle().clone();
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
                    if payload.event() == PageLoadEvent::Started {
                        // A new page: files to open wait until it asks for them (desktop_ready).
                        ready_handle.state::<bridge::Desktop>().ready.store(false, Ordering::SeqCst);
                        return;
                    }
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
            let drops = app.handle().clone();
            window.on_window_event(move |event| {
                // A file dropped on the window opens (the first that theta reads).
                if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                    if let Some(path) = paths.iter().find(|p| store::openable(p).is_ok()).or(paths.first()) {
                        bridge::open_file(&drops, path);
                    }
                    return;
                }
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
        .run(move |_app, event| match event {
            // The window closed or the application quits: the server stops with the process, and
            // the Monte Carlo hands with changes go to their working files first.
            tauri::RunEvent::Exit => theta_server::shutdown::write_live_hands("closing"),
            // macOS: a file double-clicked in Finder or dropped on the Dock icon.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls } => {
                for path in urls.iter().filter_map(|u| u.to_file_path().ok()) {
                    bridge::open_file(_app, &path);
                }
            }
            _ => {}
        });

    // The server stops with the process; this keeps it alive until then.
    drop(server);
}
