// Range Equity (HRC's Tools > Range Equity): two or three ranges, each typed,
// clicked together on a grid, filled to a share of all hands or taken from the
// saved ranges, and their preflop all-in equity with the outcome breakdown.
// Parsing, sizes, canonical notation, filling and equities all come from the
// "range", "equity" and "saved_ranges" operations.

import { call, run } from '../api.js';
import { h, clear, copyText, pct, plain, debounce, showError, store, field, uid } from '../dom.js';
import { inkOn } from '../widgets/gridcanvas.js';
import { createGrid, CLASS_COUNT, CLASS_INDEX, CLASS_NAMES } from '../widgets/grid.js';
import { openModal, promptDialog } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';
import { createTree } from '../widgets/tree.js';
import { createRangeWarnings } from '../widgets/rangewarn.js';
import { rangesLibraryPath } from './preferences.js';

const STORE_KEY = 'pie.ranges';
const EXAMPLE = { hero: 'TT+, AQs+, AKo', villain: '22+, A2s+, K9s+, QTs+, JTs, ATo+, KQo', third: 'JJ+, AKs, AKo', three: false };
const NAMES = ['Hero', 'Villain', 'Third player'];
/** The weight colour of a hand: HRC's Range colormap from Range Low to Range High, where the preferences set one. */
const weightColor = (weight) => `color-mix(in oklab, var(--range-high, var(--series-1)) ${Math.round(weight * 100)}%, var(--range-low, var(--series-1)))`;

/** A dialog with the saved ranges of the library file; resolves to one ({ name, range }) or null. */
export async function pickSavedRange() {
  const file = await rangesLibraryPath();
  const library = await run('saved_ranges', { file });
  const filter = h('input', { type: 'search', placeholder: 'Type to filter', 'aria-label': 'Filter saved ranges' });
  let chosen = null;
  const build = () => {
    const text = filter.value.trim().toLowerCase();
    const top = { kids: new Map(), items: [], path: '' };
    for (const r of library.ranges) {
      if (text && !`${r.path} ${r.range}`.toLowerCase().includes(text)) continue;
      const folders = r.path.endsWith(`/${r.name}`) ? r.path.slice(0, -r.name.length - 1).split('/') : [];
      let at = top;
      for (const folder of folders) {
        if (!at.kids.has(folder)) at.kids.set(folder, { name: folder, kids: new Map(), items: [], path: `${at.path}/${folder}` });
        at = at.kids.get(folder);
      }
      at.items.push(r);
    }
    return top;
  };
  const kids = (node) => (node.kids ? [...node.kids.values(), ...node.items] : []);
  const tree = createTree({
    label: 'Saved ranges', emptyText: library.ranges.length ? 'Nothing matches the filter.' : 'No ranges are saved yet.',
    key: (n) => (n.kids ? `d:${n.path}` : `r:${n.path}`), children: kids,
    columns: [{ title: 'Name', render: (n) => n.name }, { title: 'Range', class: 'range-cell', render: (n) => (n.kids ? '' : n.range) }, { title: 'Combos', class: 'numeric', render: (n) => (n.kids ? '' : plain(n.combos, 1)) }],
    onSelect: (n) => { chosen = n.kids ? null : n; },
    onActivate: (n) => { if (!n.kids) modal.close(n); },
  });
  const redraw = () => { tree.setRoots(kids(build())); tree.expandAll(); };
  filter.addEventListener('input', debounce(redraw, 120));
  redraw();
  const modal = openModal({
    title: 'Saved ranges', width: 680,
    body: h('div', null, filter, h('div', { class: 'tree-scroll short' }, tree.el), h('p', { class: 'hint' }, `${library.count} ranges in ${file}. Tools > Saved Ranges organises them.`)),
    buttons: [{ label: 'Cancel', value: null }, { label: 'Use this range', primary: true, onClick: (m) => { if (!chosen) { m.showError('Select a range, not a category.'); return false; } return chosen; } }],
  });
  return (await modal.result) ?? null;
}

