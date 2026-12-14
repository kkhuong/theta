// The 13x13 grid of preflop hand classes.
//
// Class indices are the API's (see crates/theta-core/src/hands.rs): a cell of a
// 13x13 table with rank 0 = deuce, pairs on the diagonal, suited hands at
// high * 13 + low and offsuit hands at low * 13 + high. The grid is drawn the
// usual way round: aces top left, suited hands above the diagonal.

import { h } from '../dom.js';
import { registerKeys } from '../commands.js';

// The keys handled below, for Help > Keyboard Shortcuts.
registerKeys('Hand grid', [['Arrow keys', 'move between hands'], ['Home End', 'first / last hand of the row'], ['Enter or Space', 'set or toggle the hand where the grid can be edited'], ['Shift+F10 or right click', 'the commands of the action (range grid of a hand)']], 32);

const RANKS = '23456789TJQKA';

export const CLASS_COUNT = 169;

export const CLASS_NAMES = Array.from({ length: CLASS_COUNT }, (_, index) => {
  const a = Math.floor(index / 13);
  const b = index % 13;
  if (a === b) return RANKS[a] + RANKS[a];
  return a > b ? RANKS[a] + RANKS[b] + 's' : RANKS[b] + RANKS[a] + 'o';
});

export const CLASS_INDEX = new Map(CLASS_NAMES.map((name, index) => [name, index]));

/**
 * Creates a grid. `paint(cellOf)` redraws it, where cellOf(index) returns
 *   { fraction, color, on, value, describe }
 * - fraction 0..1: how much of the cell is filled, from the left;
 * - color / on: CSS colours of the fill and of text on it;
 * - value: optional second line of text;
 * - describe: optional accessible description of the cell.
 * or null for an empty cell. Instead of one fill a cell may have
 * - segments: [{ fraction, color }] side by side from the left (the rest stays empty), or
 * - pie: the same list drawn as a pie in the middle of the cell;
 * and with either kind or none
 * - dim: true greys the cell out (a hand the player no longer holds).
 *
 * Options: label (accessible name), onHover(index | null, event), onToggle(index, event)
 * (makes cells act as buttons), onStroke(index, phase, event) for painting with the
 * pointer held down (phase 'start' | 'move' | 'end'; index null at the end), onContext(index,
 * event). One cell is in the tab order; arrow keys move.
 */
