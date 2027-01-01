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
//!   the app made or the user chose in a folder panel (`grant_dir`), and the Library's reference
//!   folders only as folders the user chose in a folder panel (kept, granted again at start; the
//!   page can drop one, never add one). What the page sends is
//!   checked: kinds and formats against a fixed list ([`store::check_format`]), names made safe
//!   ([`store::clean_name`]: no folders, no reserved characters), recent files only when the
//!   server may already use them, every list bounded.
//! * **Nothing runs from a file.** The shell opens files by handing their paths to the page,
//!   which asks the server to read them like any other file.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use crate::store::{self, Kept, PanelAnswers, RecentFile};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FilePath};

/// The commands of the bridge, as the build declares them (build.rs keeps the same list).
pub const COMMANDS: [&str; 13] = [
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
    "desktop_choose_reference_folder",
    "desktop_keep_reference_folders",
];

/// The capability that lets the page at `origin` (the server's address) call the bridge's
/// commands, and nothing else.
pub fn capability(origin: &tauri::Url) -> tauri::ipc::CapabilityBuilder {
    let mut cap = tauri::ipc::CapabilityBuilder::new("bridge")
        .local(false)
        .window("main")
        .remote(format!("{}*", origin.as_str()));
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
        let sims = theta_runtime::environment::SIMS_DIR
            .get()
            .or_else(|| kept.sims_dir.clone().map(PathBuf::from))
            .unwrap_or_else(|| {
                store::default_sims_dir(
                    &documents.unwrap_or_else(theta_server::files::default_root),
                )
            });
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
    pub fn sims_dir(&self) -> Result<PathBuf, Error> {
        let dir = self.sims_dir.lock().unwrap().clone();
        std::fs::create_dir_all(&dir).context(dir.display())?;
        theta_server::files::grant_dir(&dir)
    }

    /// The Library's reference folders that still exist, let through to the server (read in place).
    pub fn reference_dirs(&self) -> Vec<String> {
        let dirs = self.kept.lock().unwrap().reference_dirs.clone();
        dirs.into_iter()
            .filter(|d| {
                Path::new(d).is_absolute()
                    && Path::new(d).is_dir()
                    && theta_server::files::grant_dir(d).is_ok()
            })
            .collect()
    }

    /// The recent files that still exist, let through to the server again: they were let through when they were
    /// added (desktop_note_recent only takes a file the server may use), but grants live in memory, so after a
    /// restart the server refused the start page's recent files outside its root.
    pub fn recent(&self) -> Vec<RecentFile> {
        let recent = self.kept.lock().unwrap().existing_recent();
        recent
            .into_iter()
            .filter(|r| {
                store::openable(Path::new(&r.path))
                    .and_then(theta_server::files::grant_file)
                    .is_ok()
            })
            .collect()
    }

    fn save_kept(&self) {
        if let Err(error) = self.kept.lock().unwrap().save(&self.config_file) {
            eprintln!("theta-desktop: {error}");
        }
    }
}

/// Sends the page an event (`theta-desktop`, the detail as given).
pub fn send(window: &WebviewWindow, detail: Value) {
    let _ = window.eval(format!(
        "window.dispatchEvent(new CustomEvent('theta-desktop', {{ detail: {detail} }}))"
    ));
}

/// A file to open, from Finder, Explorer, the command line or a drop: checked, let through to
/// the server, then handed to the page (or kept until it is ready).
pub fn open_file(app: &AppHandle, path: &Path) {
    let path = match store::openable(path).and_then(theta_server::files::grant_file) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("theta-desktop: {error}");
            if let Some(window) = app.get_webview_window("main") {
                send(&window, json!({"type": "error", "message": error.to_string()}));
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
    reference_dirs: Vec<String>,
    platform: &'static str,
    pending: Vec<PathBuf>,
    recent: Vec<RecentFile>,
}

/// An error as the page gets it from a command: its text.
pub struct Shown(Error);

impl<E: Into<Error>> From<E> for Shown {
    #[track_caller]
    fn from(e: E) -> Shown {
        Shown(e.into())
    }
}

impl serde::Serialize for Shown {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.log();
        s.collect_str(&self.0)
    }
}

/// The page has loaded: where the Sims folder is, the files waiting to be opened, the recent files.
#[tauri::command]
pub fn desktop_ready(state: tauri::State<'_, Desktop>) -> Result<Ready, Shown> {
    let sims_dir = state.sims_dir()?;
    state.ready.store(true, Ordering::SeqCst);
    let pending = std::mem::take(&mut *state.pending.lock().unwrap());
    let recent = state.recent();
    Ok(Ready {
        sims_dir,
        reference_dirs: state.reference_dirs(),
        platform: std::env::consts::OS,
        pending,
        recent,
    })
}

