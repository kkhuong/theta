//! The bridge between the page and the shell: the few commands the page may call
//! (`window.__TAURI_INTERNALS__.invoke`, see `web/app/js/desktop.js`), and the events the shell
//! sends it (`theta-desktop` DOM events: a menu item, a file to open).
//!
//! Its safety, in short: the page is a web page of our own server, and the shell gives it as
//! little as it can.
//!
//! * **Only these commands.** The build declares them (build.rs, the app manifest), and one
//!   capability made at run time ([`capability`]) allows exactly them to the window "main" at
//!   the server's own address (`http://127.0.0.1:PORT`), nothing else: no Tauri core commands, no
//!   plugin commands (the dialog plugin is used from Rust only), no other origin. A page that
//!   navigated elsewhere could not call them (the window refuses to leave its server anyway).
//! * **Paths come from the user, not from the page.** The page cannot name a file for the
//!   server to use outside its root: a file is let through (`theta_server::files::grant_file`)
//!   only when the user picked it in the system's Open or Save panel, dropped it on the window or
//!   opened it from Finder / Explorer / the command line, and the Sims folder only as a folder
//!   the app made or the user chose in a folder panel (`grant_dir`). What the page sends is
//!   checked: kinds and formats against a fixed list ([`store::check_format`]), names made safe
//!   ([`store::clean_name`]: no folders, no reserved characters), recent files only when the
//!   server may already use them, every list bounded.
//! * **Nothing runs from a file.** The shell opens files by handing their paths to the page,
//!   which asks the server to read them like any other file.

use crate::store::{self, Kept, PanelAnswers, RecentFile};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FilePath};

/// The commands of the bridge, as the build declares them (build.rs keeps the same list).
pub const COMMANDS: [&str; 11] = [
    "desktop_ready",
    "desktop_open_panel",
    "desktop_save_panel",
    "desktop_autosave_path",
    "desktop_set_edited",
    "desktop_note_recent",
    "desktop_recent",
    "desktop_forget_recent",
    "desktop_menu_state",
    "desktop_show_sims_folder",
    "desktop_choose_sims_folder",
];

/// The capability that lets the page at `origin` (the server's address) call the bridge's
/// commands, and nothing else.
pub fn capability(origin: &tauri::Url) -> tauri::ipc::CapabilityBuilder {
    let mut cap = tauri::ipc::CapabilityBuilder::new("bridge").local(false).window("main").remote(format!("{}*", origin.as_str()));
    for command in COMMANDS {
        cap = cap.permission(format!("allow-{}", command.replace('_', "-")));
    }
    cap
}

/// The shell's state.
pub struct Desktop {
    pub kept: Mutex<Kept>,
    pub config_file: PathBuf,
    pub sims_dir: Mutex<PathBuf>,
    pub answers: Mutex<PanelAnswers>,
    /// Files to open that the page has not taken yet (Finder at start, the command line, a drop
    /// before the page was ready).
    pub pending: Mutex<Vec<PathBuf>>,
    /// The page has asked for its pending files (desktop_ready) since it last loaded.
    pub ready: AtomicBool,
}

impl Desktop {
    pub fn new(config_file: PathBuf, documents: Option<PathBuf>, answers: PanelAnswers) -> Desktop {
        let kept = Kept::load(&config_file);
        let sims = std::env::var_os("THETA_SIMS_DIR")
            .map(PathBuf::from)
            .or_else(|| kept.sims_dir.clone().map(PathBuf::from))
            .unwrap_or_else(|| store::default_sims_dir(&documents.unwrap_or_else(|| theta_server::files::default_root())));
        Desktop {
            kept: Mutex::new(kept),
            config_file,
            sims_dir: Mutex::new(sims),
            answers: Mutex::new(answers),
            pending: Mutex::default(),
            ready: AtomicBool::new(false),
        }
    }

    /// The Sims folder, made if missing, and let through to the server.
    pub fn sims_dir(&self) -> Result<PathBuf, String> {
        let dir = self.sims_dir.lock().unwrap().clone();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        theta_server::files::grant_dir(&dir)
    }

    fn save_kept(&self) {
        if let Err(error) = self.kept.lock().unwrap().save(&self.config_file) {
            eprintln!("theta-desktop: {error}");
        }
    }
}

/// Sends the page an event (`theta-desktop`, the detail as given).
pub fn send(window: &WebviewWindow, detail: Value) {
    let _ = window.eval(format!("window.dispatchEvent(new CustomEvent('theta-desktop', {{ detail: {detail} }}))"));
}

