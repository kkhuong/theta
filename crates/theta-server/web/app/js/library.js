// theta app: the Files page (#/files, D). Every file under the theta folder (four folders deep,
// newest first; tmp left out), searchable, by kind (solved hands, spots, postflop trees, hand
// histories, other). Open sends a hand or a tree to its page (files.js routeOpen), a hand history
// to Import; Download sends a file to this computer; drop files (or Upload…) to put them in the
// theta folder. The list takes one tab stop: arrows move, Enter opens, Ctrl/⌘+D downloads.

import { fs, splitPath } from './api.js';
import { h, clear, button, segmented, store, toast, problemEl } from './ui.js';
import { routeOpen, OPEN_EXTS } from './files.js';
import { downloadFile, uploadFiles, fmtSize, fmtAgo } from './filebrowser.js';

/** A file of the theta folder. @typedef {import('#types/server').FileEntry & { folder: string, rel: string }} Found */

const SKIP = new Set(['tmp']);
const HISTORY = new Set(['txt', 'xml']);

/** The kind of a file, from its extension and folder: hands, spots, postflop, histories, other. @param {{ name: string, rel: string }} f */
export function kindOfFile(f) {
  const ext = splitPath(f.name).ext;
  if (ext === 'theta' && /(^|[\\/])postflop/i.test(f.rel)) return 'postflop';
  if (ext === 'theta' || ext === 'hrcz' || ext === 'hrcv') return 'hands';
  if (ext === 'json') return 'spots';
  if (HISTORY.has(ext)) return 'histories';
  return 'other';
}
/** @type {Record<string, string>} */
const KIND_NAMES = { hands: 'Solved hand', postflop: 'Postflop tree', spots: 'Spot or library', histories: 'Hand history', other: '' };

/** Every file under the theta folder (folders to `depth` levels), newest first. @param {number} [depth] */
export async function allFiles(depth = 4) {
  const info = await fs.info();
  const root = info.root || info.workspace;
  /** @type {Found[]} */
  const files = [];
  /** @param {string} dir @param {number} level */
  async function walk(dir, level) {
    let listing;
    try { listing = await fs.list(dir); } catch { return; }
    const subs = [];
    for (const e of listing.entries) {
      if (e.name.startsWith('.')) continue;
      if (e.dir) {
        if (level === 0 && SKIP.has(e.name)) continue;
        if (level < depth) subs.push(walk(e.path, level + 1));
      } else {
        files.push({ ...e, folder: dir, rel: e.path.slice(root.length).replace(/^[\\/]/, '') });
      }
    }
    await Promise.all(subs);
  }
  await walk(root, 0);
  files.sort((a, b) => (b.modified || 0) - (a.modified || 0));
  return { root, files };
}

export function libraryPage() {
  let tab = store.get('files.tab', 'all');
  let query = '';
  /** @type {Found[]} */
  let all = [];
  let root = '';
  let cursor = 0;
  const search = h('input', { type: 'search', class: 'fp-search', placeholder: 'Search the files', 'aria-label': 'Search the files', spellcheck: 'false' });
  search.addEventListener('input', () => { query = search.value.trim().toLowerCase(); cursor = 0; draw(); });
  const tabs = segmented([['all', 'All'], ['hands', 'Solved hands'], ['spots', 'Spots'], ['postflop', 'Postflop'], ['histories', 'Hand histories'], ['other', 'Other']], tab, (v) => { tab = v; store.set('files.tab', v); cursor = 0; draw(); }, { label: 'Kind', small: true });
  const count = h('span', { class: 'small muted', 'aria-live': 'polite' });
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
    h('div', { class: 'fp-tools' }, search, tabs, count),
    list, drop));

  const shown = () => all.filter((f) => (tab === 'all' || kindOfFile(f) === tab) && (!query || f.rel.toLowerCase().includes(query)));

  /** @param {Found} f */
  function open(f) {
    const { ext } = splitPath(f.name);
    if (HISTORY.has(ext)) {
      store.set('app.pendingImport', [f.path]);
      location.hash = '#/import';
      return;
    }
    if (!OPEN_EXTS.includes(ext) && ext !== 'cfr') { toast(`${f.name}: not a file the app opens (download it instead)`); return; }
    routeOpen(f.path, 'files', null).catch((e) => toast(e, 'error'));
  }

  function draw() {
    const files = shown();
    cursor = Math.max(0, Math.min(cursor, files.length - 1));
    count.textContent = `${files.length} of ${all.length} files`;
    clear(list, files.length ? files.slice(0, 500).map((f, i) => {
      const { ext } = splitPath(f.name);
      const openable = OPEN_EXTS.includes(ext) || HISTORY.has(ext);
      const folder = f.rel.includes('/') || f.rel.includes('\\') ? f.rel.slice(0, f.rel.length - f.name.length - 1) : '';
      const row = h('div', { class: `fp-row${i === cursor ? ' cur' : ''}`, role: 'option', id: `fp-${i}`, 'aria-selected': String(i === cursor), title: f.path },
        h('span', { class: 'fb-k' }, (ext || 'file').toUpperCase().slice(0, 5)),
        h('span', { class: 'fp-n' }, h('b', null, f.name), folder ? h('span', { class: 'small faint' }, ` ${folder}`) : null),
        h('span', { class: 'small muted fp-kind' }, KIND_NAMES[kindOfFile(f)]),
        h('span', { class: 'small faint fp-when' }, fmtAgo(f.modified)),
        h('span', { class: 'small faint num fp-size' }, fmtSize(f.size)),
        h('span', { class: 'fp-acts' },
          openable ? button(HISTORY.has(ext) ? 'Import' : 'Open', (e) => { e.stopPropagation(); open(f); }, { kind: 'sm' }) : null,
          button('Download', (e) => { e.stopPropagation(); downloadFile(f.path); }, { kind: 'ghost sm', title: 'Send to this computer (⌘/Ctrl + D)' })));
      row.addEventListener('click', () => { cursor = i; draw(); list.focus({ preventScroll: true }); });
      row.addEventListener('dblclick', () => open(f));
      return row;
    }) : h('p', { class: 'small muted fp-empty' }, all.length ? 'No file matches.' : 'The theta folder is empty: solves you save and files you upload show here.'));
    if (files.length) list.setAttribute('aria-activedescendant', `fp-${cursor}`);
    list.querySelector('.fp-row.cur')?.scrollIntoView?.({ block: 'nearest' });
  }
  list.addEventListener('keydown', (e) => {
    const files = shown();
    if (e.key === 'ArrowDown') { cursor = Math.min(files.length - 1, cursor + 1); draw(); e.preventDefault(); } else if (e.key === 'ArrowUp') { cursor = Math.max(0, cursor - 1); draw(); e.preventDefault(); } else if (e.key === 'Home') { cursor = 0; draw(); e.preventDefault(); } else if (e.key === 'End') { cursor = files.length - 1; draw(); e.preventDefault(); } else if (e.key === 'Enter' && files[cursor]) { open(files[cursor]); e.preventDefault(); } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'd' && files[cursor]) { downloadFile(files[cursor].path); e.preventDefault(); }
    e.stopPropagation();
  });

  async function load() {
    clear(list, h('p', { class: 'small muted fp-empty' }, 'Reading the theta folder…'));
    try {
      const r = await allFiles();
      all = r.files;
      root = r.root;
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
