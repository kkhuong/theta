# Desktop-native saving and opening (2026-12-18)

Roadmap item "desktop-native saving and opening" (docs/ROADMAP.md). The desktop app (crates/theta-desktop, Tauri 2.13,
tauri-plugin-dialog 2.9) built with `cargo tauri build` on the M3 Pro (macOS 26), then driven by
`crates/theta-desktop/check-files.sh THETA_BIN theta.app/Contents/MacOS/theta-desktop OUT`: the page script
`check-files.js` with the system's panels answered from a list (`THETA_DESKTOP_PANEL_ANSWERS`), the Sims folder, the
server's root and the recent files (`THETA_DESKTOP_CONFIG`) in a scratch folder.

Result: 10 of 10 steps (`check-files.txt`, `check-files-report.json`; paths shown as OUT):

- a `.theta` named on the command line (how Windows and Linux pass a double-clicked file) opens on the Postflop page;
- the bridge refuses a wrong format or kind, a recent file the user never picked (`/etc/hosts`), the dialog plugin's
  and Tauri core's own commands ("not allowed by ACL"), and the server still refuses files outside its root;
- File > Save As: theta's Format / Precision sheet, then the panel; written outside the root (granted), listed in
  Open Recent; File > Open of that file; a cancelled panel writes nothing;
- a flop report (a real one-flop `postflop_report`) saved as one `.theta`, `file_kind` "report", opened again in the
  flop report dialog, saved through File > Save Report and loaded back;
- the autosave into the Sims folder (a second autosave never replaces the first), the Start page's recent files, the
  unsaved mark.

Screens (light theme; captured with `screencapture -l` of the theta window, the menus with System Events):

| File | What |
|---|---|
| `desktop-file-menu.png` | the File menu with Open Recent (Save Setup Only and Save Report greyed: a postflop tree, no report) |
| `desktop-file-export.png` | File > Export: HRC (.hrcz) greyed on Postflop, PioSOLVER (.cfr) |
| `desktop-save-choices.png` | Save As: Format and Precision before the panel |
| `desktop-save-panel.png` | the system's Save panel, starting in the Sims folder |
| `desktop-unsaved-dot.png` | the dot in the close button (results not saved); the title stays theta |

Not checked by hand here: Windows and Linux (CI builds and runs the shell's tests there: the satellites job), a real
double-click in Finder (the bundle's Info.plist declares `.theta` as owner with an exported type and `.hrcz` / `.cfr`
as alternate; Launch Services registers it on first launch from /Applications), a drop on the window (the same path
as the command line after `DragDropEvent::Drop`).
