// theta app: the library managers (HRC's Structure Manager and the saved-ranges manager). Both
// are a tree of categories with the same commands, done by the `library_edit` operation on a
// library file in HRC's format: new category, new item, edit, rename (F2), delete (Delete),
// copy / cut / paste (⌘/Ctrl+C / X / V), move up / down (Alt+↑ / ↓), move to a category, drag and
// drop, import, export, save (⌘/Ctrl+S). The structures also list the built-in ones (read-only,
// "Copy to Custom").
//
//   const m = libraryManager('structures' | 'ranges', { file, onChange, onUse })
//     m.el, m.reload(), m.focus(), m.file()
//     onUse(item)   ranges: "Use" / double-click on a saved range (the editor loads it)
//   await libraryFile(kind)   the library file: settings (structuresLibrary / rangesLibrary) or
//                             theta-structures.json / theta-ranges.json in the theta folder
//   nameProblem(text)         HRC's rule for names
//
// A node of the custom library is addressed as library_edit does: "" the root, "0.2" a folder,
// "0.2#1" an item in it. Addresses shift with every change, so every action redraws from the result.

import { run, fs } from './api.js';
import { h, clear, fmt, field, button, toast, dialog, copyText, select } from './ui.js';
import { settings } from './settings.js';
import { askText, askPath, confirmAsk, fullPath } from './ask.js';
import { createRangeViewer } from './rangeviewer.js';
import { CLASS_INDEX } from './range.js';

const KINDS = {
  structures: { title: 'Structures', item: 'structure', Item: 'Structure', items: 'structures', setting: 'structuresLibrary', file: 'theta-structures.json' },
  ranges: { title: 'Saved ranges', item: 'range', Item: 'Range', items: 'ranges', setting: 'rangesLibrary', file: 'theta-ranges.json' },
};

