// theta app: the range editor. Paint on the 13x13 grid with a weight brush (or erase), edit
// single combos of a hand with suit filters, select by rule, take the top X% by a ranking, keep
// a text box in sync both ways (HRC, Pio and GTO Wizard text), import from GTO Wizard trees and
// from solved nodes, copy out, a saved-ranges library (theta-ranges.json), undo/redo, and
// compare two ranges.
//
//   createRangeEditor({ initial (1326 or 169 weights), onChange, ev, unit }) -> { el, get() 1326, classes() 169, set(w), dirty() }
//   openRangeEditor({ title, initial, ev, unit }) -> Promise<1326 weights | null>   (a dialog, for range inputs)
//   editorPage()                                                         (#/ranges)
//
// With `ev` (169 EVs, one per hand class, null where none; `unit` { symbol, factor } of the result
// they come from) the editor also ranks the top-X% fill by EV (as HRC does), filters by an EV edge
// (filter_by_edge, ⌘/Ctrl+E) and can show the grid as EVs (a diverging scale, not the action colours).
// Shift+click paints a hand and every better hand of its kind (higher pairs; higher kickers).
// ⌘/Ctrl+B goes to the saved ranges; "Manage…" opens the library manager (library_edit).
//
// The model is 1326 combo weights in theta's order (range.js); a cell shows its class's mean.

import { run, fs, joinPath } from './api.js';
import {
  CLASS_NAMES, RANKS, cellClass, cellOf, combosIn, combosOf, comboIndexes, classMeans, expandClasses, comboRangeText, kindOf,
} from './range.js';
import { parseRangeFull, cardsText } from './rangeviewer.js';
import { h, clear, fmt, icon, ICONS, copyText, dialog, toast, store, segmented, handoff, button, field } from './ui.js';
import { libraryManager, libraryFile, rangeWarnings } from './libmanager.js';
import { heatLegend } from './heat.js';
import { fitGrid } from './fit.js';
import { canvasNumber } from './gridnumber.js';

const cssVar = (el, n) => getComputedStyle(el).getPropertyValue(n).trim();
const SUIT_NAMES = { s: '♠', h: '♥', d: '♦', c: '♣' };

