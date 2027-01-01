// theta app: the strategy grid of a decision as a PNG image (Export grid…). Drawn as the page
// draws it: each hand split left to right from the most aggressive action to fold, in the fixed
// action colours, its height the hand's weight; a legend with each action's frequency.

import { CLASS_NAMES, cellClass } from './range.js';
import { hatch } from './hatch.js';
import { inkOn } from './actions.js';
import { unsolvedOf } from './handdata.js';

/** @typedef {import('./handcells.js').GridCell} GridCell */

/**
 * cells[k] = { w (0..1), s: [share per action, in `actions` order], unsolved } or null (unsolved: no strategy, hatched); actions = deco
 * (display order with .index, .color, .label, .frequency). Resolves to a PNG Blob.
 * @param {{ cells: Array<GridCell | null>, actions: Array<{ index: number, label: string, color: string, frequency?: number | null }>, title?: string }} options
 */
export function gridPng({ cells, actions, title = '' }) {
  const cell = 44;
  const gap = 2;
  const pad = 16;
  const head = title ? 34 : 8;
  const legendH = 22 + Math.ceil(actions.length / 3) * 20;
  const size = 13 * cell + 12 * gap;
  const W = size + pad * 2;
  const H = head + size + legendH + pad;
  const c = document.createElement('canvas');
  const scale = 2;
  c.width = W * scale;
  c.height = H * scale;
  const g = /** @type {CanvasRenderingContext2D} */ (c.getContext('2d'));
  g.scale(scale, scale);
  g.fillStyle = '#ffffff';
  g.fillRect(0, 0, W, H);
  g.font = '600 14px system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif';
  g.fillStyle = '#1a1b1e';
  if (title) g.fillText(title, pad, 24);
  for (let i = 0; i < 13; i++) {
    for (let j = 0; j < 13; j++) {
      const k = cellClass(i, j);
      const x = pad + j * (cell + gap);
      const y = head + i * (cell + gap);
      g.fillStyle = '#ecece8';
      g.fillRect(x, y, cell, cell);
      const data = cells[k];
      let ink = '#55585e';
      if (data?.unsolved) hatch(g, x, y, cell, '#b9b9b2');
      else if (data && data.w > 0) {
        const hgt = Math.max(2, cell * Math.min(1, data.w));
        let at = x;
        const total = actions.reduce((sum, a) => sum + (data.s[a.index] || 0), 0) || 1;
        for (const a of actions) {
          const share = (data.s[a.index] || 0) / total;
          if (share <= 0) continue;
          const wd = cell * share;
          g.fillStyle = a.color;
          g.fillRect(at, y + cell - hgt, wd, hgt);
          at += wd;
        }
        // The label takes the ink of the fill under it where the fill covers it.
        const top = actions.reduce((best, a) => ((data.s[a.index] || 0) > (data.s[best.index] || 0) ? a : best), actions[0]);
        if (hgt > cell * 0.6) ink = inkOn(top.color);
      }
      g.fillStyle = ink;
      g.font = '600 11px system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif';
      g.fillText(CLASS_NAMES[k], x + 4, y + 14);
    }
  }
  let lx = pad;
  let ly = head + size + 20;
  g.font = '12px system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif';
  actions.forEach((a, n) => {
    if (n && n % 3 === 0) { lx = pad; ly += 20; }
    g.fillStyle = a.color;
    g.fillRect(lx, ly - 10, 12, 12);
    g.fillStyle = '#1a1b1e';
    g.fillText(`${a.label} ${a.frequency == null ? 'not solved' : `${(a.frequency * 100).toFixed(1)}%`}`, lx + 18, ly);
    lx += Math.floor((W - pad * 2) / 3);
  });
  return new Promise((resolve, reject) => c.toBlob((b) => (b ? resolve(b) : reject(new Error('The browser could not draw the image.'))), 'image/png'));
}

/** The grid data of the decision on screen (cells as the preflop page draws them).
 *  @param {{ node: { reach?: ArrayLike<number> | null }, acts: Array<{ strategy?: ArrayLike<number> | null }> }} decision */
export function cellsOf(decision) {
  const { node, acts } = decision;
  const missing = unsolvedOf(node);
  return Array.from({ length: 169 }, (_, k) => {
    const w = Array.isArray(node.reach) ? node.reach[k] : 1;
    if (!(w > 0)) return null;
    return { w, s: acts.map((a) => a.strategy?.[k] ?? 0), unsolved: !!missing?.[k] };
  });
}
