// theta app: the Ladder view of the postflop page (design B, results/nodelock_ladder_2026-12-20/mockups): "what if
// this player over-folds by 5, 10, 20 points?" as one column per step.
//
//   ladderPanel(opts)   the setup row (player, leak, steps, earlier decisions at theory, Run), then Theory and each
//                       step as a column: the leak's frequency, the other player's reply (bar, mix, 13x13 by hand
//                       class), both players' EV; the lines that change most below. Clicking a column opens that
//                       step's solved tree (Theory goes back to the spot). The model is laddermodel.js.
//
//   opts: { record, names, node, picked, busy, setup, onSetup(setup), onRun(setup), onPick(col), onExport(fmt),
//           saved: [{ index, name }], onSaved(index), unit }

import { h, fmt, button, listField, select, segmented } from './ui.js';
import { decorate } from './actions.js';
import { CLASS_NAMES, cellOf } from './range.js';
import { readSteps, LEAKS, leaksFor, ladderColumns, changedLines, playerName, leakFrequency, actionWord, lineWords } from './laddermodel.js';

/** How the next ladder runs. @typedef {{ leak: string, steps: string, earlier?: boolean }} Setup */
/**
 * @typedef {{ record?: Ladder | null, names: import('./simsmodel.js').Pos | null, node?: { player?: string, actions?: Array<{ action: string }> } | null, picked?: string | null, reply?: number, busy?: boolean, unit?: string,
 *   setup: Setup, saved?: Array<{ index: number, name: string }>, savedIndex?: number | null, onSetup: (s: Setup) => void, onRun: (s: Setup) => void, onExport: (kind: 'csv' | 'json') => void,
 *   onSaved?: (index: number) => void, onPick?: (column: ReturnType<typeof ladderColumns>[number]) => void, onReply?: (index: number) => void, [more: string]: any }} Panel (any: what postflop/ladder.js passes besides)
 */

/** @typedef {import('./laddermodel.js').Ladder} Ladder */
/** @typedef {import('./actions.js').Decorated<{ kind: string, size?: number, label: string, frequency: number }>} Deco */

/** @param {string} short */
function actKind(short) {
  if (short === 'f') return { kind: 'fold' };
  if (short === 'x') return { kind: 'check' };
  if (short === 'c') return { kind: 'call' };
  if (short === 'allin') return { kind: 'allin' };
  return { kind: short?.[0] === 'r' ? 'raise' : 'bet', size: Number(String(short).slice(1)) || 0 };
}

/** The reply's actions with the app's colours, most aggressive first (each keeps its index).
 *  @param {Array<{ short: string, frequency: number }>} actions @returns {Deco[]} */
function colours(actions) {
  return decorate(actions.map((a) => ({ ...actKind(a.short), label: actionWord(a.short), frequency: a.frequency })));
}

/** @param {Deco[]} deco @param {number} width */
function mixBar(deco, width) {
  const b = h('span', { class: 'ld-bar', style: { width: `${width}px` } });
  for (const a of deco) if (a.frequency > 0) b.append(h('span', { style: { width: `${a.frequency * 100}%`, background: a.color }, title: `${a.label} ${fmt.pct(a.frequency)}` }));
  return b;
}

/** A 13x13 of the reply by hand class: each cell split by action, as the main grid; empty where the class is not in
 *  range. Drawn on a canvas (fixed size: ranges never scroll).
 *  @param {Deco[]} deco @param {Ladder['theory']['replies'][number]['grid']} grid @param {number} px */
function miniGrid(deco, grid, px) {
  const c = h('canvas', { class: 'ld-grid', width: px * 2, height: px * 2, style: { width: `${px}px`, height: `${px}px` }, 'aria-label': 'Reply by hand class' });
  const ctx = c.getContext?.('2d');
  if (!ctx) return c;
  const cell = (px * 2) / 13;
  const st = typeof getComputedStyle === 'function' ? getComputedStyle(document.documentElement) : null;
  const empty = st?.getPropertyValue('--rv-empty').trim() || '#ecece8';
  const gap = st?.getPropertyValue('--rv-gap').trim() || '#f6f6f4';
  ctx.fillStyle = gap;
  ctx.fillRect(0, 0, px * 2, px * 2);
  for (let k = 0; k < 169; k++) {
    const { i, j } = cellOf(k);
    const [x, y] = [j * cell, i * cell];
    const g = grid[CLASS_NAMES[k]];
    if (!g) { ctx.fillStyle = empty; ctx.fillRect(x + 1, y + 1, cell - 2, cell - 2); continue; }
    let left = x + 1;
    const w = cell - 2;
    for (const a of deco) {
      const f = g.strategy?.[a.index] ?? 0;
      if (!(f > 0)) continue;
      ctx.fillStyle = a.color;
      ctx.fillRect(left, y + 1, w * f, cell - 2);
      left += w * f;
    }
  }
  return c;
}