export const nameProblem = (text) => (String(text).trim().length < 1 || String(text).trim().length > 100 ? 'The name must have 1 to 100 characters.' : /[\\'"<>]/.test(text) ? 'The name contains invalid characters (\\ \' " < >).' : null);
const bountyText = (type) => ({ ko: 'KO', pko: 'PKO' }[type] || '');
const parentOf = (id) => (id.includes('#') ? id.slice(0, id.indexOf('#')) : id.includes('.') ? id.slice(0, id.lastIndexOf('.')) : '');

export async function libraryFile(kind) {
  const K = KINDS[kind];
  const chosen = settings.get(K.setting);
  return chosen ? fullPath(chosen) : fullPath(K.file);
}

/** The dialog of a structure: name, prizes per place, bounty type and amount, chips. Resolves to HRC's JSON form or null. */
export async function editStructure(existing) {
  const s = existing?.structure || {};
  const name = h('input', { type: 'text', value: existing?.name || '', spellcheck: 'false', autocomplete: 'off', maxlength: 100 });
  const prizes = h('textarea', { rows: 6, spellcheck: 'false', class: 'mono', placeholder: 'One prize per place: 50, 30, 20' });
  prizes.value = (existing?.payouts || []).join('\n');
  const type = select([['none', 'No bounties'], ['ko', 'Knockout (KO)'], ['pko', 'Progressive knockout (PKO)']], existing?.bounty_type || 'none', null, { label: 'Bounties' });
  const bounty = h('input', { type: 'number', min: 0, step: 'any', value: existing?.bounty ?? s.bounty ?? '' });
  const factor = h('input', { type: 'number', min: 0, max: 100, step: 'any', value: Math.round((existing?.progressive_factor ?? s.progressiveFactor ?? 0.5) * 100) });
  const chips = h('input', { type: 'number', min: 0, step: 'any', value: existing?.chips ?? s.chips ?? '' });
  const summary = h('p', { class: 'small muted', role: 'status' });
  const bountyField = field('Bounty per player', bounty, 'In the unit of the prizes.');
  const factorField = field('Share paid out directly (%)', factor, 'The rest goes onto the winner\'s own bounty. HRC\'s default is 50.');
  const args = () => {
    const list = String(prizes.value).split(/[\s,;]+/).filter(Boolean).map(Number);
    if (!list.length || list.some((x) => !Number.isFinite(x) || x < 0)) throw new Error('Enter the prizes, one per place.');
    const a = { structure: list.join(','), name: name.value.trim(), bounty_type: type.value };
    if (type.value === 'ko') a.bounty = Number(bounty.value) || 0;
    if (type.value === 'pko') a.progressive_factor = (Number(factor.value) || 0) / 100;
    if (String(chips.value).trim() !== '') a.chips = Number(chips.value);
    return a;
  };
  let timer = null;
  const describe = () => {
    bountyField.hidden = type.value !== 'ko';
    factorField.hidden = type.value !== 'pko';
    clearTimeout(timer);
    timer = setTimeout(async () => {
      try {
        const c = await run('structure', args());
        summary.textContent = c.problem || String(c.description || '').replace(/\s*\n\s*/g, '; ').replace(/^Structure:; /, '');
      } catch (e) { summary.textContent = e.message; }
    }, 150);
  };
  for (const el of [prizes, type, bounty, factor, chips]) { el.addEventListener('input', describe); el.addEventListener('change', describe); }
  describe();
  for (;;) {
    const ok = await dialog({
      title: existing ? `Edit ${existing.name}` : 'New structure', width: 520, dirty: true,
      body: [field('Name', name), field('Prizes, first place first', prizes, 'One per line or separated by commas, in any unit ($ or %).'),
        h('div', { class: 'grid2' }, field('Bounties', type), field('Chips in play (optional)', chips, 'For the MTT stack generator.')), bountyField, factorField, summary],
      buttons: [['Cancel', null], [existing ? 'Save' : 'Create', true, 'primary']],
    });
    if (!ok) return null;
    try {
      const problem = nameProblem(name.value);
      if (problem) throw new Error(problem);
      const c = await run('structure', args());
      if (c.problem) throw new Error(c.problem);
      return c.structure;
    } catch (e) { toast(e.message, 'error'); }
  }
}

/** The dialog of a saved range: name, text and a grid to check it. Resolves to { name, range } or null. */
export async function editSavedRange(existing) {
  const name = h('input', { type: 'text', value: existing?.name || '', spellcheck: 'false', autocomplete: 'off', maxlength: 100 });
  const text = h('textarea', { rows: 3, spellcheck: 'false', class: 'mono', placeholder: '22+, A2s+, KTo+, 76s:0.5' });
  text.value = existing?.range || '';
  const info = h('p', { class: 'small muted', role: 'status' });
  const warn = rangeWarnings();
  const rv = createRangeViewer({ title: 'Range', compact: true, showDetail: false });
  let timer = null;
  const parse = () => {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      try {
        const r = text.value.trim() ? await run('range', { range: text.value }) : { fraction: 0, combos: 0, hands: {} };
        const w = new Float64Array(169);
        for (const [n, x] of Object.entries(r.hands || {})) { const k = CLASS_INDEX.get(n); if (k != null) w[k] = x; }
        rv.setRange(w, { label: 'In range' });
        info.textContent = `${fmt.pct1(r.fraction)} of hands, ${fmt.combos(r.combos)} combos`;
        warn.show(r);
      } catch (e) { info.textContent = e.message; warn.clear(); }
    }, 200);
  };
  text.addEventListener('input', parse);
  parse();
  const editBtn = button('Edit on the grid…', async () => {
    const { openRangeEditor } = await import('./editor.js');
    const { comboRangeText } = await import('./range.js');
    const parsed = text.value.trim() ? await run('range', { range: text.value }).catch(() => null) : null;
    const w = new Float64Array(169);
    for (const [n, x] of Object.entries(parsed?.hands || {})) { const k = CLASS_INDEX.get(n); if (k != null) w[k] = x; }
    const got = await openRangeEditor({ title: `Range: ${name.value || 'new'}`, initial: w });
    if (!got) return;
    const pio = comboRangeText(got, 'pio');
    text.value = pio ? (await run('range', { range: pio })).notation : '';
    parse();
  }, { kind: 'sm' });
  for (;;) {
    const ok = await dialog({
      title: existing ? `Edit ${existing.name}` : 'New range', width: 560, dirty: true,
      body: [field('Name', name), field('Range (HRC notation)', text), warn.el, info, editBtn, rv.el],
      buttons: [['Cancel', null], [existing ? 'Save' : 'Create', true, 'primary']],
    });
    if (!ok) return null;
    try {
      const problem = nameProblem(name.value);
      if (problem) throw new Error(problem);
      const c = await run('range', { range: text.value });
      if (!(c.combos > 0)) throw new Error('The range is empty.');
      return { name: name.value.trim(), range: c.notation };
    } catch (e) { toast(e.message, 'error'); }
  }
}

