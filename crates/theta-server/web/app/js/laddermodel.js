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

export const LEAKS = [
  ['overfold', 'over-folds', 'Calls become folds, lowest call EV first'],
  ['overcall', 'over-calls', 'Folds become calls, highest call EV first'],
  ['underbluff', 'under-bluffs', 'Bets and raises with the least equity become checks (folds facing a bet)'],
  ['passive', 'bets / raises less', 'Bets and raises become checks or calls, the smallest EV gain first; +100: never'],
];

export function parseSteps(text) {
  const parts = String(text ?? '').split(/[\s,;]+/).map((s) => s.trim().replace(/^\+/, '').replace(/%$/, '')).filter(Boolean);
  if (!parts.length) throw new Error('steps: e.g. +5 +10 +20');
  const out = [];
  for (const p of parts) {
    const x = Number(p);
    if (!Number.isFinite(x) || x <= 0 || x > 100) throw new Error(`steps: "${p}" is not 0 < points ≤ 100`);
    if (!out.includes(x)) out.push(x);
  }
  return out.sort((a, b) => a - b);
}

export function playerName(who, names) {
  const k = String(who).toLowerCase() === 'oop' ? 'oop' : 'ip';
  return names?.[k] || String(who).toUpperCase();
}

/** Leaks the decision allows: overfold / overcall need a fold and a call; the others a bet or raise. */
export function leaksFor(actions) {
  const kinds = new Set((actions || []).map((a) => (a.action === 'fold' ? 'fold' : a.action === 'check' || a.action === 'call' ? 'passive' : 'aggressive')));
  const facing = (actions || []).some((a) => a.action === 'call');
  return LEAKS.filter(([k]) => {
    if (k === 'overfold' || k === 'overcall') return kinds.has('fold') && facing;
    return kinds.has('aggressive');
  });
}

/** "OOP x, IP b33" → "BB x, BTN b33". */
function lineIn(names, line) {
  return String(line ?? '').replace(/\b(OOP|IP)\b/g, (w) => playerName(w, names));
}

function column(label, row, theory, names, k) {
  // "after b10" (a token) -> "after r50" (the action's short name at the locked decision).
  const shortOf = (tok) => (theory.node || []).find((a) => a.token === tok)?.short || tok;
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

export function ladderColumns(record, names) {
  if (!record?.theory) return [];
  const cols = [column('Theory', { ...record.theory, points: 0, applied: 0 }, record.theory, names, 0)];
  (record.rows || []).forEach((row, i) => cols.push(column(`+${fmtPoints(row.points)}`, row, record.theory, names, i + 1)));
  return cols;
}

export function fmtPoints(x) {
  return Number.isInteger(x) ? String(x) : String(Math.round(x * 10) / 10);
}

/** The frequency of the action the leak moves to, in the locked decision (the fold of an over-folder). */
export function leakFrequency(col, record) {
  const a = col.node.find((x) => x.short === record.to);
  return a ? a.frequency : null;
}

export function changedLines(record, names, n = 5) {
  const rows = new Map();
  const steps = record?.rows || [];
  steps.forEach((row, i) => {
    for (const l of row.lines || []) {
      const key = `${l.path}|${l.action}`;
      if (!rows.has(key)) rows.set(key, { path: l.path, line: lineIn(names, l.line), player: playerName(l.player, names), action: l.action, before: l.before, change: new Array(steps.length).fill(null) });
      rows.get(key).change[i] = l.change;
    }
  });
  const size = (r) => Math.max(...r.change.map((x) => Math.abs(x ?? 0)));
  return [...rows.values()].sort((a, b) => size(b) - size(a)).slice(0, n);
}

/** The setup the form sends: postflop_ladder's arguments. */
export function ladderArgs({ handle, line, leak, steps, earlier = true, accuracy, maxIterations, accuracyOf, saveTo }) {
  const args = { handle, line, leak, steps: parseSteps(steps), earlier_at_theory: !!earlier };
  if (saveTo) args.save_to = saveTo;
  if (accuracy != null && accuracy !== '') args.accuracy = Number(accuracy);
  if (accuracyOf) args.accuracy_of = accuracyOf;
  if (maxIterations != null && maxIterations !== '') args.max_iterations = Math.round(Number(maxIterations));
  return args;
}
