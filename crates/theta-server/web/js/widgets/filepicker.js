// The file dialog. Files live on the machine the server runs on; the dialog
// browses that machine's disk through /api/fs. A browser on another machine can
// send a file up (open) or fetch the written one afterwards (downloadFile).
//
//   const path = await pickFile({ mode: 'open', title: 'Load Hand', filters: [{ label: 'Hands', ext: ['hrcz', 'hrcv'] }] });
//   const path = await pickFile({ mode: 'save', title: 'Save As', filters, name: 'hand.hrcz' });
//   const dir  = await pickFile({ mode: 'dir', title: 'Choose a folder' });
//
// Resolves to the path, or null when cancelled. In save mode an existing file is
// confirmed first (unless confirmReplace is false: the file is only named, not written),
// and the first filter's extension is added to a bare name. With `multiple` (open mode)
// a click adds a file to the selection or takes it out, and the dialog resolves to an
// array of paths.

import { fs, joinPath, splitPath } from '../api.js';
import { h, bytes, clear, uid } from '../dom.js';
import { prefs } from '../state.js';
import { confirmDialog, openModal, promptDialog } from './modal.js';
import { registerKeys } from '../commands.js';

// The keys handled below, for Help > Keyboard Shortcuts.
registerKeys('File dialog', [['Enter in the path field', 'go to the folder or file typed there'], ['Double click', 'open the folder, choose the file']], 80);

