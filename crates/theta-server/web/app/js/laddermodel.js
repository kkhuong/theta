// theta app: the exploit ladder's model (postflop_ladder's record → what the Ladder view shows). No DOM, so tests run it
// in plain node (crates/theta-server/tests/ladder_model.rs).
//
//   parseSteps(text)                 "+5 +10 +20" / "5,10,20" → [5, 10, 20] (sorted, unique, 0 < x ≤ 100) or an error
//   playerName(who, names)           'OOP' / 'IP' → our position name (names = { oop: 'BB', ip: 'BTN' })
//   LEAKS                            [key, label, tip] of postflop_ladder's leaks, in menu order
//   leaksFor(actions)                the leaks a decision allows (by its actions' kinds)
//   ladderColumns(record, names)     Theory and one column per step: the locked decision as played, both players' EV
//                                    and change, the other player's replies (actions by short name, frequencies, per
//                                    hand class), the step's tree file
//   changedLines(record, names, n)   the lines that change most over the ladder: one row per (line, action), its change
//                                    at every step, largest first
//   ladderArgs(setup)                postflop_ladder's arguments (saveTo: the step trees' folder; a server confined to a
//                                    folder takes a relative one from its root)

import { weakerSide } from './problem.js';
import { PASSIVE } from './actions.js';
import { readSizes, sizeIn, sizeParts } from './typed.js';

/** @import { Arguments, Answers } from '#types/operations' */
/** @typedef {import('./simsmodel.js').Pos} Pos */
/** @typedef {Answers['postflop_ladder']} Ladder */
/** A step of the ladder, or the theory it starts from. @typedef {Partial<Ladder['rows'][number]> & Ladder['theory']} Row */

/** @type {Array<[string, string, string]>} */
export const LEAKS = [
  ['overfold', 'over-folds', 'Calls become folds, lowest call EV first'],
  ['overcall', 'over-calls', 'Folds become calls, highest call EV first'],
  ['underbluff', 'under-bluffs', 'Bets and raises with the least equity become checks (folds facing a bet)'],
  ['passive', 'bets / raises less', 'Bets and raises become checks or calls, the smallest EV gain first; +100: never'],
];

/** The steps as their field looks at them: why a part is none, or what was read where a comma could have been meant otherwise. @param {string} text @returns {{ why?: string, shown?: string }} */
export function readSteps(text) {
  return text.trim() ? { ...readSizes(text.replaceAll('+', ' '), { unit: '', allIn: [], like: '+5 +10 +20' }) } : {};
}

/** @param {string | null | undefined} text */
export function parseSteps(text) {
  const parts = sizeParts(text).map((s) => s.replace(/^\+/, '')).filter(Boolean);
  if (!parts.length) throw new Error('steps: e.g. +5 +10 +20');
  /** @type {number[]} */
  const out = [];
  for (const p of parts) {
    const x = sizeIn(p);
    if (!Number.isFinite(x) || x <= 0 || x > 100) throw new Error(`steps: "${p}" is not 0 < points ≤ 100`);
    if (!out.includes(x)) out.push(x);
  }
  return out.sort((a, b) => a - b);
}

/** @param {string} who @param {Pos | null | undefined} names */
export function playerName(who, names) {
  const k = String(who).toLowerCase() === 'oop' ? 'oop' : 'ip';
  return names?.[k] || String(who).toUpperCase();
}

/** @type {Record<string, string>} */
const WORDS = { ...PASSIVE, allin: 'all-in' };
/** An action of a ladder in words; a size stays b33 or r55. @param {string | null | undefined} short */
export const actionWord = (short) => WORDS[short ?? ''] ?? String(short ?? '');
/** A line of a ladder in words: "OOP x, IP b33" is "BB check, BTN b33"; the first decision has no line. @param {string | null | undefined} line @param {import('./simsmodel.js').Pos | null} names */
export const lineWords = (line, names) => (!line || line === 'root' ? 'first decision' : line.split(', ').map((step) => { const [who, ...act] = step.split(' '); return `${/^(oop|ip)$/i.test(who) ? playerName(who, names) : who} ${actionWord(act.join(' '))}`; }).join(', '));

/** Leaks the decision allows: overfold / overcall need a fold and a call; the others a bet or raise.
 *  @param {Array<{ action: string }> | null | undefined} actions */
export function leaksFor(actions) {
  const kinds = new Set((actions || []).map((a) => (a.action === 'fold' ? 'fold' : a.action === 'check' || a.action === 'call' ? 'passive' : 'aggressive')));
  const facing = (actions || []).some((a) => a.action === 'call');
  return LEAKS.filter(([k]) => {
    if (k === 'overfold' || k === 'overcall') return kinds.has('fold') && facing;
    return kinds.has('aggressive');
  });
}