export function createRangeEditor({ initial = null, onChange, compactLibrary = false, ev = null, unit = null } = {}) {
  let w = toCombos(initial);
  const start = w.slice(); // the range as given: dirty() compares with it
  // EVs of the hand classes (169, null where none) when the editor edits an action's range.
  const evs = Array.isArray(ev) && ev.length === 169 ? ev.map((v) => (v == null || !Number.isFinite(Number(v)) ? null : Number(v))) : null;
  const ranking = evs ? evs.slice() : null;
  let showEv = !!evs && store.get('re.showEv', false);
  let evScale = 0;
  if (evs) {
    const s = evs.filter((v) => v != null).map(Math.abs).sort((a, b) => a - b);
    evScale = s.length ? Math.max(s[Math.floor(s.length * 0.9)], s[s.length - 1] / 4) : 0;
  }
  const evText = (v) => (v == null ? '–' : `${fmt.signed(v, Math.abs(v) >= 100 ? 0 : 2)}${unit?.symbol ? ` ${unit.symbol}` : ''}`);
  let compare = null; // 1326 weights of a second range, or null
  let brush = 1;
  let erase = false;
  let openClass = null; // the hand whose combos are shown
  const undo = [];
  const redo = [];
  let textFormat = store.get('re.format', 'hrc');

  // ---------- grid ----------
  const canvas = h('canvas', { tabindex: 0, role: 'img', 'aria-label': 'Range grid: drag to paint, right-click or Alt-click a hand for its combos' });
  const gridWrap = h('div', { class: 'rv-gridwrap re-grid' }, canvas);
  const stats = h('span', { class: 'rv-stats' });
  const title = h('div', { class: 'rv-head' }, h('div', { class: 'rv-name' }, h('span', { class: 'rv-title' }, 'Range'), stats), h('div', { class: 'rv-tools' }));
  const undoBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Undo (⌘/Ctrl+Z)', onclick: () => doUndo() }, 'Undo');
  const redoBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Redo (⇧⌘/Ctrl+Shift+Z)', onclick: () => doRedo() }, 'Redo');
  const clearBtn = h('button', { type: 'button', class: 'btn ghost sm', onclick: () => apply(() => new Float64Array(1326)) }, 'Clear');
  title.lastChild.append(undoBtn, redoBtn, clearBtn);

  // text box, in sync both ways
  const ta = h('textarea', { class: 'mono', rows: 4, spellcheck: 'false', 'aria-label': 'Range as text', placeholder: 'Type or paste: 22+, A2s+, KTo:0.5 (HRC), AA,AKs:0.5,AsKd (Pio / GTO Wizard)' });
  const taStatus = h('span', { class: 'small faint' });
  const warn = rangeWarnings();
  const fmtSeg = segmented([['hrc', 'HRC'], ['pio', 'Pio'], ['gtow', 'GTO Wizard']], textFormat, (v) => { textFormat = v; store.set('re.format', v); writeText(); }, { small: true, label: 'Text format' });
  let typingTimer = null;
  let lastWritten = '';
  ta.addEventListener('input', () => {
    clearTimeout(typingTimer);
    typingTimer = setTimeout(readText, 450);
  });
  async function readText() {
    const t = ta.value.trim();
    if (t === lastWritten) return;
    if (!t) { apply(() => new Float64Array(1326), { fromText: true }); taStatus.textContent = ''; warn.clear(); return; }
    try {
      const r = await parseRangeFull(t);
      apply(() => r.combos || expandClasses(r.classes), { fromText: true });
      taStatus.textContent = '';
      ta.classList.remove('bad');
    } catch (e) {
      taStatus.textContent = e.message;
      taStatus.className = 'small err';
    }
    checkWarnings(t);
  }
  /** What HRC's parser ignores or misreads in the text (range_warnings), shown under the box. */
  async function checkWarnings(t) {
    if (/^\[?\s*[\d.]+(\s*[, ]\s*[\d.]+){100,}\s*\]?$/.test(t)) { warn.clear(); return; }
    try { warn.show(await run('range', { range: t })); } catch { warn.clear(); }
  }
  async function writeText() {
    const pio = comboRangeText(w, textFormat === 'gtow' ? 'gtow' : 'pio');
    let t = pio;
    if (textFormat === 'hrc' && pio) {
      // HRC notation: compressed by the server ("22+, A2s+"); single combos stay as they are.
      const uniform = combosUniform(w);
      try { if (uniform) t = (await run('range', { range: pio })).notation; } catch { /* the plain text reads in HRC */ }
    }
    if (document.activeElement === ta) return; // never rewrite what the user is typing
    ta.value = t;
    warn.clear();
    lastWritten = t.trim();
    taStatus.className = 'small faint';
    taStatus.textContent = '';
  }

  // ---------- tools ----------
  const brushSeg = segmented([['1', '100%'], ['0.75', '75%'], ['0.5', '50%'], ['0.25', '25%']], '1', (v) => { brush = Number(v); custom.value = ''; setErase(false); }, { label: 'Brush weight' });
  const custom = h('input', { type: 'number', min: 0, max: 100, step: 1, placeholder: 'custom %', style: { width: '86px' }, 'aria-label': 'Custom brush weight in percent' });
  custom.addEventListener('input', () => { const v = Number(custom.value); if (custom.value !== '' && v >= 0 && v <= 100) { brush = v / 100; brushSeg.setValue(''); setErase(false); } });
  const modeSeg = segmented([['paint', 'Brush'], ['erase', 'Eraser']], 'paint', (v) => setErase(v === 'erase'), { label: 'Mode' });
  function setErase(on) { erase = on; modeSeg.setValue(on ? 'erase' : 'paint'); }

  const rule = (label, test, tip) => h('button', { type: 'button', class: 'preset', title: tip || `Paint every ${label.toLowerCase()} hand with the brush`, onclick: () => paintClasses(test) }, label);
  const isBroad = (k) => { const a = Math.floor(k / 13); const b = k % 13; return a >= 8 && b >= 8; };
  const gap = (k) => Math.abs(Math.floor(k / 13) - (k % 13));
  const rules = h('div', { class: 'rules' },
    rule('Pairs', (k) => kindOf(k) === 'pair'),
    rule('Suited', (k) => kindOf(k) === 'suited'),
    rule('Offsuit', (k) => kindOf(k) === 'offsuit'),
    rule('Broadways', isBroad),
    rule('Suited connectors', (k) => kindOf(k) === 'suited' && (gap(k) === 1 || (Math.floor(k / 13) === 12 && k % 13 === 0))),
    rule('Connectors', (k) => kindOf(k) !== 'pair' && gap(k) === 1),
    rule('Suited gappers', (k) => kindOf(k) === 'suited' && gap(k) === 2),
    rule('Ax', (k) => kindOf(k) !== 'pair' && Math.max(Math.floor(k / 13), k % 13) === 12),
    h('button', { type: 'button', class: 'preset', title: 'Every hand in the range out, every hand out of it in (at the brush weight)', onclick: () => apply((x) => x.map((v) => (v > 0 ? 0 : brush))) }, 'Invert'));

  // top X% by a ranking (the server's: HRC's range editor ranking, or the hands' EVs when known).
  // The slider takes the best hands from the top (exact: whole classes, the last one in part) or,
  // "grow / shrink", adds whole classes to this range from the top or removes them from the bottom
  // (HRC's slider). The field takes an exact share.
  let fillMode = store.get('re.fillMode', 'exact');
  const topSlider = h('input', { type: 'range', min: 0, max: 100, step: 0.5, value: 0, 'aria-label': 'Top percent of hands', style: { flex: 1 } });
  const topLabel = h('span', { class: 'num small', style: { minWidth: '120px' } }, '0%, 0 combos');
  const topField = h('input', { type: 'number', min: 0, max: 100, step: 'any', placeholder: '%', 'aria-label': 'Exact percent of hands', title: 'Enter: the best hands in full and one hand class in part' });
  const fillSeg = segmented([['exact', 'From the top'], ['slider', 'Grow / shrink this range']], fillMode, (v) => { fillMode = v; store.set('re.fillMode', v); }, { small: true, label: 'How the percent fills the range' });
  const fillArgs = (fraction, mode) => ({ range: mode === 'slider' ? (comboRangeText(expandClasses(classMeans(w)), 'pio') || '') : '', fill: Math.max(0, Math.min(1, fraction)), fill_mode: mode, ...(ranking ? { ranking } : {}) });
  async function fillTo(p, mode) {
    try {
      if (p === 0 && mode === 'exact') { apply(() => new Float64Array(1326), { group: 'top' }); return; }
      const r = await run('range', fillArgs(p / 100, mode));
      const cls = new Float64Array(169);
      for (const [n, x] of Object.entries(r.hands || {})) { const k = CLASS_NAMES.indexOf(n); if (k >= 0) cls[k] = x; }
      apply(() => expandClasses(cls), { group: 'top' });
      topLabel.textContent = `${fmt.pct1(r.fraction ?? p / 100)}, ${fmt.combos(r.combos ?? p / 100 * 1326)} combos`;
    } catch (e) { toast(e, 'error'); }
  }
  let topTimer = null;
  topSlider.addEventListener('input', () => {
    const p = Number(topSlider.value);
    topLabel.textContent = `${p.toFixed(1)}%, ${fmt.combos(p / 100 * 1326)} combos`;
    clearTimeout(topTimer);
    topTimer = setTimeout(() => fillTo(p, fillMode), 120);
  });
  topField.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    const p = Number(topField.value);
    if (topField.value === '' || !(p >= 0 && p <= 100)) { toast('A percent between 0 and 100.', 'error'); return; }
    topSlider.value = p;
    fillTo(p, 'exact');
  });

  // combos of one hand + suit filters
  const comboPanel = h('div', { class: 'sec' });
  function drawCombos() {
    clear(comboPanel, h('div', { class: 'sec-t' }, openClass == null ? 'Combos' : `Combos of ${CLASS_NAMES[openClass]}`, openClass == null ? null : h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { openClass = null; drawCombos(); draw(); } }, 'Close')));
    if (openClass == null) {
      comboPanel.append(h('p', { class: 'small muted' }, 'Right-click (or Alt-click) a hand to set its suit combos one by one.'));
    } else {
      const idx = comboIndexes(openClass);
      const names = combosOf(openClass);
      comboPanel.append(h('div', { class: 'ce' }, names.map((name, n) => {
        const x = w[idx[n]];
        const b = h('button', { type: 'button', class: x > 0 ? '' : 'off', title: `${name}: ${fmt.pct(x)} — click to set to the brush weight, again to remove` },
          cardsText(name), h('span', { class: 'ce-w' }, fmt.pct(x)), h('span', { class: 'ce-fill', style: { width: `${x * 100}%` } }));
        b.addEventListener('click', () => apply((v) => { const y = v.slice(); y[idx[n]] = (y[idx[n]] > 0 && Math.abs(y[idx[n]] - (erase ? 0 : brush)) < 1e-9) || erase ? 0 : brush; return y; }));
        return b;
      })));
    }
    const scope = openClass == null ? 'every hand' : CLASS_NAMES[openClass];
    comboPanel.append(
      h('div', { class: 'small muted' }, `Suit filters (${scope})`),
      h('div', { class: 'suits' }, ['s', 'h', 'd', 'c'].map((s) => h('button', { type: 'button', class: 'btn sm', title: `Keep only combos with a ${SUIT_NAMES[s]}`, onclick: () => suitFilter((c) => c.includes(s)) }, `only ${SUIT_NAMES[s]}`))),
      h('div', { class: 'suits' }, ['s', 'h', 'd', 'c'].map((s) => h('button', { type: 'button', class: 'btn sm', title: `Remove combos with a ${SUIT_NAMES[s]}`, onclick: () => suitFilter((c) => !c.includes(s)) }, `no ${SUIT_NAMES[s]}`))),
      h('div', { class: 'suits' }, ['s', 'h', 'd', 'c'].map((s) => h('button', { type: 'button', class: 'btn sm', title: `Suited hands: keep only ${SUIT_NAMES[s]}${SUIT_NAMES[s]}`, onclick: () => suitFilter((c, k) => kindOf(k) !== 'suited' || c[1] === s) }, `${SUIT_NAMES[s]}${SUIT_NAMES[s]} suited`))));
  }
  function suitFilter(keep) {
    apply((v) => {
      const y = v.slice();
      const classes = openClass == null ? [...Array(169).keys()] : [openClass];
      for (const k of classes) {
        const names = combosOf(k);
        comboIndexes(k).forEach((i, n) => { if (!keep(names[n].toLowerCase(), k)) y[i] = 0; });
      }
      return y;
    });
  }

  // copy out
  const copyRow = h('div', { class: 'rin-btns' },
    ['hrc', 'pio', 'gtow'].map((f) => h('button', { type: 'button', class: 'btn sm', onclick: () => copyAs(f) }, icon(ICONS.copy), { hrc: 'HRC', pio: 'Pio', gtow: 'GTO Wizard' }[f])));
  async function copyAs(f) {
    let t = comboRangeText(w, f === 'gtow' ? 'gtow' : 'pio');
    if (!t) { toast('The range is empty.'); return; }
    if (f === 'hrc' && combosUniform(w)) { try { t = (await run('range', { range: t })).notation; } catch { /* plain */ } }
    copyText(t, `Copied (${{ hrc: 'HRC', pio: 'Pio', gtow: 'GTO Wizard' }[f]})`);
  }

  // import
  const importRow = h('div', { class: 'rin-btns' },
    h('button', { type: 'button', class: 'btn sm', onclick: importGtowTree, title: 'A player\'s range at a spot of a saved GTO Wizard tree (kk/1 JSON)' }, 'GTO Wizard tree…'),
    h('button', { type: 'button', class: 'btn sm', onclick: importFromSolve, title: 'A player\'s range at a node of the current solve' }, 'From a solved node…'));

  async function importGtowTree() {
    const file = h('input', { type: 'text', class: 'mono', placeholder: 'trees/btn_vs_bb.json (in the theta folder)', value: store.get('re.gtowFile', '') });
    const line = h('input', { type: 'text', class: 'mono', placeholder: 'action codes joined by -, e.g. F-F-R2.5 ("" = first decision)', value: store.get('re.gtowLine', '') });
    const actor = h('input', { type: 'text', placeholder: 'BB, BTN, …', value: store.get('re.gtowActor', '') });
    const ok = await dialog({ title: 'Import from a GTO Wizard tree', body: [h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Saved tree file'), file), h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Line'), line), h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Player'), actor), h('p', { class: 'small muted' }, 'The range is the product of how often the player took each of their actions on the line.')], buttons: [['Cancel', null], ['Import', true, 'primary']] });
    if (!ok) return;
    store.set('re.gtowFile', file.value); store.set('re.gtowLine', line.value); store.set('re.gtowActor', actor.value);
    try {
      const info = await fs.info();
      const path = file.value.startsWith('/') || /^[A-Za-z]:/.test(file.value) ? file.value : joinPath(info.workspace, file.value, info.separator);
      const r = await run('gtow_range', { range: { file: path, line: line.value, actor: actor.value } });
      apply(() => Float64Array.from(r.weights));
      toast(`Imported ${fmt.combos(r.combos)} combos`);
    } catch (e) { toast(e, 'error'); }
  }

  async function importFromSolve() {
    const sources = handoff.ranges || [];
    if (!sources.length) {
      dialog({ title: 'From a solved node', body: h('p', null, 'Solve a spot first (Preflop or Postflop) and go to the node: the ranges of its players are offered here.') });
      return;
    }
    const pick = await dialog({
      title: 'From a solved node',
      body: [h('p', { class: 'small muted' }, `The players' ranges ${sources[0].where}. Pick one:`)],
      buttons: [['Cancel', null], ...sources.map((s, i) => [s.label, i, ''])],
    });
    if (pick == null) return;
    const s = sources[pick];
    apply(() => (s.weights.length === 1326 ? Float64Array.from(s.weights) : expandClasses(s.weights)));
  }

  // library
  const libSearch = h('input', { type: 'text', 'data-no-dirty': '', placeholder: 'Search saved ranges', 'aria-label': 'Search saved ranges' });
  const libList = h('div', { class: 'lib', role: 'listbox', 'aria-label': 'Saved ranges' });
  let libRanges = [];
  libSearch.addEventListener('input', drawLib);
  const libFile = () => libraryFile('ranges');
  const libWhere = h('p', { class: 'small faint' });
  async function manageLib() {
    const m = libraryManager('ranges', {
      onChange: () => loadLib(),
      onUse: async (r) => {
        try { const p = await parseRangeFull(r.range); apply(() => p.combos || expandClasses(p.classes)); toast(`${r.name}: in the editor`); } catch (e) { toast(e, 'error'); }
      },
    });
    const keys = (e) => { if (e.key === 'Escape') return; e.stopPropagation(); };
    m.el.addEventListener('keydown', keys);
    setTimeout(() => m.focus(), 50);
    await dialog({ title: 'Saved ranges', body: m.el, width: 920 });
    loadLib();
  }
  async function loadLib() {
    let file = '';
    try {
      file = await libFile();
      libWhere.textContent = file;
      const st = await fs.stat(file).catch(() => ({ exists: true }));
      libRanges = st.exists === false ? [] : ((await run('saved_ranges', { file })).ranges || []);
    } catch (e) { libRanges = []; }
    drawLib();
  }
  function drawLib() {
    const q = libSearch.value.trim().toLowerCase();
    const items = libRanges.filter((r) => !q || r.path.toLowerCase().includes(q) || (r.range || '').toLowerCase().includes(q));
    const byCat = new Map();
    for (const r of items) {
      const cat = r.path.includes('/') ? r.path.slice(0, r.path.lastIndexOf('/')) : '';
      if (!byCat.has(cat)) byCat.set(cat, []);
      byCat.get(cat).push(r);
    }
    clear(libList);
    if (!items.length) libList.append(h('p', { class: 'small muted', style: { padding: '8px' } }, libRanges.length ? 'Nothing matches.' : 'No saved ranges yet. "Save as…" keeps this range in the library.'));
    for (const [cat, rs] of [...byCat.entries()].sort()) {
      if (cat) libList.append(h('div', { class: 'lib-cat' }, cat));
      for (const r of rs) {
        const b = h('button', { type: 'button', class: 'lib-item', role: 'option', title: r.range }, h('span', null, r.name), h('span', { class: 'faint small' }, `${fmt.combos(r.combos)} c`));
        b.addEventListener('click', async () => {
          try { const p = await parseRangeFull(r.range); apply(() => p.combos || expandClasses(p.classes)); } catch (e) { toast(e, 'error'); }
        });
        b.addEventListener('contextmenu', (e) => { e.preventDefault(); setCompare(r.range, r.path); });
        libList.append(b);
      }
    }
  }
  async function saveAs() {
    const name = h('input', { type: 'text', placeholder: 'Category/name, e.g. 6max/BTN/open' });
    const ok = await dialog({ title: 'Save range as', body: [h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Name (folders with /)'), name), h('p', { class: 'small muted' }, 'Saved per hand class in the saved-ranges library (HRC\'s format; the file is under the list, Manage… changes it).')], buttons: [['Cancel', null], ['Save', true, 'primary']] });
    if (!ok || !name.value.trim()) return;
    try {
      const pio = comboRangeText(expandClasses(classMeans(w)), 'pio');
      const hrcText = (await run('range', { range: pio || 'AA:0' })).notation;
      const r = await run('saved_ranges', { file: await libFile(), add_name: name.value.trim(), add_range: hrcText });
      libRanges = r.ranges || [];
      drawLib();
      toast('Saved');
    } catch (e) { toast(e, 'error'); }
  }

  // compare
  const compareInfo = h('div', { class: 'small muted' }, 'Compare with a second range: right-click a saved range, or paste one.');
  const compareRow = h('div', { class: 'rin-btns' },
    h('button', { type: 'button', class: 'btn sm', onclick: async () => {
      const ta2 = h('textarea', { class: 'mono', rows: 5, placeholder: 'The range to compare with' });
      const ok = await dialog({ title: 'Compare with', body: [ta2], buttons: [['Cancel', null], ['Compare', true, 'primary']] });
      if (ok) setCompare(ta2.value, 'pasted range');
    } }, 'Compare with…'),
    h('button', { type: 'button', class: 'btn sm', onclick: () => equityVsCompare(), title: 'All-in equity of this range against the other (preflop, card removal)' }, 'Equity'),
    h('button', { type: 'button', class: 'btn sm', onclick: () => { compare = null; drawCompareInfo(); draw(); } }, 'Stop comparing'));
  const equityEl = h('div', { class: 'small' });
  async function equityVsCompare() {
    if (!compare) { toast('Choose the other range first (Compare with…).'); return; }
    const hero = comboRangeText(w, 'pio');
    const villain = comboRangeText(compare, 'pio');
    if (!hero || !villain) { toast('Both ranges need hands.'); return; }
    clear(equityEl, 'Calculating…');
    try {
      // The equity operation reads HRC notation per class: combos are averaged into their class.
      const toHrc = async (x) => (await run('range', { range: comboRangeText(expandClasses(classMeans(x)), 'pio') })).notation;
      const r = await run('equity', { hero: await toHrc(w), villain: await toHrc(compare) });
      clear(equityEl, h('dl', { class: 'kv' },
        h('dt', null, 'This range'), h('dd', null, fmt.pct1(r.equity)),
        h('dt', null, 'Win / tie / lose'), h('dd', null, `${fmt.pct1(r.win)} / ${fmt.pct1(r.tie)} / ${fmt.pct1(r.lose)}`)));
    } catch (e) { clear(equityEl, h('span', { class: 'err' }, e.message)); }
  }
  async function setCompare(textValue, label) {
    try {
      const p = await parseRangeFull(textValue);
      compare = p.combos || expandClasses(p.classes);
      compare.label = label;
      showTab('compare');
      drawCompareInfo();
      draw();
    } catch (e) { toast(e, 'error'); }
  }
  function drawCompareInfo() {
    if (!compare) { clear(compareInfo, 'Compare with a second range: right-click a saved range, or paste one.'); return; }
    let a = 0; let b = 0; let both = 0;
    for (let i = 0; i < 1326; i++) { a += w[i]; b += compare[i]; both += Math.min(w[i], compare[i]); }
    clear(compareInfo,
      h('div', null, 'Comparing with ', h('b', null, compare.label || 'second range')),
      h('div', { class: 'kv' },
        h('dt', null, h('span', { class: 'sw', style: { background: 'var(--range)' } }), 'In both'), h('dd', null, fmt.combos(both)),
        h('dt', null, h('span', { class: 'sw', style: { background: '#b0574a' } }), 'Only this range'), h('dd', null, fmt.combos(a - both)),
        h('dt', null, h('span', { class: 'sw', style: { background: '#d9a441' } }), 'Only the other'), h('dd', null, fmt.combos(b - both))));
  }

  // ---------- EVs: the grid as EVs, filter by edge ----------
  const evSeg = evs ? segmented([['w', 'Hand weight'], ['ev', 'EVs']], showEv ? 'ev' : 'w', (v) => { showEv = v === 'ev'; store.set('re.showEv', showEv); drawEvLegend(); draw(); }, { small: true, label: 'The grid shows' }) : null;
  const evLegend = h('div');
  function drawEvLegend() {
    clear(evLegend, showEv && evs ? heatLegend(evText(-evScale), evText(evScale), { diverging: true, label: 'EV', mid: '0' }) : null);
  }
  async function filterByEdge() {
    if (!evs) { toast('Filter by edge needs the hands\' EVs: open the editor from a decision.'); return; }
    const factor = unit?.factor ?? 1;
    let first;
    try { first = await run('filter_by_edge', { ev: evs, edge: 0, factor }); } catch (e) { toast(e, 'error'); return; }
    const sl = first.slider || null;
    const slider = h('input', { type: 'range', min: 0, max: sl?.steps ?? 100, step: 1, value: Math.round(sl?.start ?? 0), 'aria-label': 'Edge', style: { width: '100%' } });
    const edgeIn = h('input', { type: 'number', step: 'any', value: 0, 'aria-label': `Edge${unit?.symbol ? ` (${unit.symbol})` : ''}` });
    const info = h('p', { class: 'small muted', role: 'status' });
    const notation = h('p', { class: 'mono small' });
    let latest = first;
    let seq = 0;
    async function refresh(edge) {
      const mine = ++seq;
      try {
        const r = await run('filter_by_edge', { ev: evs, edge, factor });
        if (mine !== seq) return;
        latest = r;
        info.textContent = `${fmt.pct1(r.fraction)} of hands, ${fmt.combos(r.combos)} combos`;
        notation.textContent = r.notation || '(no hand)';
      } catch (e) { if (mine === seq) info.textContent = e.message; }
    }
    const edgeOf = () => (sl ? sl.min + sl.step * Number(slider.value) : 0);
    slider.addEventListener('input', () => { const e = edgeOf(); edgeIn.value = Number(e.toFixed(4)); refresh(e); });
    let t = null;
    edgeIn.addEventListener('input', () => {
      clearTimeout(t);
      t = setTimeout(() => {
        const e = Number(edgeIn.value);
        if (edgeIn.value.trim() === '' || !Number.isFinite(e)) return;
        if (sl) slider.value = Math.round((e - sl.min) / sl.step);
        refresh(e);
      }, 150);
    });
    if (sl) edgeIn.value = Number(edgeOf().toFixed(4));
    refresh(Number(edgeIn.value) || 0);
    const ok = await dialog({
      title: 'Filter by edge',
      body: [h('p', { class: 'small muted' }, 'Keep the hands whose EV is at least the edge.'), slider, field(`Edge${unit?.symbol ? ` (${unit.symbol})` : ''}`, edgeIn), info, notation],
      buttons: [['Cancel', null], ['Use these hands', true, 'primary']], width: 480,
    });
    if (!ok || !latest) return;
    const cls = new Float64Array(169);
    for (const [n, x] of Object.entries(latest.hands || {})) { const k = CLASS_NAMES.indexOf(n); if (k >= 0) cls[k] = x; }
    apply(() => expandClasses(cls));
  }
  const evSec = evs ? h('div', { class: 'sec re-ev' }, h('div', { class: 'sec-t' }, 'EVs', h('span', { class: 'faint' }, '⌘/Ctrl+E')), evSeg,
    h('div', { class: 'rin-btns' }, button('Filter by edge…', () => filterByEdge(), { kind: 'sm', title: 'The hands whose EV is at least an edge (⌘/Ctrl+E)' })),
    evLegend, h('p', { class: 'small faint' }, 'Top % fills by the hands\' EVs here, best first.')) : null;
  drawEvLegend();

  // Beside the grid: the brush always, the rest in tabs, so the grid and what edits it fit the window (the owner,
  // 2026-12-16: never scroll to see or edit a range). The tab is remembered in this browser.
  const brushSec = h('div', { class: 'sec re-brush' }, h('div', { class: 'sec-t' }, 'Brush', h('span', { class: 'faint' }, 'B / E, 1–4')), h('div', { class: 'brush' }, modeSeg, brushSeg, custom), h('p', { class: 'small muted' }, 'Click or drag over hands; shift-click also paints every better hand of its kind (higher pairs, higher kickers). Painting a hand that has the brush weight already removes it.'));
  const panels = {
    select: h('div', { class: 'sec re-panel' }, h('div', { class: 'sec-t' }, 'Select by rule'), rules,
      fillSeg,
      h('div', { class: 'row', style: { alignItems: 'center' } }, h('span', { class: 'small muted' }, 'Top'), topSlider, topLabel),
      h('div', { class: 're-fill' }, h('span', { class: 'small muted' }, 'Exactly'), topField, h('span', { class: 'small faint' }, `% (Enter), ranked by ${ranking ? 'EV' : 'HRC\'s order'}`))),
    text: h('div', { class: 'sec re-panel' },
      h('div', { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center' } }, h('span', { class: 'sec-t' }, 'As text'), fmtSeg), ta, warn.el, taStatus,
      h('div', { class: 'sec-t' }, 'Import and copy'), importRow, copyRow),
    combos: comboPanel,
    saved: h('div', { class: 'sec re-panel' }, h('div', { class: 'sec-t' }, 'Saved ranges', h('span', { class: 'faint' }, '⌘/Ctrl+B'), h('span', { class: 'rin-btns' }, h('button', { type: 'button', class: 'btn sm', onclick: saveAs }, 'Save as…'), h('button', { type: 'button', class: 'btn sm', onclick: manageLib, title: 'Categories, rename, delete, move, import and export, another library file' }, 'Manage…'))), libSearch, libList, libWhere),
    compare: h('div', { class: 'sec re-panel' }, h('div', { class: 'sec-t' }, 'Compare'), compareInfo, compareRow, equityEl),
    ...(evSec ? { ev: evSec } : {}),
  };
  comboPanel.classList.add('re-panel');
  evSec?.classList.add('re-panel');
  const TABS = [['select', 'Select'], ['text', 'Text'], ['combos', 'Combos'], ['saved', 'Saved'], ['compare', 'Compare'], ...(evSec ? [['ev', 'EVs']] : [])];
  let tab = store.get('re.tab', 'select');
  if (!panels[tab]) tab = 'select';
  const tabSeg = segmented(TABS, tab, (v) => showTab(v), { small: true, label: 'Editor tools' });
  tabSeg.classList.add('re-tabs');
  function showTab(v, focus = false) {
    if (!panels[v]) return;
    tab = v;
    store.set('re.tab', v);
    tabSeg.setValue(v);
    for (const [k, el] of Object.entries(panels)) el.hidden = k !== v;
    if (focus) tabSeg.querySelector(`[data-value="${v}"]`)?.scrollIntoView?.({ block: 'nearest' });
  }
  const tools = h('div', { class: 're-tools' }, brushSec, tabSeg, Object.values(panels));
  showTab(tab);

  const left = h('div', { class: 'rv' }, title, gridWrap);
  const el = h('div', { class: 're' }, left, tools);

  // ---------- model ----------
  function apply(fn, { fromText = false, group = null } = {}) {
    const next = fn(w);
    const same = next.length === w.length && next.every((x, i) => Math.abs(x - w[i]) < 1e-12);
    if (same) return;
    // A drag or a slider is one step of history.
    if (!(group && undo.length && undo[undo.length - 1].group === group)) {
      undo.push({ w, group });
      if (undo.length > 200) undo.shift();
    }
    redo.length = 0;
    w = Float64Array.from(next);
    changed(fromText);
  }
  function changed(fromText) {
    draw();
    drawStats();
    if (openClass != null) drawCombos();
    if (compare) drawCompareInfo();
    if (!fromText) writeText();
    undoBtn.disabled = !undo.length;
    redoBtn.disabled = !redo.length;
    onChange?.(w);
  }
  function doUndo() { if (!undo.length) return; redo.push(w); w = undo.pop().w; changed(false); }
  function doRedo() { if (!redo.length) return; undo.push({ w, group: null }); w = redo.pop(); changed(false); }
  function drawStats() {
    let c = 0;
    for (let i = 0; i < 1326; i++) c += w[i];
    stats.textContent = `${fmt.combos(c)} combos, ${fmt.pct1(c / 1326)} of hands`;
  }
  function paintClasses(test, group = null) {
    apply((v) => {
      const y = v.slice();
      for (let k = 0; k < 169; k++) if (test(k)) for (const i of comboIndexes(k)) y[i] = erase ? 0 : brush;
      return y;
    }, { group });
  }

  // ---------- drawing ----------
  let size = 0;
  new ResizeObserver(() => { fitGrid(gridWrap); const s = Math.floor(gridWrap.clientWidth); if (s && s !== size) { size = s; draw(); } }).observe(gridWrap);
  // The grid's side follows the window's height too (fit.js); its column takes the grid's width.
  fitGrid(gridWrap, { onFit: (side) => el.style.setProperty('--re-side', `${side}px`) });
  let hover = null;
  function draw() {
    if (!size) return;
    const dpr = window.devicePixelRatio || 1;
    const px = Math.round(size * dpr);
    if (canvas.width !== px || canvas.height !== px) { canvas.width = px; canvas.height = px; } // a new canvas is 300 x 150
    canvas.style.height = `${size}px`;
    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const gapPx = 1;
    const cell = (size - 12 * gapPx) / 13;
    ctx.fillStyle = cssVar(el, '--rv-gap');
    ctx.fillRect(0, 0, size, size);
    const means = classMeans(w);
    const other = compare ? classMeans(compare) : null;
    const empty = cssVar(el, '--rv-empty');
    const rangeColor = cssVar(el, '--range');
    const text = cssVar(el, '--text');
    const muted = cssVar(el, '--text-3');
    const font = cssVar(el, '--font');
    const heatLo = cssVar(el, '--heat-lo') || '#f3f3f0';
    const heatPos = cssVar(el, '--heat-pos') || '#c26a12';
    const heatNeg = cssVar(el, '--heat-neg') || '#2459c9';
    const fontPx = Math.max(8, Math.min(13, cell * 0.27));
    for (let i = 0; i < 13; i++) {
      for (let j = 0; j < 13; j++) {
        const k = cellClass(i, j);
        const x = j * (cell + gapPx);
        const y = i * (cell + gapPx);
        ctx.fillStyle = empty;
        ctx.fillRect(x, y, cell, cell);
        const m = means[k];
        let ink = m > 0 ? text : muted;
        if (showEv && evs && !other) {
          // EVs: blue below zero, orange above, darker further out; hands out of the range faded.
          const v = evs[k];
          if (v != null) {
            const tt = evScale > 0 ? Math.max(-1, Math.min(1, v / evScale)) : 0;
            const strength = Math.sqrt(Math.abs(tt)) * (m > 0 ? 1 : 0.3);
            ctx.fillStyle = mixHex(heatLo, tt >= 0 ? heatPos : heatNeg, strength);
            ctx.fillRect(x, y, cell, cell);
            if (strength > 0.6) ink = '#ffffff';
            if (cell >= 30) {
              ctx.fillStyle = ink;
              ctx.textBaseline = 'bottom';
              ctx.fillText(canvasNumber(ctx, v, cell - 5, { px: fontPx * 0.8, font, d: Math.abs(v) >= 10 ? 1 : 2, sign: true }), x + 3, y + cell - 2);
            }
          }
          if (m > 0) { ctx.strokeStyle = text; ctx.lineWidth = 1; ctx.strokeRect(x + 0.5, y + 0.5, cell - 1, cell - 1); }
        } else if (other) {
          // overlay: both (range colour), only this (red), only the other (amber), side by side
          const both = Math.min(m, other[k]);
          const onlyA = m - both;
          const onlyB = other[k] - both;
          let xx = x;
          for (const [f, c] of [[both, rangeColor], [onlyA, '#b0574a'], [onlyB, '#d9a441']]) {
            if (f <= 0) continue;
            ctx.fillStyle = c;
            ctx.fillRect(xx, y, cell * f, cell);
            xx += cell * f;
          }
          if (both + onlyA + onlyB > 0.5) ink = '#ffffff';
        } else if (m > 0) {
          const ht = cell * m;
          ctx.fillStyle = rangeColor;
          ctx.fillRect(x, y + cell - ht, cell, ht);
          // a hand whose combos differ: a notch at the top right
          const idx = comboIndexes(k);
          const first = w[idx[0]];
          if (idx.some((ii) => Math.abs(w[ii] - first) > 1e-6)) {
            ctx.fillStyle = text;
            ctx.beginPath(); ctx.moveTo(x + cell - 7, y); ctx.lineTo(x + cell, y); ctx.lineTo(x + cell, y + 7); ctx.fill();
          }
          if (m > 0.6) ink = '#ffffff';
        }
        ctx.fillStyle = ink;
        ctx.font = `600 ${fontPx}px ${font}`;
        ctx.textBaseline = 'top';
        ctx.fillText(CLASS_NAMES[k], x + 3, y + 3);
        if (m > 0 && m < 0.9995 && cell > 34 && !other) {
          ctx.font = `500 ${fontPx * 0.8}px ${font}`;
          ctx.textBaseline = 'bottom';
          ctx.fillText(fmt.pct(m), x + 3, y + cell - 2);
        }
      }
    }
    const outline = (k, color, lw) => { const { i, j } = cellOf(k); ctx.strokeStyle = color; ctx.lineWidth = lw; ctx.strokeRect(j * (cell + gapPx) + lw / 2, i * (cell + gapPx) + lw / 2, cell - lw, cell - lw); };
    if (openClass != null) outline(openClass, cssVar(el, '--accent'), 2);
    if (hover != null && hover !== openClass) outline(hover, text, 1.5);
  }

  // ---------- painting ----------
  let dragging = false;
  let dragTarget = null; // weight being painted during this drag
  const painted = new Set();
  function classAt(e) {
    const r = canvas.getBoundingClientRect();
    const c = r.width / 13;
    const j = Math.floor((e.clientX - r.left) / c);
    const i = Math.floor((e.clientY - r.top) / c);
    return i < 0 || j < 0 || i > 12 || j > 12 ? null : cellClass(i, j);
  }
  function paintAt(k) {
    if (k == null || painted.has(k)) return;
    painted.add(k);
    const idx = comboIndexes(k);
    apply((v) => { const y = v.slice(); for (const i of idx) y[i] = dragTarget; return y; }, { group: 'drag' });
  }
  canvas.addEventListener('pointerdown', (e) => {
    const k = classAt(e);
    if (k == null) return;
    if (e.button === 2 || e.altKey) { openClass = k; drawCombos(); showTab('combos'); draw(); return; }
    if (e.button !== 0) return;
    if (e.shiftKey) {
      // Shift+click: this hand and every better one of its kind, at the brush weight (or out).
      const m0 = classMeans(w)[k];
      const target = erase ? 0 : Math.abs(m0 - brush) < 1e-9 ? 0 : brush;
      const set = betterHands(k);
      apply((v) => { const y = v.slice(); for (const c of set) for (const i of comboIndexes(c)) y[i] = target; return y; });
      return;
    }
    canvas.setPointerCapture(e.pointerId);
    dragging = true;
    painted.clear();
    // Clicking a hand that already has the brush weight takes it out (a toggle); a drag keeps that choice.
    const m = classMeans(w)[k];
    dragTarget = erase ? 0 : Math.abs(m - brush) < 1e-9 ? 0 : brush;
    undo.push({ w, group: null }); // the drag is one step
    redo.length = 0;
    const before = undo.length;
    paintAt(k);
    if (undo.length > before) undo.pop();
  });
  canvas.addEventListener('pointermove', (e) => {
    const k = classAt(e);
    if (k !== hover) { hover = k; canvas.title = showEv && evs?.[k] != null ? `${CLASS_NAMES[k]}: EV ${fmt.signed(evs[k], 2)}` : ''; if (!dragging) draw(); }
    if (dragging) {
      const before = undo.length;
      paintAt(k);
      if (undo.length > before) undo.pop();
    }
  });
  const end = () => { dragging = false; painted.clear(); };
  canvas.addEventListener('pointerup', end);
  canvas.addEventListener('pointercancel', end);
  canvas.addEventListener('pointerleave', () => { hover = null; draw(); });
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());
  // keyboard: arrows move a cursor, space paints, enter opens combos
  canvas.addEventListener('keydown', (e) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    let k = hover ?? 168;
    let { i, j } = cellOf(k);
    if (e.key === 'ArrowUp') i = Math.max(0, i - 1);
    else if (e.key === 'ArrowDown') i = Math.min(12, i + 1);
    else if (e.key === 'ArrowLeft') j = Math.max(0, j - 1);
    else if (e.key === 'ArrowRight') j = Math.min(12, j + 1);
    else if (e.key === ' ') { const m = classMeans(w)[k]; const t = erase ? 0 : Math.abs(m - brush) < 1e-9 ? 0 : brush; apply((v) => { const y = v.slice(); for (const ii of comboIndexes(k)) y[ii] = t; return y; }); e.preventDefault(); return; }
    else if (e.key === 'Enter') { openClass = k; drawCombos(); showTab('combos'); draw(); e.preventDefault(); return; }
    else return;
    e.preventDefault();
    hover = cellClass(i, j);
    draw();
  });

  /** Keys the page passes on (when no text field has focus). */
  function onKey(e) {
    const mod = e.metaKey || e.ctrlKey;
    if (e.target?.closest?.('.lm')) return false; // the library manager has its own keys
    if (mod && !e.shiftKey && e.key.toLowerCase() === 'b') { showTab('saved'); libSearch.focus(); libSearch.select(); return true; }
    if (mod && !e.shiftKey && e.key.toLowerCase() === 'e' && evs) { filterByEdge(); return true; }
    if (mod && e.key.toLowerCase() === 'z') { if (e.shiftKey) doRedo(); else doUndo(); return true; }
    if (mod && e.key.toLowerCase() === 'y') { doRedo(); return true; }
    if (mod || e.altKey) return false;
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT')) return false;
    if (e.key === 'b') { setErase(false); return true; }
    if (e.key === 'e') { setErase(true); return true; }
    const b = { 1: 1, 2: 0.75, 3: 0.5, 4: 0.25 }[e.key];
    if (b) { brush = b; brushSeg.setValue(String(b)); setErase(false); return true; }
    return false;
  }

  drawCombos();
  loadLib();
  changed(false);
  undoBtn.disabled = true;
  redoBtn.disabled = true;

  return {
    el, onKey,
    get: () => w.slice(),
    classes: () => classMeans(w),
    set: (x) => apply(() => toCombos(x)),
    /** The range differs from the one the editor opened with. */
    dirty: () => w.some((x, i) => Math.abs(x - start[i]) > 1e-9),
    dispose: () => {},
  };
}

