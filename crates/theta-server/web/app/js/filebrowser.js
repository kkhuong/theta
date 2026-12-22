// theta app: the server's files from the page. A folder browser (the theta folder and below: the
// server refuses anything outside it), used inside the Open and Save dialogs and on its own; upload
// from this computer, download to it.
//
//   const fb = fileBrowser({ start, exts, onFile(entry), onOpen(entry) })
//     fb.el            Up, theta folder, New folder…, Upload…, the path, and the list (one tab stop:
//                      arrows move, Enter opens a folder or picks a file, Backspace goes up)
//     fb.dir           the folder shown; fb.go(dir); fb.refresh()
//   pickServerFile({ title, exts, save, name, multiple })  a dialog; resolves to a path (or paths) or null
//   uploadFiles(files, dir)   writes browser File objects into a folder (asks before replacing)
//   downloadFile(path)        sends a file of the server to this computer
//   downloadWhenWritten(path, since)  waits for a page to write the file, then downloads it
//   fmtSize(bytes), fmtAgo(seconds)

import { fs, joinPath, splitPath } from './api.js';
import { h, clear, button, dialog, field, store, toast } from './ui.js';

export const fmtSize = (n) => (n == null ? '' : n < 1024 ? `${n} B` : n < 1 << 20 ? `${Math.round(n / 1024)} KB` : n < 1 << 30 ? `${(n / (1 << 20)).toFixed(1)} MB` : `${(n / (1 << 30)).toFixed(2)} GB`);
export function fmtAgo(seconds) {
  if (!seconds) return '';
  const d = Date.now() / 1000 - seconds;
  if (d < 60) return 'just now';
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  if (d < 86400 * 7) return `${Math.floor(d / 86400)} d ago`;
  return new Date(seconds * 1000).toISOString().slice(0, 10);
}

export function downloadFile(path) {
  const a = h('a', { href: fs.downloadUrl(path), download: splitPath(path).name, hidden: true });
  document.body.append(a);
  a.click();
  a.remove();
}

/** After a Save: once the file at `path` is written (newer than `since`, its size steady), download it. */
export function downloadWhenWritten(path, since = Date.now() / 1000 - 1) {
  let last = null;
  let tries = 0;
  const tick = async () => {
    tries++;
    try {
      const s = await fs.stat(path);
      if (s?.exists && !s.dir && (s.modified || 0) >= Math.floor(since) && s.size === last) { downloadFile(path); return; }
      last = s?.exists ? s.size : null;
    } catch { /* not written yet */ }
    if (tries < 600) setTimeout(tick, 1000);
  };
  setTimeout(tick, 800);
}

const bodyOf = async (file) => (typeof file.arrayBuffer === 'function' ? file.arrayBuffer() : file);

/** Writes browser files into `dir` on the server; asks before replacing one. Resolves to the paths written. */
export async function uploadFiles(files, dir) {
  const out = [];
  const info = await fs.info();
  for (const file of files) {
    const path = joinPath(dir || info.workspace, file.name, info.separator);
    try {
      await fs.write(path, await bodyOf(file), false);
      out.push(path);
    } catch (e) {
      if (e.status !== 409) { toast(`${file.name}: ${e.message}`, 'error'); continue; }
      const ok = await dialog({ title: 'Replace the file?', body: h('p', null, `${file.name} is already in this folder. Replace it?`), buttons: [['Keep the old one', null], ['Replace', true, 'danger']] });
      if (!ok) continue;
      try { await fs.write(path, await bodyOf(file), true); out.push(path); } catch (e2) { toast(`${file.name}: ${e2.message}`, 'error'); }
    }
  }
  if (out.length) toast(out.length === 1 ? `Uploaded ${splitPath(out[0]).name}` : `Uploaded ${out.length} files`);
  return out;
}

