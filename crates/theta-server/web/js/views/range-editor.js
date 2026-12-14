// The range editor: HRC's dialog for a range, with its bookmarked ranges.
//
//   const edited = await editRange({ title, range: '22+, AKs', ev, unit, locked, withLock: true });
//   // -> { range: 'canonical notation', lock: bool, changed: bool } or null when cancelled
//
// - The grid is painted with the pointer: a click or a drag sets hands to the current weight
//   (starting on a hand that has it clears instead), Shift+click fills all better hands of the
//   same kind. Arrow keys move, Space or Enter sets the hand under the focus.
// - Hand Weight: slider, percent field and the presets Ctrl+1 .. Ctrl+4 (25, 50, 75, 100%).
// - Range Percent: the field takes the best hands in full and one in part, the slider adds or
//   removes whole hands; both rank by `ev` (the EV of each hand in the range being edited) and
//   HRC's own ranking where there is none (`range` with `fill`).
// - Filter by Edge (Ctrl+E), grid as weights or EVs, Reset (Ctrl+Z), lock (Alt+L).
// - Bookmarks (Ctrl+B): the tree of a saved-ranges library file with a filter; Enter or a double
//   click applies a range; add, organise, import and export go through `library_edit`, which
//   writes the file on every change.
//
// Everything about notation, sizes and rankings is the server's (`range`, `filter_by_edge`).

import { fs, joinPath, run as callOp } from '../api.js';
import { registerCommand, registerKeys } from '../commands.js';
import { formatEv, validEv } from '../detail.js';
import { h, clear, copyText, debounce, field, pct, plain, uid } from '../dom.js';
import { prefs } from '../state.js';
import { pickFile } from '../widgets/filepicker.js';
import { inkOn } from '../widgets/gridcanvas.js';
import { CLASS_COUNT, CLASS_INDEX, CLASS_NAMES, createGrid } from '../widgets/grid.js';
import { confirmDialog, openModal, promptDialog } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';
import { createTree } from '../widgets/tree.js';
import { createRangeWarnings } from '../widgets/rangewarn.js';

// The keys handled in the dialog, for Help > Keyboard Shortcuts.
registerKeys('Range editor (Edit Range, Tools > Range Editor)', [
  ['Click or drag', 'set hands to the current weight (starting on a hand that has it clears)'], ['Shift+click', 'all better hands of the same kind too'],
  ['Arrow keys, Space or Enter', 'move on the grid, set the hand'],
  ['Ctrl+1 .. Ctrl+4', 'hand weight 25 / 50 / 75 / 100%'], ['Ctrl+E', 'Filter by Edge (when the range has EVs)'], ['Ctrl+Z', 'Reset: discard all changes (outside the text fields)'],
  ['Ctrl+B', 'show or hide the bookmarked ranges'], ['Alt+L', 'Lock this range'],
  ['Enter or double click on a saved range', 'apply it'], ['F2 / Delete', 'rename / delete the saved range or category'], ['Ctrl+C / Ctrl+X / Ctrl+V', 'copy / cut / paste saved ranges'],
], 40);

const RANKS = '23456789TJQKA';

/** The hands at least as good as `index` of its kind: higher pairs, or higher kickers with the same high card. */
function betterHands(index) {
  const a = Math.floor(index / 13);
  const b = index % 13;
  const out = [];
  if (a === b) for (let r = a; r < 13; r++) out.push(r * 13 + r);
  else if (a > b) for (let k = b; k < a; k++) out.push(a * 13 + k);
  else for (let k = a; k < b; k++) out.push(k * 13 + b);
  return out;
}

const notationOf = (weights) => {
  const hands = [];
  weights.forEach((w, i) => {
    if (w > 0) hands.push(w >= 0.99995 ? CLASS_NAMES[i] : `${CLASS_NAMES[i]}:${Number(w.toFixed(4))}`);
  });
  return hands.join(', ');
};

export async function libraryPath() {
  const chosen = prefs.get('rangesLibrary');
  if (chosen) return chosen;
  const info = await fs.info();
  return joinPath(info.workspace, 'theta-ranges.json', info.separator);
}

// ---- Filter by Edge ----