/** a..b at t (0..1), two #rrggbb colours. */
function mixHex(a, b, t) {
  const p = (c) => { const s = String(c).trim().replace('#', ''); const f = s.length === 3 ? s.split('').map((x) => x + x).join('') : s; return [0, 2, 4].map((i) => parseInt(f.slice(i, i + 2), 16) || 0); };
  const [x, y] = [p(a), p(b)];
  const k = Math.max(0, Math.min(1, t));
  return `rgb(${x.map((v, i) => Math.round(v + (y[i] - v) * k)).join(',')})`;
}

/** The hands at least as good as `k` of its kind: higher pairs, or higher kickers with the same high card. */
function betterHands(k) {
  const a = Math.floor(k / 13);
  const b = k % 13;
  const out = [];
  if (a === b) for (let r = a; r < 13; r++) out.push(r * 13 + r);
  else if (a > b) for (let x = b; x < a; x++) out.push(a * 13 + x);
  else for (let x = a; x < b; x++) out.push(x * 13 + b);
  return out;
}

function toCombos(x) {
  if (!x) return new Float64Array(1326);
  if (x.length === 1326) return Float64Array.from(x);
  if (x.length === 169) return expandClasses(x);
  return new Float64Array(1326);
}

function combosUniform(w) {
  for (let k = 0; k < 169; k++) {
    const idx = comboIndexes(k);
    for (const i of idx) if (Math.abs(w[i] - w[idx[0]]) > 1e-6) return false;
  }
  return true;
}