/// A file to open, from Finder, Explorer, the command line or a drop: checked, let through to
/// the server, then handed to the page (or kept until it is ready).
pub fn open_file(app: &AppHandle, path: &Path) {
    let path = match store::openable(path).and_then(|p| theta_server::files::grant_file(p)) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("theta-desktop: {error}");
            if let Some(window) = app.get_webview_window("main") {
                send(&window, json!({"type": "error", "message": error}));
            }
            return;
        }
    };
    let state = app.state::<Desktop>();
    match app.get_webview_window("main") {
        Some(window) if state.ready.load(Ordering::SeqCst) => {
            let _ = window.set_focus();
            send(&window, json!({"type": "open", "path": path}));
        }
        _ => state.pending.lock().unwrap().push(path),
    }
}

fn panel_path(answer: Option<FilePath>) -> Option<PathBuf> {
    match answer? {
        FilePath::Path(path) => Some(path),
        FilePath::Url(url) => url.to_file_path().ok(),
    }
}

#[derive(Serialize)]
pub struct Ready {
    sims_dir: PathBuf,
    platform: &'static str,
    pending: Vec<PathBuf>,
    recent: Vec<RecentFile>,
}

/// The page has loaded: where the Sims folder is, the files waiting to be opened, the recent files.
#[tauri::command]
pub fn desktop_ready(state: tauri::State<'_, Desktop>) -> Result<Ready, String> {
    let sims_dir = state.sims_dir()?;
    state.ready.store(true, Ordering::SeqCst);
    let pending = std::mem::take(&mut *state.pending.lock().unwrap());
    let recent = state.kept.lock().unwrap().existing_recent();
    Ok(Ready { sims_dir, platform: std::env::consts::OS, pending, recent })
}

/// The system's Open panel: a file theta opens, or null. The file is let through to the server.
#[tauri::command]
pub async fn desktop_open_panel(app: AppHandle, window: WebviewWindow, state: tauri::State<'_, Desktop>) -> Result<Option<PathBuf>, String> {
    let answer = state.answers.lock().unwrap().next();
    let picked = match answer {
        Some(answer) => answer,
        None => {
            let start = state.sims_dir()?;
            panel_path(
                app.dialog()
                    .file()
                    .set_parent(&window)
                    .set_title("Open")
                    .set_directory(start)
                    .add_filter("theta, HRC and PioSOLVER files", &store::OPEN_EXTS)
                    .blocking_pick_file(),
            )
        }
    };
    let Some(path) = picked else { return Ok(None) };
    Ok(Some(theta_server::files::grant_file(store::openable(&path)?)?))
}

/// The system's Save panel for a file of `kind` in `format` (theta's own choice, made in the
/// page before), starting in the Sims folder with the name `name`. Returns the path (its
/// extension the format's) or null; the file is let through to the server.
#[tauri::command(rename_all = "snake_case")]
pub async fn desktop_save_panel(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, Desktop>,
    kind: String,
    format: String,
    name: String,
    title: Option<String>,
) -> Result<Option<PathBuf>, String> {
    let format = store::check_format(&kind, &format)?;
    let name = store::clean_name(&name);
    let answer = state.answers.lock().unwrap().next();
    let picked = match answer {
        Some(answer) => answer,
        None => {
            let start = state.sims_dir()?;
            let title: String = title.unwrap_or_else(|| "Save".into()).chars().filter(|c| !c.is_control()).take(80).collect();
            panel_path(
                app.dialog()
                    .file()
                    .set_parent(&window)
                    .set_title(title)
                    .set_directory(start)
                    .set_file_name(format!("{name}.{format}"))
                    .set_can_create_directories(true)
                    .add_filter(format!("{} (.{format})", store::format_label(format)), &[format])
                    .blocking_save_file(),
            )
        }
    };
    let Some(path) = picked else { return Ok(None) };
    if !path.is_absolute() || path.is_dir() {
        return Err(format!("{}: not a file", path.display()));
    }
    Ok(Some(theta_server::files::grant_file(store::with_format(&path, format))?))
}

/// Where a finished solve is saved on its own: a new file in the Sims folder (never over another).
#[tauri::command(rename_all = "snake_case")]
pub fn desktop_autosave_path(state: tauri::State<'_, Desktop>, name: String, format: String, kind: String) -> Result<PathBuf, String> {
    let format = store::check_format(&kind, &format)?;
    let dir = state.sims_dir()?;
    Ok(store::unique_in(&dir, &name, format))
}

/// The unsaved-changes mark: on macOS the dot in the close button (NSWindow.documentEdited); the
/// title stays "theta". Windows and Linux have no such convention: nothing changes there.
#[tauri::command]
pub fn desktop_set_edited(window: WebviewWindow, edited: bool) -> Result<(), String> {
    crate::edited::set(&window, edited);
    Ok(())
}