async function filterByEdge(ev, unit) {
  const factor = unit?.factor ?? 1;
  const values = ev.map((v) => (validEv(v) ? v : null));
  const first = await callOp('filter_by_edge', { ev: values, edge: 0, factor });
  const { slider } = first;
  const range = h('input', { type: 'range', min: 0, max: slider.steps, step: 1, value: Math.round(slider.start), 'aria-label': 'Edge' });
  const edgeField = h('input', { type: 'number', step: 'any', 'data-no-submit': '' });
  const info = h('p', { class: 'range-info', role: 'status' });
  const notation = h('p', { class: 'hint mono' });
  let latest = first;
  let token = 0;
  const edgeOf = () => slider.min + slider.step * Number(range.value);
  async function refresh(edge) {
    const mine = ++token;
    try {
      const result = await callOp('filter_by_edge', { ev: values, edge, factor });
      if (mine !== token) return;
      latest = result;
      info.textContent = `${pct(result.fraction)} of hands · ${plain(result.combos, 1)} combos`;
      notation.textContent = result.notation || '(no hand)';
    } catch (e) {
      if (mine === token) info.textContent = e.message;
    }
  }
  const fromSlider = () => {
    const edge = edgeOf();
    edgeField.value = Number(edge.toFixed(4));
    refresh(edge);
  };
  range.addEventListener('input', fromSlider);
  edgeField.addEventListener('input', debounce(() => {
    const edge = Number(edgeField.value);
    if (!Number.isFinite(edge) || edgeField.value.trim() === '') return;
    range.value = Math.round((edge - slider.min) / slider.step);
    refresh(edge);
  }, 150));
  fromSlider();
  return openModal({
    title: 'Filter by Edge', width: 520,
    body: h('div', null,
      h('p', { class: 'hint' }, `Keeps the hands whose EV is at least the edge${unit?.symbol ? `, in ${unit.symbol === '%' ? `percent of ${unit.title || 'equity'}` : unit.symbol}` : ''}.`),
      field('Edge', range), field('Edge (typed)', edgeField), info, notation),
    buttons: [{ label: 'Cancel', value: null }, { label: 'Apply', primary: true, onClick: () => latest }],
  }).result;
}

// ---- the bookmarks panel ----

