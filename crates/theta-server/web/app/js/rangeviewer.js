// theta app: the range viewer. A 13x13 grid on a canvas with mixed strategies drawn as
// proportional splits (most aggressive action on the left, fold on the right), the height of a
// cell by the hand's weight (reach), an action legend that isolates actions, a per-combo panel
// for the hovered or selected hand, copy as text (Pio, GTO Wizard, HRC) and paste.
// The colour blocks of a combo card have a formatted tip (action, hand, frequency, weight, EV), after
// GTOpen 1.48.5's hand cards (github.com/MatthewPDingle/GTOpen, Apache-2.0; reimplemented).
//
//   const rv = createRangeViewer({ title, compact, onSelect, onImport })
//   rv.el            toolbar + grid + legend (place it)
//   rv.detailEl      the hand panel (place it anywhere; the viewer fills it)
//   rv.set({ actions, cells, combos, unit })
//       actions: decorated actions (actions.js) in display order; each has .index into cell.s
//       cells:   169 entries (class index) of { w, s: [freq per action index], ev, eq, eqr, chip, aev: [ev per action index] } or null
//                (eq: equity 0..1, eqr: equity realisation 1 = 100%, chip: chip EV under a payout model; all from the API)
//       combos:  optional Map(className -> [{ hand, w, s, ev, eq, eqr, aev }]) for suit-level data
//       eqrNote: optional text: why EQR is blank or how it is taken (e.g. from chip EV under ICM)
//       EQR is shown only where the view has it (some cell's eqr is a number): no EQR option, tooltip
//       part or "–" in a view where it is not defined at all (preflop by default, ICM without chip EV);
//       inside a view that has it, a hand without one (EQ 0) shows "–".
//       detailExtra: optional (classIndex) -> element added to the hand panel under its head (e.g. the
//                other player's numbers for the same class)
//       unit:    'bb' | '$' | 'chips' | '%' (EV unit label)
//       evModes: optional [{ id, label, value(cell) -> number | null, note }]: more displays drawn as
//                diverging EV heat (the preflop page's EV vs fold / EV vs best)
//       evUnits: optional [{ id, label, symbol, title, native, value(cell or combo) -> number | null, map(ev) -> number }]:
//                the EV units of the view (under ICM: chip EV bb, CSTE, CSTE % of pot, $EV, TEQ; postflop.js); a select
//                next to the display picks one (kept in the store), the first is the default. A unit converts every EV
//                the viewer shows: cells and combos by `value`, action EVs by `map` (none: left out); `native` keeps
//                the data's own EVs. One unit or none: no select.
//       continuation: true adds the Continuation display (every action but the fold, how often and how)
//       aevBest per cell (optional): EV of each action minus the best other action ("vs best" column)
//   rv.setRange(weights169, { label }) a plain range (one colour), e.g. a player's range at a node
//   rv.isolated()    the action indexes shown alone (legend / 1-9); onIsolate(indexes) on a change
//   onUnit(unit) after the EV unit select changes (the unit now shown)
//   onContextMenu(classIndex, event) right-click or Shift+F10 / the menu key on a hand
//
// Keyboard (grid focused): arrows move, Enter selects, Esc clears, 1-9 isolate an action, 0 shows all,
// h toggles height by weight, e toggles each hand's EV in the bottom-right corner of its cell (Strategy display,
// cells of 30 px or more, never in compact grids), c copies the range.

import { amountUnit } from './simsmodel.js';
import { decorate } from './actions.js';
import { CLASS_NAMES, CLASS_INDEX, cellClass, cellOf, combosIn, combosOf, canonCombo, rangeText, rangeCombos, classMeans } from './range.js';
import { h, clear, fmt, icon, ICONS, copyText, dialog, toast, store, kv } from './ui.js';
import { run } from './api.js';
import { actionTotals } from './handcells.js';
import { hatch } from './hatch.js';
import { NOT_SOLVED_HAND } from './rarespots.js';
import { fitGrid } from './fit.js';
import { canvasNumber } from './gridnumber.js';

const RANGE_ACTION = decorate([{ kind: 'call', label: 'In range' }])[0];

function cssVar(el, name) {
  return getComputedStyle(el).getPropertyValue(name).trim();
}

