//! The native menu bar (Tauri's menu API): on macOS the screen's menu bar with the app menu, on
//! Windows and Linux the same menus inside the window, Ctrl in place of ⌘.
//!
//! File: New Sim ⌘N, Open… ⌘O, Open Recent ▸, Close Window ⌘W, Save ⌘S, Save As… ⇧⌘S, Save Setup
//! Only…, Save Report…, Export ▸ (HRC .hrcz, PioSOLVER .cfr), Show Sims Folder ⌥⌘R. Open, Open
//! Recent and Show Sims Folder are the shell's own; the other items go to the page as
//! `{"type": "menu", "id"}` events (`web/app/js/desktop.js`), which knows what is on screen and
//! tells the shell which items apply (`desktop_menu_state`).

use crate::store::RecentFile;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use tauri::menu::{
    Menu, MenuBuilder, MenuItem, MenuItemBuilder, PredefinedMenuItem, Submenu, SubmenuBuilder,
};
use tauri::{AppHandle, Manager, Wry};

/// Menu items the page handles.
pub const PAGE_ITEMS: [&str; 11] = [
    "new",
    "save",
    "save-as",
    "save-setup",
    "save-report",
    "export-hrcz",
    "export-cfr",
    "settings",
    "about",
    "help",
    "shortcuts",
];

/// The items whose state changes: the ones the page enables, and Open Recent.
pub struct Handles {
    items: HashMap<&'static str, MenuItem<Wry>>,
    recent: Submenu<Wry>,
    /// The paths of the Open Recent items, by position.
    recent_paths: Vec<String>,
}

pub type State = Mutex<Option<Handles>>;

fn sims_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show Sims Folder in Finder"
    } else if cfg!(target_os = "windows") {
        "Show Sims Folder in Explorer"
    } else {
        "Show Sims Folder"
    }
}

/// The menu bar. Its handles go into the app's state ([`State`]).
pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let mut items: HashMap<&'static str, MenuItem<Wry>> = HashMap::new();
    let mut item = |id: &'static str,
                    label: &str,
                    keys: Option<&str>,
                    enabled: bool|
     -> tauri::Result<MenuItem<Wry>> {
        let mut b = MenuItemBuilder::with_id(id, label).enabled(enabled);
        if let Some(keys) = keys {
            b = b.accelerator(keys);
        }
        let built = b.build(app)?;
        items.insert(id, built.clone());
        Ok(built)
    };
    let sep = || PredefinedMenuItem::separator(app);
    let mac = cfg!(target_os = "macos");

    let recent = SubmenuBuilder::with_id(app, "recent", "Open Recent").build()?;
    let export = SubmenuBuilder::new(app, "Export")
        .item(&item("export-hrcz", "HRC (.hrcz)…", None, false)?)
        .item(&item("export-cfr", "PioSOLVER (.cfr)…", None, false)?)
        .build()?;
    let mut file = SubmenuBuilder::new(app, "File")
        .item(&item("new", "New Sim", Some("CmdOrCtrl+N"), true)?)
        .item(&item("open", "Open…", Some("CmdOrCtrl+O"), true)?)
        .item(&recent)
        .item(&sep()?)
        .item(&PredefinedMenuItem::close_window(
            app,
            Some("Close Window"),
        )?)
        .item(&item("save", "Save", Some("CmdOrCtrl+S"), false)?)
        .item(&item(
            "save-as",
            "Save As…",
            Some("Shift+CmdOrCtrl+S"),
            false,
        )?)
        .item(&item("save-setup", "Save Setup Only…", None, false)?)
        .item(&item("save-report", "Save Report…", None, false)?)
        .item(&sep()?)
        .item(&export)
        .item(&sep()?)
        .item(&item(
            "show-sims",
            sims_label(),
            Some("Alt+CmdOrCtrl+R"),
            true,
        )?);
    if !mac {
        file = file.item(&sep()?).item(&item("quit", "Exit", None, true)?);
    }
    let file = file.build()?;

    let mut edit = SubmenuBuilder::new(app, "Edit")
        .item(&PredefinedMenuItem::undo(app, None)?)
        .item(&PredefinedMenuItem::redo(app, None)?)
        .item(&sep()?)
        .item(&PredefinedMenuItem::cut(app, None)?)
        .item(&PredefinedMenuItem::copy(app, None)?)
        .item(&PredefinedMenuItem::paste(app, None)?)
        .item(&PredefinedMenuItem::select_all(app, None)?);
    if !mac {
        edit = edit
            .item(&sep()?)
            .item(&item("settings", "Settings…", Some("Ctrl+,"), true)?);
    }
    let edit = edit.build()?;
    let view = SubmenuBuilder::new(app, "View")
        .item(&PredefinedMenuItem::fullscreen(app, None)?)
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .item(&PredefinedMenuItem::minimize(app, None)?)
        .item(&PredefinedMenuItem::maximize(app, None)?)
        .build()?;
    let mut help = SubmenuBuilder::new(app, "Help")
        .item(&item("help", "theta Help", None, true)?)
        .item(&item("shortcuts", "Keyboard Shortcuts", None, true)?);
    if !mac {
        help = help
            .item(&sep()?)
            .item(&item("about", "About theta", None, true)?);
    }
    let help = help.build()?;

    let mut bar = MenuBuilder::new(app);
    if mac {
        let theta = SubmenuBuilder::new(app, "theta")
            .item(&item("about", "About theta", None, true)?)
            .item(&sep()?)
            .item(&item("settings", "Settings…", Some("Cmd+,"), true)?)
            .item(&sep()?)
            .item(&PredefinedMenuItem::services(app, None)?)
            .item(&sep()?)
            .item(&PredefinedMenuItem::hide(app, None)?)
            .item(&PredefinedMenuItem::hide_others(app, None)?)
            .item(&PredefinedMenuItem::show_all(app, None)?)
            .item(&sep()?)
            .item(&item("quit", "Quit theta", Some("Cmd+Q"), true)?)
            .build()?;
        bar = bar.item(&theta);
    }
    let menu = bar.items(&[&file, &edit, &view, &window, &help]).build()?;
    *app.state::<State>().lock().unwrap() = Some(Handles {
        items,
        recent,
        recent_paths: Vec::new(),
    });
    Ok(menu)
}

