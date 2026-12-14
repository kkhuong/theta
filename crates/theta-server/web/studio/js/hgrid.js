// The 13x13 hand grid of the Studio: each cell is split into bars in the colours of
// the actions, as wide as their frequencies (the way GTO Wizard draws a strategy).
//
// Class indices are the API's: rank 0 = deuce, pairs at r * 13 + r, suited hands at
// high * 13 + low, offsuit hands at low * 13 + high. Drawn aces top left, suited above
// the diagonal.

import { h } from '../../js/dom.js';

const RANKS = '23456789TJQKA';

export const CLASS_NAMES = Array.from({ length: 169 }, (_, index) => {
  const a = Math.floor(index / 13);
  const b = index % 13;
  if (a === b) return RANKS[a] + RANKS[a];
  return a > b ? RANKS[a] + RANKS[b] + 's' : RANKS[b] + RANKS[a] + 'o';
});
export const CLASS_INDEX = new Map(CLASS_NAMES.map((n, i) => [n, i]));
export const combosOf = (index) => { const n = CLASS_NAMES[index]; return n.length === 2 ? 6 : n[2] === 's' ? 4 : 12; };

/** Class index of the cell in row `r`, column `c` (0 = aces). */
export function cellIndex(r, c) {
  const hi = 12 - Math.min(r, c);
  const lo = 12 - Math.max(r, c);
  if (r === c) return hi * 13 + hi;
  return r < c ? hi * 13 + lo : lo * 13 + hi;
}

/** "AhKd" -> class index. */
export function classOfCards(cards) {
  const s = String(cards).replace(/\s+/g, '');
  if (s.length < 4) return null;
  const r1 = RANKS.indexOf(s[0].toUpperCase());
  const r2 = RANKS.indexOf(s[2].toUpperCase());
  if (r1 < 0 || r2 < 0) return null;
  const hi = Math.max(r1, r2);
  const lo = Math.min(r1, r2);
  if (hi === lo) return hi * 13 + hi;
  return s[1].toLowerCase() === s[3].toLowerCase() ? hi * 13 + lo : lo * 13 + hi;
}

/**
 * createHandGrid({ label, small, onHover(index | null), onSelect(index) }) -> { el, paint(cellOf), focus(index) }
 * cellOf(index) -> { segments: [{ fraction, color }], fill, empty, dim, hero, hot, describe } | null
 */
export function createHandGrid({ label, small = false, onHover, onSelect } = {}) {
  const el = h('div', { class: `hg ${small ? 'small' : ''}`, role: 'grid', 'aria-label': label || 'Hand grid' });
  const cells = [];
  let focusAt = 0;
  for (let r = 0; r < 13; r++) {
    const row = h('div', { role: 'row', style: 'display: contents' });
    for (let c = 0; c < 13; c++) {
      const index = cellIndex(r, c);
      const bars = h('span', { class: 'bars', 'aria-hidden': 'true' });
      const cell = h('button', { type: 'button', class: 'hg-cell', role: 'gridcell', tabIndex: r === 0 && c === 0 ? 0 : -1, 'data-index': index },
        bars, h('span', { class: 'lbl' }, CLASS_NAMES[index]));
      cell._bars = bars;
      cell._pos = r * 13 + c;
      if (onHover) {
        cell.addEventListener('mouseenter', () => onHover(index));
        cell.addEventListener('focus', () => onHover(index));
      }
      cell.addEventListener('click', () => onSelect?.(index));
      cell.addEventListener('keydown', (e) => {
        const d = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 13, ArrowUp: -13, Home: -(cell._pos % 13), End: 12 - (cell._pos % 13) }[e.key];
        if (d == null) return;
        e.preventDefault();
        const next = cell._pos + d;
        if (next < 0 || next >= 169) return;
        move(next);
      });
      cells.push(cell);
      row.append(cell);
    }
    el.append(row);
  }
  if (onHover) el.addEventListener('mouseleave', () => onHover(null));
  function move(pos) {
    cells[focusAt].tabIndex = -1;
    focusAt = pos;
    cells[pos].tabIndex = 0;
    cells[pos].focus();
  }
  return {
    el,
    paint(cellOf) {
      for (const cell of cells) {
        const index = Number(cell.dataset.index);
        const spec = cellOf(index) || { empty: true };
        const segs = (spec.segments || []).filter((s) => s.fraction > 0.0005);
        cell._bars.replaceChildren(...segs.map((s) => {
          const i = h('i');
          i.style.width = `${(s.fraction * 100).toFixed(2)}%`;
          i.style.background = s.color;
          return i;
        }));
        // `fill` (0 to 1): the bars only that high, from the bottom (a hand's weight in the range).
        cell._bars.style.top = spec.fill != null && !spec.empty ? `${((1 - Math.max(0, Math.min(1, spec.fill))) * 100).toFixed(2)}%` : '';
        cell.classList.toggle('empty', !!spec.empty || !segs.length);
        cell.classList.toggle('dim', !!spec.dim);
        cell.classList.toggle('hero', !!spec.hero);
        cell.classList.toggle('hot', !!spec.hot);
        cell.setAttribute('aria-label', spec.describe || CLASS_NAMES[index]);
      }
    },
    focus(index) {
      const pos = cells.findIndex((c) => Number(c.dataset.index) === index);
      if (pos >= 0) move(pos);
    },
  };
}