export function createRangeViewer({ title = '', compact = false, onSelect, onHover, onImport, showDetail = true, onContextMenu, onIsolate, onUnit } = {}) {
  let hoverCb = onHover;
  const canvas = h('canvas', { class: 'rv-canvas', tabindex: 0, role: 'img', 'aria-roledescription': 'hand grid' });
  const live = h('div', { class: 'sr-only', 'aria-live': 'polite' });
  const titleEl = h('span', { class: 'rv-title' }, title);
  const statsEl = h('span', { class: 'rv-stats' });
  const tools = h('div', { class: 'rv-tools' });
  const head = h('div', { class: 'rv-head' }, h('div', { class: 'rv-name' }, titleEl, statsEl), tools);
  const legendEl = h('div', { class: 'rv-legend', role: 'group', 'aria-label': 'Actions' });
  const wrap = h('div', { class: 'rv-gridwrap' }, canvas);
  const el = h('section', { class: `rv${compact ? ' rv-compact' : ''}` }, head, wrap, legendEl, live);
  const detailEl = h('div', { class: 'rv-detail' });

  let data = { actions: [], cells: new Array(169).fill(null), combos: null, unit: 'bb' };
  let isolated = new Set(); // action indexes shown alone
  // Cell height: 'range' (the hand's weight), 'normalized' (weight over the grid's largest, so a thin
  // range still reads), 'full' (every cell full height).
  let heightMode = store.get('rv.heightMode', store.get('rv.height', true) ? 'range' : 'full');
  let heightByWeight = heightMode !== 'full';
  let maxWeight = 1;
  let display = 'strategy'; // strategy | ev | eq | eqr
  let evInCells = store.get('rv.evcells', true);
  const EV_CELL_MIN = 30; // px: below this an EV in its smallest type has no room under the hand's name
  let cursor = null; // keyboard/mouse hover class index
  let selected = null;
  let size = 0;

  // ---------- tools ----------
  const displaySel = h('select', { class: 'rv-display', 'aria-label': 'Grid shows' });
  displaySel.addEventListener('change', () => { display = displaySel.value; fillUnits(); draw(); });
  const HEIGHT_LABEL = { range: 'Weight', normalized: 'Normalized', full: 'Full' };
  const heightBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Cell height (H): the hand\'s weight in the range, its weight relative to the heaviest hand, or full', 'aria-pressed': String(heightByWeight) }, HEIGHT_LABEL[heightMode] || 'Weight');
  heightBtn.addEventListener('click', () => toggleHeight());
  const copyBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Copy the range as text (C)' }, icon(ICONS.copy), h('span', null, 'Copy'));
  copyBtn.addEventListener('click', () => copyMenu(copyBtn));
  const evBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Each hand\'s EV in the corner of its cell (E); shown when the cells are big enough', 'aria-pressed': String(evInCells) }, 'EV in cells');
  evBtn.addEventListener('click', () => toggleEvCells());
  // EV unit (data.evUnits): kept across views; the data as given to set(), before the conversion.
  let evUnitId = store.get('rv.evunit', null);
  let given = null;
  let shownUnit = null; // the unit the view shows (one of data.evUnits), null without units
  const unitSel = h('select', { class: 'rv-display', 'aria-label': 'EV unit' });
  unitSel.hidden = true;
  unitSel.addEventListener('change', () => {
    // Off (Strategy display only): no EV in the cells, as the E key does.
    const off = unitSel.value === 'off';
    if (evInCells === off) toggleEvCells();
    if (off) return;
    evUnitId = unitSel.value;
    store.set('rv.evunit', evUnitId);
    if (given) set(given);
    onUnit?.(shownUnit);
  });
  tools.append(displaySel, unitSel, heightBtn, evBtn, copyBtn);
  function toggleEvCells() {
    evInCells = !evInCells;
    store.set('rv.evcells', evInCells);
    evBtn.setAttribute('aria-pressed', String(evInCells));
    fillUnits();
    draw();
  }
  if (onImport) {
    const pasteBtn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Paste or import a range' }, icon(ICONS.paste), h('span', null, 'Paste'));
    pasteBtn.addEventListener('click', () => importDialog());
    tools.append(pasteBtn);
  }

  function toggleHeight() {
    heightMode = heightMode === 'range' ? 'normalized' : heightMode === 'normalized' ? 'full' : 'range';
    heightByWeight = heightMode !== 'full';
    store.set('rv.heightMode', heightMode);
    store.set('rv.height', heightByWeight);
    heightBtn.setAttribute('aria-pressed', String(heightByWeight));
    heightBtn.textContent = HEIGHT_LABEL[heightMode];
    draw();
  }
  /** A weight as the cell's height share under the height mode. */
  const heightShare = (w) => (heightMode === 'normalized' ? Math.min(1, w / maxWeight) : Math.min(1, w));

  /** Whether this view has EQR at all (else every EQR part is left out, not shown as "–"). */
  const viewHasEqr = () => data.cells.some((c) => c && c.eqr != null);

  function updateDisplayOptions() {
    const hasEv = data.cells.some((c) => c && c.ev != null);
    const hasEq = data.cells.some((c) => c && c.eq != null);
    const hasEqr = viewHasEqr();
    const opts = [['strategy', data.actions.length > 1 || data.plain ? (data.plain ? 'Range' : 'Strategy') : 'Range']];
    // Each cell split into its combos (4 suited, 6 pairs, 12 offsuit), each drawn with its own strategy.
    if (!data.plain && !compact) opts.push(['combos', 'Combos'], ['columns', 'Combo columns']);
    if (hasEv) opts.push(['ev', 'EV']);
    if (hasEq) opts.push(['eq', 'Equity']);
    if (hasEqr) opts.push(['eqr', 'EQR']);
    if (data.continuation && !data.plain) opts.push(['continue', 'Continuation']);
    for (const m of data.evModes || []) if (data.cells.some((c) => c && m.value(c) != null)) opts.push([m.id, m.label]);
    if (!opts.some(([v]) => v === display)) display = 'strategy';
    clear(displaySel, opts.map(([v, t]) => h('option', { value: v, selected: v === display }, t)));
    displaySel.hidden = opts.length < 2;
    evBtn.hidden = compact || !hasEv || !!data.plain;
    fillUnits();
  }

  /** The EV unit select (data.evUnits): the units, after Off on the Strategy display (the EV in the cells'
   *  corners, which the EV in cells button toggles in views without units). */
  function fillUnits() {
    const us = (given?.evUnits || []).filter(Boolean);
    if (us.length < 2 || !shownUnit || data.plain) { unitSel.hidden = true; return; }
    const strat = display === 'strategy';
    const opts = (strat ? [{ id: 'off', label: 'Off', title: 'No EV in the cells' }] : []).concat(us);
    const cur = strat && !evInCells ? 'off' : shownUnit.id;
    clear(unitSel, opts.map((x) => h('option', { value: x.id, selected: x.id === cur, title: x.title || '' }, x.label)));
    unitSel.title = opts.find((x) => x.id === cur)?.title || '';
    unitSel.hidden = false;
    evBtn.hidden = true;
  }

  // ---------- data ----------
  /** `d` in the chosen EV unit (data.evUnits); the unit select is filled here. */
  function inUnit(d) {
    const us = (d.evUnits || []).filter(Boolean);
    shownUnit = null;
    if (us.length < 2) return d;
    const u = us.find((x) => x.id === evUnitId) || us[0];
    shownUnit = u;
    if (u.native) return { ...d, unit: u.symbol ?? d.unit };
    const num = (x) => (x != null && Number.isFinite(x) ? x : null);
    const map = (x) => (u.map && num(x) != null ? u.map(x) : null);
    const conv = (c) => (c ? { ...c, ev: num(u.value(c)), aev: c.aev && u.map ? c.aev.map(map) : undefined, dealt: c.dealt && u.map ? { w: c.dealt.w, ev: c.dealt.ev.map(map) } : undefined, aevBest: undefined } : c);
    const combos = d.combos ? new Map([...d.combos].map(([k, list]) => [k, list.map(conv)])) : d.combos;
    return { ...d, unit: u.symbol, cells: d.cells.map(conv), combos, actions: d.actions.map((a) => ({ ...a, ev: map(a.ev) ?? undefined })) };
  }

  function set(next) {
    given = next;
    data = inUnit({ actions: [], cells: new Array(169).fill(null), combos: null, unit: 'bb', ...next });
    data.plain = false;
    // Keep isolation only if the actions are the same.
    const sig = data.actions.map((a) => a.label).join('|');
    if (sig !== el.dataset.sig) isolated = new Set();
    el.dataset.sig = sig;
    updateDisplayOptions();
    legend();
    stats();
    draw();
    detail();
  }

  function setRange(weights, { label = 'In range', color } = {}) {
    const a = { ...RANGE_ACTION, label, index: 0, color: color || RANGE_ACTION.color };
    const cells = Array.from({ length: 169 }, (_, k) => (weights[k] > 0 ? { w: weights[k], s: [1] } : null));
    data = { actions: [a], cells, combos: null, unit: 'bb', plain: true };
    given = null;
    shownUnit = null;
    unitSel.hidden = true;
    isolated = new Set();
    updateDisplayOptions();
    legend();
    stats();
    draw();
    detail();
  }

  const weightOf = (k) => data.cells[k]?.w ?? 0;
  const freqOf = (k, a) => data.cells[k]?.s?.[a.index] ?? 0;

  function stats() {
    let combos = 0;
    for (let k = 0; k < 169; k++) combos += weightOf(k) * combosIn(k);
    statsEl.textContent = combos > 0 ? `${fmt.combos(combos)} combos, ${fmt.pct1(combos / 1326)} of hands` : 'empty';
  }

  // ---------- legend ----------
  function legend() {
    clear(legendEl);
    if (data.plain || !data.actions.length) return;
    const { total, per } = actionTotals(data.actions, data.cells);
    data.actions.forEach((a, i) => {
      const share = total > 0 ? per[i].combos / total : (a.frequency ?? 0);
      const ev = a.ev ?? per[i].ev;
      const on = isolated.has(a.index);
      const row = h('button', {
        type: 'button', class: `rv-act${on ? ' on' : ''}${isolated.size && !on ? ' dim' : ''}`, 'aria-pressed': String(on),
        title: `Show only ${a.label} (${i + 1}); again to show all`,
      },
      h('span', { class: 'sw', style: { background: a.color } }),
      h('span', { class: 'rv-act-l' }, a.label),
      h('span', { class: 'rv-act-f num' }, fmt.pct1(a.frequency ?? share)),
      compact ? null : h('span', { class: 'rv-act-c num' }, fmt.combos(per[i].combos)),
      compact ? null : h('span', { class: 'rv-act-e num' }, ev == null ? '' : fmt.signed(ev, 2)),
      h('span', { class: 'rv-act-bar', style: { '--w': `${Math.round((a.frequency ?? share) * 100)}%`, '--c': a.color } }));
      row.addEventListener('click', () => toggleIsolate(a.index));
      legendEl.append(row);
    });
    if (!compact) {
      // The EV column as wide as its longest number.
      legendEl.style.setProperty('--rv-ev', `${Math.max(...[...legendEl.querySelectorAll('.rv-act-e')].map((x) => x.textContent.length))}ch`);
      legendEl.prepend(h('div', { class: 'rv-act rv-act-head', 'aria-hidden': 'true' }, h('span'), h('span', { class: 'rv-act-l' }, 'Action'), h('span', { class: 'num' }, 'Freq'), h('span', { class: 'num' }, 'Combos'), h('span', { class: 'num' }, `EV${data.unit ? ` (${data.unit})` : ''}`)));
    }
  }

  function toggleIsolate(index) {
    if (isolated.has(index)) isolated.delete(index);
    else isolated.add(index);
    if (isolated.size === data.actions.length) isolated.clear();
    legend();
    draw();
    onIsolate?.([...isolated]);
  }

  // ---------- drawing ----------
  const ro = new ResizeObserver(() => resize());
  ro.observe(wrap);
  // The grid never runs past the window's bottom edge (fit.js). Where the viewer is wide enough for a grid of that
  // size and the legend beside it, the legend goes to the right of the grid instead of under it.
  let fitSide = 0;
  const LEGEND_W = 300;
  function placeLegend() {
    if (compact || !fitSide) return;
    const side = Math.min(640, fitSide);
    const wide = el.clientWidth - side >= LEGEND_W + 16;
    el.classList.toggle('rv-wide', wide);
    el.style.setProperty('--rv-side', `${side}px`);
  }
  fitGrid(wrap, { onFit: (side) => { fitSide = side; placeLegend(); } });
  new ResizeObserver(() => placeLegend()).observe(el);

  function resize() {
    fitGrid(wrap); // back on the page: measure again
    const w = Math.floor(wrap.clientWidth);
    if (!w || w === size) return;
    size = w;
    draw();
  }

  function evColor(v, lo, hi, empty) {
    // Diverging around 0: below orange-brown, above teal; neutral at 0.
    if (v == null || !Number.isFinite(v)) return empty;
    const t = v >= 0 ? Math.min(1, v / (hi || 1)) : Math.min(1, v / (lo || -1));
    const neutral = [236, 236, 232];
    const to = v >= 0 ? [42, 140, 128] : [196, 112, 64];
    const mix = neutral.map((n, i) => Math.round(n + (to[i] - n) * Math.sqrt(t)));
    return `rgb(${mix.join(',')})`;
  }

  const evMode = () => (data.evModes || []).find((m) => m.id === display) || null;
  /** The number a heat display draws for a cell (EV, equity over 50%, or an EV mode's value). */
  function heatOf(c) {
    if (!c) return null;
    if (display === 'ev') return c.ev;
    if (display === 'eq') return c.eq != null ? c.eq - 0.5 : null;
    // EQR around 100%, drawn from 0% to 200% (beyond that the colour stays at its end).
    if (display === 'eqr') return c.eqr != null && Number.isFinite(c.eqr) ? Math.max(-1, Math.min(1, c.eqr - 1)) : null;
    const m = evMode();
    return m ? m.value(c) : null;
  }
  const isHeat = () => display === 'ev' || display === 'eq' || display === 'eqr' || !!evMode();

  function draw() {
    if (!size) return;
    const dpr = window.devicePixelRatio || 1;
    const px = Math.round(size * dpr);
    // Both sides: a new canvas is 300 x 150, so a 300 px grid at 1x would keep a half-height buffer.
    if (canvas.width !== px || canvas.height !== px) { canvas.width = px; canvas.height = px; }
    canvas.style.height = `${size}px`;
    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const gap = 1;
    const cell = (size - gap * 12) / 13;
    const bg = cssVar(el, '--rv-gap') || '#ddd';
    const empty = cssVar(el, '--rv-empty') || '#eee';
    const text = cssVar(el, '--text') || '#111';
    const muted = cssVar(el, '--text-3') || '#888';
    const accent = cssVar(el, '--accent') || '#2463d6';
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, size, size);
    const fontPx = Math.max(8, Math.min(13, cell * (compact ? 0.3 : 0.27)));
    const smallPx = Math.max(7, fontPx * 0.78);
    ctx.textBaseline = 'top';

    maxWeight = 1e-9;
    for (const c of data.cells) if (c && c.w > maxWeight) maxWeight = c.w;
    if (data.combos) for (const list of data.combos.values()) for (const x of list) if (x.w > maxWeight) maxWeight = x.w;
    let lo = 0;
    let hi = 0;
    if (isHeat()) {
      for (const c of data.cells) {
        const v = heatOf(c);
        if (v == null || !(c.w > 0)) continue;
        lo = Math.min(lo, v);
        hi = Math.max(hi, v);
      }
    }

    for (let i = 0; i < 13; i++) {
      for (let j = 0; j < 13; j++) {
        const k = cellClass(i, j);
        const x = j * (cell + gap);
        const y = i * (cell + gap);
        const c = data.cells[k];
        const w = c?.w ?? 0;
        ctx.fillStyle = empty;
        ctx.fillRect(x, y, cell, cell);
        let topInk = w > 0 ? text : muted;
        if (c?.unsolved && w > 0) {
          hatch(ctx, x, y, cell, cssVar(el, '--line-strong') || '#bbb');
        } else if (w > 0) {
          const ht = heightByWeight ? Math.max(1.5, cell * heightShare(w)) : cell;
          const y0 = y + cell - ht;
          if (display === 'combos' || display === 'columns') {
            drawCombos(ctx, k, x, y, cell, c, empty, display === 'columns');
            topInk = text;
          } else if (display === 'strategy' || display === 'continue') {
            let xx = x;
            let firstColor = null;
            for (const a of data.actions) {
              if (display === 'continue' && a.kind === 'fold') continue;
              const f = c.s?.[a.index] ?? 0;
              if (f <= 0) continue;
              const ww = cell * f;
              if (!isolated.size || isolated.has(a.index)) {
                ctx.fillStyle = a.color;
                ctx.fillRect(xx, y0, Math.min(ww + 0.5, x + cell - xx), ht);
                firstColor ??= a;
              }
              xx += ww;
            }
            // The label sits at the top of the cell: use the fill's ink only where the fill reaches it.
            if (firstColor && y0 <= y + 3 + fontPx * 0.5) topInk = firstColor.ink;
          } else {
            const v = heatOf(c);
            ctx.fillStyle = evColor(v, lo, hi, empty);
            ctx.fillRect(x, y0, cell, ht);
            if (y0 <= y + 3 + fontPx * 0.5) topInk = '#16181b';
          }
        }
        ctx.font = `600 ${fontPx}px ${cssVar(el, '--font') || 'system-ui'}`;
        if ((display === 'combos' || display === 'columns') && w > 0) {
          // The label on a chip: the sub-cells below it have many colours.
          const tw = ctx.measureText(CLASS_NAMES[k]).width;
          ctx.globalAlpha = 0.8;
          ctx.fillStyle = cssVar(el, '--surface') || '#fff';
          ctx.fillRect(x + 1, y + 1, tw + 4, fontPx + 3);
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = topInk;
        ctx.fillText(CLASS_NAMES[k], x + 3, y + 3);
        if (!compact && w > 0 && !c.unsolved && cell >= EV_CELL_MIN) {
          let v = null;
          let ev = null; // an amount, written to fit the cell (gridnumber.js)
          if (display === 'ev' && c.ev != null) ev = c.ev;
          else if (display === 'eq' && c.eq != null) v = fmt.pct(c.eq);
          else if (display === 'eqr' && c.eqr != null) v = fmt.pct(c.eqr);
          else if (evMode() && heatOf(c) != null) ev = heatOf(c);
          else if (display === 'continue') {
            let f = 0;
            for (const a of data.actions) if (a.kind !== 'fold') f += c.s?.[a.index] ?? 0;
            v = f > 0.0005 ? fmt.pct(f) : null;
          }
          else if (display === 'strategy' && isolated.size && !data.plain) {
            let f = 0;
            for (const idx of isolated) f += c.s?.[idx] ?? 0;
            v = fmt.pct(f);
          }
          let leftW = 0;
          if (v || ev != null) {
            const font = cssVar(el, '--font') || 'system-ui';
            ctx.font = `500 ${smallPx}px ${font}`;
            ctx.fillStyle = heightByWeight && w < 0.45 ? text : '#16181b';
            if (display === 'strategy') ctx.fillStyle = text;
            ctx.textBaseline = 'bottom';
            if (ev != null) ctx.fillText(canvasNumber(ctx, ev, cell - 5, { px: smallPx, font, d: Math.abs(ev) < 10 ? 2 : 1 }), x + 3, y + cell - 2);
            else { ctx.fillText(v, x + 3, y + cell - 2); leftW = ctx.measureText(v).width + 3; }
            ctx.textBaseline = 'top';
          }
          // The hand's EV in the bottom-right corner (Strategy display, cells of EV_CELL_MIN and more), on a
          // translucent chip of the page colour so it reads on any action fill.
          if (display === 'strategy' && evInCells && !data.plain && cell >= EV_CELL_MIN && c.ev != null && Number.isFinite(c.ev)) {
            const t = canvasNumber(ctx, c.ev, cell - 10 - leftW, { px: smallPx, font: cssVar(el, '--font') || 'system-ui', d: Math.abs(c.ev) < 10 ? 2 : 1 });
            ctx.textAlign = 'right';
            ctx.textBaseline = 'bottom';
            const tw = ctx.measureText(t).width;
            if (t) {
              const ch = smallPx + 2;
              ctx.globalAlpha = 0.78;
              ctx.fillStyle = cssVar(el, '--surface') || '#fff';
              ctx.fillRect(x + cell - 3 - tw - 2, y + cell - 2 - ch + 1, tw + 4, ch);
              ctx.globalAlpha = 1;
              ctx.fillStyle = text;
              ctx.fillText(t, x + cell - 3, y + cell - 2);
            }
            ctx.textAlign = 'left';
            ctx.textBaseline = 'top';
          }
        }
      }
    }
    // Selection and cursor outlines.
    const outline = (k, color, width) => {
      const { i, j } = cellOf(k);
      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      ctx.strokeRect(j * (cell + gap) + width / 2, i * (cell + gap) + width / 2, cell - width, cell - width);
    };
    if (selected != null) outline(selected, accent, 2);
    if (cursor != null && cursor !== selected) outline(cursor, text, 1.5);
  }

  /** A cell in Combos display: one sub-cell per combo (2x2 suited, 3x2 pairs, 4x3 offsuit), each split
   * by its own strategy, its height by the combo's weight (H); combos not in the range stay empty.
   * Without suit-level data (preflop) every combo shows the class's strategy. */
  function drawCombos(ctx, k, x, y, cell, c, empty, columns = false) {
    const list = combosOf(k);
    // Columns: one vertical bar per combo, its height by weight, its actions stacked (most
    // aggressive on top), so suits read left to right.
    const [cols, rows] = columns ? [list.length, 1] : list.length === 4 ? [2, 2] : list.length === 6 ? [3, 2] : [4, 3];
    const per = data.combos?.get(CLASS_NAMES[k]);
    const byHand = per ? new Map(per.map((x2) => [canonCombo(x2.hand), x2])) : null;
    const g = 1;
    const sw = (cell - g * (cols - 1)) / cols;
    const sh = (cell - g * (rows - 1)) / rows;
    ctx.fillStyle = cssVar(el, '--rv-gap') || '#ddd';
    ctx.fillRect(x, y, cell, cell);
    list.forEach((hand, n) => {
      const sx = x + (n % cols) * (sw + g);
      const sy = y + Math.floor(n / cols) * (sh + g);
      ctx.fillStyle = empty;
      ctx.fillRect(sx, sy, sw, sh);
      const it = byHand ? byHand.get(hand) : { w: c.w, s: c.s };
      if (!it || !(it.w > 0)) return;
      if (it.unsolved) { hatch(ctx, sx, sy, Math.max(sw, sh), cssVar(el, '--line-strong') || '#bbb', 4); return; }
      const ht = heightByWeight ? Math.max(1, sh * heightShare(it.w)) : sh;
      if (columns) {
        let yy = sy + sh - ht;
        for (const a of data.actions) {
          const f = it.s?.[a.index] ?? 0;
          if (f <= 0) continue;
          if (!isolated.size || isolated.has(a.index)) {
            ctx.fillStyle = a.color;
            ctx.fillRect(sx, yy, sw, Math.min(ht * f + 0.5, sy + sh - yy));
          }
          yy += ht * f;
        }
        return;
      }
      let xx = sx;
      for (const a of data.actions) {
        const f = it.s?.[a.index] ?? 0;
        if (f <= 0) continue;
        if (!isolated.size || isolated.has(a.index)) {
          ctx.fillStyle = a.color;
          ctx.fillRect(xx, sy + sh - ht, Math.min(sw * f + 0.5, sx + sw - xx), ht);
        }
        xx += sw * f;
      }
    });
  }

  // ---------- pointer and keyboard ----------
  function classAt(ev) {
    const r = canvas.getBoundingClientRect();
    const cell = r.width / 13;
    const j = Math.floor((ev.clientX - r.left) / cell);
    const i = Math.floor((ev.clientY - r.top) / cell);
    if (i < 0 || j < 0 || i > 12 || j > 12) return null;
    return cellClass(i, j);
  }
  canvas.addEventListener('mousemove', (e) => {
    const k = classAt(e);
    if (k !== cursor) { cursor = k; draw(); detail(); hoverCb?.(k); }
  });
  canvas.addEventListener('mouseleave', () => { cursor = null; draw(); detail(); hoverCb?.(null); });
  canvas.addEventListener('click', (e) => {
    const k = classAt(e);
    select(k === selected ? null : k);
  });
  canvas.addEventListener('contextmenu', (e) => {
    if (!onContextMenu) return;
    const k = classAt(e);
    if (k == null) return;
    e.preventDefault();
    onContextMenu(k, e);
  });
  canvas.addEventListener('focus', () => { if (cursor == null) { cursor = selected ?? 168; draw(); detail(); announce(); } });
  canvas.addEventListener('keydown', (e) => {
    if (onContextMenu && ((e.key === 'F10' && e.shiftKey) || e.key === 'ContextMenu')) {
      const k = cursor ?? selected ?? 168;
      const { i, j } = cellOf(k);
      const r = canvas.getBoundingClientRect();
      const cw = r.width / 13;
      e.preventDefault();
      e.stopPropagation();
      onContextMenu(k, { clientX: r.left + (j + 0.5) * cw, clientY: r.top + (i + 0.5) * cw });
      return;
    }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const k = cursor ?? selected ?? 168;
    let { i, j } = cellOf(k);
    const key = e.key;
    if (key === 'ArrowUp') i = Math.max(0, i - 1);
    else if (key === 'ArrowDown') i = Math.min(12, i + 1);
    else if (key === 'ArrowLeft') j = Math.max(0, j - 1);
    else if (key === 'ArrowRight') j = Math.min(12, j + 1);
    else if (key === 'Enter' || key === ' ') { select(k === selected ? null : k); e.preventDefault(); return; }
    else if (key === 'Escape') { if (selected != null || isolated.size) { select(null); isolated.clear(); legend(); draw(); e.preventDefault(); e.stopPropagation(); } return; }
    else if (/^[1-9]$/.test(key)) { const a = data.actions[Number(key) - 1]; if (a && !data.plain) toggleIsolate(a.index); e.preventDefault(); return; }
    else if (key === '0') { isolated.clear(); legend(); draw(); e.preventDefault(); return; }
    else if (key === 'h') { toggleHeight(); e.preventDefault(); return; }
    else if (key === 'e' && !compact) { toggleEvCells(); e.preventDefault(); return; }
    else if (key === 'c') { copyMenu(copyBtn); e.preventDefault(); return; }
    else return;
    e.preventDefault();
    cursor = cellClass(i, j);
    draw();
    detail();
    announce();
    hoverCb?.(cursor);
  });

  function select(k) {
    selected = k;
    draw();
    detail();
    onSelect?.(k);
  }

  function describe(k) {
    const c = data.cells[k];
    if (!c || !(c.w > 0)) return `${CLASS_NAMES[k]}: not in range`;
    if (c.unsolved) return `${CLASS_NAMES[k]}: not solved`;
    const parts = data.actions.filter((a) => (c.s?.[a.index] ?? 0) > 0.0005).map((a) => `${a.label} ${fmt.pct(c.s[a.index])}`);
    return `${CLASS_NAMES[k]}: weight ${fmt.pct(c.w)}${parts.length && !data.plain ? `, ${parts.join(', ')}` : ''}${c.ev != null ? `, EV ${fmt.num(c.ev, 2)}` : ''}`;
  }
  function announce() { if (cursor != null) live.textContent = describe(cursor); }

  // ---------- the hand panel ----------
  function detail() {
    if (!showDetail) return;
    const k = cursor ?? selected;
    if (k == null) {
      clear(detailEl, h('div', { class: 'rv-detail-empty' },
        h('p', null, 'Hover a hand to see its combos.'),
        h('p', { class: 'muted' }, 'Click to pin it. Arrow keys move, 1–9 show one action, H switches cell height.')));
      return;
    }
    const c = data.cells[k];
    const name = CLASS_NAMES[k];
    const n = combosIn(k);
    const head = h('div', { class: 'hd-head' },
      h('span', { class: 'hd-name' }, name),
      h('span', { class: 'hd-sub' }, c && c.w > 0 ? `${fmt.combos(c.w * n)} of ${n} combos` : `${n} combos, not in range`),
      c?.ev != null ? h('span', { class: 'hd-ev num' }, `EV ${fmt.signed(c.ev, 2)}${data.unit ? ` ${data.unit}` : ''}`) : null,
      k === selected ? h('span', { class: 'pill' }, 'pinned') : null);
    const eqLine = c && c.w > 0 ? eqrLine(c) : null;
    const extra = data.detailExtra?.(k) || null;
    const rows = [];
    const vsBest = !!c?.aevBest;
    if (c && c.w > 0 && c.unsolved) rows.push(h('tr', null, h('td', null, `${NOT_SOLVED_HAND}.`)));
    else if (c && c.w > 0 && !data.plain) {
      for (const a of data.actions) {
        const f = c.s?.[a.index] ?? 0;
        const ev = c.aev?.[a.index];
        const vb = c.aevBest?.[a.index];
        rows.push(h('tr', { class: f < 0.0005 ? 'zero' : null },
          h('td', null, h('span', { class: 'sw', style: { background: a.color } }), a.label),
          h('td', { class: 'num' }, fmt.pct1(f)),
          h('td', { class: 'num' }, ev == null ? '–' : fmt.signed(ev, 2)),
          vsBest ? h('td', { class: 'num', title: 'EV minus the best other action' }, vb == null ? '–' : fmt.signed(vb, 2)) : null));
      }
    }
    const table = c?.unsolved && rows.length ? h('table', { class: 'tbl' }, h('tbody', null, rows)) : rows.length ? h('table', { class: 'tbl hd-acts' }, h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', { class: 'num' }, 'Freq'), h('th', { class: 'num' }, data.evHead || 'EV'), vsBest ? h('th', { class: 'num' }, 'vs best') : null)), h('tbody', null, rows)) : null;

    // Combos: suit-level data when there is some, else the class's values on each combo.
    const perCombo = data.combos?.get(name);
    const byHand = new Map((perCombo || []).map((x) => [canonCombo(x.hand), x]));
    const combos = combosOf(k).map((hand) => {
      const x = perCombo ? byHand.get(hand) : c && c.w > 0 ? { w: c.w, s: c.s, ev: c.ev } : null;
      const bar = h('span', { class: 'cb-bar' });
      if (x && x.w > 0) {
        for (const a of data.actions) {
          const f = x.s?.[a.index] ?? 0;
          if (f > 0) {
            const seg = h('span', { style: { width: `${f * 100}%`, background: a.color } });
            seg.addEventListener('mouseenter', () => showBlockTip(seg, hand, a, f, x));
            seg.addEventListener('mouseleave', hideBlockTip);
            bar.append(seg);
          }
        }
      }
      return h('div', { class: `cb${x && x.w > 0 ? '' : ' out'}`, title: x && x.w > 0 ? comboTitle(hand, x) : `${hand}: not in range` },
        cardsText(hand), bar,
        h('span', { class: 'cb-v num' }, x && x.w > 0 ? fmt.pct(x.w) : '–'),
        h('span', { class: 'cb-e num' }, x && x.w > 0 && x.ev != null ? fmt.num(x.ev, 2) : ''));
    });
    hideBlockTip();
    clear(detailEl, head, eqLine, extra, table,
      h('div', { class: 'hd-sec' }, 'Combos', h('span', { class: 'muted' }, perCombo ? ' (weight and EV of each)' : ' (preflop: every combo of a class plays alike)')),
      // An EV of 1,000 and more needs a wide card: two beside each other only where the panel has the room.
      h('div', { class: `cbs cbs-${n}${Math.abs(c?.ev ?? 0) >= 1000 || perCombo?.some((x) => Math.abs(x.ev ?? 0) >= 1000) ? ' cbs-wide' : ''}` }, combos));
  }

  /**
   * The tip on a colour block of a combo card, laid out like the app's other tips (after GTOpen 1.48.5): the
   * action with its colour, the hand, and its frequency, weight and EV in a small table. The card's own title
   * (all actions in one line) stays for the rest of the card.
   */
  var blockTip = null; // eslint-disable-line no-var -- read before this line runs (a redraw during construction)
  function showBlockTip(seg, hand, a, f, x) {
    if (!blockTip) { blockTip = h('div', { class: 'cb-tip', role: 'status' }); document.body.append(blockTip); }
    const rows = [['Frequency', fmt.pct1(f)], ['Weight', fmt.pct1(x.w)]];
    const ev = x.aev?.[a.index] ?? null;
    if (ev != null) rows.push([`EV of ${a.label}`, fmt.num(ev, 2)]);
    if (x.ev != null) rows.push(['EV of the hand', fmt.num(x.ev, 2)]);
    if (x.eq != null) rows.push(['EQ', fmt.pct1(x.eq)]);
    clear(blockTip,
      h('div', { class: 'cb-tip-h' }, h('span', { class: 'sw', style: { background: a.color } }), h('b', null, a.label), ' ', cardsText(hand)),
      h('table', null, h('tbody', null, rows.map(([k, v]) => h('tr', null, h('td', { class: 'muted' }, k), h('td', { class: 'num' }, v))))));
    const rc = seg.getBoundingClientRect();
    blockTip.hidden = false;
    const w = blockTip.offsetWidth || 170;
    blockTip.style.left = `${Math.max(8, Math.min(window.innerWidth - w - 8, rc.left + rc.width / 2 - w / 2))}px`;
    blockTip.style.top = `${rc.bottom + 6}px`;
  }
  function hideBlockTip() { if (blockTip) blockTip.hidden = true; }

  function comboTitle(hand, x) {
    const parts = data.actions.filter((a) => (x.s?.[a.index] ?? 0) > 0.0005).map((a) => `${a.label} ${fmt.pct1(x.s[a.index])}`);
    return `${hand}: weight ${fmt.pct1(x.w)}${parts.length ? `; ${parts.join(', ')}` : ''}${x.ev != null ? `; EV ${fmt.num(x.ev, 2)}` : ''}${x.eq != null ? `; EQ ${fmt.pct1(x.eq)}` : ''}${x.eqr != null ? `; EQR ${fmt.pct(x.eqr)}` : viewHasEqr() ? '; EQR –' : ''}`;
  }

  /** EQ and EQR of a cell (and its chip EV under a payout model), as the API gives them. */
  function eqrLine(c) {
    const withEqr = viewHasEqr();
    if (c.eq == null && !(withEqr && c.eqr != null) && c.chip == null) return null;
    const tip = `EQ: equity against the other range here (share of the pot at a check-down).${withEqr ? ' EQR: EV as a share of the pot / (EQ x P), P the pot as GTO Wizard counts it (facing a bet, without the bet still to call); 100% realises exactly its equity.' : ''}`;
    return h('div', { class: 'hd-eq small', title: data.eqrNote && withEqr ? `${tip} ${data.eqrNote}` : tip },
      kv(...[c.chip != null ? h('span', { class: 'num' }, `chip EV ${fmt.signed(c.chip, 2)} ${amountUnit()}`) : null,
        c.eq != null ? h('span', { class: 'num' }, `EQ ${fmt.pct1(c.eq)}`) : null,
        withEqr ? h('span', { class: 'num' }, `EQR ${c.eqr != null ? fmt.pct(c.eqr) : '–'}`) : null].filter(Boolean)));
  }

  // ---------- copy / paste ----------
  function weightsOf(actionIndexes) {
    const out = new Float64Array(169);
    for (let k = 0; k < 169; k++) {
      const c = data.cells[k];
      if (!c || !(c.w > 0)) continue;
      let f = 1;
      if (actionIndexes) { f = 0; for (const i of actionIndexes) f += c.s?.[i] ?? 0; }
      out[k] = c.w * f;
    }
    return out;
  }

  async function copyAs(weights, format, what) {
    if (rangeCombos(weights) <= 0) { toast('That range is empty.'); return; }
    let textValue = rangeText(weights, format === 'hrc' ? 'pio' : format);
    if (format === 'hrc') {
      try { textValue = (await run('range', { range: textValue })).notation; } catch { /* the Pio text reads in HRC too */ }
    }
    copyText(textValue, `Copied ${what} (${{ pio: 'Pio', gtow: 'GTO Wizard', hrc: 'HRC' }[format]})`);
  }

  let menuEl = null;
  function closeMenu() { menuEl?.remove(); menuEl = null; document.removeEventListener('pointerdown', outside, true); }
  function outside(e) { if (menuEl && !menuEl.contains(e.target)) closeMenu(); }
  function copyMenu(anchor) {
    if (menuEl) { closeMenu(); return; }
    const sources = [['range', 'Whole range', null]];
    if (!data.plain) for (const a of data.actions) sources.push([`a${a.index}`, a.label, [a.index]]);
    if (isolated.size && !data.plain) sources.splice(1, 0, ['iso', 'Shown actions', [...isolated]]);
    const items = [];
    for (const [id, label, idx] of sources) {
      items.push(h('div', { class: 'mn-group' }, label));
      for (const [fmtId, fmtName] of [['pio', 'Pio / plain'], ['gtow', 'GTO Wizard'], ['hrc', 'HRC']]) {
        const b = h('button', { type: 'button', role: 'menuitem', class: 'mn-item' }, fmtName);
        b.addEventListener('click', () => { closeMenu(); copyAs(weightsOf(idx), fmtId, label.toLowerCase()); });
        items.push(b);
      }
    }
    menuEl = h('div', { class: 'mn', role: 'menu' }, items);
    document.body.append(menuEl);
    const r = anchor.getBoundingClientRect();
    menuEl.style.top = `${Math.min(r.bottom + 4, window.innerHeight - menuEl.offsetHeight - 8)}px`;
    menuEl.style.left = `${Math.max(8, r.right - menuEl.offsetWidth)}px`;
    menuEl.querySelector('button')?.focus();
    menuEl.addEventListener('keydown', (e) => {
      const btns = [...menuEl.querySelectorAll('button')];
      const i = btns.indexOf(document.activeElement);
      if (e.key === 'Escape') { closeMenu(); anchor.focus(); }
      else if (e.key === 'ArrowDown') { btns[(i + 1) % btns.length].focus(); e.preventDefault(); }
      else if (e.key === 'ArrowUp') { btns[(i - 1 + btns.length) % btns.length].focus(); e.preventDefault(); }
    });
    setTimeout(() => document.addEventListener('pointerdown', outside, true));
  }

  async function importDialog() {
    const weights = await importRange({ title: `Paste a range${title ? ` for ${title}` : ''}` });
    if (weights) onImport?.(weights);
  }

  return {
    el, detailEl, set, setRange, select,
    /** The EV unit shown (one of set()'s evUnits), or null. */
    evUnit: () => shownUnit,
    get selected() { return selected; },
    /** Hover a hand from outside (a grid shown beside this one); null clears. Does not call onHover. */
    setCursor(k) { if (k === cursor) return; cursor = k; draw(); detail(); },
    /** Replace the hover callback. */
    onHover(fn) { hoverCb = fn; },
    setTitle(t) { titleEl.textContent = t; },
    redraw: draw,
    focus: () => canvas.focus(),
    weights: () => weightsOf(null),
    isolated: () => [...isolated],
    /** Shows only these action indexes (none: all), as the legend does. */
    isolate(indexes) { isolated = new Set(indexes || []); legend(); draw(); onIsolate?.([...isolated]); },
    get display() { return display; },
  };
}

