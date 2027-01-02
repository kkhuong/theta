// theta app: the Files page (#/files, D). Every file under the theta folder (four folders deep,
// newest first; Theta's own folders only when asked for), searchable, by kind (preflop, spots, postflop, hand
// histories, other); ⋯ renames, moves and deletes one (F2, Delete). Open sends a hand or a tree to its page (files.js routeOpen), a hand history
// to Import; Download sends a file to this computer; drop files (or Upload…) to put them in the
// theta folder. The list takes one tab stop: arrows move, Enter opens, Ctrl/⌘+D downloads.

import { fs, joinPath, splitPath } from './api.js';
import { h, clear, button, dialog, field, segmented, store, toast, problemEl } from './ui.js';
import { Problem } from './problem.js';
import { menuButton } from './menu.js';
import { routeOpen, recent, OPEN_EXTS } from './files.js';
import { downloadFile, uploadFiles, fmtSize, fmtAgo } from './filebrowser.js';

/** A file of the theta folder. @typedef {import('#types/server').FileEntry & { folder: string, rel: string, own: boolean }} Found */

const SKIP = new Set(['tmp']);
/** Folders with the steps of exploit ladders: the trees behind a ladder's columns, which the ladder opens itself. */
const LADDERS = 'ladders';
const HISTORY = new Set(['txt', 'xml']);

/** The kind of a file, from its extension and what the server read in it: hands, spots, postflop, histories, other. @param {{ name: string, kind: string | null }} f */
export function kindOfFile(f) {
  const ext = splitPath(f.name).ext;
  if (f.kind === 'postflop' || f.kind === 'multiway') return 'postflop';
  if (ext === 'theta' || ext === 'hrcz' || ext === 'hrcv') return 'hands';
  if (ext === 'json') return 'spots';
  if (HISTORY.has(ext)) return 'histories';
  return 'other';
}
/** @type {Record<string, string>} */
const KIND_NAMES = { hands: 'Preflop', postflop: 'Postflop', spots: 'Spot or library', histories: 'Hand history', other: '' };

/** Every file under the theta folder (folders to `depth` levels), newest first, and the folders; `own`: in a folder Theta keeps for itself. @param {number} [depth] */
export async function allFiles(depth = 4) {
  const info = await fs.info();
  const root = info.root || info.workspace;
  /** @type {Found[]} */
  const files = [];
  /** @type {string[]} */
  const folders = [root];
  /** @param {string} dir @param {number} level @param {boolean} own */
  async function walk(dir, level, own) {
    let listing;
    try { listing = await fs.list(dir); } catch { return; }
    const subs = [];
    for (const e of listing.entries) {
      if (e.name.startsWith('.')) continue;
      if (e.dir) {
        if (level === 0 && SKIP.has(e.name)) continue;
        const hers = own || e.path === info.work || e.name === LADDERS;
        if (!hers) folders.push(e.path);
        if (level < depth) subs.push(walk(e.path, level + 1, hers));
      } else {
        files.push({ ...e, own, folder: dir, rel: e.path.slice(root.length).replace(/^[\\/]/, '') });
      }
    }
    await Promise.all(subs);
  }
  await walk(root, 0, false);
  files.sort((a, b) => (b.modified || 0) - (a.modified || 0));
  return { root, files, folders, separator: info.separator };
}

