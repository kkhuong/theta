// Files in the Lab interface, the way a web site does them: the Open and Save page (a searchable
// list of everything in the server's folder, ~/pie by default, with drop-to-upload and downloads), and the
// dialogs that replace the folder browser of Studio: open = pick from the list or drop a file,
// save = a name and a folder.

import { fs, joinPath, run as call, splitPath } from '../../js/api.js';
import { openFile } from '../../studio/js/files.js';
import { forget, recentList, remember } from '../../studio/js/recent.js';
import * as solver from '../../studio/js/solve.js';
import { clear, download, fmt, h, toast } from '../../studio/js/ui.js';
import { icon } from './icons.js';

const KIND = {
  hrcz: 'Solved hand', hrcv: 'Viewer save', json: 'Spot or library', txt: 'Hand history', xml: 'Hand history',
  csv: 'Table', zip: 'Export', pdf: 'Document',
};
const OPENABLE = new Set(['hrcz', 'json']);
const SKIP = new Set(['tmp']);

function ago(seconds) {
  if (!seconds) return '';
  const d = Date.now() / 1000 - seconds;
  if (d < 60) return 'just now';
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  if (d < 86400 * 7) return `${Math.floor(d / 86400)} d ago`;
  return new Date(seconds * 1000).toLocaleDateString();
}
const size = (n) => (n == null ? '' : n < 1024 ? `${n} B` : n < 1 << 20 ? `${Math.round(n / 1024)} KB` : `${(n / (1 << 20)).toFixed(1)} MB`);

/** Every file under the root (folders to `depth` levels), newest first; `tmp` left out. */
async function allFiles(depth = 4) {
  const info = await fs.info();
  const root = info.root || info.workspace;
  const files = [];
  const folders = [root];
  async function walk(dir, level) {
    let listing;
    try { listing = await fs.list(dir); } catch { return; }
    const subs = [];
    for (const e of listing.entries) {
      if (e.dir) {
        if (level === 0 && SKIP.has(e.name)) continue;
        folders.push(e.path);
        if (level < depth) subs.push(walk(e.path, level + 1));
      } else {
        files.push({ ...e, folder: dir, rel: e.path.slice(root.length).replace(/^[\\/]/, '') });
      }
    }
    await Promise.all(subs);
  }
  await walk(root, 0);
  files.sort((a, b) => (b.modified || 0) - (a.modified || 0));
  return { root, files, folders, separator: info.separator };
}

const relFolder = (root, dir) => (dir === root ? 'theta' : `theta/${dir.slice(root.length).replace(/^[\\/]/, '')}`);

function fileRow(f, root, { onOpen, compact = false } = {}) {
  const { ext } = splitPath(f.name);
  const actions = h('div', { class: 'lab-file-actions' });
  if (onOpen && OPENABLE.has(ext)) {
    const o = h('button', { type: 'button', class: 'lab-btn small' }, 'Open');
    o.addEventListener('click', (e) => { e.stopPropagation(); onOpen(f); });
    actions.append(o);
  }
  if (!compact) {
    const d = h('button', { type: 'button', class: 'lab-icon', title: 'Download to this computer', 'aria-label': `Download ${f.name}` }, icon('save', 16));
    d.addEventListener('click', (e) => { e.stopPropagation(); download(f.path); });
    actions.append(d);
  }
  return h('div', { class: `lab-file ${OPENABLE.has(ext) ? 'openable' : ''}`, role: 'row' },
    h('span', { class: `lab-file-ico ${ext}` }, ext ? ext.toUpperCase().slice(0, 4) : 'FILE'),
    h('span', { class: 'lab-file-name' }, h('strong', null, f.name), h('small', null, relFolder(root, f.folder))),
    h('span', { class: 'lab-file-kind' }, KIND[ext] || ''),
    h('span', { class: 'lab-file-when' }, ago(f.modified)),
    compact ? null : h('span', { class: 'lab-file-size' }, size(f.size)),
    actions);
}

/** A drop area that uploads what is dropped (or chosen) into the root's work/uploads folder. */
function dropZone({ exts = [], onUploaded, label = 'Drop a file here, or browse this computer' }) {
  const input = h('input', { type: 'file', class: 'sr-only', accept: exts.map((e) => '.' + e).join(','), multiple: true });
  const zone = h('label', { class: 'lab-drop', tabIndex: 0 }, icon('folder', 22), h('span', null, label), input);
  async function upload(files) {
    for (const file of files) {
      try {
        const put = await fs.upload(file.name, file);
        toast(`Uploaded ${file.name}`);
        await onUploaded?.(put.path, file.name);
      } catch (e) {
        toast(e.message, 'error');
      }
    }
  }
  input.addEventListener('change', () => upload([...input.files]));
  zone.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); } });
  zone.addEventListener('dragover', (e) => { e.preventDefault(); zone.classList.add('over'); });
  zone.addEventListener('dragleave', () => zone.classList.remove('over'));
  zone.addEventListener('drop', (e) => { e.preventDefault(); zone.classList.remove('over'); upload([...e.dataTransfer.files]); });
  return zone;
}