/** Suits drawn as coloured letters: s ♠ h ♥ d ♦ c ♣ (four-colour deck). */
export function cardsText(hand) {
  const out = h('span', { class: 'cards' });
  for (let i = 0; i + 1 < hand.length; i += 2) {
    const s = hand[i + 1].toLowerCase();
    out.append(h('span', { class: `cd s-${s}` }, hand[i].toUpperCase(), h('span', { class: 'cd-s' }, { s: '♠', h: '♥', d: '♦', c: '♣' }[s] || s)));
  }
  return out;
}

/**
 * The paste dialog: a range as text (Pio, HRC, GTO Wizard: classes, "22+", "AKs-ATs", weights
 * with ":0.5", single combos) or a GTO Wizard 1326 array. Resolves to 169 weights or null.
 * The server reads it (gtow_range; range for older servers).
 */
export async function importRange({ title = 'Paste a range', initial = '' } = {}) {
  const ta = h('textarea', { class: 'mono', rows: 7, spellcheck: 'false', placeholder: 'AA,KK,QQ:0.5,AKs,AQs:0.75,AsKd …\nor 22+, A2s+, KTo+ (HRC)\nor a GTO Wizard range / 1326 numbers' }, initial);
  const status = h('p', { class: 'muted small' }, 'Pio, HRC and GTO Wizard texts are read; weights go from 0 to 1.');
  for (;;) {
    const ok = await dialog({ title, body: [ta, status], buttons: [['Cancel', null, ''], ['Use range', true, 'primary']] });
    if (!ok) return null;
    try {
      return await parseRangeText(ta.value);
    } catch (e) {
      toast(e, 'error');
      initial = ta.value;
    }
  }
}