/// The system's Open panel: a file theta opens, or null. The file is let through to the server.
#[tauri::command]
pub async fn desktop_open_panel(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, Desktop>,
) -> Result<Option<PathBuf>, Shown> {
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
                    .add_filter("theta and HRC files", &store::OPEN_EXTS)
                    .blocking_pick_file(),
            )
        }
    };
    let Some(path) = picked else { return Ok(None) };
    Ok(Some(theta_server::files::grant_file(store::openable(
        &path,
    )?)?))
}

/// Where the Save panel's file goes.
#[derive(Serialize)]
pub struct SaveTarget {
    /// Its extension is the format's.
    path: PathBuf,
    /// The system asked before it took a name that is there. Not where the extension was added
    /// afterwards: then it was asked about another file, and the page asks about this one.
    asked: bool,
}

/// The system's Save panel for a file of `kind` in `format` (theta's own choice, made in the
/// page before), starting in the Sims folder with the name `name`. Null: closed without one;
/// the file is let through to the server.
#[tauri::command(rename_all = "snake_case")]
pub async fn desktop_save_panel(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, Desktop>,
    kind: String,
    format: String,
    name: String,
    title: Option<String>,
) -> Result<Option<SaveTarget>, Shown> {
    let format = store::check_format(&kind, &format)?;
    let name = store::clean_name(&name);
    let answer = state.answers.lock().unwrap().next();
    let picked = match answer {
        Some(answer) => answer,
        None => {
            let start = state.sims_dir()?;
            let title: String = title
                .unwrap_or_else(|| "Save".into())
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect();
            panel_path(
                app.dialog()
                    .file()
                    .set_parent(&window)
                    .set_title(title)
                    .set_directory(start)
                    .set_file_name(format!("{name}.{format}"))
                    .set_can_create_directories(true)
                    .add_filter(
                        format!("{} (.{format})", store::format_label(format)),
                        &[format],
                    )
                    .blocking_save_file(),
            )
        }
    };
    let Some(path) = picked else { return Ok(None) };
    if !path.is_absolute() || path.is_dir() {
        return Err(err!("{}: not a file", path.display()).into());
    }
    let named = store::with_format(&path, format);
    Ok(Some(SaveTarget {
        asked: named == path,
        path: theta_server::files::grant_file(named)?,
    }))
}

/// Where a finished solve is saved on its own: a new file in the Sims folder (never over another).
#[tauri::command(rename_all = "snake_case")]
pub fn desktop_autosave_path(
    state: tauri::State<'_, Desktop>,
    name: String,
    format: String,
    kind: String,
) -> Result<PathBuf, Shown> {
    let format = store::check_format(&kind, &format)?;
    let dir = state.sims_dir()?;
    Ok(store::unique_in(&dir, &name, format))
}

/// The unsaved-changes mark: on macOS the dot in the close button (NSWindow.documentEdited); the
/// title stays "theta". Windows and Linux have no such convention: nothing changes there.
#[tauri::command]
pub fn desktop_set_edited(window: WebviewWindow, edited: bool) -> Result<(), Shown> {
    crate::edited::set(&window, edited);
    Ok(())
}

/// Adds a file the page saved or opened to the recent files (File > Open Recent, the Sims home).
/// Only a file the server may use (in its root, the Sims folder, or let through by the user).
#[tauri::command(rename_all = "snake_case")]
pub fn desktop_note_recent(
    app: AppHandle,
    state: tauri::State<'_, Desktop>,
    path: String,
    kind: String,
    detail: Option<String>,
) -> Result<(), Shown> {
    let file = store::openable(Path::new(&path))?;
    theta_server::files::allowed(&file)?;
    let kind = if matches!(kind.as_str(), "preflop" | "postflop" | "multiway" | "setup") {
        kind
    } else {
        String::new()
    };
    let detail: String = detail
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect();
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    state.kept.lock().unwrap().add_recent(RecentFile {
        path: file.to_string_lossy().into_owned(),
        kind,
        detail,
        at,
    });
    state.save_kept();
    crate::menu::set_recent(&app, &state.kept.lock().unwrap().existing_recent());
    Ok(())
}