/** "OOP x, IP b33" → "BB x, BTN b33". @param {Pos | null | undefined} names @param {string | null | undefined} line */
function lineIn(names, line) {
  return String(line ?? '').replace(/\b(OOP|IP)\b/g, (w) => playerName(w, names));
}

/** @param {string} label @param {Row} row @param {Ladder['theory']} theory @param {Pos | null | undefined} names @param {number} k */
function column(label, row, theory, names, k) {
  // "after b10" (a token) -> "after r50" (the action's short name at the locked decision).
  /** @param {string} tok */
  const shortOf = (tok) => (theory.node || []).find((a) => a.token === tok)?.short || tok;
  /** @param {string} at */
  const when = (at) => (at === 'before' ? 'before' : `after ${shortOf(String(at).replace(/^after /, ''))}`);
  const ev = { oop: row.game_value?.oop ?? null, ip: row.game_value?.ip ?? null };
  const change = k === 0 ? { oop: 0, ip: 0 } : { oop: row.change?.oop ?? null, ip: row.change?.ip ?? null };
  return {
    key: k === 0 ? 'theory' : `+${row.points}`,
    label,
    points: row.points ?? 0,
    applied: row.applied ?? 0,
    node: (row.node || []).map((a) => ({ short: a.short, label: a.label, frequency: a.frequency })),
    ev,
    change,
    nodeEv: { oop: row.node_ev?.oop ?? null, ip: row.node_ev?.ip ?? null },
    replies: (row.replies || []).map((r) => ({
      path: r.path,
      at: r.at,
      when: when(r.at),
      player: playerName(r.player, names),
      line: lineIn(names, r.line),
      actions: (r.actions || []).map((a) => ({ short: a.short, label: a.label, frequency: a.frequency })),
      grid: r.grid || {},
    })),
    file: row.file ?? null,
    capped: k > 0 && row.applied != null && row.points - row.applied > 0.05,
    iterations: row.run?.iterations ?? null,
    exploitability: row.run?.exploitability_pct ?? null,
    weakerSide: weakerSide(row.run)?.text ?? null,
  };
}

/** @param {Ladder | null | undefined} record @param {Pos | null | undefined} names */
export function ladderColumns(record, names) {
  if (!record?.theory) return [];
  const cols = [column('Theory', { ...record.theory, points: 0, applied: 0 }, record.theory, names, 0)];
  (record.rows || []).forEach((row, i) => cols.push(column(`+${fmtPoints(row.points)}`, row, record.theory, names, i + 1)));
  return cols;
}

/** @param {number} x */
export function fmtPoints(x) {
  return Number.isInteger(x) ? String(x) : String(Math.round(x * 10) / 10);
}

/** The frequency of the action the leak moves to, in the locked decision (the fold of an over-folder).
 *  @param {{ node: Array<{ short: string, frequency: number }> }} col @param {{ to: string }} record */
export function leakFrequency(col, record) {
  const a = col.node.find((x) => x.short === record.to);
  return a ? a.frequency : null;
}

/** @param {Ladder | null | undefined} record @param {Pos | null | undefined} names @param {number} [n] */
export function changedLines(record, names, n = 5) {
  /** @type {Map<string, { path: string, line: string, player: string, action: string, before: number, change: Array<number | null> }>} */
  const rows = new Map();
  const steps = record?.rows || [];
  steps.forEach((row, i) => {
    for (const l of row.lines || []) {
      const key = `${l.path}|${l.action}`;
      const row = rows.get(key) ?? { path: l.path, line: lineIn(names, l.line), player: playerName(l.player, names), action: l.action, before: l.before, change: new Array(steps.length).fill(null) };
      row.change[i] = l.change;
      rows.set(key, row);
    }
  });
  /** @param {{ change: Array<number | null> }} r */
  const size = (r) => Math.max(...r.change.map((x) => Math.abs(x ?? 0)));
  return [...rows.values()].sort((a, b) => size(b) - size(a)).slice(0, n);
}

/** The setup the form sends: postflop_ladder's arguments.
 *  @param {{ handle: string, line: string, leak: Arguments['postflop_ladder']['leak'], steps: string, earlier?: boolean, accuracy?: number | string | null, maxIterations?: number | string | null, accuracyOf?: Arguments['postflop_ladder']['accuracy_of'], saveTo?: string | null }} options */
export function ladderArgs({ handle, line, leak, steps, earlier = true, accuracy, maxIterations, accuracyOf, saveTo }) {
  /** @type {Arguments['postflop_ladder']} */
  const args = { handle, line, leak, steps: parseSteps(steps), earlier_at_theory: !!earlier };
  if (saveTo) args.save_to = saveTo;
  if (accuracy != null && accuracy !== '') args.accuracy = Number(accuracy);
  if (accuracyOf) args.accuracy_of = accuracyOf;
  if (maxIterations != null && maxIterations !== '') args.max_iterations = Math.round(Number(maxIterations));
  return args;
}
