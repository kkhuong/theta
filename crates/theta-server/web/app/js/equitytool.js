// theta app: range equity (operation equity, ranges read by `range`). Two or three ranges, each as
// text with its grid, warnings and size; a saved range or the range editor fills one. Out: each
// player's all-in equity preflop; heads-up the hero's win / tie / lose, three-way the outcomes by
// finishing order; the hero's equity by hand on the grid; a text report to copy.
//
//   equityTool()  the Tools page tab: { el, run }

import { run } from './api.js';
import { h, clear, fmt, field, button, toast, store, copyText } from './ui.js';
import { createRangeViewer } from './rangeviewer.js';
import { CLASS_NAMES, CLASS_INDEX, comboRangeText } from './range.js';
import { heatGrid169, heatLegend } from './heat.js';
import { pickSavedRange, rangeWarnings } from './libmanager.js';

const NAMES = ['Hero', 'Villain', 'Third'];
const DEFAULTS = { hero: 'TT+, AQs+, AKo', villain: '22+, A2s+, K9s+, QTs+, JTs, ATo+, KQo', third: 'JJ+, AKs, AKo', three: false };

/** The outcomes of an equity result as rows { text, share }, the most frequent first. */
export function outcomeRows(result) {
  const places = ['first', 'second', 'third'];
  const rows = Object.entries(result.outcomes || {}).map(([key, share]) => {
    // The digits are the places of hero, villain and third; equal digits are a split.
    const ranks = [...key].map(Number);
    const groups = [...new Set(ranks)].sort().map((rank) => ranks.map((r, i) => (r === rank ? NAMES[i] : null)).filter(Boolean));
    const text = groups.length === 1 ? (ranks.length === 2 ? 'Split pot' : 'Three-way split')
      : groups.map((names, i) => (names.length > 1 ? `${names.join(' and ')} split ${places[i]}` : `${names[0]} ${i === 0 ? 'wins' : places[ranks[NAMES.indexOf(names[0])] - 1]}`)).join(', ');
    return { key, text, share };
  });
  return rows.filter((r) => r.share > 0).sort((a, b) => b.share - a.share);
}

function rangePanel(name, initial, onChange) {
  const ta = h('textarea', { class: 'mono', rows: 2, spellcheck: 'false', 'aria-label': `${name}'s range` });
  ta.value = initial;
  const info = h('span', { class: 'small muted' });
  const warn = rangeWarnings();
  const rv = createRangeViewer({ title: name, compact: true, showDetail: false });
  let ok = false;
  let timer = null;
  let seq = 0;
  async function parse() {
    const mine = ++seq;
    if (!ta.value.trim()) { ok = false; info.textContent = 'Empty'; warn.clear(); rv.setRange(new Float64Array(169)); onChange(); return; }
    try {
      const r = await run('range', { range: ta.value });
      if (mine !== seq) return;
      const w = new Float64Array(169);
      for (const [n, x] of Object.entries(r.hands || {})) { const k = CLASS_INDEX.get(n); if (k != null) w[k] = x; }
      rv.setRange(w, { label: 'In range' });
      ok = r.combos > 0;
      info.textContent = `${fmt.pct1(r.fraction)} · ${fmt.combos(r.combos)} combos`;
      info.className = 'small muted';
      warn.show(r);
    } catch (e) {
      if (mine !== seq) return;
      ok = false;
      info.textContent = e.message;
      info.className = 'small err';
      warn.clear();
    }
    onChange();
  }
  ta.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(parse, 300); });
  const set = (t) => { ta.value = t; parse(); };
  const tools = h('div', { class: 'rin-btns' },
    button('Saved…', async () => { const r = await pickSavedRange({ title: `${name}: a saved range` }); if (r) set(r.range); }, { kind: 'sm', title: 'A range from the saved-ranges library' }),
    button('Edit…', async () => {
      const { openRangeEditor } = await import('./editor.js');
      let initialW = null;
      try { const r = await run('range', { range: ta.value || 'AA:0' }); initialW = new Float64Array(169); for (const [n, x] of Object.entries(r.hands || {})) { const k = CLASS_INDEX.get(n); if (k != null) initialW[k] = x; } } catch { /* empty */ }
      const w = await openRangeEditor({ title: `${name}'s range`, initial: initialW });
      if (!w) return;
      const pio = comboRangeText(w, 'pio');
      set(pio ? (await run('range', { range: pio })).notation : '');
    }, { kind: 'sm', title: 'Paint it in the range editor' }),
    button('Clear', () => set(''), { kind: 'ghost sm' }));
  const el = h('section', { class: 'tl-rp' }, field(`${name}'s range`, ta), warn.el, h('div', { class: 'row tl-head' }, info, tools), rv.el);
  parse();
  return { el, text: () => ta.value.trim(), usable: () => ok, set };
}