export function fileBrowser({ start = null, exts = null, onFile, onOpen, onDir, multiple = false } = {}) {
  let dir = start;
  let root = null;
  let entries = [];
  let cursor = 0;
  let showAll = !exts;
  const picked = new Set();
  const pathEl = h('span', { class: 'fb-path mono small', 'aria-live': 'polite' });
  const listEl = h('div', { class: 'fb-list', role: 'listbox', tabindex: 0, 'aria-label': 'Files', 'aria-multiselectable': multiple ? 'true' : null });
  const fileInput = h('input', { type: 'file', multiple: true, hidden: true, 'data-no-dirty': '' });
  const upBtn = button('Up', () => up(), { kind: 'ghost sm', title: 'The folder above (Backspace in the list)' });
  const homeBtn = button('theta folder', () => go(root), { kind: 'ghost sm', title: 'The folder theta-website works in' });
  const mkBtn = button('New folder…', () => newFolder(), { kind: 'ghost sm' });
  const upl = button('Upload…', () => fileInput.click(), { kind: 'ghost sm', title: 'Send files from this computer into this folder' });
  const allBox = h('input', { type: 'checkbox', checked: showAll, 'data-no-dirty': '' });
  allBox.addEventListener('change', () => { showAll = allBox.checked; draw(); });
  fileInput.addEventListener('change', async () => {
    const written = await uploadFiles([...(fileInput.files || [])], dir);
    fileInput.value = '';
    await refresh();
    const last = written[written.length - 1];
    if (last) { const i = entries.findIndex((e) => e.path === last); if (i >= 0) { cursor = i; pick(entries[i]); } }
  });
  const el = h('div', { class: 'fb' },
    h('div', { class: 'fb-bar' }, upBtn, homeBtn, mkBtn, upl, fileInput, exts ? h('label', { class: 'chk small' }, allBox, ' All files') : null),
    pathEl, listEl);

  const matches = (e) => e.dir || showAll || !exts || exts.includes(splitPath(e.name).ext.toLowerCase());
  const shown = () => entries.filter(matches);

  async function go(d) {
    try {
      const info = await fs.info();
      root = info.root || info.workspace;
      const listing = await fs.list(d || root);
      dir = listing.path;
      entries = listing.entries.filter((e) => !e.name.startsWith('.')).sort((a, b) => (b.dir - a.dir) || a.name.localeCompare(b.name));
      cursor = 0;
      picked.clear();
      store.set('app.lastDir', dir);
      upBtn.disabled = !listing.parent;
      onDir?.(dir);
      draw();
    } catch (e) {
      clear(listEl, h('p', { class: 'err small' }, e.message));
      if (d && d !== root) go(root);
    }
  }
  const refresh = () => go(dir);
  async function up() {
    if (!dir || dir === root) return;
    const { dir: parent } = splitPath(dir);
    await go(parent || root);
  }
  async function newFolder() {
    const input = h('input', { type: 'text', class: 'mono', spellcheck: 'false', autocomplete: 'off' });
    const ok = await dialog({ title: 'New folder', body: field('Name', input), buttons: [['Cancel', null], ['Create', true, 'primary']] });
    const name = input.value.trim();
    if (!ok || !name) return;
    if (/[\\/]/.test(name)) { toast('A folder name without / or \\', 'error'); return; }
    try {
      const info = await fs.info();
      const p = joinPath(dir, name, info.separator);
      await fs.mkdir(p);
      await go(p);
    } catch (e) { toast(e.message, 'error'); }
  }
  function pick(e) {
    if (!e) return;
    if (multiple && !e.dir) { if (picked.has(e.path)) picked.delete(e.path); else picked.add(e.path); }
    draw();
    if (!e.dir) onFile?.(e, [...picked]);
  }
  function open(e) {
    if (!e) return;
    if (e.dir) go(e.path);
    else onOpen?.(e);
  }
  function draw() {
    const rel = root && dir ? dir.slice(root.length).replace(/^[\\/]/, '') : '';
    pathEl.textContent = `theta folder${rel ? ` / ${rel.split(/[\\/]/).join(' / ')}` : ''}`;
    const list = shown();
    cursor = Math.max(0, Math.min(cursor, list.length - 1));
    clear(listEl, list.length ? list.map((e, i) => {
      const { ext } = splitPath(e.name);
      const row = h('div', {
        class: `fb-row${i === cursor ? ' cur' : ''}${picked.has(e.path) ? ' on' : ''}`, role: 'option', id: `fb-${i}`,
        'aria-selected': String(i === cursor || picked.has(e.path)), title: e.path,
      },
      h('span', { class: `fb-k${e.dir ? ' dir' : ''}` }, e.dir ? 'DIR' : (ext || 'file').toUpperCase().slice(0, 5)),
      h('span', { class: 'fb-n' }, e.name),
      h('span', { class: 'fb-s num small faint' }, e.dir ? '' : fmtSize(e.size)),
      h('span', { class: 'fb-d small faint' }, fmtAgo(e.modified)));
      row.addEventListener('click', () => { cursor = i; pick(e); });
      row.addEventListener('dblclick', () => open(e));
      return row;
    }) : h('p', { class: 'small muted fb-empty' }, exts && !showAll ? `No ${exts.map((x) => `.${x}`).join(', ')} files here.` : 'This folder is empty.'));
    if (list.length) listEl.setAttribute('aria-activedescendant', `fb-${cursor}`);
  }
  listEl.addEventListener('keydown', (ev) => {
    const list = shown();
    if (ev.key === 'ArrowDown') { cursor = Math.min(list.length - 1, cursor + 1); draw(); ev.preventDefault(); } else if (ev.key === 'ArrowUp') { cursor = Math.max(0, cursor - 1); draw(); ev.preventDefault(); } else if (ev.key === 'Home') { cursor = 0; draw(); ev.preventDefault(); } else if (ev.key === 'End') { cursor = list.length - 1; draw(); ev.preventDefault(); } else if (ev.key === 'Enter') { const e = list[cursor]; if (e?.dir) open(e); else if (e) { pick(e); open(e); } ev.preventDefault(); } else if (ev.key === ' ') { pick(list[cursor]); ev.preventDefault(); } else if (ev.key === 'Backspace') { up(); ev.preventDefault(); }
    ev.stopPropagation();
  });
  go(start || store.get('app.lastDir', null));
  return { el, go, refresh, get dir() { return dir; }, get root() { return root; }, get picked() { return [...picked]; } };
}