export function libraryPage() {
  let tab = store.get('files.tab', 'all');
  let query = '';
  /** @type {Found[]} */
  let all = [];
  let root = '';
  /** @type {string[]} */
  let folders = [];
  let separator = '/';
  let own = false;
  let cursor = 0;
  const search = h('input', { type: 'search', class: 'fp-search', placeholder: 'Search the files', 'aria-label': 'Search the files', spellcheck: 'false' });
  search.addEventListener('input', () => { query = search.value.trim().toLowerCase(); cursor = 0; draw(); });
  const tabs = segmented([['all', 'All'], ['hands', 'Preflop'], ['spots', 'Spots'], ['postflop', 'Postflop'], ['histories', 'Hand histories'], ['other', 'Other']], tab, (v) => { tab = v; store.set('files.tab', v); cursor = 0; draw(); }, { label: 'Kind', small: true });
  const count = h('span', { class: 'small muted', 'aria-live': 'polite' });
  const ownBox = h('input', { type: 'checkbox' });
  ownBox.addEventListener('change', () => { own = ownBox.checked; cursor = 0; draw(); });
  const list = h('div', { class: 'fp-list', role: 'listbox', tabindex: 0, 'aria-label': 'Files in the theta folder' });
  const input = h('input', { type: 'file', multiple: true, hidden: true });
  const drop = h('div', { class: 'fp-drop', tabindex: 0, role: 'button', 'aria-label': 'Upload files into the theta folder' }, h('b', null, 'Drop files here'), h('span', { class: 'small muted' }, ' or press to choose them: they go into the theta folder'), input);
  const upload = async (/** @type {File[]} */ files) => { if (!files.length) return; await uploadFiles(files, root); await load(); };
  input.addEventListener('change', async () => { await upload([...(input.files || [])]); input.value = ''; });
  drop.addEventListener('click', (e) => { if (e.target !== input) input.click(); });
  drop.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); } });
  drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
  drop.addEventListener('dragleave', () => drop.classList.remove('over'));
  drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); upload([...(e.dataTransfer?.files || [])]); });
  const refresh = button('Refresh', () => load(), { kind: 'ghost sm' });
  const el = h('div', { class: 'page' }, h('div', { class: 'fp' },
    h('div', { class: 'fp-head' }, h('h1', null, 'Files'), h('span', { class: 'small muted mono fp-root' }), refresh),
    h('div', { class: 'fp-tools' }, search, tabs, h('label', { class: 'chk', title: 'Solves nobody saved yet, uploads and the steps of exploit ladders' }, ownBox, " Show Theta's own files"), count),
    list, drop));

  const visible = () => all.filter((f) => own || !f.own);
  const shown = () => visible().filter((f) => (tab === 'all' || kindOfFile(f) === tab) && (!query || f.rel.toLowerCase().includes(query)));

  /** @param {Found} f */
  function open(f) {
    const { ext } = splitPath(f.name);
    if (HISTORY.has(ext)) {
      store.set('app.pendingImport', [f.path]);
      location.hash = '#/import';
      return;
    }
    if (!OPEN_EXTS.includes(ext)) { toast(`${f.name}: not a file the app opens (download it instead)`); return; }
    routeOpen(f.path, 'files', null).catch((e) => toast(e, 'error'));
  }

  /** Takes `f` to `to`; throws why not, for the dialog to say. @param {Found} f @param {string} to @param {string} name */
  async function take(f, to, name) {
    try { await fs.move(f.path, to); } catch (e) {
      if (/** @type {{ status?: number }} */ (e).status === 409) throw new Problem(`${name} is there already.`, { fix: 'Choose another name or folder.', field: 'file' });
      throw e;
    }
    recent.moved(f.path, to);
  }
  /** @param {Found} f */
  async function rename(f) {
    const { stem, ext } = splitPath(f.name);
    const name = h('input', { type: 'text', value: stem, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'New name' });
    await dialog({
      title: `Rename ${f.name}`, width: 440, body: field(`New name${ext ? ` (.${ext} stays)` : ''}`, name), buttons: [['Cancel', null], ['Rename', true, 'primary']],
      accept: async () => {
        const typed = name.value.trim();
        if (!typed || /[\\/]/.test(typed)) throw new Problem(typed ? 'A name has no / in it.' : 'The file has no name.', { fix: typed ? 'To put it in a folder, use Move.' : 'Enter one.', field: 'file' });
        const full = ext && !typed.toLowerCase().endsWith(`.${ext}`) ? `${typed}.${ext}` : typed;
        if (full !== f.name) await take(f, joinPath(f.folder, full, separator), full);
      },
    });
    await load();
  }
  /** @param {string} path */
  const short = (path) => path.slice(root.length).replace(/^[\\/]/, '');
  /** @param {Found} f */
  async function move(f) {
    const known = h('datalist', { id: 'fp-folders' }, folders.map(short).filter(Boolean).sort().map((x) => h('option', { value: x })));
    const folder = h('input', { type: 'text', value: f.own ? '' : short(f.folder), list: 'fp-folders', spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Folder', placeholder: 'the theta folder itself' });
    await dialog({
      title: `Move ${f.name}`, width: 440, body: [field('Folder, in the theta folder', folder, 'One that is not there yet is made.'), known], buttons: [['Cancel', null], ['Move', true, 'primary']],
      accept: async () => {
        const typed = folder.value.trim().replace(/[\\/]+$/, '');
        const dir = typed ? joinPath(root, typed, separator) : root;
        if (dir === f.folder) return;
        if (!(await fs.stat(dir)).exists) await fs.mkdir(dir);
        await take(f, joinPath(dir, f.name, separator), f.name);
      },
    });
    await load();
  }
  /** @param {Found} f */
  async function remove(f) {
    const ok = await dialog({ title: 'Delete this file?', width: 440, body: [h('p', null, h('b', null, f.rel)), h('p', { class: 'muted' }, 'It is deleted from this computer for good. This cannot be undone.')], buttons: [['Keep it', null], ['Delete', true, 'danger']] });
    if (!ok) return;
    try { await fs.delete(f.path); recent.remove(f.path); toast(`Deleted ${f.name}`); } catch (e) { toast(e, 'error'); }
    await load();
  }

  function draw() {
    const files = shown();
    cursor = Math.max(0, Math.min(cursor, files.length - 1));
    count.textContent = `${files.length} of ${visible().length} files`;
    clear(list, files.length ? files.slice(0, 500).map((f, i) => {
      const { ext } = splitPath(f.name);
      const openable = OPEN_EXTS.includes(ext) || HISTORY.has(ext);
      const folder = f.rel.includes('/') || f.rel.includes('\\') ? f.rel.slice(0, f.rel.length - f.name.length - 1) : '';
      const more = menuButton('⋯', () => [
        { label: 'Rename…', keys: 'F2', run: () => rename(f) },
        { label: 'Move…', run: () => move(f) },
        { sep: true },
        { label: 'Delete…', keys: 'Del', run: () => remove(f) },
      ], { kind: 'ghost sm', title: 'Rename, move, delete' });
      more.setAttribute('aria-label', `More for ${f.name}`);
      const dots = more.querySelector('span');
      if (dots) dots.textContent = '⋯';
      const row = h('div', { class: `fp-row${i === cursor ? ' cur' : ''}`, role: 'option', id: `fp-${i}`, 'aria-selected': String(i === cursor), title: f.path },
        h('span', { class: 'fb-k' }, (ext || 'file').toUpperCase().slice(0, 5)),
        h('span', { class: 'fp-n' }, h('b', null, f.name), folder ? h('span', { class: 'small faint' }, ` ${folder}`) : null),
        h('span', { class: 'small muted fp-kind' }, KIND_NAMES[kindOfFile(f)]),
        h('span', { class: 'small faint fp-when' }, fmtAgo(f.modified)),
        h('span', { class: 'small faint num fp-size' }, fmtSize(f.size)),
        h('span', { class: 'fp-acts' },
          openable ? button(HISTORY.has(ext) ? 'Import' : 'Open', (e) => { e.stopPropagation(); open(f); }, { kind: 'sm' }) : null,
          button('Download', (e) => { e.stopPropagation(); downloadFile(f.path); }, { kind: 'ghost sm', title: 'Send to this computer (⌘D)' }),
          more));
      row.addEventListener('click', () => { cursor = i; draw(); list.focus({ preventScroll: true }); });
      row.addEventListener('dblclick', () => open(f));
      return row;
    }) : h('p', { class: 'small muted fp-empty' }, visible().length ? 'No file matches.' : 'The theta folder is empty: solves you save and files you upload show here.'));
    if (files.length) list.setAttribute('aria-activedescendant', `fp-${cursor}`);
    list.querySelector('.fp-row.cur')?.scrollIntoView?.({ block: 'nearest' });
  }
  list.addEventListener('keydown', (e) => {
    const files = shown();
    if (e.key === 'ArrowDown') { cursor = Math.min(files.length - 1, cursor + 1); draw(); e.preventDefault(); } else if (e.key === 'ArrowUp') { cursor = Math.max(0, cursor - 1); draw(); e.preventDefault(); } else if (e.key === 'Home') { cursor = 0; draw(); e.preventDefault(); } else if (e.key === 'End') { cursor = files.length - 1; draw(); e.preventDefault(); } else if (e.key === 'Enter' && files[cursor]) { open(files[cursor]); e.preventDefault(); } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'd' && files[cursor]) { downloadFile(files[cursor].path); e.preventDefault(); }
    else if (e.key === 'F2' && files[cursor]) { rename(files[cursor]); e.preventDefault(); } else if (e.key === 'Delete' && files[cursor]) { remove(files[cursor]); e.preventDefault(); }
    e.stopPropagation();
  });

  async function load() {
    if (!all.length) clear(list, h('p', { class: 'small muted fp-empty' }, 'Reading the theta folder…'));
    try {
      const r = await allFiles();
      all = r.files;
      root = r.root;
      folders = r.folders;
      separator = r.separator;
      const path = el.querySelector('.fp-root');
      if (path) path.textContent = root;
      draw();
    } catch (e) { clear(list, problemEl(e)); }
  }
  load();

  /** @param {KeyboardEvent} e */
  function onKey(e) {
    const t = e.target;
    if (t instanceof Element && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT')) return false;
    if (e.key === '/' && !e.metaKey && !e.ctrlKey) { search.focus(); return true; }
    return false;
  }
  return { el, onKey };
}