const date = (seconds) => (seconds ? new Date(seconds * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '');

export async function pickFile({ mode = 'open', title, filters = [], name = '', start, okLabel, confirmReplace = true, multiple = false } = {}) {
  const info = await fs.info();
  const sep = info.separator;
  let dir = start || prefs.get('lastDir') || info.workspace;
  let filter = filters[0] || null;
  let showHidden = false;
  let entries = [];
  let selected = null;
  /** multiple: the chosen files, by path. They stay chosen while other folders are looked at. */
  const picked = new Map();

  const pathInput = h('input', { type: 'text', spellcheck: false, autocomplete: 'off', 'aria-label': 'Folder', class: 'fp-path', 'data-own-enter': '1' });
  const nameInput = h('input', { type: 'text', spellcheck: false, autocomplete: 'off', value: name, id: uid('fp-name') });
  const list = h('tbody');
  const table = h('table', { class: 'data fp-list', 'aria-label': 'Files' },
    h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Name'), h('th', { scope: 'col', class: 'numeric' }, 'Size'), h('th', { scope: 'col' }, 'Modified'))), list);
  const note = h('p', { class: 'hint fp-note' });
  const filterSelect = filters.length > 1
    ? h('select', { 'aria-label': 'File type', class: 'fp-filter' }, filters.map((f, i) => h('option', { value: i }, `${f.label} (${f.ext.map((e) => '*.' + e).join(', ')})`)), h('option', { value: -1 }, 'All files'))
    : null;
  const hiddenBox = h('input', { type: 'checkbox', id: uid('fp-hidden') });
  const upload = h('input', { type: 'file', hidden: true });
  if (filter) upload.accept = filters.flatMap((f) => f.ext).map((e) => '.' + e).join(',');
  upload.multiple = multiple;
  const pickedNote = h('span', { class: 'hint', role: 'status' });
  const drawPicked = () => { pickedNote.textContent = picked.size ? `${picked.size} file${picked.size === 1 ? '' : 's'} selected` : 'Click files to select them.'; };

  const matches = (entry) => entry.dir || !filter || filter.ext.includes(splitPath(entry.name).ext);

  async function go(to) {
    try {
      const listing = await fs.list(to, showHidden);
      dir = listing.path;
      entries = listing.entries;
      pathInput.value = dir;
      upButton.disabled = !listing.parent;
      upButton.dataset.parent = listing.parent || '';
      selected = null;
      modal.showError('');
      draw();
    } catch (e) {
      modal.showError(e.message);
    }
  }

  function draw() {
    clear(list);
    const shown = entries.filter(matches).filter((e) => mode !== 'dir' || e.dir);
    for (const entry of shown) {
      const button = h('button', { type: 'button', class: 'link fp-entry' + (entry.dir ? ' dir' : '') },
        h('span', { class: 'fp-icon', 'aria-hidden': 'true' }, entry.dir ? '▸' : ''), entry.name + (entry.dir ? sep : ''));
      const row = h('tr', { 'aria-selected': String(picked.has(entry.path)) }, h('td', null, button), h('td', { class: 'numeric' }, entry.dir ? '' : bytes(entry.size)), h('td', null, date(entry.modified)));
      button.addEventListener('click', () => {
        if (entry.dir) return go(entry.path);
        if (multiple) {
          if (picked.has(entry.path)) picked.delete(entry.path);
          else picked.set(entry.path, entry);
          row.setAttribute('aria-selected', String(picked.has(entry.path)));
          button.setAttribute('aria-pressed', String(picked.has(entry.path)));
          drawPicked();
          return undefined;
        }
        selected = entry;
        for (const r of list.children) r.setAttribute('aria-selected', String(r === row));
        if (mode === 'save') nameInput.value = entry.name;
      });
      button.addEventListener('dblclick', () => {
        if (entry.dir) return;
        if (multiple) picked.set(entry.path, entry);
        accept();
      });
      list.append(row);
    }
    note.textContent = shown.length ? '' : (entries.length ? 'No matching files in this folder.' : 'This folder is empty.');
  }

  async function accept() {
    if (mode === 'dir') return finish(dir);
    if (mode === 'open') {
      if (multiple && picked.size) return finish([...picked.keys()]);
      const typed = nameInput.value.trim();
      const path = selected ? selected.path : typed ? (/^([\\/]|[A-Za-z]:)/.test(typed) ? typed : joinPath(dir, typed, sep)) : null;
      if (!path) return modal.showError('Choose a file.');
      const stat = await fs.stat(path);
      if (!stat.exists) return modal.showError(`${path} does not exist.`);
      if (stat.dir) return go(path);
      return finish(multiple ? [path] : path);
    }
    let file = nameInput.value.trim();
    if (!file) return modal.showError('Enter a file name.');
    if (/[\\/]/.test(file) && !/^([\\/]|[A-Za-z]:)/.test(file)) return modal.showError('The name must not contain a path separator.');
    const wanted = (filter || filters[0])?.ext || [];
    if (wanted.length && !wanted.includes(splitPath(file).ext)) file += '.' + wanted[0];
    const path = /^([\\/]|[A-Za-z]:)/.test(file) ? file : joinPath(dir, file, sep);
    const stat = await fs.stat(path);
    if (stat.dir) return go(path);
    if (stat.exists && confirmReplace && !(await confirmDialog(`${splitPath(path).name} exists already. Replace it?`, { title: 'Replace file', okLabel: 'Replace' }))) return undefined;
    return finish(path);
  }

  function finish(path) {
    prefs.set('lastDir', mode === 'dir' ? path : splitPath([].concat(path)[0]).dir || dir);
    modal.close(path);
  }

  const upButton = h('button', { type: 'button', title: 'Parent folder', onclick: () => upButton.dataset.parent && go(upButton.dataset.parent) }, 'Up');
  const places = h('div', { class: 'fp-places' },
    upButton,
    h('button', { type: 'button', onclick: () => go(info.workspace), title: info.workspace }, 'Workspace'),
    info.home && info.home !== info.workspace ? h('button', { type: 'button', onclick: () => go(info.home), title: info.home }, 'Home') : null,
    mode !== 'open' ? h('button', {
      type: 'button',
      async onclick() {
        const folder = await promptDialog({ title: 'New folder', label: 'Name', okLabel: 'Create', validate: (t) => (/^[^\\/]+$/.test(t.trim()) ? null : 'Enter a name without path separators.') });
        if (!folder) return;
        try {
          const made = await fs.mkdir(joinPath(dir, folder.trim(), sep));
          go(made.path);
        } catch (e) {
          modal.showError(e.message);
        }
      },
    }, 'New folder') : null,
    mode === 'open' ? h('button', { type: 'button', title: 'Send a file from this computer to the server and open it', onclick: () => upload.click() }, 'Upload...') : null,
    multiple ? h('button', {
      type: 'button', title: 'Select every file listed here',
      onclick: () => { for (const e of entries.filter(matches)) if (!e.dir) picked.set(e.path, e); draw(); drawPicked(); },
    }, 'Select all') : null,
    multiple ? h('button', { type: 'button', onclick: () => { picked.clear(); draw(); drawPicked(); } }, 'Select none') : null,
    upload);

  pathInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      e.stopPropagation();
      go(pathInput.value.trim());
    }
  });
  hiddenBox.addEventListener('change', () => {
    showHidden = hiddenBox.checked;
    go(dir);
  });
  filterSelect?.addEventListener('change', () => {
    filter = filters[Number(filterSelect.value)] || null;
    draw();
  });
  upload.addEventListener('change', async () => {
    const file = upload.files[0];
    if (!file) return;
    try {
      if (multiple) {
        const paths = [];
        for (const one of upload.files) {
          note.textContent = `Uploading ${one.name}...`;
          paths.push((await fs.upload(one.name, one)).path);
        }
        modal.close(paths);
        return;
      }
      note.textContent = `Uploading ${file.name}...`;
      const sent = await fs.upload(file.name, file);
      modal.close(sent.path);
    } catch (e) {
      note.textContent = '';
      modal.showError(e.message);
    }
  });

  const body = h('div', { class: 'filepicker' },
    h('div', { class: 'fp-top' }, pathInput, places),
    h('div', { class: 'fp-scroll' }, table, note),
    h('div', { class: 'fp-bottom' },
      mode === 'dir' ? null : h('div', { class: 'field inline fp-name' }, h('label', { for: nameInput.id }, 'File name'), nameInput),
      multiple ? pickedNote : null,
      filterSelect,
      h('div', { class: 'field check' }, hiddenBox, h('label', { for: hiddenBox.id }, 'Hidden files'))));

  const modal = openModal({
    title: title || (mode === 'save' ? 'Save' : mode === 'dir' ? 'Choose a folder' : 'Open'),
    body, width: 760, className: 'filepicker-modal',
    buttons: [
      { label: 'Cancel', value: null },
      { label: okLabel || (mode === 'save' ? 'Save' : mode === 'dir' ? 'Choose this folder' : 'Open'), primary: true, onClick: async () => { await accept(); return false; } },
    ],
  });
  drawPicked();
  await go(dir).catch(() => {});
  if (!entries.length && dir !== info.workspace && modal.el.querySelector('.error:not([hidden])')) await go(info.workspace);
  (mode === 'save' ? nameInput : pathInput).focus();
  return (await modal.result) ?? null;
}

/** Hands a file of the server to the browser as a download (for a browser on another machine). */
export function downloadFile(path) {
  const link = h('a', { href: fs.downloadUrl(path), download: splitPath(path).name, hidden: true });
  document.body.append(link);
  link.click();
  link.remove();
}