function bookmarksPanel({ currentRange, applyRange, showError }) {
  let file = null;
  let root = null;
  let clipboard = '';
  let filter = '';
  const byKey = new Map();
  const fileLine = h('p', { class: 'hint lib-file' });
  const search = h('input', { type: 'search', placeholder: 'Type to filter', 'aria-label': 'Filter the saved ranges', 'data-no-submit': '' });

  const keyOf = (item) => (item.folder ? `f:${item.id}` : `r:${item.id}`);
  const matches = (item) => {
    if (!filter) return true;
    if (!item.folder) return item.name.toLowerCase().includes(filter) || (item.range || '').toLowerCase().includes(filter);
    return childrenOf(item).length > 0;
  };
  function childrenOf(item) {
    if (!item.folder) return [];
    const kids = [...(item.node.folders || []).map(wrapFolder), ...(item.node.ranges || []).map((r) => ({ folder: false, id: r.id, name: r.name, range: r.range }))];
    return kids.filter(matches);
  }
  const wrapFolder = (node) => ({ folder: true, id: node.id, name: node.name, node });

  const tree = createTree({
    label: 'Saved ranges',
    emptyText: 'No saved ranges yet. "Add current range" saves the range being edited.',
    key: keyOf,
    children: childrenOf,
    columns: [
      { title: 'Name', render: (item) => h('span', { class: item.folder ? 'lib-folder' : 'lib-range' }, item.name) },
      { title: 'Range', class: 'lib-range-text', render: (item) => (item.folder ? '' : h('span', { title: item.range }, item.range)) },
    ],
    onActivate(item) {
      if (item.folder) {
        tree.expand(keyOf(item), !tree.isExpanded(keyOf(item)));
        tree.refresh();
      } else {
        applyRange(item.range);
      }
    },
  });

  const selected = () => byKey.get(tree.selectedKey()) || null;

  function index(item) {
    byKey.set(keyOf(item), item);
    if (!item.folder) return;
    for (const f of item.node.folders || []) index(wrapFolder(f));
    for (const r of item.node.ranges || []) index({ folder: false, id: r.id, name: r.name, range: r.range });
  }

  function draw() {
    byKey.clear();
    if (!root) {
      tree.setRoots([]);
      return;
    }
    const top = wrapFolder(root);
    index(top);
    tree.expand(keyOf(top));
    if (filter) for (const item of byKey.values()) if (item.folder) tree.expand(keyOf(item));
    tree.setRoots([top]);
  }

  async function edit(action, args = {}) {
    try {
      file ||= await libraryPath();
      fileLine.textContent = file;
      fileLine.title = 'The library file; every change is written to it at once';
      const result = await callOp('library_edit', { file, kind: 'ranges', action, ...args });
      if (result.tree) root = result.tree;
      draw();
      if (result.created != null) {
        // Open the way to what was made: "0.2#1" lies in folder "0.2", which lies in "0".
        const id = String(result.created);
        const folder = id.includes('#') ? id.slice(0, id.indexOf('#')) : id.split('.').slice(0, -1).join('.');
        const ancestors = ['f:'];
        if (folder !== '') folder.split('.').forEach((_, i, parts) => ancestors.push(`f:${parts.slice(0, i + 1).join('.')}`));
        tree.select(id.includes('#') ? `r:${id}` : `f:${id}`, { ancestors, focus: false });
      }
      showError('');
      return result;
    } catch (e) {
      showError(e.message);
      return null;
    }
  }

  const needSelection = (what) => {
    const item = selected();
    if (!item) showError(`Select ${what} first.`);
    return item;
  };

  async function addCurrent() {
    const range = currentRange();
    if (!range) return showError('The range is empty.');
    const name = await promptDialog({ title: 'Add Current Range', label: 'Name', value: '', okLabel: 'Add', validate: (text) => (text.trim().length < 1 || text.trim().length > 100 ? 'A name has 1 to 100 characters.' : null) });
    if (!name) return undefined;
    return edit('add', { selected: selected()?.id ?? '', name: name.trim(), range });
  }
  async function newCategory() {
    const name = await promptDialog({ title: 'New Category', label: 'Name', value: 'New Category', okLabel: 'Create', validate: (text) => (text.trim().length < 1 || text.trim().length > 100 ? 'A name has 1 to 100 characters.' : null) });
    if (name) await edit('new_category', { selected: selected()?.id ?? '', name: name.trim() });
  }
  async function rename() {
    const item = needSelection('a range or category');
    if (!item) return;
    const name = await promptDialog({ title: 'Rename', label: 'New name', value: item.name, okLabel: 'Rename', validate: (text) => (text.trim().length < 1 || text.trim().length > 100 ? 'A name has 1 to 100 characters.' : null) });
    if (name && name.trim() !== item.name) await edit('rename', { selected: item.id, name: name.trim() });
  }
  async function remove() {
    const item = needSelection('a range or category');
    if (!item) return;
    if (!(await confirmDialog(item.folder ? `Delete the category "${item.name}" with everything in it?` : `Delete the range "${item.name}"?`, { title: 'Delete', okLabel: 'Delete', danger: true }))) return;
    await edit('delete', { items: [item.id] });
  }
  async function copy(cut) {
    const item = needSelection('a range or category');
    if (!item) return;
    const result = await edit(cut ? 'cut' : 'copy', { items: [item.id] });
    if (result?.clipboard != null) {
      clipboard = result.clipboard;
      copyText(clipboard);
      toast(cut ? 'Cut' : 'Copied');
    }
  }
  /** Pastes what was copied or cut here; `given` is the text of a paste with the keyboard (Ctrl+V). */
  async function paste(given) {
    let text = given || clipboard;
    if (!text) {
      try {
        text = await navigator.clipboard.readText();
      } catch { /* the browser keeps the clipboard to itself */ }
    }
    if (!text || !text.trim()) return showError('Nothing to paste: copy or cut a range first, or press Ctrl+V on the list to paste a range from elsewhere.');
    return edit('paste', { selected: selected()?.id ?? '', text });
  }
  async function importFile() {
    const path = await pickFile({ title: 'Import Ranges', filters: [{ label: 'HRC ranges', ext: ['json'] }] });
    if (path) {
      const result = await edit('import', { from: [path] });
      if (result) toast('Ranges imported');
    }
  }
  async function exportFile() {
    const item = selected();
    const items = item && item.id !== '' ? [item.id] : [];
    let name;
    if (item?.folder === false) {
      name = await promptDialog({ title: 'Export Ranges', label: 'Name of the top folder', value: 'Custom Folder', okLabel: 'Next' });
      if (!name) return;
    }
    const to = await pickFile({ mode: 'save', title: items.length ? `Export "${item.name}"` : 'Export all ranges', filters: [{ label: 'HRC ranges', ext: ['json'] }], name: 'ranges.json' });
    if (!to) return;
    const result = await edit('export', { items, to, ...(name ? { name: name.trim() } : {}) });
    if (result) toast(`Exported to ${to}`);
  }
  async function chooseLibrary() {
    const path = await pickFile({ mode: 'save', title: 'Ranges library file', filters: [{ label: 'HRC ranges', ext: ['json'] }], name: 'theta-ranges.json', okLabel: 'Use this file' });
    if (!path) return;
    prefs.set('rangesLibrary', path);
    file = path;
    root = null;
    await edit('list');
  }

  search.addEventListener('input', () => {
    filter = search.value.trim().toLowerCase();
    draw();
  });

  // Drag and drop between categories.
  let dragged = null;
  const observer = new MutationObserver(() => { for (const tr of tree.el.querySelectorAll('tr[data-key]')) tr.draggable = true; });
  observer.observe(tree.el, { childList: true, subtree: true });
  tree.el.addEventListener('dragstart', (e) => {
    const tr = e.target.closest?.('tr[data-key]');
    dragged = tr ? byKey.get(tr.dataset.key) : null;
    if (!dragged || dragged.id === '') { e.preventDefault(); return; }
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/plain', dragged.name);
  });
  tree.el.addEventListener('dragover', (e) => {
    if (dragged && e.target.closest?.('tr[data-key]')) e.preventDefault();
  });
  tree.el.addEventListener('drop', (e) => {
    const tr = e.target.closest?.('tr[data-key]');
    const target = tr ? byKey.get(tr.dataset.key) : null;
    if (!dragged || !target || target === dragged) return;
    e.preventDefault();
    edit('move', { items: [dragged.id], target: target.id, position: target.folder ? 'on' : 'after' });
    dragged = null;
  });
  tree.el.addEventListener('keydown', (e) => {
    const mod = e.ctrlKey || e.metaKey;
    if (e.key === 'F2') { e.preventDefault(); rename(); }
    else if (e.key === 'Delete') { e.preventDefault(); remove(); }
    else if (mod && e.key.toLowerCase() === 'c') { e.preventDefault(); copy(false); }
    else if (mod && e.key.toLowerCase() === 'x') { e.preventDefault(); copy(true); }
  });
  // Ctrl+V arrives as the browser's paste event, which carries the text without asking.
  tree.el.addEventListener('paste', (e) => {
    e.preventDefault();
    paste(e.clipboardData?.getData('text') || '');
  });

  const button = (label, onclick, title) => h('button', { type: 'button', class: 'small', onclick, title }, label);
  const el = h('div', { class: 'lib-panel' },
    h('div', { class: 'panel-head' }, h('h3', null, 'Saved ranges'), h('span', { class: 'hint' }, 'Enter or double click applies a range')),
    search,
    h('div', { class: 'tree-scroll short lib-scroll' }, tree.el),
    h('div', { class: 'tool-row' }, button('Add current range', addCurrent, 'Save the range being edited in the selected category'), button('New category', newCategory),
      button('Rename', rename, 'F2'), button('Delete', remove, 'Delete')),
    h('div', { class: 'tool-row' }, button('Copy', () => copy(false)), button('Cut', () => copy(true)), button('Paste', () => paste(), 'Into the selected category what was copied or cut here; Ctrl+V on the list also takes a range in HRC notation from elsewhere'),
      button('Import...', importFile, 'Read an HRC ranges file into the library'), button('Export...', exportFile, 'Write the selected range or category, or the whole library, to a file')),
    h('div', { class: 'tool-row' }, fileLine, button('Other file...', chooseLibrary, 'Use another library file')),
    h('p', { class: 'hint' }, 'Every change is saved to the library file at once. Drag a range onto a category to move it.'));

  return { el, load: () => edit('list'), dispose: () => observer.disconnect() };
}