/** A dialog listing the saved ranges (search, folders); resolves to { path, name, range } or null. */
export async function pickSavedRange({ title = 'Pick a saved range' } = {}) {
  const file = await libraryFile('ranges');
  let ranges = [];
  try { ranges = (await run('saved_ranges', { file })).ranges || []; } catch { ranges = []; }
  const search = h('input', { type: 'search', placeholder: 'Search saved ranges', 'aria-label': 'Search saved ranges' });
  const listEl = h('div', { class: 'lib', role: 'listbox', 'aria-label': 'Saved ranges' });
  let picked = null;
  let close = null;
  const draw = () => {
    const t = search.value.trim().toLowerCase();
    const items = ranges.filter((r) => !t || r.path.toLowerCase().includes(t) || String(r.range || '').toLowerCase().includes(t));
    clear(listEl);
    if (!items.length) listEl.append(h('p', { class: 'small muted', style: { padding: '8px' } }, ranges.length ? 'Nothing matches.' : `No saved ranges in ${file} yet.`));
    let cat = null;
    for (const r of items) {
      const c = r.path.includes('/') ? r.path.slice(0, r.path.lastIndexOf('/')) : '';
      if (c !== cat) { if (c) listEl.append(h('div', { class: 'lib-cat' }, c)); cat = c; }
      const b = h('button', { type: 'button', class: 'lib-item', role: 'option', title: r.range }, h('span', null, r.name), h('span', { class: 'faint small' }, `${fmt.combos(r.combos)} c`));
      b.addEventListener('click', () => { picked = r; close?.(); });
      listEl.append(b);
    }
  };
  search.addEventListener('input', draw);
  search.addEventListener('keydown', (e) => { if (e.key === 'ArrowDown') { e.preventDefault(); listEl.querySelector('button')?.focus(); } });
  listEl.addEventListener('keydown', (e) => {
    const bs = [...listEl.querySelectorAll('button')];
    const i = bs.indexOf(document.activeElement);
    if (e.key === 'ArrowDown') { bs[Math.min(bs.length - 1, i + 1)]?.focus(); e.preventDefault(); }
    if (e.key === 'ArrowUp') { (i <= 0 ? search : bs[i - 1]).focus(); e.preventDefault(); }
  });
  draw();
  const p = dialog({ title, body: [search, listEl, h('p', { class: 'small faint' }, `From ${file}.`)], buttons: [['Cancel', null]], width: 460 });
  close = () => listEl.closest('dialog')?.querySelector('footer button')?.click();
  await p;
  return picked;
}

/** What the range parser ignored or misread (`range_warnings` of any operation reading a range). */
export function rangeWarnings() {
  const el = h('ul', { class: 'rwarn small', role: 'status', 'aria-live': 'polite', hidden: true });
  return {
    el,
    show(result, textValue) {
      let list = Array.isArray(result?.range_warnings) ? result.range_warnings : [];
      if (textValue != null) list = list.filter((w) => String(w.range).trim() === String(textValue).trim());
      const several = new Set(list.map((w) => w.range)).size > 1;
      el.replaceChildren(...list.map((w) => h('li', null, several ? `"${w.range}": ${w.warning}` : w.warning)));
      el.hidden = !list.length;
    },
    clear() { el.replaceChildren(); el.hidden = true; },
  };
}