/** @param {Panel} o */
function setupRow(o) {
  const s = o.setup;
  const allowed = leaksFor(o.node?.actions);
  const leakSel = select(allowed.map(([k, label]) => [k, label]), allowed.some(([k]) => k === s.leak) ? s.leak : allowed[0]?.[0], (v) => o.onSetup({ ...s, leak: v }), { label: 'Leak' });
  leakSel.title = (LEAKS.find(([k]) => k === s.leak) || [])[2] || '';
  const steps = h('input', { type: 'text', value: s.steps, 'aria-label': 'Steps (points)', title: 'Points of the range the leak moves, per step', style: { width: '96px' } });
  listField(steps, readSteps);
  steps.addEventListener('change', () => o.onSetup({ ...s, steps: steps.value }));
  const earlier = h('input', { type: 'checkbox', checked: s.earlier !== false });
  earlier.addEventListener('change', () => o.onSetup({ ...s, earlier: earlier.checked }));
  const who = playerName(o.node?.player || 'OOP', o.names);
  if (!allowed.length) return h('div', { class: 'ld-setup small' }, h('b', null, who), h('span', { class: 'faint' }, 'no leak to model here'));
  return h('div', { class: 'ld-setup small' },
    h('b', null, who), leakSel,
    h('span', { class: 'muted' }, 'steps'), steps,
    h('label', { class: 'chk', title: `${who}'s earlier decisions on this line locked as solved` }, earlier, `earlier ${who} nodes at theory`),
    h('span', { class: 'bar-spacer' }),
    button('Run ladder', () => o.onRun({ ...s, steps: steps.value, leak: leakSel.value }), { kind: 'sm primary', disabled: !!o.busy }));
}

/** @param {Panel} o */
export function ladderPanel(o) {
  const { record, names } = o;
  const parts = [];
  const saved = o.saved || [];
  const head = h('div', { class: 'ld-head' },
    saved.length > 1 ? select(saved.map((x) => [String(x.index), x.name]), String(o.savedIndex ?? saved[saved.length - 1].index), (v) => o.onSaved?.(Number(v)), { label: 'Saved ladders' }) : h('span'),
    record ? h('span', { class: 'row', style: { alignItems: 'center', gap: '4px' } },
      button('CSV', () => o.onExport('csv'), { kind: 'ghost sm', ico: 'download', title: 'Export the ladder as CSV' }),
      button('JSON', () => o.onExport('json'), { kind: 'ghost sm', ico: 'download', title: 'Export the ladder as JSON' }),
      o.onRemove ? button('Remove', () => o.onRemove(), { kind: 'ghost sm', title: 'Forget this ladder; its solved steps stay on the disk' }) : null) : null);
  parts.push(head, setupRow(o));
  if (!record) return h('div', { class: 'ld' }, parts);
  const cols = ladderColumns(record, names);
  const replies = cols[0]?.replies || [];
  const ri = Math.min(o.reply ?? 0, Math.max(0, replies.length - 1));
  if (replies.length > 1) {
    parts.push(segmented(replies.map((r, i) => [String(i), `${r.player} ${r.when}`, r.line]), String(ri), (v) => o.onReply?.(Number(v)), { label: 'Reply', small: true }));
  }
  const who = playerName(record.player, names);
  const unit = o.unit || 'bb';
  const grids = h('div', { class: 'ld-cols', style: { gridTemplateColumns: `repeat(${cols.length}, minmax(0, 1fr))` } }, cols.map((c) => {
    const rep = c.replies[ri];
    const deco = rep ? colours(rep.actions) : [];
    const lf = leakFrequency(c, record);
    const el = h('button', { type: 'button', class: `ld-col${o.picked === c.key ? ' pick' : ''}`, title: c.key === 'theory' ? 'The spot as solved' : c.file ? 'Open this step\'s solved tree' : 'No tree saved for this step', disabled: c.key !== 'theory' && !c.file },
      h('span', { class: 'ld-ct' }, h('b', null, c.label), h('span', { class: 'small muted', title: `${who} ${actionWord(record.to)} this % of the time${c.capped ? ` (the range had ${fmt.num(c.applied, 1)} points to move)` : ''}` }, `${who} ${actionWord(record.to)} ${fmt.pct(lf)}${c.capped ? '*' : ''}`)),
      rep ? h('span', { class: 'small muted ld-line', title: lineWords(rep.line, names) }, `${rep.player} after ${lineWords(rep.line, names)}`) : null,
      rep ? mixBar(deco, 160) : null,
      rep ? h('span', { class: 'small ld-mix' }, deco.map((a) => h('span', null, h('span', { class: 'sw', style: { background: a.color } }), `${a.label} ${fmt.pct(a.frequency)}`))) : null,
      rep ? miniGrid(deco, rep.grid, 150) : null,
      h('dl', { class: 'kv' },
        /** @type {const} */ (['oop', 'ip']).flatMap((p) => [
          h('dt', null, `${playerName(p, names)} EV`),
          h('dd', { title: c.exploitability != null ? `Solved to ${fmt.num(c.exploitability, 2)} % of the pot on average${c.weakerSide ? ` (${c.weakerSide})` : ''}` : '', class: c.key === 'theory' ? '' : ((c.change[p] ?? 0) > 0 ? 'up' : (c.change[p] ?? 0) < 0 ? 'down' : '') }, c.key === 'theory' ? `${fmt.num(c.ev[p], 2)} ${unit}` : `${fmt.signed(c.change[p], 2)} ${unit}`)])));
    el.addEventListener('click', () => o.onPick?.(c));
    return el;
  }));
  parts.push(grids);
  const lines = changedLines(record, names, 5);
  if (lines.length) {
    parts.push(h('table', { class: 'tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Lines that change most'), h('th', null, ''), (record.rows || []).map((r) => h('th', { class: 'num' }, `+${r.points}`)))),
      h('tbody', null, lines.map((l) => h('tr', null, h('td', { title: l.path }, lineWords(l.line, names)), h('td', null, `${l.player} ${actionWord(l.action)}`),
        l.change.map((x) => h('td', { class: 'num' }, x == null ? '–' : fmt.signed(x * 100, 0))))))));
  }
  if (record.cancelled) parts.push(h('span', { class: 'pill warn' }, 'cancelled'));
  return h('div', { class: 'ld' }, parts);
}