/// The recent files that still exist, newest first.
#[tauri::command]
pub fn desktop_recent(state: tauri::State<'_, Desktop>) -> Vec<RecentFile> {
    state.recent()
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
pub fn desktop_menu_state(app: AppHandle, save: bool, setup: bool, export_hrcz: bool) {
    crate::menu::set_enabled(
        &app,
        &[
            ("save", save),
            ("save-as", save),
            ("save-setup", setup),
            ("export-hrcz", export_hrcz),
        ],
    );
}

/// Shows the Sims folder in Finder / Explorer / the file manager.
#[tauri::command]
pub fn desktop_show_sims_folder(state: tauri::State<'_, Desktop>) -> Result<(), Shown> {
    crate::reveal(&state.sims_dir()?);
    Ok(())
}

/// A folder panel to choose another Sims folder; kept for the next runs. Returns the folder, or null.
#[tauri::command]
pub async fn desktop_choose_sims_folder(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, Desktop>,
) -> Result<Option<PathBuf>, Shown> {
    let answer = state.answers.lock().unwrap().next();
    let picked = match answer {
        Some(answer) => answer,
        None => {
            let start = state.sims_dir()?;
            panel_path(
                app.dialog()
                    .file()
                    .set_parent(&window)
                    .set_title("Sims folder")
                    .set_directory(start)
                    .set_can_create_directories(true)
                    .blocking_pick_folder(),
            )
        }
    };
    let Some(dir) = picked else { return Ok(None) };
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(err!("{}: not a folder", dir.display()).into());
    }
    let dir = theta_server::files::grant_dir(&dir)?;
    *state.sims_dir.lock().unwrap() = dir.clone();
    state.kept.lock().unwrap().sims_dir = Some(dir.to_string_lossy().into_owned());
    state.save_kept();
    Ok(Some(dir))
}

/// Most reference folders kept.
const MAX_REFERENCE_DIRS: usize = 16;

/// A folder panel to add a Library reference folder; kept for the next runs and let through to the server.
/// Returns the folder, or null.
#[tauri::command]
pub async fn desktop_choose_reference_folder(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, Desktop>,
) -> Result<Option<PathBuf>, Shown> {
    let answer = state.answers.lock().unwrap().next();
    let picked = match answer {
        Some(answer) => answer,
        None => panel_path(
            app.dialog()
                .file()
                .set_parent(&window)
                .set_title("Reference folder")
                .blocking_pick_folder(),
        ),
    };
    let Some(dir) = picked else { return Ok(None) };
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(err!("{}: not a folder", dir.display()).into());
    }
    let dir = theta_server::files::grant_dir(&dir)?;
    {
        let mut kept = state.kept.lock().unwrap();
        let text = dir.to_string_lossy().into_owned();
        if !kept.reference_dirs.contains(&text) {
            if kept.reference_dirs.len() >= MAX_REFERENCE_DIRS {
                return Err(err!("at most {MAX_REFERENCE_DIRS} reference folders").into());
            }
            kept.reference_dirs.push(text);
        }
    }
    state.save_kept();
    Ok(Some(dir))
}

/// The reference folders the page keeps: only folders chosen in the panel before (the page can drop one, not add one).
#[tauri::command]
pub fn desktop_keep_reference_folders(
    state: tauri::State<'_, Desktop>,
    dirs: Vec<String>,
) -> Vec<String> {
    {
        let mut kept = state.kept.lock().unwrap();
        kept.reference_dirs.retain(|d| dirs.contains(d));
    }
    state.save_kept();
    state.reference_dirs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_declares_the_same_commands() {
        let build = include_str!("../build.rs");
        for command in COMMANDS {
            assert!(
                build.contains(&format!("\"{command}\"")),
                "build.rs does not declare {command}"
            );
        }
        assert_eq!(
            build.matches("\"desktop_").count(),
            COMMANDS.len(),
            "build.rs declares a command the bridge does not have"
        );
    }

    #[test]
    fn the_capability_is_for_the_server_only() {
        let origin: tauri::Url = "http://127.0.0.1:4321/".parse().unwrap();
        let tauri::utils::acl::capability::CapabilityFile::Capability(cap) =
            tauri::ipc::RuntimeCapability::build(capability(&origin))
        else {
            panic!("one capability")
        };
        let text = format!("{cap:?}");
        assert!(text.contains("http://127.0.0.1:4321/*"), "{text}");
        assert!(text.contains("local: false"), "{text}");
        assert!(text.contains("allow-desktop-save-panel"), "{text}");
        assert!(!text.contains("core:"), "no core permissions: {text}");
        assert!(
            !text.contains("dialog:"),
            "no dialog plugin permissions: {text}"
        );
    }
}