export function libraryManager(kind, { file: fixedFile = null, onChange = null, onUse = null } = {}) {
  const K = KINDS[kind];
  let file = fixedFile;
  let custom = { id: '', name: 'Custom', folders: [], [K.items]: [] };
  let builtin = null;
  let selectedKey = null;
  const expanded = new Set(['d:Custom']);
  const marked = new Set();
  let clipboard = '';
  let rows = [];

  const filter = h('input', { type: 'search', placeholder: `Filter ${K.items} (⌘/Ctrl+F)`, 'aria-label': `Filter ${K.items}` });
  const where = h('p', { class: 'small faint lm-file' });
  const errEl = h('p', { class: 'err', role: 'alert', hidden: true });
  const status = h('p', { class: 'small muted', role: 'status' });
  const tree = h('div', { class: 'lm-tree', role: 'tree', 'aria-label': K.title, 'aria-multiselectable': 'false' });
  const detail = h('div', { class: 'lm-detail' });
  const toolbar = h('div', { class: 'lm-bar', role: 'toolbar', 'aria-label': `${K.title} commands` });
  const el = h('div', { class: 'lm' },
    h('div', { class: 'row lm-top' }, filter),
    where, toolbar, errEl,
    h('div', { class: 'lm-main' }, tree, detail), status,
    h('p', { class: 'small faint' }, 'Every change is written to the library file at once; Save rewrites it in HRC\'s form. Drag entries onto a category or between entries to move them; Alt+↑ / ↓ moves the selection. Space marks several entries for Delete, Copy, Cut, Move to and Export.'));

  // ---------- the tree as rows ----------
  const wrap = (folder, readOnly, trail, level) => ({ folder: true, readOnly, id: folder.id, name: folder.name, trail, raw: folder, root: level === 1, level });
  const q = () => filter.value.trim().toLowerCase();
  function matches(node) {
    const t = q();
    if (!t) return true;
    if (node.folder) return kidsOf(node).length > 0 || node.name.toLowerCase().includes(t);
    return node.name.toLowerCase().includes(t) || String(node.range || '').toLowerCase().includes(t);
  }
  function kidsOf(node) {
    if (!node.folder) return [];
    const folders = (node.raw.folders || []).map((f) => wrap(f, node.readOnly, `${node.trail}/${f.name}`, node.level + 1));
    const items = (node.raw[K.items] || []).map((it, i) => ({ ...it, folder: false, readOnly: node.readOnly, trail: `${node.trail}/${it.name}#${i}`, level: node.level + 1 }));
    return [...folders, ...items].filter(matches);
  }
  const keyOf = (n) => (n.folder ? `d:${n.trail}` : `i:${n.trail}`);
  const roots = () => [wrap(custom, false, 'Custom', 1), ...(builtin ? [wrap(builtin, true, 'Built-in', 1)] : [])];
  function flatten() {
    const out = [];
    const walk = (n) => {
      out.push(n);
      if (n.folder && (expanded.has(keyOf(n)) || q())) for (const k of kidsOf(n)) walk(k);
    };
    for (const r of roots()) walk(r);
    return out;
  }
  const selected = () => rows.find((r) => keyOf(r) === selectedKey) || null;
  const targets = () => {
    if (marked.size) return [...marked];
    const s = selected();
    return s && !s.readOnly && !s.root ? [s.id] : [];
  };
  function findById(id) {
    const walk = (n) => { if (n.id === id && !n.readOnly) return n; for (const k of kidsOf(n)) { if (k.id === id && !k.readOnly) return k; if (k.folder) { const hit = walk(k); if (hit) return hit; } } return null; };
    return walk(wrap(custom, false, 'Custom', 1));
  }
  function reveal(id) {
    // open the way to the node at address id and select it
    let at = wrap(custom, false, 'Custom', 1);
    expanded.add(keyOf(at));
    for (;;) {
      const next = kidsOf(at).find((k) => k.folder && (id === k.id || id.startsWith(`${k.id}.`) || id.startsWith(`${k.id}#`)));
      if (!next || next.id === id) break;
      expanded.add(keyOf(next));
      at = next;
    }
    const node = findById(id);
    if (node) selectedKey = keyOf(node);
  }

  function draw(focus = false) {
    rows = flatten();
    for (const id of [...marked]) if (!findById(id)) marked.delete(id);
    if (!selected()) selectedKey = rows[0] ? keyOf(rows[0]) : null;
    clear(tree);
    for (const n of rows) {
      const key = keyOf(n);
      const on = key === selectedKey;
      const cols = kind === 'structures'
        ? [h('span', { class: 'lm-c num' }, n.folder ? '' : String(n.paid_places ?? n.paid ?? '')), h('span', { class: 'lm-c' }, n.folder ? '' : bountyText(n.bounty_type))]
        : [h('span', { class: 'lm-c lm-range mono' }, n.folder ? '' : n.range)];
      const mark = !n.readOnly && !n.root ? h('input', { type: 'checkbox', tabindex: -1, checked: marked.has(n.id), 'aria-label': `Mark ${n.name}` }) : h('span', { class: 'lm-nomark' });
      mark.addEventListener?.('click', (e) => e.stopPropagation());
      mark.addEventListener?.('change', () => { if (mark.checked) marked.add(n.id); else marked.delete(n.id); drawBar(); });
      const row = h('div', {
        class: `lm-row${on ? ' on' : ''}${n.readOnly ? ' ro' : ''}${n.folder ? ' dir' : ''}`, role: 'treeitem', 'aria-level': n.level, 'aria-selected': String(on),
        'aria-expanded': n.folder ? String(expanded.has(key) || !!q()) : null, tabindex: on ? 0 : -1, 'data-key': key, draggable: !n.readOnly && !n.root ? 'true' : null,
        style: { paddingLeft: `${(n.level - 1) * 14 + 6}px` },
      },
      h('span', { class: 'lm-tw', 'aria-hidden': 'true' }, n.folder ? (expanded.has(key) || q() ? '▾' : '▸') : ''),
      h('span', { class: 'lm-name' }, n.name), ...cols, mark);
      row.addEventListener('click', () => { selectedKey = key; draw(true); drawDetail(); });
      row.addEventListener('dblclick', () => activate(n));
      row.addEventListener('dragstart', (e) => { dragging = marked.has(n.id) ? [...marked] : [n.id]; e.dataTransfer?.setData('text/plain', n.name); });
      row.addEventListener('dragover', (e) => { if (!dragging || n.readOnly) return; e.preventDefault(); clearDrop(); row.classList.add(`drop-${dropPos(e, n, row)}`); });
      row.addEventListener('dragleave', clearDrop);
      row.addEventListener('drop', (e) => {
        if (!dragging || n.readOnly) return;
        e.preventDefault();
        const items = dragging;
        dragging = null;
        clearDrop();
        if (items.some((id) => n.id === id || n.id.startsWith(`${id}.`) || n.id.startsWith(`${id}#`))) return;
        marked.clear();
        act(() => edit({ action: 'move', items, target: n.id, position: dropPos(e, n, row) }));
      });
      row.addEventListener('dragend', () => { dragging = null; clearDrop(); });
      tree.append(row);
    }
    if (!rows.length) tree.append(h('p', { class: 'small muted', style: { padding: '8px' } }, 'Nothing matches the filter.'));
    if (focus) tree.querySelector('[tabindex="0"]')?.focus({ preventScroll: true });
    tree.querySelector('.lm-row.on')?.scrollIntoView?.({ block: 'nearest' });
    drawBar();
  }
  let dragging = null;
  const clearDrop = () => { for (const r of tree.querySelectorAll('.drop-on, .drop-before, .drop-after')) r.classList.remove('drop-on', 'drop-before', 'drop-after'); };
  function dropPos(e, n, row) {
    if (n.root) return 'on';
    const box = row.getBoundingClientRect();
    const y = box.height ? (e.clientY - box.top) / box.height : 0.5;
    if (n.folder) return y < 0.25 ? 'before' : y > 0.75 ? 'after' : 'on';
    return y < 0.5 ? 'before' : 'after';
  }

  // ---------- the operations ----------
  const edit = (args) => run('library_edit', { file, kind, ...args });
  async function act(fn) {
    errEl.hidden = true;
    try {
      const r = await fn();
      if (r?.tree) {
        custom = r.tree;
        if (r.saved) marked.clear();
        if (r.created != null) reveal(r.created);
        draw(true);
        drawDetail();
        drawWhere();
        onChange?.();
      }
      return r;
    } catch (e) {
      errEl.textContent = e.message;
      errEl.hidden = false;
      return null;
    }
  }
  const currentFolder = () => { const s = selected(); return s && !s.readOnly ? (s.folder ? s.id : parentOf(s.id)) : ''; };

  async function newCategory() {
    const name = await askText({ title: 'New category', label: 'Name', value: 'New Category', ok: 'Create', validate: nameProblem });
    return name ? edit({ action: 'new_category', selected: currentFolder(), name: name.trim() }) : null;
  }
  async function newItem() {
    const made = kind === 'structures' ? await editStructure(null) : await editSavedRange(null);
    if (!made) return null;
    return edit(kind === 'structures' ? { action: 'add', selected: currentFolder(), structure: made } : { action: 'add', selected: currentFolder(), name: made.name, range: made.range });
  }
  /** library_edit has no replace: the changed item is added, moved where the old one was, and the old one deleted. */
  async function editItem() {
    const old = selected();
    if (!old || old.readOnly || old.root) return null;
    if (old.folder) return rename();
    const made = kind === 'structures' ? await editStructure(old) : await editSavedRange(old);
    if (!made) return null;
    const folder = parentOf(old.id);
    const added = await edit(kind === 'structures' ? { action: 'add', selected: folder, structure: made } : { action: 'add', selected: folder, name: made.name, range: made.range });
    await edit({ action: 'move', items: [added.created], target: old.id, position: 'before' });
    const index = Number(old.id.slice(old.id.indexOf('#') + 1));
    const r = await edit({ action: 'delete', items: [`${folder}#${index + 1}`] });
    return { ...r, created: old.id };
  }
  async function rename() {
    const s = selected();
    if (!s || s.readOnly || s.root) return null;
    const name = await askText({ title: `Rename ${s.name}`, label: 'Name', value: s.name, ok: 'Rename', validate: nameProblem });
    if (!name || name.trim() === s.name) return null;
    const r = await edit({ action: 'rename', selected: s.id, name: name.trim() });
    return { ...r, created: s.id };
  }
  async function remove() {
    const items = targets();
    if (!items.length) return null;
    const names = items.map((id) => findById(id)?.name).filter(Boolean);
    if (!(await confirmAsk(`Delete ${names.length === 1 ? `"${names[0]}"` : `${names.length} entries`}? A category is deleted with everything in it.`, { title: 'Delete', ok: 'Delete', danger: true }))) return null;
    marked.clear();
    return edit({ action: 'delete', items });
  }
  async function copy(cut) {
    const items = targets();
    if (!items.length) return null;
    const r = await edit({ action: cut ? 'cut' : 'copy', items });
    clipboard = r.clipboard || '';
    if (cut) marked.clear();
    try { await navigator.clipboard.writeText(clipboard); } catch { /* kept here */ }
    status.textContent = `${items.length} ${items.length === 1 ? 'entry' : 'entries'} ${cut ? 'cut' : 'copied'}; Paste puts ${items.length === 1 ? 'it' : 'them'} into the selected category.`;
    return r;
  }
  async function paste() {
    let t = clipboard;
    if (!t) { try { t = await navigator.clipboard.readText(); } catch { t = ''; } }
    if (!t) throw new Error(kind === 'ranges' ? 'Nothing to paste: copy a saved range here first, or a range in HRC notation.' : 'Nothing to paste: copy a structure or a category here first.');
    return edit({ action: 'paste', selected: currentFolder(), text: t });
  }
  async function nudge(by) {
    const s = selected();
    if (!s || s.readOnly || s.root) return null;
    const parent = findById(parentOf(s.id)) || wrap(custom, false, 'Custom', 1);
    const sib = kidsOf(parent).filter((k) => k.folder === s.folder);
    const at = sib.findIndex((k) => k.id === s.id);
    const other = sib[at + by];
    if (!other) return null;
    const r = await edit({ action: 'move', items: [s.id], target: other.id, position: by < 0 ? 'before' : 'after' });
    return { ...r, created: other.id };
  }
  async function moveTo() {
    const items = targets();
    if (!items.length) return null;
    const folders = [];
    const walk = (n, d) => { folders.push([n.id, `${'\u00a0\u00a0'.repeat(d)}${n.name}`]); for (const k of kidsOf(n)) if (k.folder && !items.includes(k.id)) walk(k, d + 1); };
    walk(wrap(custom, false, 'Custom', 1), 0);
    const sel = select(folders, '', null, { label: 'Category' });
    sel.size = Math.min(12, Math.max(4, folders.length));
    const ok = await dialog({ title: 'Move to category', body: field('Category', sel), buttons: [['Cancel', null], ['Move', true, 'primary']], width: 400 });
    if (!ok) return null;
    marked.clear();
    return edit({ action: 'move', items, target: sel.value, position: 'on' });
  }
  async function importFile() {
    const from = await askPath({ title: `Import ${K.items}`, label: `HRC ${K.item} library files`, multiple: true, ok: 'Import' });
    if (!from) return null;
    const r = await edit({ action: 'import', from });
    toast(r?.message || `Imported ${from.length} file${from.length === 1 ? '' : 's'}`);
    return r;
  }
  async function exportFile() {
    const items = targets();
    const args = { action: 'export', items };
    if (items.length > 1) {
      const name = await askText({ title: `Export ${K.items}`, label: `Folder the ${items.length} entries are put under`, value: 'Custom Folder', ok: 'Next', validate: nameProblem });
      if (!name) return null;
      args.name = name.trim();
      if (kind === 'structures') args.gather = true;
    }
    const to = await askPath({ title: items.length ? `Export the selected ${K.items}` : `Export every ${K.item}`, label: 'Export to', value: `${K.items}-export.json`, ok: 'Export' });
    if (!to) return null;
    await edit({ ...args, to });
    toast(`Exported to ${to}`);
    return null;
  }
  async function save() {
    const r = await edit({ action: 'save' });
    status.textContent = `Saved ${file}.`;
    toast('Saved');
    return r;
  }
  async function copyToCustom() {
    const s = selected();
    if (!s || !s.readOnly || s.folder) return null;
    const made = await run('structure', { structure: s.path, name: s.name });
    return edit({ action: 'add', selected: '', structure: made.structure });
  }
  async function chooseFile() {
    const p = await askPath({ title: `${K.title} library file`, label: 'Library file (HRC\'s format)', value: file || '', ok: 'Use this file', hint: `Empty: ${K.file} in the theta folder. Remembered in this browser (Settings).` });
    if (p == null) return null;
    settings.set(K.setting, p);
    await load();
    return null;
  }

  function activate(n) {
    if (n.folder) { const k = keyOf(n); if (expanded.has(k)) expanded.delete(k); else expanded.add(k); draw(true); return; }
    if (n.readOnly) return;
    if (kind === 'ranges' && onUse) { onUse(n); return; }
    act(editItem);
  }

  const s0 = () => selected();
  const can = { edit: () => { const s = s0(); return !!s && !s.readOnly && !s.root; } };
  const COMMANDS = [
    ['New category', '', newCategory, () => true],
    [`New ${K.item}`, '', newItem, () => true],
    ['Edit', 'Enter', editItem, can.edit],
    ['Rename', 'F2', rename, can.edit],
    ['Delete', 'Del', remove, () => targets().length > 0],
    null,
    ['Copy', '⌘C', () => copy(false), () => targets().length > 0],
    ['Cut', '⌘X', () => copy(true), () => targets().length > 0],
    ['Paste', '⌘V', paste, () => true],
    null,
    ['Up', 'Alt+↑', () => nudge(-1), can.edit],
    ['Down', 'Alt+↓', () => nudge(1), can.edit],
    ['Move to…', '', moveTo, () => targets().length > 0],
    null,
    ['Import…', '', importFile, () => true],
    [() => (targets().length ? 'Export selected…' : 'Export all…'), '', exportFile, () => true],
    ['Save', '⌘S', save, () => true],
    ['File…', '', chooseFile, () => !fixedFile],
  ];
  function drawBar() {
    clear(toolbar, COMMANDS.map((c) => (c ? h('button', { type: 'button', class: 'btn sm', disabled: !c[3](), title: c[1] ? `${typeof c[0] === 'function' ? c[0]() : c[0]} (${c[1]})` : null, onclick: () => act(c[2]) }, typeof c[0] === 'function' ? c[0]() : c[0]) : h('span', { class: 'lm-gap' }))));
  }

  // ---------- keys ----------
  tree.addEventListener('keydown', (e) => {
    const mod = e.metaKey || e.ctrlKey;
    const i = rows.findIndex((r) => keyOf(r) === selectedKey);
    const n = rows[i];
    const k = e.key.toLowerCase();
    const go = (j) => { const r = rows[Math.max(0, Math.min(rows.length - 1, j))]; if (r) { selectedKey = keyOf(r); draw(true); drawDetail(); } };
    let hit = null;
    if (e.altKey && e.key === 'ArrowUp') hit = () => nudge(-1);
    else if (e.altKey && e.key === 'ArrowDown') hit = () => nudge(1);
    else if (e.key === 'ArrowDown') { go(i + 1); e.preventDefault(); return; } else if (e.key === 'ArrowUp') { go(i - 1); e.preventDefault(); return; } else if (e.key === 'Home') { go(0); e.preventDefault(); return; } else if (e.key === 'End') { go(rows.length - 1); e.preventDefault(); return; } else if (e.key === 'ArrowRight' && n?.folder) {
      if (!expanded.has(keyOf(n))) { expanded.add(keyOf(n)); draw(true); } else go(i + 1);
      e.preventDefault(); return;
    } else if (e.key === 'ArrowLeft' && n) {
      if (n.folder && expanded.has(keyOf(n))) { expanded.delete(keyOf(n)); draw(true); } else { const p = rows.slice(0, i).reverse().find((r) => r.folder && r.level < n.level); if (p) { selectedKey = keyOf(p); draw(true); drawDetail(); } }
      e.preventDefault(); return;
    } else if (e.key === 'Enter' && n) { activate(n); e.preventDefault(); e.stopPropagation(); return; } else if (e.key === ' ' && n && !n.readOnly && !n.root) {
      if (marked.has(n.id)) marked.delete(n.id); else marked.add(n.id);
      draw(true); e.preventDefault(); return;
    } else if (e.key === 'F2') hit = rename;
    else if (e.key === 'Delete' || (e.key === 'Backspace' && mod)) hit = remove;
    else if (mod && k === 'c') hit = () => copy(false);
    else if (mod && k === 'x') hit = () => copy(true);
    else if (mod && k === 'v') hit = paste;
    if (!hit) return;
    e.preventDefault();
    e.stopPropagation();
    act(hit);
  });
  el.addEventListener('keydown', (e) => {
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === 'f') { e.preventDefault(); e.stopPropagation(); filter.focus(); filter.select(); }
    if (mod && !e.altKey && e.key.toLowerCase() === 's') { e.preventDefault(); e.stopPropagation(); act(save); }
  });
  let ft = null;
  filter.addEventListener('input', () => { clearTimeout(ft); ft = setTimeout(() => draw(false), 120); });
  filter.addEventListener('keydown', (e) => { if (e.key === 'ArrowDown') { e.preventDefault(); tree.querySelector('[tabindex="0"]')?.focus(); } });

  // ---------- the selected entry ----------
  let seq = 0;
  async function drawDetail() {
    const mine = ++seq;
    const n = selected();
    clear(detail);
    if (!n) { detail.append(h('p', { class: 'small muted' }, `Select a ${K.item} or a category.`)); return; }
    if (n.folder) {
      const count = (raw) => (raw[K.items] || []).length + (raw.folders || []).reduce((a, f) => a + count(f), 0);
      detail.append(h('h3', null, n.name), h('p', { class: 'small muted' }, `Category with ${count(n.raw)} ${K.items}.${n.readOnly ? ' Built-in structures cannot be changed: select one and "Copy to Custom".' : ''}`));
      return;
    }
    detail.append(h('h3', null, n.name));
    if (kind === 'ranges') {
      const rv = createRangeViewer({ title: n.name, compact: true, showDetail: false });
      const info = h('p', { class: 'small muted' });
      const warn = rangeWarnings();
      detail.append(h('p', { class: 'mono small lm-rtext' }, n.range), warn.el, info, rv.el,
        h('div', { class: 'rin-btns' }, onUse ? button('Use', () => onUse(n), { kind: 'sm primary' }) : null, button('Copy as text', () => copyText(n.range, 'Range copied'), { kind: 'sm' })));
      try {
        const r = await run('range', { range: n.range });
        if (mine !== seq) return;
        const w = new Float64Array(169);
        for (const [c, x] of Object.entries(r.hands || {})) { const k = CLASS_INDEX.get(c); if (k != null) w[k] = x; }
        rv.setRange(w, { label: 'In range' });
        info.textContent = `${fmt.pct1(r.fraction)} of hands, ${fmt.combos(r.combos)} combos`;
        warn.show(r);
      } catch (e) { info.textContent = e.message; }
      return;
    }
    const payouts = n.payouts || [];
    const total = payouts.reduce((a, b) => a + b, 0);
    const s = n.structure || {};
    const facts = [`${payouts.length} place${payouts.length === 1 ? '' : 's'} paid`, `${fmt.num(total, 2)} in regular prizes`];
    if (n.bounty_type === 'ko') facts.push(`KO bounty ${fmt.num(n.bounty ?? s.bounty ?? 0, 2)}`);
    if (n.bounty_type === 'pko') facts.push(`PKO, ${fmt.num((n.progressive_factor ?? s.progressiveFactor ?? 0.5) * 100, 0)}% paid out`);
    if (n.chips ?? s.chips) facts.push(`${fmt.num(n.chips ?? s.chips, 0)} chips in play`);
    detail.append(h('p', { class: 'small muted' }, facts.join(', ') + (n.problem ? `. ${n.problem}` : '.')),
      h('div', { class: 'lm-prizes' }, h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Place'), h('th', { class: 'num' }, 'Prize'), h('th', { class: 'num' }, 'Share'))),
        h('tbody', null, payouts.map((p, i) => h('tr', null, h('td', null, String(i + 1)), h('td', { class: 'num' }, fmt.num(p, 2)), h('td', { class: 'num' }, total > 0 ? fmt.pct1(p / total) : '')))))),
      h('div', { class: 'rin-btns' },
        n.readOnly ? button('Copy to Custom', () => act(copyToCustom), { kind: 'sm', title: 'Add this built-in structure to the custom library' }) : button('Edit…', () => act(editItem), { kind: 'sm' }),
        button('Copy prizes', () => copyText(payouts.join(', '), 'Prizes copied'), { kind: 'sm' })));
  }

  async function drawWhere() {
    const st = await fs.stat(file).catch(() => ({}));
    clear(where, `Library file: ${file}${st.exists ? '' : ' (not written yet)'}`);
  }

  async function load() {
    errEl.hidden = true;
    try {
      if (!fixedFile) file = await libraryFile(kind);
      const [list, shipped] = await Promise.all([edit({ action: 'list' }), kind === 'structures' ? run('structures', { library: 'builtin' }) : null]);
      custom = list.tree;
      if (shipped) builtin = foldersOf(shipped.structures);
      drawWhere();
      draw(false);
      drawDetail();
    } catch (e) { errEl.textContent = e.message; errEl.hidden = false; }
  }
  function foldersOf(list) {
    const top = { id: 'builtin', name: 'Built-in', folders: [], structures: [] };
    for (const s of list) {
      const folders = s.path.endsWith(`/${s.name}`) ? s.path.slice(0, -s.name.length - 1).split('/') : [];
      let at = top;
      for (const name of folders) {
        let next = at.folders.find((f) => f.name === name);
        if (!next) { next = { id: `builtin/${name}`, name, folders: [], structures: [] }; at.folders.push(next); }
        at = next;
      }
      at.structures.push({ ...s, id: `builtin:${s.path}` });
    }
    return top;
  }

  drawBar();
  load();
  return { el, reload: load, focus: () => (tree.querySelector('[tabindex="0"]') || filter).focus(), file: () => file };
}