/** Saves a range under a name in the library file ("6max/UTG/open" makes categories). */
export async function saveRangeAs(range) {
  const file = await rangesLibraryPath();
  const name = await promptDialog({
    title: 'Add current range to the saved ranges', label: 'Name', okLabel: 'Save', hint: `Saved to ${file}. A name like "6max/UTG/open" makes categories.`,
    validate: (t) => (t.trim().length < 1 || t.trim().length > 100 ? 'The name must have 1 to 100 characters.' : /[\\'"<>]/.test(t) ? 'The name contains invalid characters.' : null),
  });
  if (!name) return;
  await run('saved_ranges', { file, add_name: name.trim(), add_range: range });
  toast(`Saved "${name.trim()}"`);
}

export function initRanges(operations, root) {
  const missing = ['range', 'equity'].filter((name) => !operations.some((op) => op.name === name));
  if (missing.length) {
    root.append(h('div', { class: 'error' }, `This server lacks the operations: ${missing.join(', ')}.`));
    return;
  }

  const saved = { ...EXAMPLE, ...store.get(STORE_KEY) };
  let byHand = null; // hero's equity per hand class name, when known
  let mode = 'weights';
  let last = null;

  const three = h('input', { type: 'checkbox', checked: !!saved.three });
  const changed = debounce(() => {
    store.set(STORE_KEY, { hero: hero.text(), villain: villain.text(), third: third.text(), three: three.checked });
    updateEquity();
  }, 150);
  const hero = rangePanel('Hero range', 'range-hero', saved.hero, changed);
  const villain = rangePanel('Villain range', 'range-villain', saved.villain, changed);
  const third = rangePanel('Third player\'s range', 'range-third', saved.third, changed);
  const panels = [hero, villain, third];
  const active = () => (three.checked ? panels : panels.slice(0, 2));

  // ---- equity strip ----
  const equityBody = h('div', { class: 'equity-body' });
  const equityError = h('div', { class: 'error', role: 'alert', hidden: true });
  const modePick = h('div', { class: 'segmented', role: 'radiogroup', 'aria-label': 'What the hero grid shows' },
    [['weights', 'Range'], ['equity', 'Equity by hand']].map(([value, text]) => {
      const radio = h('input', { type: 'radio', name: 'hero-grid-mode', value, checked: value === mode });
      radio.addEventListener('change', () => {
        mode = value;
        paintHero();
      });
      return h('label', null, radio, h('span', null, text));
    }));
  const heroLegend = h('p', { class: 'legend' });
  const copyReport = h('button', { type: 'button', class: 'small', disabled: true, onclick: async () => toast((await copyText(reportText())) ? 'Report copied' : 'The browser refused to copy') }, 'Copy report');

  function paintHero() {
    if (mode === 'equity' && byHand) {
      const fair = three.checked ? 1 / 3 : 0.5;
      heroLegend.textContent = `Each hero hand shows its equity against the other range${three.checked ? 's' : ''}, in percent: the EV High colour is ahead of ${pct(fair, 0)}, the EV Low colour behind.`;
      hero.setPainter((index, weight) => {
        const equity = byHand[CLASS_NAMES[index]];
        if (!(weight > 0) || equity == null) return null;
        // Class-against-range equities lie within about 0.35 of an even share.
        const t = Math.max(-1, Math.min(1, (equity - fair) / 0.35));
        const strength = Math.round(Math.abs(t) * 100);
        const color = `color-mix(in oklab, var(--${t >= 0 ? 'pos' : 'neg'}) ${strength}%, var(--mid))`;
        return {
          fraction: 1,
          color,
          on: inkOn(color),
          value: (equity * 100).toFixed(0),
          describe: `${CLASS_NAMES[index]}: ${pct(equity)} equity`,
        };
      }, (index) => {
        const equity = byHand[CLASS_NAMES[index]];
        return equity == null ? 'not in the range' : `${pct(equity, 2)} equity against the other range${three.checked ? 's' : ''}`;
      });
    } else {
      heroLegend.textContent = mode === 'equity'
        ? 'Equities appear once the ranges are valid.'
        : 'Each cell is filled by the weight of the hand in its range.';
      hero.setPainter(null);
    }
  }

  function reportText() {
    if (!last) return '';
    const lines = ['Range Equity'];
    active().forEach((p, i) => lines.push(`${NAMES[i]}: ${p.text()} (${p.summary()})`));
    lines.push('');
    last.equities.forEach((e, i) => lines.push(`${NAMES[i]} equity: ${pct(e, 2)}`));
    lines.push('');
    for (const row of outcomeRows(last)) lines.push(`${row.text}: ${pct(row.share, 2)}`);
    return lines.join('\n');
  }

  let sequence = 0;
  async function updateEquity() {
    const mine = ++sequence;
    third.el.hidden = !three.checked;
    pair.classList.toggle('three', three.checked);
    const finish = (message, hands, result) => {
      if (mine !== sequence) return false;
      showError(equityError, message);
      byHand = hands;
      last = result || null;
      copyReport.disabled = !last;
      paintHero();
      return true;
    };
    if (!active().every((p) => p.usable())) {
      if (finish(null, null)) clear(equityBody).append(h('p', { class: 'hint' }, `Enter ${three.checked ? 'three' : 'two'} valid, non-empty ranges to see the equity.`));
      return;
    }
    try {
      const args = { hero: hero.text(), villain: villain.text(), by_hand: true };
      if (three.checked) args.third = third.text();
      if (three.checked) equityBody.classList.add('busy');
      const { result } = await call('equity', args);
      if (finish(null, result.by_hand || null, result)) clear(equityBody).append(equityView(result));
    } catch (e) {
      if (finish(e.message, null)) clear(equityBody);
    } finally {
      if (mine === sequence) equityBody.classList.remove('busy');
    }
  }
  three.addEventListener('change', changed);

  const pair = h('div', { class: 'range-pair' }, hero.el, villain.el, third.el);
  root.append(
    h('section', { class: 'panel', 'aria-label': 'Equity' },
      h('div', { class: 'panel-head' }, h('h2', null, 'Preflop all-in equity'), h('span', { class: 'spacer' }),
        h('label', { class: 'inline-label' }, three, 'Three players'), copyReport),
      equityBody, equityError,
      h('div', { class: 'grid-tools' }, h('span', null, 'Hero grid shows'), modePick, heroLegend)),
    pair);
  third.el.hidden = !three.checked;
  paintHero();
}

/** The outcomes of an equity result as rows { text, share }, the most frequent first. */
function outcomeRows(result) {
  const places = ['first', 'second', 'third'];
  const rows = Object.entries(result.outcomes).map(([key, share]) => {
    // The digits are the places of hero, villain and third; equal digits are a split.
    const ranks = [...key].map(Number);
    const groups = [...new Set(ranks)].sort().map((rank) => ranks.map((r, i) => (r === rank ? NAMES[i] : null)).filter(Boolean));
    const text = groups.length === 1 ? (ranks.length === 2 ? 'Split pot' : 'Three-way split')
      : groups.map((names, i) => (names.length > 1 ? `${names.join(' and ')} split ${places[i]}` : `${names[0]} ${i === 0 ? 'wins' : places[ranks[NAMES.indexOf(names[0])] - 1]}`)).join(', ');
    return { key, text, share };
  });
  return rows.filter((r) => r.share > 0).sort((a, b) => b.share - a.share);
}

function equityView(result) {
  const tile = (label, value, detail) => h('div', { class: 'tile' },
    h('div', { class: 'tile-label' }, label), h('div', { class: 'tile-value' }, value), detail ? h('div', { class: 'tile-detail' }, detail) : null);
  const tiles = h('div', { class: 'tiles' }, result.equities.map((e, i) => tile(`${NAMES[i]} equity`, pct(e, 2))));
  if (result.equities.length === 2) {
    const parts = [['Win', result.win, 'var(--pos)'], ['Tie', result.tie, 'var(--neutral)'], ['Lose', result.lose, 'var(--neg)']];
    const bar = h('div', { class: 'stack-bar', role: 'img', 'aria-label': parts.map(([l, v]) => `${l} ${pct(v)}`).join(', ') },
      parts.filter(([, v]) => v > 0).map(([, value, color]) => {
        const segment = h('span');
        segment.style.flexGrow = value;
        segment.style.background = color;
        return segment;
      }));
    const key = h('div', { class: 'key' }, parts.map(([label, value, color]) => {
      const swatch = h('span', { class: 'swatch' });
      swatch.style.background = color;
      return h('span', null, swatch, `${label} ${pct(value, 2)}`);
    }));
    return h('div', { class: 'equity' }, tiles, h('div', { class: 'outcomes' }, h('div', { class: 'tile-label' }, 'Hero’s outcomes'), bar, key));
  }
  const rows = outcomeRows(result);
  const largest = Math.max(...rows.map((r) => r.share));
  return h('div', { class: 'equity three' }, tiles,
    h('div', { class: 'table-wrap outcomes-table' }, h('table', { class: 'data' },
      h('caption', null, 'Outcomes by finishing order'),
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Outcome'), h('th', { scope: 'col', class: 'numeric' }, 'Share'), h('th', { scope: 'col' }, h('span', { class: 'offscreen' }, 'Bar')))),
      h('tbody', null, rows.map((r) => {
        const bar = h('span', { class: 'bar wide' }, h('span'));
        bar.firstChild.style.width = pct(r.share / largest, 1);
        return h('tr', null, h('th', { scope: 'row' }, r.text), h('td', { class: 'numeric' }, pct(r.share, 2)), h('td', null, bar));
      })))));
}

/** A range as text and as a grid, kept in step through the "range" operation. */
function rangePanel(title, id, initial, onChange) {
  const weights = new Float64Array(CLASS_COUNT);
  let valid = false;
  let combos = 0;
  let fraction = 0;
  let painter = null;
  let describer = null;
  let sequence = 0;
  let hovered = null;

  const input = h('textarea', { id, rows: 2, spellcheck: false, autocomplete: 'off', value: initial });
  const info = h('p', { class: 'range-info', role: 'status' });
  const canonical = h('p', { class: 'hint mono' });
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const warnings = createRangeWarnings();
  const readout = h('p', { class: 'readout' });
  const percent = h('input', { type: 'number', min: 0, max: 100, step: 'any', class: 'range-percent', id: uid('pct') });
  const slider = h('input', { type: 'range', min: 0, max: 100, step: 0.5, class: 'range-slider', 'aria-label': `${title}: widen or narrow by ranking` });
  const weight = h('input', { type: 'number', min: 1, max: 100, step: 1, value: 100, class: 'range-percent', id: uid('w') });

  const hover = (index) => {
    hovered = index;
    if (index == null) {
      readout.textContent = 'Click a hand to add or remove it; arrow keys move, Enter toggles.';
      return;
    }
    const w = weights[index];
    const detail = describer ? describer(index) : w > 0 ? `weight ${pct(w)}` : 'not in the range';
    readout.replaceChildren(h('strong', null, CLASS_NAMES[index]), ' ', detail);
  };
  const grid = createGrid({ label: `${title}: hands`, onHover: hover, onToggle: toggle });

  function paint() {
    hover(hovered);
    grid.paint((index) => {
      if (painter) return painter(index, weights[index]);
      const w = weights[index];
      return w > 0
        ? { fraction: w, color: weightColor(w), on: 'var(--on-series-1)', describe: `${CLASS_NAMES[index]}: weight ${pct(w)}` }
        : null;
    });
  }

  function apply(result, text) {
    weights.fill(0);
    for (const [name, w] of Object.entries(result.hands)) weights[CLASS_INDEX.get(name)] = w;
    valid = true;
    combos = result.combos;
    fraction = result.fraction;
    showError(error, null);
    warnings.show(result);
    el.classList.remove('invalid');
    info.textContent = `${pct(result.fraction)} of hands · ${plain(result.combos, 1)} combos`;
    canonical.textContent = result.notation && result.notation !== text ? `Canonical: ${result.notation}` : '';
    if (document.activeElement !== percent) percent.value = plain(result.fraction * 100, 1).replace(/,/g, '');
    if (document.activeElement !== slider) slider.value = result.fraction * 100;
    paint();
    onChange();
  }

  function fail(message) {
    valid = false;
    showError(error, message);
    warnings.clear();
    el.classList.add('invalid');
    info.textContent = '';
    canonical.textContent = '';
    onChange();
  }

  /** Sends `text` to the API; `rewrite` puts the canonical notation back into the input. `fill` is { fill, fill_mode }. */
  async function parse(text, rewrite, fill) {
    const mine = ++sequence;
    text = text.trim();
    if (text === '' && !fill) {
      if (rewrite) input.value = '';
      apply({ fraction: 0, combos: 0, notation: '', hands: {} }, '');
      return;
    }
    try {
      const { result } = await call('range', { range: text, ...fill });
      if (mine !== sequence) return;
      if (rewrite) input.value = result.notation;
      apply(result, rewrite ? result.notation : text);
    } catch (e) {
      if (mine === sequence) fail(e.message);
    }
  }

  function toggle(index) {
    const next = Array.from(weights);
    const w = Math.max(1, Math.min(100, Number(weight.value) || 100)) / 100;
    next[index] = next[index] > 0 ? 0 : w;
    const hands = [];
    next.forEach((value, i) => {
      if (value > 0) hands.push(value === 1 ? CLASS_NAMES[i] : `${CLASS_NAMES[i]}:${value}`);
    });
    parse(hands.join(', '), true);
  }

  input.addEventListener('input', debounce(() => parse(input.value, false), 200));
  // HRC's Range Percent field: the best hands in full and one in part. Its slider adds or removes whole hands.
  percent.addEventListener('change', () => {
    const value = Number(percent.value);
    if (percent.value.trim() === '' || !Number.isFinite(value) || value < 0 || value > 100) return fail('Range %: enter a number from 0 to 100.');
    return parse('', true, { fill: value / 100, fill_mode: 'exact' });
  });
  slider.addEventListener('input', debounce(() => parse(valid ? input.value : '', true, { fill: Number(slider.value) / 100, fill_mode: 'slider' }), 60));

  const tools = h('div', { class: 'range-tools' },
    h('div', { class: 'tool-row' }, h('label', { class: 'inline-label', for: percent.id, title: 'The best hands in full and one in part, by HRC\'s ranking' }, 'Range %'), percent, slider),
    h('div', { class: 'tool-row' }, h('label', { class: 'inline-label', for: weight.id, title: 'The weight a click on the grid gives a hand' }, 'Hand weight %'), weight));
  const more = h('div', { class: 'tool-row' },
    h('button', {
      type: 'button', class: 'small',
      async onclick() {
        try {
          const range = await pickSavedRange();
          if (range) parse(range.range, true);
        } catch (e) { showError(error, e.message); }
      },
    }, 'Saved ranges...'),
    h('button', {
      type: 'button', class: 'small',
      async onclick() {
        if (!(valid && combos > 0)) return showError(error, 'Enter a range before saving it.');
        try { await saveRangeAs(input.value.trim()); } catch (e) { showError(error, e.message); }
        return undefined;
      },
    }, 'Save range...'),
    h('button', { type: 'button', class: 'small', onclick: async () => toast((await copyText(input.value.trim())) ? 'Range copied' : 'The browser refused to copy') }, 'Copy'),
    h('button', { type: 'button', class: 'small', onclick: () => parse('', true) }, 'Clear'));

  const el = h('section', { class: 'panel range-panel', 'aria-label': title },
    h('h2', null, h('label', { for: id }, title)),
    input, warnings.el, info, canonical, error, tools, more, grid.el, readout);
  hover(null);
  parse(initial, false);

  return {
    el,
    text: () => input.value.trim(),
    usable: () => valid && combos > 0,
    summary: () => `${pct(fraction)} of hands, ${plain(combos, 1)} combos`,
    setPainter(cellOf, describe = null) {
      painter = cellOf;
      describer = describe;
      paint();
    },
  };
}