// ---- the dialog ----

export async function editRange({ title = 'Edit Range', range = '', ev = null, unit = null, locked = false, withLock = false, okLabel = 'OK', hint = null } = {}) {
  const weights = new Float64Array(CLASS_COUNT);
  let original = new Float64Array(CLASS_COUNT);
  let weight = 1;
  let changed = false;
  let showEv = !!ev && prefs.get('rangeEditorEv') === true;
  let hovered = null;
  let token = 0;
  let evScale = 0;
  if (ev) {
    const sorted = ev.filter(validEv).map(Math.abs).sort((a, b) => a - b);
    evScale = sorted.length ? Math.max(sorted[Math.floor(sorted.length * 0.9)], sorted[sorted.length - 1] / 4) : 0;
  }
  const ranking = ev ? ev.map((v) => (validEv(v) ? v : null)) : null;

  const notation = h('textarea', { rows: 3, spellcheck: false, autocomplete: 'off', 'aria-label': 'Range in HRC notation', class: 'mono' });
  const warnings = createRangeWarnings();
  const info = h('p', { class: 'range-info', role: 'status' });
  const readout = h('p', { class: 'readout' });
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const showError = (message) => {
    error.hidden = !message;
    clear(error);
    if (message) error.append(h('strong', null, 'Error'), ' ', message);
  };
  const lockBox = h('input', { type: 'checkbox', checked: locked });
  const weightSlider = h('input', { type: 'range', min: 0, max: 100, step: 1, value: 100, 'aria-label': 'Hand weight' });
  const weightField = h('input', { type: 'number', min: 0, max: 100, step: 1, value: 100, 'data-no-submit': '', class: 'short' });
  const percentSlider = h('input', { type: 'range', min: 0, max: 100, step: 0.5, value: 0, 'aria-label': 'Range percent' });
  const percentField = h('input', { type: 'number', min: 0, max: 100, step: 'any', 'data-no-submit': '', class: 'short', title: 'Enter takes the best hands in full and one in part' });

  function describe(index) {
    const w = weights[index];
    const value = ev && validEv(ev[index]) ? `, EV ${formatEv(ev[index], unit)}${unit?.symbol ? ` ${unit.symbol}` : ''}` : '';
    return `${CLASS_NAMES[index]}: ${w > 0 ? `weight ${pct(w)}` : 'not in the range'}${value}`;
  }

  function paint() {
    grid.paint((index) => {
      const w = weights[index];
      if (showEv && ev) {
        const value = ev[index];
        if (!validEv(value)) return w > 0 ? { fraction: w, color: 'var(--neutral)', on: inkOn('var(--neutral)'), describe: describe(index) } : null;
        const t = evScale > 0 ? Math.max(-1, Math.min(1, value / evScale)) : 0;
        const strength = Math.round(Math.sqrt(Math.abs(t)) * 100);
        const full = `color-mix(in oklab, var(--${t >= 0 ? 'pos' : 'neg'}) ${strength}%, var(--mid))`;
        return {
          fraction: 1, color: w > 0 ? full : `color-mix(in oklab, ${full} 30%, var(--surface))`, on: inkOn(w > 0 ? full : `color-mix(in oklab, ${full} 30%, var(--surface))`),
          value: formatEv(value, unit), describe: describe(index),
        };
      }
      if (!(w > 0)) return null;
      return { fraction: w, color: 'var(--series-1)', on: 'var(--on-series-1)', value: w > 0.9995 ? null : (w * 100).toFixed(0), describe: describe(index) };
    });
    if (hovered != null) readout.textContent = describe(hovered);
  }

  function setInfo(result) {
    info.textContent = `${pct(result.fraction)} of hands · ${plain(result.combos, 1)} combos`;
    if (document.activeElement !== percentField) percentField.value = Number((result.fraction * 100).toFixed(2));
    if (document.activeElement !== percentSlider) percentSlider.value = result.fraction * 100;
  }

  function adopt(result, { keepText = false } = {}) {
    weights.fill(0);
    for (const [name, w] of Object.entries(result.hands || {})) weights[CLASS_INDEX.get(name)] = w;
    if (!keepText) notation.value = result.notation || '';
    setInfo(result);
    showError('');
    warnings.show(result);
    paint();
  }

  function touched() {
    changed = true;
    if (withLock) lockBox.checked = true;
  }

  /** Asks the server about a range (optionally filled to a percentage) and shows it. */
  async function ask(args, options) {
    const mine = ++token;
    try {
      const result = await callOp('range', args);
      if (mine !== token) return;
      adopt(result, options);
    } catch (e) {
      if (mine === token) { showError(e.message); warnings.clear(); }
    }
  }

  // After painting: the notation and the size follow from the weights.
  const syncFromWeights = debounce(() => ask({ range: notationOf(weights) }), 120);

  let erase = false;
  const grid = createGrid({
    label: 'Hands of the range',
    onHover(index) {
      hovered = index;
      readout.textContent = index == null ? 'Click or drag to set hands to the current weight; Shift+click fills all better hands of the same kind.' : describe(index);
    },
    onStroke(index, phase, event) {
      if (phase === 'end') return;
      if (phase === 'start') {
        if (event?.shiftKey) {
          for (const i of betterHands(index)) weights[i] = weight;
          touched();
          paint();
          syncFromWeights();
          return;
        }
        erase = weight > 0 && Math.abs(weights[index] - weight) < 1e-6;
      }
      weights[index] = erase ? 0 : weight;
      touched();
      paint();
      syncFromWeights();
    },
  });

  notation.addEventListener('input', debounce(() => {
    touched();
    ask({ range: notation.value.trim() }, { keepText: true });
  }, 250));

  function setWeight(percent) {
    const p = Math.max(0, Math.min(100, Number(percent) || 0));
    weight = p / 100;
    weightSlider.value = p;
    if (document.activeElement !== weightField) weightField.value = p;
  }
  weightSlider.addEventListener('input', () => setWeight(weightSlider.value));
  weightField.addEventListener('input', () => setWeight(weightField.value));

  const fillArgs = (fraction, mode) => ({ range: mode === 'slider' ? notationOf(weights) : '', fill: Math.max(0, Math.min(1, fraction)), fill_mode: mode, ...(ranking ? { ranking } : {}) });
  percentSlider.addEventListener('input', debounce(() => {
    touched();
    ask(fillArgs(Number(percentSlider.value) / 100, 'slider'));
  }, 60));
  const fillExact = () => {
    const p = Number(percentField.value);
    if (percentField.value.trim() === '' || !Number.isFinite(p)) return;
    touched();
    ask(fillArgs(p / 100, 'exact'));
  };
  percentField.addEventListener('change', fillExact);
  percentField.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); percentField.blur(); percentField.focus(); } });

  function reset() {
    weights.set(original);
    changed = false;
    lockBox.checked = locked;
    paint();
    ask({ range: notationOf(weights) });
  }
  function clearAll() {
    weights.fill(0);
    touched();
    paint();
    ask({ range: '' });
  }
  async function edge() {
    if (!ev) return;
    try {
      const result = await filterByEdge(ev, unit);
      if (!result) return;
      touched();
      adopt(result);
    } catch (e) {
      showError(e.message);
    }
  }

  const evToggle = ev ? h('div', { class: 'segmented', role: 'radiogroup', 'aria-label': 'What the grid shows' },
    [[false, 'Hand weight'], [true, 'EVs']].map(([value, text]) => {
      const radio = h('input', { type: 'radio', name: uid('re-mode'), checked: value === showEv });
      radio.dataset.ev = String(value);
      radio.addEventListener('change', () => {
        showEv = value;
        prefs.set('rangeEditorEv', showEv);
        paint();
      });
      return h('label', null, radio, h('span', null, text));
    })) : null;
  if (evToggle) {
    // The two radios share a name.
    const name = uid('re-mode');
    for (const radio of evToggle.querySelectorAll('input')) radio.name = name;
  }

  const library = bookmarksPanel({
    currentRange: () => notation.value.trim() || notationOf(weights),
    applyRange(text) {
      touched();
      ask({ range: text });
    },
    showError,
  });
  let libraryShown = prefs.get('rangeBookmarks') ?? true;
  let libraryLoaded = false;
  const libraryToggle = h('button', { type: 'button', class: 'small', 'aria-pressed': String(libraryShown), title: 'Show or hide the saved ranges (Ctrl+B)' }, 'Bookmarks');
  function showLibrary(on) {
    libraryShown = on;
    prefs.set('rangeBookmarks', on);
    library.el.hidden = !on;
    libraryToggle.setAttribute('aria-pressed', String(on));
    body.classList.toggle('with-library', on);
    if (on && !libraryLoaded) {
      libraryLoaded = true;
      library.load();
    }
  }
  libraryToggle.addEventListener('click', () => showLibrary(!libraryShown));

  const presets = h('span', { class: 'presets' }, [25, 50, 75, 100].map((p, i) => h('button', { type: 'button', class: 'small', title: `Ctrl+${i + 1}`, onclick: () => setWeight(p) }, `${p}%`)));
  const editor = h('div', { class: 'range-editor-main' },
    hint ? h('p', { class: 'hint' }, hint) : null,
    h('div', { class: 'tool-row' }, evToggle,
      ev ? h('button', { type: 'button', class: 'small', onclick: edge, title: 'Keep the hands whose EV is at least an edge (Ctrl+E)' }, 'Filter by Edge...') : null,
      h('button', { type: 'button', class: 'small', onclick: reset, title: 'Discard all changes (Ctrl+Z)' }, 'Reset'),
      h('button', { type: 'button', class: 'small', onclick: clearAll }, 'Clear'),
      h('span', { class: 'spacer' }), libraryToggle),
    grid.el, readout,
    h('div', { class: 'range-editor-controls' },
      h('div', { class: 'field' }, h('label', { for: (weightField.id = uid('f')) }, 'Hand weight (%)'), h('div', { class: 'slider-row' }, weightSlider, weightField, presets)),
      h('div', { class: 'field' }, h('label', { for: (percentField.id = uid('f')) }, 'Range percent'), h('div', { class: 'slider-row' }, percentSlider, percentField, info),
        h('p', { class: 'hint' }, ranking ? 'Hands are ranked by their EV in this range.' : 'Hands are ranked by HRC\'s default order.'))),
    field('Notation', notation),
    warnings.el,
    withLock ? field('Lock this range', lockBox, 'Locked ranges are not updated by additional calculations (Alt+L).') : null,
    error);
  const body = h('div', { class: 'range-editor' }, editor, library.el);

  const modal = openModal({
    title, body, width: 1080, className: 'range-editor-modal',
    buttons: [{ label: 'Cancel', value: null }, {
      label: okLabel, primary: true,
      async onClick() {
        // The server has the last word on the notation.
        const result = await callOp('range', { range: notationOf(weights) });
        return { range: result.notation || '', lock: withLock ? lockBox.checked : false, changed, hands: result.hands, fraction: result.fraction };
      },
    }],
  });
  modal.el.addEventListener('keydown', (e) => {
    const mod = e.ctrlKey || e.metaKey;
    const typing = /^(TEXTAREA)$/.test(e.target.tagName) || (e.target.tagName === 'INPUT' && /^(text|search|number)$/.test(e.target.type));
    if (mod && /^[1-4]$/.test(e.key)) setWeight(Number(e.key) * 25);
    else if (mod && e.key.toLowerCase() === 'e' && ev) edge();
    else if (mod && e.key.toLowerCase() === 'z' && !typing) reset();
    else if (mod && e.key.toLowerCase() === 'b') showLibrary(!libraryShown);
    else if (e.altKey && e.code === 'KeyL' && withLock) lockBox.checked = !lockBox.checked;
    else return;
    e.preventDefault();
  });

  showLibrary(libraryShown);
  // The range as given; Reset comes back to it.
  try {
    const first = await callOp('range', { range });
    adopt(first);
    original = Float64Array.from(weights);
  } catch (e) {
    showError(e.message);
  }
  grid.focus(CLASS_INDEX.get('AA'));
  const value = await modal.result;
  library.dispose();
  return value ?? null;
}

export function registerRangeEditor() {
  registerCommand({
    id: 'tools.rangeEditor', title: 'Range Editor and Saved Ranges...', menu: 'Tools', group: 1, order: 15,
    description: 'Build a range on the grid, by percentage or from the saved ranges; the result is copied to the clipboard',
    async run() {
      const edited = await editRange({ title: 'Range Editor', okLabel: 'Copy range', hint: 'A range built here is copied to the clipboard. To change a range of a hand, use Edit Range on an action of its tree.' });
      if (edited?.range) toast((await copyText(edited.range)) ? 'Range copied' : 'The browser refused access to the clipboard');
    },
  });
}