/** The editor in a dialog, for any range input. Resolves to 1326 weights or null. */
export async function openRangeEditor({ title = 'Edit range', initial = null, ev = null, unit = null } = {}) {
  const ed = createRangeEditor({ initial, ev, unit });
  const keys = (e) => { if (ed.onKey(e)) e.preventDefault(); };
  document.addEventListener('keydown', keys, true);
  const shown = dialog({ title, body: ed.el, width: 1080, tall: true, dirty: () => ed.dirty(), buttons: [['Cancel', null], ['Use this range', true, 'primary']] });
  ed.el.querySelector('canvas')?.focus({ preventScroll: true }); // the grid takes the keys (brush 1-4, B / E, arrows)
  const ok = await shown;
  document.removeEventListener('keydown', keys, true);
  ed.dispose();
  return ok ? ed.get() : null;
}

/** The Ranges page. */
export function editorPage() {
  // #/ranges?range=<text> opens a range given in the address (links, notes).
  const fromHash = new URLSearchParams(location.hash.split('?')[1] || '').get('range');
  const initial = handoff.editor || store.get('re.last', null);
  handoff.editor = null;
  let saveTimer = null;
  const ed = createRangeEditor({ initial, onChange: (w) => { clearTimeout(saveTimer); saveTimer = setTimeout(() => store.set('re.last', Array.from(w, (x) => Math.round(x * 1000) / 1000)), 400); } });
  const el = h('div', { class: 'page' }, h('div', { class: 'page-in' },
    h('div', { class: 'row', style: { justifyContent: 'space-between', alignItems: 'baseline', marginBottom: '16px' } },
      h('h1', null, 'Range editor'),
      h('span', { class: 'small muted' }, 'Drag to paint, right-click a hand for its combos, text and grid stay in sync')),
    ed.el));
  if (fromHash) parseRangeFull(fromHash).then((p) => ed.set(p.combos || p.classes)).catch((e) => toast(e, 'error'));
  return { el, onKey: ed.onKey, dispose: ed.dispose };
}