export function createGrid({ label, onHover, onToggle, onStroke, onContext }) {
  const cells = new Array(CLASS_COUNT);
  let current = CLASS_INDEX.get('AA');

  const el = h('div', { class: 'grid' + (onToggle || onStroke ? ' editable' : ''), role: 'grid', 'aria-label': label });
  for (let row = 0; row < 13; row++) {
    const rowEl = h('div', { class: 'grid-row', role: 'row' });
    for (let col = 0; col < 13; col++) {
      const index = (12 - row) * 13 + (12 - col);
      const name = CLASS_NAMES[index];
      const kind = row === col ? 'pair' : row < col ? 'suited' : 'offsuit';
      const fillText = h('span', { class: 'cell-text', 'aria-hidden': 'true' });
      const fill = h('span', { class: 'cell-fill' }, fillText);
      const text = h('span', { class: 'cell-text' });
      const cell = h('div', { class: `cell ${kind}`, role: 'gridcell', tabIndex: index === current ? 0 : -1 }, text, fill);
      cell.dataset.index = index;
      cells[index] = { cell, fill, text, fillText, name, row, col };
      rowEl.append(cell);
    }
    el.append(rowEl);
  }

  const indexOf = (target) => {
    const cell = target.closest?.('.cell');
    return cell ? Number(cell.dataset.index) : null;
  };

  const focusCell = (index) => {
    cells[current].cell.tabIndex = -1;
    current = index;
    cells[current].cell.tabIndex = 0;
    cells[current].cell.focus();
  };

  if (onHover) {
    el.addEventListener('mouseover', (e) => {
      const index = indexOf(e.target);
      if (index != null) onHover(index, e);
    });
    el.addEventListener('mouseleave', () => onHover(null));
    el.addEventListener('focusin', (e) => {
      const index = indexOf(e.target);
      if (index != null) onHover(index);
    });
    el.addEventListener('focusout', () => onHover(null));
  }

  if (onToggle) {
    el.addEventListener('click', (e) => {
      const index = indexOf(e.target);
      if (index == null) return;
      focusCell(index);
      onToggle(index, e);
    });
  }

  if (onStroke) {
    let painting = false;
    let last = null;
    el.addEventListener('pointerdown', (e) => {
      const index = indexOf(e.target);
      if (index == null || e.button !== 0) return;
      painting = true;
      last = index;
      focusCell(index);
      onStroke(index, 'start', e);
      e.preventDefault();
    });
    el.addEventListener('pointerover', (e) => {
      if (!painting) return;
      const index = indexOf(e.target);
      if (index == null || index === last) return;
      last = index;
      onStroke(index, 'move', e);
    });
    const end = (e) => {
      if (!painting) return;
      painting = false;
      onStroke(null, 'end', e);
    };
    window.addEventListener('pointerup', end);
    window.addEventListener('pointercancel', end);
  }

  if (onContext) {
    el.addEventListener('contextmenu', (e) => {
      const index = indexOf(e.target);
      if (index == null) return;
      e.preventDefault();
      onContext(index, e);
    });
  }

  el.addEventListener('keydown', (e) => {
    const index = indexOf(e.target);
    if (index == null) return;
    let { row, col } = cells[index];
    switch (e.key) {
      case 'ArrowLeft': col = Math.max(0, col - 1); break;
      case 'ArrowRight': col = Math.min(12, col + 1); break;
      case 'ArrowUp': row = Math.max(0, row - 1); break;
      case 'ArrowDown': row = Math.min(12, row + 1); break;
      case 'Home': col = 0; break;
      case 'End': col = 12; break;
      case 'Enter':
      case ' ':
        if (!onToggle && !onStroke) return;
        e.preventDefault();
        if (onToggle) onToggle(index, e);
        else {
          onStroke(index, 'start', e);
          onStroke(null, 'end', e);
        }
        return;
      default:
        return;
    }
    e.preventDefault();
    focusCell((12 - row) * 13 + (12 - col));
  });

  function paint(cellOf) {
    for (let index = 0; index < CLASS_COUNT; index++) {
      const { cell, fill, text, fillText, name } = cells[index];
      const spec = cellOf(index);
      const fraction = spec ? Math.max(0, Math.min(1, spec.fraction)) : 0;
      const lines = [h('span', { class: 'cell-name' }, name)];
      if (spec?.value != null) lines.push(h('span', { class: 'cell-value' }, spec.value));
      text.replaceChildren(...lines);
      fillText.replaceChildren(...lines.map((line) => line.cloneNode(true)));
      const bands = spec?.segments || null;
      const pie = spec?.pie || null;
      cell.classList.toggle('empty', fraction === 0 && !bands && !pie);
      cell.classList.toggle('removed', !!spec?.dim);
      cell.classList.toggle('banded', !!bands);
      cell.setAttribute('aria-label', spec?.describe ?? name);
      cell.style.backgroundImage = bands ? bandsBackground(bands) : '';
      cells[index].pie?.remove();
      cells[index].pie = null;
      if (pie) {
        const disc = h('span', { class: 'cell-pie', 'aria-hidden': 'true' });
        disc.style.background = pieBackground(pie);
        cells[index].pie = disc;
        cell.insertBefore(disc, text);
      }
      if (fraction === 0 || bands || pie) {
        fill.hidden = true;
        continue;
      }
      fill.hidden = false;
      fill.style.width = `${fraction * 100}%`;
      fill.style.background = spec.color;
      // The copy of the text inside the fill is as wide as the whole cell, so the
      // two copies coincide and the label changes colour exactly at the fill's edge.
      fillText.style.width = `${100 / fraction}%`;
      fillText.style.color = spec.on;
    }
  }

  paint(() => null);
  return { el, paint, focus: focusCell, cellEl: (index) => cells[index].cell };
}

/** Segments side by side as a CSS background; what they leave over shows the cell's own colour. */
export function bandsBackground(segments) {
  const stops = [];
  let at = 0;
  for (const segment of segments) {
    const to = Math.min(1, at + Math.max(0, segment.fraction));
    if (to > at) stops.push(`${segment.color} ${(at * 100).toFixed(2)}% ${(to * 100).toFixed(2)}%`);
    at = to;
  }
  if (!stops.length) return '';
  if (at < 1) stops.push(`transparent ${(at * 100).toFixed(2)}% 100%`);
  return `linear-gradient(to right, ${stops.join(', ')})`;
}

function pieBackground(segments) {
  const stops = [];
  let at = 0;
  for (const segment of segments) {
    const to = Math.min(1, at + Math.max(0, segment.fraction));
    if (to > at) stops.push(`${segment.color} ${(at * 360).toFixed(1)}deg ${(to * 360).toFixed(1)}deg`);
    at = to;
  }
  if (at < 1) stops.push(`var(--act-inactive, var(--line-strong)) ${(at * 360).toFixed(1)}deg 360deg`);
  return `conic-gradient(${stops.join(', ')})`;
}
