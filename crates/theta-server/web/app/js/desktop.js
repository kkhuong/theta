// theta app: the desktop app's side of the page (crates/theta-desktop, src/bridge.rs). In the desktop
// app the page reaches the shell through a few commands (Tauri's invoke, allowed for this page only)
// and hears from it through `theta-desktop` events: a File menu item, a file to open (Finder,
// Explorer, a drop on the window, Open Recent). In a browser there is no shell: `isDesktop()` is
// false, every call here is skipped, and the pages keep their in-page dialogs.
//
//   isDesktop()                       the page runs in the desktop app
//   ready()                           { sims_dir, platform, pending, recent } once per page load
//   openPanel()                       the system's Open panel: a path or null
//   savePanel({ kind, format, name }) the system's Save panel: a path (its extension the format's) or null
//   autosavePath({ kind, format, name }) a new file in the Sims folder
//   setEdited(bool)                   the unsaved-changes mark (macOS: the dot in the close button)
//   mark(part, bool), edited()        what is not saved, by part (the mark shows while any is)
//   noteRecent({ path, kind, detail }), recentFiles(), forgetRecent(path)
//   setMenu({ save, setup, report, exportHrcz, exportCfr }) which File menu items apply
//   setFileActions(handlers)          the page on screen handles the File menu (null: none)
//   showSimsFolder(), chooseSimsFolder()
//   chooseReferenceFolder(), keepReferenceFolders(dirs)   the Library's reference folders (granted, kept)

const tauri = () => (typeof window !== 'undefined' ? window.__TAURI_INTERNALS__ : null);

/** The page runs inside the desktop app (and may call the shell). */
export const isDesktop = () => typeof tauri()?.invoke === 'function';

const invoke = (cmd, args = {}) => (isDesktop() ? tauri().invoke(cmd, args) : Promise.resolve(null));

let readyPromise = null;
/** Asked once per page load: the shell then sends files to open straight to the page. */
export function ready() {
  if (!isDesktop()) return Promise.resolve(null);
  readyPromise ??= invoke('desktop_ready');
  return readyPromise;
}

export const openPanel = () => invoke('desktop_open_panel');
export const savePanel = ({ kind, format, name, title = 'Save' }) => invoke('desktop_save_panel', { kind, format, name, title });
export const autosavePath = ({ kind, format, name }) => invoke('desktop_autosave_path', { kind, format, name });
export const noteRecent = ({ path, kind, detail = '' }) => invoke('desktop_note_recent', { path, kind, detail }).catch(() => {});
export const recentFiles = () => invoke('desktop_recent').then((x) => x || []);
export const forgetRecent = (path) => invoke('desktop_forget_recent', { path });
export const showSimsFolder = () => invoke('desktop_show_sims_folder');
/** A folder panel for a Library reference folder (granted to the server, kept): the path, or null. */
export const chooseReferenceFolder = () => invoke('desktop_choose_reference_folder').then((dir) => {
  if (dir && readyPromise) readyPromise = readyPromise.then((r) => ({ ...r, reference_dirs: [...new Set([...(r.reference_dirs || []), dir])] }));
  return dir;
});
/** The reference folders to keep (only ones chosen in the panel before): the ones kept. */
export const keepReferenceFolders = (dirs) => invoke('desktop_keep_reference_folders', { dirs }).then((kept) => {
  if (readyPromise) readyPromise = readyPromise.then((r) => ({ ...r, reference_dirs: kept }));
  return kept;
});
export const chooseSimsFolder = () => invoke('desktop_choose_sims_folder').then((dir) => {
  if (dir && readyPromise) readyPromise = readyPromise.then((r) => ({ ...r, sims_dir: dir }));
  return dir;
});

let editedShown = null;
/** The unsaved-changes mark; sent only when it changes. */
export function setEdited(on) {
  if (!isDesktop() || editedShown === !!on) return;
  editedShown = !!on;
  invoke('desktop_set_edited', { edited: !!on }).catch(() => {});
}

// What is not saved, by part of the app ("preflop": the hand of solve.js, "postflop": the tree on the
// Postflop page); the mark shows while any of them is.
const marks = {};
export function mark(part, on) {
  marks[part] = !!on;
  setEdited(Object.values(marks).some(Boolean));
}
/** Something is not saved (desktop app only). */
export const edited = () => isDesktop() && Object.values(marks).some(Boolean);

let menuKey = '';
/** Which File menu items apply on the page as it is now. */
export function setMenu({ save = false, setup = false, report = false, exportHrcz = false, exportCfr = false } = {}) {
  if (!isDesktop()) return;
  const args = { save, setup, report, export_hrcz: exportHrcz, export_cfr: exportCfr };
  const key = JSON.stringify(args);
  if (key === menuKey) return;
  menuKey = key;
  invoke('desktop_menu_state', args).catch(() => {});
}

// ---------- the File menu and files from outside ----------

let actions = null;
/**
 * The page on screen handles the File menu: { save, saveAs, saveSetup, saveReport, exportAs(format), state() }
 * (state() returns setMenu's argument). null when the page has none.
 */
export function setFileActions(handlers) {
  actions = handlers;
  setMenu(handlers?.state?.() || {});
}
/** The page's state changed (a solve finished, a file opened): the menu follows. */
export const refreshMenu = () => setMenu(actions?.state?.() || {});

const hooks = { open: null, menu: null };
/** The app shell's handlers: open(path) routes a file to its page; menu(id) the items no page owns. */
export function installDesktop({ open, menu }) {
  hooks.open = open;
  hooks.menu = menu;
  if (!isDesktop()) return;
  window.addEventListener('theta-desktop', (event) => {
    const d = event.detail || {};
    if (d.type === 'open' && d.path) hooks.open?.(d.path);
    else if (d.type === 'menu') onMenu(d.id);
    else if (d.type === 'recent') window.dispatchEvent(new CustomEvent('theta-recent'));
    else if (d.type === 'error' && d.message) hooks.menu?.('error', d.message);
  });
  ready().then((r) => { for (const path of r?.pending || []) hooks.open?.(path); }).catch(() => {});
}

async function onMenu(id) {
  const a = actions;
  try {
    if (id === 'open') {
      const path = await openPanel();
      if (path) hooks.open?.(path);
    } else if (id === 'save' && a?.save) await a.save();
    else if (id === 'save-as' && a?.saveAs) await a.saveAs();
    else if (id === 'save-setup' && a?.saveSetup) await a.saveSetup();
    else if (id === 'save-report' && a?.saveReport) await a.saveReport();
    else if (id === 'export-hrcz' && a?.exportAs) await a.exportAs('hrcz');
    else if (id === 'export-cfr' && a?.exportAs) await a.exportAs('cfr');
    else hooks.menu?.(id);
  } catch (e) {
    hooks.menu?.('error', e?.message || String(e));
  }
}
