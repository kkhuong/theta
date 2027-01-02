// theta app: heat scales for numeric grids that are not strategies (bubble factors, risk
// premiums, equity by hand, EVs in the range editor). Never the action colours: a sequential
// scale (one hue, light to dark) for magnitudes, a diverging one (blue below zero... orange
// above) only for signed values. Colours come from app.css (--heat-*).
//
//   heatFill(t)            t in 0..1 -> { background, color } for a cell (sequential)
//   divergingFill(t)       t in -1..1 -> { background, color } (negative blue, positive orange)
//   heatLegend(lo, hi, { diverging, up, label })  a small legend bar with its end labels; `up`: the half of divergingFill above 0
//   heatTable({ rows, cols, value(i, j), text(i, j), title(i, j), scale(v) -> t, caption })
//                          a table of tinted cells (screen readers read it as a table)
//   heatGrid169({ value(k), text(k), title(k), scale(v), label })  the 13x13 hand grid as a table

import { h } from './ui.js';
import { CLASS_NAMES, cellClass } from './range.js';

/** @import { Child } from '#types/ui' */
/** @typedef {import('./simsmodel.js').Num} Num */

/** @param {Num} t */
const clamp = (t) => Math.max(0, Math.min(1, Number.isFinite(t) ? t : 0));

/** @param {Num} t */
export function heatFill(t) {
  const p = Math.round(clamp(t) * 100);
  return { background: `color-mix(in srgb, var(--heat-hi) ${p}%, var(--heat-lo))`, color: p > 55 ? 'var(--heat-ink-hi)' : 'var(--text)' };
}

/** @param {Num} t */
export function divergingFill(t) {
  const v = Math.max(-1, Math.min(1, Number.isFinite(t) ? t : 0));
  const p = Math.round(Math.sqrt(Math.abs(v)) * 100);
  const hue = v >= 0 ? 'var(--heat-pos)' : 'var(--heat-neg)';
  return { background: `color-mix(in srgb, ${hue} ${p}%, var(--heat-lo))`, color: p > 60 ? 'var(--heat-ink-hi)' : 'var(--text)' };
}

/** @param {Child} lo @param {Child} hi @param {{ diverging?: boolean, up?: boolean, label?: string, mid?: Child }} [options] */
export function heatLegend(lo, hi, { diverging = false, up = false, label = '', mid = null } = {}) {
  const bar = h('span', { class: `heat-bar${diverging ? ' div' : up ? ' up' : ''}`, 'aria-hidden': 'true' });
  return h('div', { class: 'heat-legend small muted' }, label ? h('span', null, label) : null, h('span', { class: 'num' }, lo), bar,
    mid != null ? h('span', { class: 'num heat-mid' }, mid) : null, h('span', { class: 'num' }, hi));
}

/** @param {{ rows: Child[], cols: Child[], value: (i: number, j: number) => Num, text: (i: number, j: number) => Child, title?: (i: number, j: number) => string | null, scale: (v: number) => number, caption?: string, corner?: string, fill?: (t: Num) => { background: string, color: string } }} options */
export function heatTable({ rows, cols, value, text, title, scale, caption, corner = '', fill = heatFill }) {
  return h('table', { class: 'tbl heat-tbl' },
    caption ? h('caption', { class: 'sr-only' }, caption) : null,
    h('thead', null, h('tr', null, h('th', { scope: 'col' }, corner), cols.map((c) => h('th', { scope: 'col', class: 'num' }, c)))),
    h('tbody', null, rows.map((r, i) => h('tr', null, h('th', { scope: 'row' }, r), cols.map((_, j) => {
      const v = value(i, j);
      if (v == null) return h('td', { class: 'num heat-self' }, '');
      const f = fill(scale(v));
      return h('td', { class: 'num heat-c', title: title?.(i, j) || null, style: { background: f.background, color: f.color } }, text(i, j));
    })))));
}

/** @param {{ value: (k: number) => Num, text: (k: number) => Child, title?: (k: number) => string | null, scale: (v: number) => number, label: string, fill?: (t: Num) => { background: string, color: string } }} options */
export function heatGrid169({ value, text, title, scale, label, fill = heatFill }) {
  const rows = [];
  for (let i = 0; i < 13; i++) {
    const cells = [];
    for (let j = 0; j < 13; j++) {
      const k = cellClass(i, j);
      const v = value(k);
      const f = v == null ? null : fill(scale(v));
      cells.push(h('td', { class: `hg-c${v == null ? ' off' : ''}`, title: title?.(k) || CLASS_NAMES[k], style: f ? { background: f.background, color: f.color } : null },
        h('span', { class: 'hg-n' }, CLASS_NAMES[k]), v == null ? null : h('span', { class: 'hg-v' }, text(k))));
    }
    rows.push(h('tr', null, cells));
  }
  return h('table', { class: 'hg', 'aria-label': label || 'Hand grid' }, h('tbody', null, rows));
}
