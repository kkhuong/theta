// theta app: the range editor. Paint on the 13x13 grid with a weight brush (or erase), edit
// single combos of a hand with suit filters, select by rule, take the top X% by a ranking, keep
// a text box in sync both ways (HRC, Pio and GTO Wizard text), import from GTO Wizard trees and
// from solved nodes, copy out, a saved-ranges library (theta-ranges.json), undo/redo, and
// compare two ranges.
//
//   createRangeEditor({ initial (1326 or 169 weights), onChange }) -> { el, get() 1326, classes() 169, set(w) }
//   openRangeEditor({ title, initial }) -> Promise<1326 weights | null>   (a dialog, for range inputs)
//   editorPage()                                                         (#/ranges)
//
// The model is 1326 combo weights in theta's order (range.js); a cell shows its class's mean.

import { run, fs, joinPath } from '../../js/api.js';
import {
  CLASS_NAMES, RANKS, cellClass, cellOf, combosIn, combosOf, comboIndexes, classMeans, expandClasses, comboRangeText, kindOf,
} from './range.js';
import { parseRangeFull, cardsText } from './rangeviewer.js';
import { h, clear, fmt, icon, ICONS, copyText, dialog, toast, store, segmented, bus, handoff } from './ui.js';

const cssVar = (el, n) => getComputedStyle(el).getPropertyValue(n).trim();
const SUIT_NAMES = { s: '♠', h: '♥', d: '♦', c: '♣' };