function modal(title, sub, body, { width = 640 } = {}) {
  const back = h('div', { class: 'lab-modal-back' });
  const close = h('button', { type: 'button', class: 'lab-modal-x', 'aria-label': 'Close' }, '✕');
  const dialog = h('div', { class: 'lab-modal', role: 'dialog', 'aria-modal': 'true', 'aria-label': title }, close, h('h2', null, title), sub ? h('p', { class: 'lab-modal-sub' }, sub) : null, body);
  dialog.style.width = `min(${width}px, calc(100vw - 32px))`;
  back.append(dialog);
  let done;
  const result = new Promise((r) => { done = r; });
  const finish = (v) => { document.removeEventListener('keydown', onKey); back.remove(); done(v); };
  const onKey = (e) => { if (e.key === 'Escape') finish(null); };
  document.addEventListener('keydown', onKey);
  close.addEventListener('click', () => finish(null));
  back.addEventListener('mousedown', (e) => { if (e.target === back) finish(null); });
  document.body.append(back);
  return { finish, result, dialog };
}

/** Lab's file dialog (ui.js pickFile): resolves to a path in the root, or null. */
export async function labPickFile({ mode = 'open', title, exts = [], name = '' } = {}) {
  return mode === 'save' ? saveDialog({ title, exts, name }) : openDialog({ title, exts });
}

async function openDialog({ title, exts }) {
  const search = h('input', { type: 'search', class: 'lab-input wide', placeholder: 'Search files', 'aria-label': 'Search files' });
  const list = h('div', { class: 'lab-files', role: 'table' }, h('p', { class: 'lab-note pad' }, 'Loading'));
  const body = h('div', { class: 'lab-stack' }, search, list);
  const m = modal(title || 'Open a file', exts.length ? `${exts.map((e) => '.' + e).join(' or ')} files in your theta folder, newest first.` : 'Files in your theta folder, newest first.', body);
  body.append(dropZone({ exts, onUploaded: (path) => m.finish(path) }));
  const { root, files } = await allFiles();
  const mine = files.filter((f) => !exts.length || exts.includes(splitPath(f.name).ext));
  const draw = () => {
    const q = search.value.trim().toLowerCase();
    const shown = mine.filter((f) => !q || f.rel.toLowerCase().includes(q)).slice(0, 200);
    clear(list);
    if (!shown.length) list.append(h('p', { class: 'lab-note pad' }, q ? 'No file matches.' : 'No files yet. Drop one below.'));
    for (const f of shown) {
      const row = fileRow(f, root, { compact: true });
      row.tabIndex = 0;
      row.classList.add('pick');
      row.addEventListener('click', () => m.finish(f.path));
      row.addEventListener('keydown', (e) => { if (e.key === 'Enter') m.finish(f.path); });
      list.append(row);
    }
  };
  search.addEventListener('input', draw);
  draw();
  search.focus();
  return m.result;
}