/** Text -> 169 class weights, via the server. */
export async function parseRangeText(textValue) {
  return (await parseRangeFull(textValue)).classes;
}

/**
 * Text (or a 1326-number array) -> { classes: 169 weights, combos: 1326 weights | null, notation },
 * read by the server (gtow_range; `range` on a server without it).
 */
export async function parseRangeFull(textValue) {
  const t = String(textValue || '').trim();
  if (!t) throw new Error('The range is empty.');
  const isArray = /^\[?\s*[\d.]+(\s*[, ]\s*[\d.]+){100,}\s*\]?$/.test(t);
  try {
    const source = isArray ? { combos: JSON.parse(t.startsWith('[') ? t : `[${t.replace(/\s+/g, ',')}]`) } : { text: t };
    const r = await run('gtow_range', { range: source });
    const combos = Float64Array.from(r.weights);
    return { classes: classMeans(combos), combos, notation: r.notation };
  } catch (e) {
    if (isArray) throw e;
    try {
      // HRC notation through `range` (a server without gtow_range, or text only HRC's parser reads).
      const r = await run('range', { range: t });
      const out = new Float64Array(169);
      for (const [n, w] of Object.entries(r.hands || {})) { const k = CLASS_INDEX.get(n); if (k != null) out[k] = Number(w); }
      return { classes: out, combos: null, notation: r.notation };
    } catch {
      throw e;
    }
  }
}

/** 1326 weights in theta's combo order (card = rank*4 + suit, suits c d h s; combo hi*(hi-1)/2 + lo) -> 169. */
export function fromCombos1326(weights) {
  const sum = new Float64Array(169);
  for (let hi = 1; hi < 52; hi++) {
    for (let lo = 0; lo < hi; lo++) {
      const w = Number(weights[(hi * (hi - 1)) / 2 + lo]) || 0;
      if (!w) continue;
      const rh = hi >> 2;
      const rl = lo >> 2;
      const suited = (hi & 3) === (lo & 3);
      const k = rh === rl ? 14 * rh : suited ? 13 * Math.max(rh, rl) + Math.min(rh, rl) : 13 * Math.min(rh, rl) + Math.max(rh, rl);
      sum[k] += w;
    }
  }
  for (let k = 0; k < 169; k++) sum[k] /= combosIn(k);
  return sum;
}