/**
 * A dialog to pick a file on the server (or, with `save`, a file name in a folder). Resolves to the
 * full path, an array of paths with `multiple`, or null.
 */
export async function pickServerFile({ title = 'Choose a file', exts = null, save = false, name = '', multiple = false } = {}) {
  const input = h('input', { type: 'text', class: 'mono', value: name, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'File name' });
  let chosen = null;
  let okBtnClick = null;
  const fb = fileBrowser({
    exts, multiple,
    onFile: (e, many) => { input.value = multiple && many.length > 1 ? many.map((p) => splitPath(p).name).join(', ') : e.name; chosen = e.path; },
    onOpen: (e) => { input.value = e.name; chosen = e.path; okBtnClick?.(); },
  });
  const p = dialog({ title, body: [fb.el, field(save ? 'File name' : 'File', input)], width: 640, buttons: [['Cancel', null], [save ? 'Choose' : 'Open', true, 'primary']] });
  setTimeout(() => { const d = [...document.querySelectorAll('dialog')].pop(); const b = d?.querySelector('footer .primary'); okBtnClick = () => b?.click(); }, 0);
  const ok = await p;
  if (!ok) return null;
  if (multiple) {
    const many = fb.picked;
    if (many.length) return many;
    return chosen ? [chosen] : null;
  }
  const typed = input.value.trim();
  if (!typed) return null;
  if (/^(\/|[A-Za-z]:)/.test(typed)) return typed;
  if (chosen && splitPath(chosen).name === typed) return chosen;
  const info = await fs.info();
  return joinPath(fb.dir || info.workspace, typed, info.separator);
}