export function equityTool() {
  const f = { ...DEFAULTS, ...store.get('tools.equity', {}) };
  const save = () => store.set('tools.equity', { hero: panels[0].text(), villain: panels[1].text(), third: panels[2].text(), three: f.three });
  let autoTimer = null;
  const changed = () => { save(); clearTimeout(autoTimer); if (!f.three) autoTimer = setTimeout(calculate, 400); };
  const panels = [rangePanel('Hero', f.hero, changed), rangePanel('Villain', f.villain, changed), rangePanel('Third', f.third, changed)];
  const threeBox = h('input', { type: 'checkbox', checked: f.three });
  threeBox.addEventListener('change', () => { f.three = threeBox.checked; panels[2].el.hidden = !f.three; pair.classList.toggle('three', f.three); save(); calculate(); });
  panels[2].el.hidden = !f.three;
  const pair = h('div', { class: `tl-ranges${f.three ? ' three' : ''}` }, panels.map((p) => p.el));
  const out = h('div', { class: 'tl-eq', 'aria-live': 'polite' });
  const errEl = h('p', { class: 'err', role: 'alert', hidden: true });
  const calcBtn = button('Calculate', () => calculate(), { kind: 'primary', keys: '⌘↵' });
  let last = null;
  const copyBtn = button('Copy report', () => { if (last) copyText(reportText(), 'Report copied'); }, { kind: 'sm', disabled: true });

  function reportText() {
    const active = panels.slice(0, f.three ? 3 : 2);
    const lines = ['Range equity (preflop all-in)'];
    active.forEach((p, i) => lines.push(`${NAMES[i]}: ${p.text()}`));
    lines.push('');
    last.equities.forEach((e, i) => lines.push(`${NAMES[i]} equity: ${fmt.pct1(e)}`));
    lines.push('');
    for (const row of outcomeRows(last)) lines.push(`${row.text}: ${fmt.pct1(row.share)}`);
    return lines.join('\n');
  }

  let seq = 0;
  async function calculate() {
    const mine = ++seq;
    errEl.hidden = true;
    const active = panels.slice(0, f.three ? 3 : 2);
    if (!active.every((p) => p.usable())) {
      clear(out, h('p', { class: 'small muted' }, `Enter ${f.three ? 'three' : 'two'} valid, non-empty ranges to see the equity.`));
      last = null; copyBtn.disabled = true;
      return;
    }
    calcBtn.disabled = true;
    if (f.three) clear(out, h('p', { class: 'small muted' }, 'Calculating three-way equity…'));
    try {
      const a = { hero: panels[0].text(), villain: panels[1].text(), by_hand: true };
      if (f.three) a.third = panels[2].text();
      const r = await run('equity', a);
      if (mine !== seq) return;
      last = r;
      copyBtn.disabled = false;
      draw(r);
    } catch (e) {
      if (mine !== seq) return;
      clear(out);
      errEl.textContent = e.message;
      errEl.hidden = false;
    } finally { calcBtn.disabled = false; }
  }

  function draw(r) {
    const tiles = h('div', { class: 'tl-tiles' }, r.equities.map((e, i) => h('div', { class: 'tl-tile' }, h('span', { class: 'fld-l' }, `${NAMES[i]} equity`), h('b', { class: 'num' }, fmt.pct1(e)))));
    let outcome;
    if (r.equities.length === 2) {
      const parts = [['Win', r.win, 'var(--heat-pos)'], ['Tie', r.tie, 'var(--text-3)'], ['Lose', r.lose, 'var(--heat-neg)']];
      outcome = h('div', { class: 'tl-wtl' },
        h('span', { class: 'fld-l' }, 'Hero\'s outcomes'),
        h('div', { class: 'tl-stack', role: 'img', 'aria-label': parts.map(([l, v]) => `${l} ${fmt.pct1(v)}`).join(', ') }, parts.filter(([, v]) => v > 0).map(([, v, c]) => h('span', { style: { flexGrow: v, background: c } }))),
        h('div', { class: 'tl-key small' }, parts.map(([l, v, c]) => h('span', null, h('span', { class: 'sw', style: { background: c } }), `${l} ${fmt.pct1(v)}`))));
    } else {
      const rows = outcomeRows(r);
      const top = Math.max(...rows.map((x) => x.share));
      outcome = h('table', { class: 'tbl' }, h('caption', { class: 'sr-only' }, 'Outcomes by finishing order'),
        h('thead', null, h('tr', null, h('th', null, 'Outcome'), h('th', { class: 'num' }, 'Share'), h('th', null, h('span', { class: 'sr-only' }, 'Bar')))),
        h('tbody', null, rows.map((x) => h('tr', null, h('td', null, x.text), h('td', { class: 'num' }, fmt.pct1(x.share)), h('td', { class: 'tl-barc' }, h('span', { class: 'tl-bar', style: { width: `${(x.share / top) * 100}%` } }))))));
    }
    const byHand = r.by_hand || null;
    const grid = byHand ? h('div', { class: 'sec' },
      h('div', { class: 'sec-t' }, 'Hero\'s equity by hand'),
      heatGrid169({
        label: 'Hero\'s equity by hand', value: (k) => byHand[CLASS_NAMES[k]] ?? null, text: (k) => fmt.pct(byHand[CLASS_NAMES[k]]),
        title: (k) => (byHand[CLASS_NAMES[k]] != null ? `${CLASS_NAMES[k]}: ${fmt.pct1(byHand[CLASS_NAMES[k]])} equity` : `${CLASS_NAMES[k]}: not in hero's range`),
        scale: (v) => v,
      }),
      heatLegend('0%', '100%', { label: 'Equity', mid: '50%' })) : null;
    clear(out, tiles, outcome, grid);
  }

  const el = h('div', { class: 'tl-one' },
    h('div', { class: 'row tl-head' }, h('label', { class: 'check' }, threeBox, 'Three players'), calcBtn, copyBtn),
    pair, errEl, out);
  setTimeout(calculate, 500);
  return { el, run: calculate };
}