/// Turns the page's items on or off.
pub fn set_enabled(app: &AppHandle, states: &[(&str, bool)]) {
    let state = app.state::<State>();
    let guard = state.lock().unwrap();
    let Some(handles) = guard.as_ref() else {
        return;
    };
    for (id, on) in states {
        if let Some(item) = handles.items.get(id) {
            let _ = item.set_enabled(*on);
        }
    }
}

/// "Name — folder" for a recent file.
fn recent_label(entry: &RecentFile) -> String {
    let path = Path::new(&entry.path);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.path.clone());
    let folder = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Menus take & as a mnemonic on Windows and Linux.
    let text = if entry.detail.is_empty() {
        name
    } else {
        format!("{name} · {}", entry.detail)
    };
    let text = if folder.is_empty() {
        text
    } else {
        format!("{text} — {folder}")
    };
    if cfg!(target_os = "macos") {
        text
    } else {
        text.replace('&', "&&")
    }
}

/// Fills Open Recent with `list` (and Clear Menu).
pub fn set_recent(app: &AppHandle, list: &[RecentFile]) {
    let state = app.state::<State>();
    let mut guard = state.lock().unwrap();
    let Some(handles) = guard.as_mut() else {
        return;
    };
    if let Ok(old) = handles.recent.items() {
        for item in old {
            let _ = handles.recent.remove(&item);
        }
    }
    handles.recent_paths = list.iter().map(|e| e.path.clone()).collect();
    for (n, entry) in list.iter().enumerate() {
        if let Ok(item) =
            MenuItemBuilder::with_id(format!("recent:{n}"), recent_label(entry)).build(app)
        {
            let _ = handles.recent.append(&item);
        }
    }
    if let Ok(sep) = PredefinedMenuItem::separator(app) {
        let _ = handles.recent.append(&sep);
    }
    if let Ok(clear) = MenuItemBuilder::with_id("recent-clear", "Clear Menu")
        .enabled(!list.is_empty())
        .build(app)
    {
        let _ = handles.recent.append(&clear);
    }
}

/// The path of Open Recent's item `n`.
pub fn recent_path(app: &AppHandle, n: usize) -> Option<String> {
    app.state::<State>()
        .lock()
        .unwrap()
        .as_ref()?
        .recent_paths
        .get(n)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_labels() {
        let e = RecentFile {
            path: "/Users/k/Documents/Theta Poker/Sims/BTN vs BB.theta".into(),
            kind: "postflop".into(),
            detail: "Exact".into(),
            at: 0,
        };
        let label = recent_label(&e);
        assert!(
            label.starts_with("BTN vs BB.theta · Exact — Sims"),
            "{label}"
        );
        let amp = RecentFile {
            path: "/x/A&B.theta".into(),
            kind: String::new(),
            detail: String::new(),
            at: 0,
        };
        if cfg!(target_os = "macos") {
            assert_eq!(recent_label(&amp), "A&B.theta — x");
        } else {
            assert_eq!(recent_label(&amp), "A&&B.theta — x");
        }
    }
}