/// Adds a file the page saved or opened to the recent files (File > Open Recent, the Sims home).
/// Only a file the server may use (in its root, the Sims folder, or let through by the user).
#[tauri::command(rename_all = "snake_case")]
pub fn desktop_note_recent(app: AppHandle, state: tauri::State<'_, Desktop>, path: String, kind: String, detail: Option<String>) -> Result<(), String> {
    let file = store::openable(Path::new(&path))?;
    theta_server::files::allowed(&file)?;
    let kind = if matches!(kind.as_str(), "preflop" | "postflop" | "multiway" | "report" | "setup") { kind } else { String::new() };
    let detail: String = detail.unwrap_or_default().chars().filter(|c| !c.is_control()).take(160).collect();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    state.kept.lock().unwrap().add_recent(RecentFile { path: file.to_string_lossy().into_owned(), kind, detail, at });
    state.save_kept();
    crate::menu::set_recent(&app, &state.kept.lock().unwrap().existing_recent());
    Ok(())
}

/// The recent files that still exist, newest first.
#[tauri::command]
pub fn desktop_recent(state: tauri::State<'_, Desktop>) -> Vec<RecentFile> {
    state.kept.lock().unwrap().existing_recent()
}

/// Takes a file off the recent files (the file stays).
#[tauri::command]
pub fn desktop_forget_recent(app: AppHandle, state: tauri::State<'_, Desktop>, path: String) {
    state.kept.lock().unwrap().forget_recent(&path);
    state.save_kept();
    crate::menu::set_recent(&app, &state.kept.lock().unwrap().existing_recent());
}

/// Which File menu items apply on the page as it is (the others are greyed out).
#[tauri::command(rename_all = "snake_case")]
pub fn desktop_menu_state(app: AppHandle, save: bool, setup: bool, report: bool, export_hrcz: bool, export_cfr: bool) {
    crate::menu::set_enabled(&app, &[("save", save), ("save-as", save), ("save-setup", setup), ("save-report", report), ("export-hrcz", export_hrcz), ("export-cfr", export_cfr)]);
}

/// Shows the Sims folder in Finder / Explorer / the file manager.
#[tauri::command]
pub fn desktop_show_sims_folder(state: tauri::State<'_, Desktop>) -> Result<(), String> {
    crate::reveal(&state.sims_dir()?);
    Ok(())
}

/// A folder panel to choose another Sims folder; kept for the next runs. Returns the folder, or null.
#[tauri::command]
pub async fn desktop_choose_sims_folder(app: AppHandle, window: WebviewWindow, state: tauri::State<'_, Desktop>) -> Result<Option<PathBuf>, String> {
    let answer = state.answers.lock().unwrap().next();
    let picked = match answer {
        Some(answer) => answer,
        None => {
            let start = state.sims_dir()?;
            panel_path(app.dialog().file().set_parent(&window).set_title("Sims folder").set_directory(start).set_can_create_directories(true).blocking_pick_folder())
        }
    };
    let Some(dir) = picked else { return Ok(None) };
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(format!("{}: not a folder", dir.display()));
    }
    let dir = theta_server::files::grant_dir(&dir)?;
    *state.sims_dir.lock().unwrap() = dir.clone();
    state.kept.lock().unwrap().sims_dir = Some(dir.to_string_lossy().into_owned());
    state.save_kept();
    Ok(Some(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_declares_the_same_commands() {
        let build = include_str!("../build.rs");
        for command in COMMANDS {
            assert!(build.contains(&format!("\"{command}\"")), "build.rs does not declare {command}");
        }
        assert_eq!(build.matches("\"desktop_").count(), COMMANDS.len(), "build.rs declares a command the bridge does not have");
    }

    #[test]
    fn the_capability_is_for_the_server_only() {
        let origin: tauri::Url = "http://127.0.0.1:4321/".parse().unwrap();
        let tauri::utils::acl::capability::CapabilityFile::Capability(cap) = tauri::ipc::RuntimeCapability::build(capability(&origin)) else {
            panic!("one capability")
        };
        let text = format!("{cap:?}");
        assert!(text.contains("http://127.0.0.1:4321/*"), "{text}");
        assert!(text.contains("local: false"), "{text}");
        assert!(text.contains("allow-desktop-save-panel"), "{text}");
        assert!(!text.contains("core:"), "no core permissions: {text}");
        assert!(!text.contains("dialog:"), "no dialog plugin permissions: {text}");
    }
}