export function createRangeEditor({ initial = null, onChange, compactLibrary = false } = {}) {
  let w = toCombos(initial);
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
  const ta = h('textarea', { class: 'mono', rows: 4, spellcheck: 'false', 'aria-label': 'Range as text', placeholder: 'Type or paste: 22+, A2s+, KTo:0.5 (HRC) · AA,AKs:0.5,AsKd (Pio / GTO Wizard)' });
  const taStatus = h('span', { class: 'small faint' });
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
    if (!t) { apply(() => new Float64Array(1326), { fromText: true }); taStatus.textContent = ''; return; }
    try {
      const r = await parseRangeFull(t);
      apply(() => r.combos || expandClasses(r.classes), { fromText: true });
      taStatus.textContent = '';
      ta.classList.remove('bad');
    } catch (e) {
      taStatus.textContent = e.message;
      taStatus.className = 'small err';
    }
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

  // top X% by a ranking (the server's: HRC's range editor ranking)
  const topSlider = h('input', { type: 'range', min: 0, max: 100, step: 0.5, value: 0, 'aria-label': 'Top percent of hands', style: { flex: 1 } });
  const topLabel = h('span', { class: 'num small', style: { minWidth: '120px' } }, '0% · 0 combos');
  let topTimer = null;
  topSlider.addEventListener('input', () => {
    const p = Number(topSlider.value);
    topLabel.textContent = `${p.toFixed(1)}% · ${fmt.combos(p / 100 * 1326)} combos`;
    clearTimeout(topTimer);
    topTimer = setTimeout(async () => {
      try {
        if (p === 0) { apply(() => new Float64Array(1326), { group: 'top' }); return; }
        const r = await run('range', { range: '', fill: p / 100 });
        const cls = new Float64Array(169);
        for (const [n, x] of Object.entries(r.hands || {})) { const k = CLASS_NAMES.indexOf(n); if (k >= 0) cls[k] = x; }
        apply(() => expandClasses(cls), { group: 'top' });
      } catch (e) { toast(e.message, 'error'); }
    }, 120);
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
    } catch (e) { toast(e.message, 'error'); }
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
  const libSearch = h('input', { type: 'text', placeholder: 'Search saved ranges', 'aria-label': 'Search saved ranges' });
  const libList = h('div', { class: 'lib', role: 'listbox', 'aria-label': 'Saved ranges' });
  let libRanges = [];
  libSearch.addEventListener('input', drawLib);
  async function libFile() {
    const info = await fs.info();
    return joinPath(info.workspace, 'theta-ranges.json', info.separator);
  }
  async function loadLib() {
    try {
      const r = await run('saved_ranges', { file: await libFile() });
      libRanges = r.ranges || [];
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
    if (!items.length) libList.append(h('p', { class: 'small muted', style: { padding: '8px' } }, libRanges.length ? 'Nothing matches.' : 'No saved ranges yet. "Save as…" keeps this range in theta-ranges.json.'));
    for (const [cat, rs] of [...byCat.entries()].sort()) {
      if (cat) libList.append(h('div', { class: 'lib-cat' }, cat));
      for (const r of rs) {
        const b = h('button', { type: 'button', class: 'lib-item', role: 'option', title: r.range }, h('span', null, r.name), h('span', { class: 'faint small' }, `${fmt.combos(r.combos)} c`));
        b.addEventListener('click', async () => {
          try { const p = await parseRangeFull(r.range); apply(() => p.combos || expandClasses(p.classes)); } catch (e) { toast(e.message, 'error'); }
        });
        b.addEventListener('contextmenu', (e) => { e.preventDefault(); setCompare(r.range, r.path); });
        libList.append(b);
      }
    }
  }
  async function saveAs() {
    const name = h('input', { type: 'text', placeholder: 'Category/name, e.g. 6max/BTN/open' });
    const ok = await dialog({ title: 'Save range as', body: [h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Name (folders with /)'), name), h('p', { class: 'small muted' }, 'Saved per hand class in theta-ranges.json (HRC\'s ranges library format) in the theta folder.')], buttons: [['Cancel', null], ['Save', true, 'primary']] });
    if (!ok || !name.value.trim()) return;
    try {
      const pio = comboRangeText(expandClasses(classMeans(w)), 'pio');
      const hrcText = (await run('range', { range: pio || 'AA:0' })).notation;
      const r = await run('saved_ranges', { file: await libFile(), add_name: name.value.trim(), add_range: hrcText });
      libRanges = r.ranges || [];
      drawLib();
      toast('Saved');
    } catch (e) { toast(e.message, 'error'); }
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
      drawCompareInfo();
      draw();
    } catch (e) { toast(e.message, 'error'); }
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

  const tools = h('div', { class: 're-tools' },
    h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Brush', h('span', { class: 'faint' }, 'B / E, 1–4')), h('div', { class: 'brush' }, modeSeg, brushSeg, custom), h('p', { class: 'small muted' }, 'Click or drag over hands. Painting a hand that has the brush weight already removes it.')),
    h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Select by rule'), rules,
      h('div', { class: 'row', style: { alignItems: 'center' } }, h('span', { class: 'small muted' }, 'Top'), topSlider, topLabel)),
    comboPanel,
    h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Import and copy'), importRow, copyRow),
    h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Saved ranges', h('button', { type: 'button', class: 'btn sm', onclick: saveAs }, 'Save as…')), libSearch, libList),
    h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Compare'), compareInfo, compareRow, equityEl));

  const left = h('div', { class: 'rv' }, title, gridWrap,
    h('div', { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center' } }, h('span', { class: 'fld-l' }, 'As text'), fmtSeg), ta, taStatus);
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
    stats.textContent = `${fmt.combos(c)} combos · ${fmt.pct1(c / 1326)} of hands`;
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
  new ResizeObserver(() => { const s = Math.floor(gridWrap.clientWidth); if (s && s !== size) { size = s; draw(); } }).observe(gridWrap);
  let hover = null;
  function draw() {
    if (!size) return;
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(size * dpr)) { canvas.width = Math.round(size * dpr); canvas.height = canvas.width; }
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
        if (other) {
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
    if (e.button === 2 || e.altKey) { openClass = k; drawCombos(); draw(); return; }
    if (e.button !== 0) return;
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
    if (k !== hover) { hover = k; if (!dragging) draw(); }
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
    else if (e.key === 'Enter') { openClass = k; drawCombos(); draw(); e.preventDefault(); return; }
    else return;
    e.preventDefault();
    hover = cellClass(i, j);
    draw();
  });

  /** Keys the page passes on (when no text field has focus). */
  function onKey(e) {
    const mod = e.metaKey || e.ctrlKey;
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
  const off = bus.on('themechange', draw);
  window.addEventListener('themechange', draw);

  return {
    el, onKey,
    get: () => w.slice(),
    classes: () => classMeans(w),
    set: (x) => apply(() => toCombos(x)),
    dispose: () => { off(); window.removeEventListener('themechange', draw); },
  };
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
export async function openRangeEditor({ title = 'Edit range', initial = null } = {}) {
  const ed = createRangeEditor({ initial });
  const keys = (e) => { if (ed.onKey(e)) e.preventDefault(); };
  document.addEventListener('keydown', keys, true);
  const ok = await dialog({ title, body: ed.el, width: 1080, buttons: [['Cancel', null], ['Use this range', true, 'primary']] });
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
      h('span', { class: 'small muted' }, 'Drag to paint · right-click a hand for its combos · text and grid stay in sync')),
    ed.el));
  if (fromHash) parseRangeFull(fromHash).then((p) => ed.set(p.combos || p.classes)).catch((e) => toast(e.message, 'error'));
  return { el, onKey: ed.onKey, dispose: ed.dispose };
}