async function saveDialog({ title, exts, name }) {
  const { root, folders, separator } = await allFiles(3);
  const ext = exts[0] || '';
  const stem = ext && name.toLowerCase().endsWith('.' + ext) ? name.slice(0, -(ext.length + 1)) : name;
  const nameInput = h('input', { type: 'text', class: 'lab-input wide', value: stem, spellcheck: false, 'aria-label': 'File name' });
  const folder = h('select', { class: 'lab-input wide', 'aria-label': 'Folder' },
    folders.filter((d) => !/[\\/](tmp|work)([\\/]|$)/.test(d.slice(root.length))).map((d) => h('option', { value: d }, relFolder(root, d))),
    h('option', { value: '__new' }, 'New folder...'));
  const newFolder = h('input', { type: 'text', class: 'lab-input wide', placeholder: 'Name of the new folder', hidden: true, 'aria-label': 'New folder' });
  const copy = h('input', { type: 'checkbox' });
  const note = h('p', { class: 'lab-modal-note', role: 'status' });
  const save = h('button', { type: 'button', class: 'lab-continue' }, 'Save');
  const cancel = h('button', { type: 'button', class: 'lab-ghostbtn' }, 'Cancel');
  folder.addEventListener('change', () => { newFolder.hidden = folder.value !== '__new'; if (!newFolder.hidden) newFolder.focus(); });
  const body = h('div', { class: 'lab-stack' },
    h('label', { class: 'lab-field' }, h('span', null, 'File name'), h('span', { class: 'lab-with-ext' }, nameInput, ext ? h('span', { class: 'ext' }, '.' + ext) : null)),
    h('label', { class: 'lab-field' }, h('span', null, 'Folder'), folder, newFolder),
    h('label', { class: 'lab-check' }, copy, h('span', null, 'Also download a copy to this computer')),
    note,
    h('div', { class: 'lab-modal-foot' }, h('span', { class: 'grow' }), cancel, save));
  const m = modal(title || 'Save', 'Saved in your theta folder on the machine that runs the solver.', body, { width: 520 });
  cancel.addEventListener('click', () => m.finish(null));
  let confirmOverwrite = null;
  async function go() {
    note.classList.add('bad');
    let file = nameInput.value.trim().replace(/[\\/:*?"<>|]/g, '');
    if (!file) { note.textContent = 'Enter a name.'; return; }
    if (ext && !file.toLowerCase().endsWith('.' + ext)) file += '.' + ext;
    let dir = folder.value;
    if (dir === '__new') {
      const sub = newFolder.value.trim().replace(/[\\/:*?"<>|]/g, '');
      if (!sub) { note.textContent = 'Name the new folder.'; return; }
      dir = joinPath(root, sub, separator);
      try { await fs.mkdir(dir); } catch (e) { note.textContent = e.message; return; }
    }
    const path = joinPath(dir, file, separator);
    const there = await fs.stat(path).catch(() => ({ exists: false }));
    if (there.exists && confirmOverwrite !== path) {
      confirmOverwrite = path;
      note.textContent = `${file} exists already. Save again to replace it.`;
      save.textContent = 'Replace';
      return;
    }
    if (copy.checked) downloadWhenWritten(path, there.modified);
    m.finish(path);
  }
  save.addEventListener('click', go);
  nameInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); go(); } });
  nameInput.dataset.ownEnter = '1';
  nameInput.focus();
  nameInput.select();
  return m.result;
}

/** Downloads `path` once the save that is about to happen has written it. */
async function downloadWhenWritten(path, before) {
  for (let i = 0; i < 240; i++) {
    await new Promise((r) => setTimeout(r, 1000));
    const s = await fs.stat(path).catch(() => null);
    if (s?.exists && s.modified !== before) {
      await new Promise((r) => setTimeout(r, 800));
      download(path);
      return;
    }
  }
}

/** Saves the solution on screen: a full hand as .hrcz, a preflop spot as its setup (.json). */
export async function saveCurrent() {
  const spot = solver.current?.spot;
  if (!spot) throw new Error('Nothing is solved yet.');
  const clean = (spot.name || 'spot').replace(/[\\/:*?"<>|]/g, '');
  if (spot.engine === 'monte_carlo') {
    const target = await labPickFile({ mode: 'save', title: 'Save hand', exts: ['hrcz'], name: `${clean}.hrcz` });
    if (!target) return;
    await solver.saveHand(target);
    remember({ name: spot.name, path: target, kind: spot.kind, form: spot.form, engine: spot.engine });
    toast(`Saved ${splitPath(target).name}`);
  } else {
    const target = await labPickFile({ mode: 'save', title: 'Save spot', exts: ['json'], name: `${clean}.json` });
    if (!target) return;
    await call('hand_config', { nash: spot.args, save: target });
    remember({ name: spot.name, path: target, kind: spot.kind, form: spot.form, engine: spot.engine });
    toast(`Saved ${splitPath(target).name}`);
  }
}

/** The Open and Save page. */
export function libraryPage({ openSpot, startSolve }) {
  const el = h('div', { class: 'page lab-page' });
  const search = h('input', { type: 'search', class: 'lab-input wide', placeholder: 'Search your files', 'aria-label': 'Search your files' });
  const tabs = h('div', { class: 'seg', role: 'radiogroup', 'aria-label': 'Which files' });
  const list = h('div', { class: 'lab-files', role: 'table', 'aria-label': 'Files' });
  const recentBox = h('div', { class: 'lab-files' });
  let which = 'all';
  let data = null;
  const open = (f) => openFile(f.path, { openSpot, startSolve, entry: recentList().find((e) => e.path === f.path) }).catch((e) => toast(e.message, 'error'));

  for (const [id, label] of [['all', 'All files'], ['hands', 'Solved hands'], ['spots', 'Spots'], ['other', 'Other']]) {
    const b = h('button', { type: 'button', role: 'radio', 'aria-checked': String(id === which) }, label);
    b.addEventListener('click', () => { which = id; for (const x of tabs.children) x.setAttribute('aria-checked', String(x === b)); draw(); });
    tabs.append(b);
  }

  const run = solver.current;
  const saveNow = h('button', { type: 'button', class: 'btn' }, 'Save the current solution');
  saveNow.disabled = !run || solver.busy();
  saveNow.addEventListener('click', () => saveCurrent().then(load).catch((e) => toast(e.message, 'error')));

  el.append(
    h('h1', { class: 'lab-title' }, 'Open and Save'),
    h('section', { class: 'lab-hero lab-files-hero' },
      h('div', { class: 'lab-hero-text' },
        h('h2', null, 'Your files'),
        h('p', null, 'Solved hands, spots and hand histories, kept in the theta folder of the machine that runs the solver. Open one to continue where you left off, or drop files from this computer.'),
        h('div', { class: 'row' }, saveNow, run ? h('span', { class: 'lab-note' }, `On screen: ${run.spot.name}`) : null)),
      dropZone({ onUploaded: () => load(), label: 'Drop hands, spots or hand histories here, or browse this computer' })),
    h('div', { class: 'lab-files-bar' }, search, tabs),
    h('section', { class: 'lab-panel' }, list),
    h('h2', { class: 'lab-h2' }, 'Recent in this browser'),
    h('section', { class: 'lab-panel' }, recentBox));

  function draw() {
    if (!data) return;
    const q = search.value.trim().toLowerCase();
    const shown = data.files.filter((f) => {
      const ext = splitPath(f.name).ext;
      if (which === 'hands' && ext !== 'hrcz' && ext !== 'hrcv') return false;
      if (which === 'spots' && ext !== 'json') return false;
      if (which === 'other' && ['hrcz', 'hrcv', 'json'].includes(ext)) return false;
      return !q || f.rel.toLowerCase().includes(q);
    });
    clear(list);
    list.append(h('div', { class: 'lab-file head', role: 'row' }, h('span'), h('span', null, 'Name'), h('span', null, 'Kind'), h('span', null, 'Changed'), h('span', null, 'Size'), h('span')));
    if (!shown.length) list.append(h('p', { class: 'lab-note pad' }, q ? 'No file matches.' : 'Nothing here yet. Save a solution, or drop files above.'));
    for (const f of shown.slice(0, 300)) {
      const row = fileRow(f, data.root, { onOpen: open });
      if (OPENABLE.has(splitPath(f.name).ext)) row.addEventListener('dblclick', () => open(f));
      list.append(row);
    }
  }

  function drawRecent() {
    const items = recentList();
    clear(recentBox);
    if (!items.length) { recentBox.append(h('p', { class: 'lab-note pad' }, 'Nothing opened or saved yet.')); return; }
    for (const e of items) {
      const o = h('button', { type: 'button', class: 'lab-btn small' }, 'Open');
      o.addEventListener('click', () => openFile(e.path, { openSpot, startSolve, entry: e }).catch((err) => toast(err.message, 'error')));
      const rm = h('button', { type: 'button', class: 'lab-icon', title: 'Remove from this list', 'aria-label': `Remove ${e.name || e.path} from the list` }, '✕');
      rm.addEventListener('click', () => { forget(e.path); drawRecent(); });
      recentBox.append(h('div', { class: 'lab-file', role: 'row' },
        h('span', { class: `lab-file-ico ${splitPath(e.path).ext}` }, splitPath(e.path).ext.toUpperCase()),
        h('span', { class: 'lab-file-name' }, h('strong', null, e.name || splitPath(e.path).stem), h('small', null, e.path)),
        h('span', { class: 'lab-file-kind' }, `${e.kind === 'cash' ? 'Cash' : 'Tournament'}, ${e.engine === 'monte_carlo' ? 'full hand' : 'preflop'}`),
        h('span', { class: 'lab-file-when' }, ago(e.at / 1000)),
        h('span'),
        h('div', { class: 'lab-file-actions' }, o, rm)));
    }
  }

  async function load() {
    clear(list).append(h('p', { class: 'lab-note pad' }, 'Loading'));
    try {
      data = await allFiles();
      draw();
    } catch (e) {
      clear(list).append(h('div', { class: 'error-box' }, e.message));
    }
  }
  search.addEventListener('input', draw);
  load();
  drawRecent();
  return { el };
}

export { fmt };
