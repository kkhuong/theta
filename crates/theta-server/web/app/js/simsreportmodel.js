// theta app: the Sims reports' model (flop, turn and river reports; the redesign's StudyReport / TurnReport /
// RiverReport boards). No DOM; imports only simsmodel.js and problem.js, so tests run it in plain node
// (crates/theta-server/tests/sims_report_model.rs).
//
// A report is a **doc**: { kind: 'flop'|'turn'|'river', pot, behind, first, reply, rows, settle, ... } where first is
// the out-of-position player's first decision and reply the in-position player's after a check, each
// { actor: 'oop'|'ip', acts } (acts ordered most aggressive first, each with its index into the rows' arrays), and
// every row is one flop or one card:
//   { id: 'Ks7d2c' | '4h', cards: ['Ks', '7d', '2c'], w, tex | groups, first: [freq by act.index], reply: [...],
//     p: { oop: { ev, eq, eqr }, ip: { ev, eq, eqr } }, settled: true|false|null, warn }
// EVs are GTO Wizard's: the share of the pot from this street on (the chips put in before the street are not counted),
// so both players' EVs add up to the pot in chip EV; EQR = EV / (EQ x pot).
//
//   fromFlopReport(report, ctx)            a postflop_report answer (or report_queue's result, or a partial)
//   fromTurnCards(first, reply, ctx)       two postflop_turn_cards answers: OOP first, IP after the check
//   fromRiverNodes(chance, first, reply, ctx)  postflop_node answers at the river chance node and per card
//   cardGroups(board, card)                overcard, pairs_top, pairs_lower, flush, straight, blank (theta's
//                                          postflop_turn_cards rules, also on a four-card board)
//   keepRow, sortRows, average, columnsOf, groupRowsOf   the views' filters, sorting and weighted averages

import { unitOf } from './answerunit.js';
import { bb, orderActions, stopLabel, unitSuffix } from './simsmodel.js';
import { skippedText } from './problem.js';

/**
 * What a turn or river report says of its solve (`s`: postflop_solve's answer): { settled: false, movement_pp } a limit stopped it
 * still moving; { settled: true }; { stop } it reached its accuracy before it had settled (stopLabel's Target); null: solved
 * without the check.
 */
export function settleVerdict(s) {
  const w = s?.settle_warning || s?.run?.settle_warning;
  if (w) return { settled: false, movement_pp: w.movement_pp ?? null };
  if (s?.run?.settle?.settled === true || s?.settle?.settled === true) return { settled: true };
  const stop = s?.run?.settle ? stopLabel(s) : null;
  return stop ? { settled: null, stop } : null;
}

const RANKS = 'AKQJT98765432';
const LOW = '23456789TJQKA';

export const GROUPS = [['overcard', 'Overcards'], ['pairs_top', 'Pairs the top card'], ['pairs_lower', 'Pairs a lower card'], ['flush', 'Flush cards'], ['straight', 'Straight cards'], ['blank', 'Blanks']];

/** Five-rank windows (by their low end, ace low too) that hold at least three different ranks of `ranks` (0 = 2 .. 12 = A). */
function windows(ranks) {
  let mask = 0;
  for (const r of ranks) { mask |= 1 << (r + 1); if (r === 12) mask |= 1; }
  const out = [];
  for (let lo = 0; lo < 10; lo++) {
    let m = (mask >> lo) & 0x1f;
    let n = 0;
    while (m) { n += m & 1; m >>= 1; }
    if (n >= 3) out.push(lo);
  }
  return out;
}
/** The groups of a card dealt on a board (the flop, or the flop and turn): never empty, a card in no other group is a blank. */
export function cardGroups(board, card) {
  const rk = (c) => LOW.indexOf(c[0].toUpperCase());
  const ranks = board.map(rk);
  const rank = rk(card);
  const top = Math.max(...ranks);
  const out = [];
  if (rank > top) out.push('overcard');
  else if (rank === top) out.push('pairs_top');
  else if (ranks.includes(rank)) out.push('pairs_lower');
  if (board.filter((c) => c[1].toLowerCase() === card[1].toLowerCase()).length >= 2) out.push('flush');
  if (!ranks.includes(rank)) {
    const before = windows(ranks);
    if (windows([...ranks, rank]).some((lo) => !before.includes(lo))) out.push('straight');
  }
  if (!out.length) out.push('blank');
  return out;
}

/** A flop's texture: high card ('A'..'T', '9 or lower'), pairing, suits, connected (three ranks within a five-rank window). */
export function flopTexture(cards) {
  const r = cards.map((c) => c[0].toUpperCase());
  const ns = new Set(cards.map((c) => c[1].toLowerCase())).size;
  const nr = new Set(r).size;
  const high = r.slice().sort((a, b) => RANKS.indexOf(a) - RANKS.indexOf(b))[0];
  const v = r.map((c) => LOW.indexOf(c));
  return {
    high: '98765432'.includes(high) ? '9 or lower' : high,
    pairing: nr === 3 ? 'unpaired' : nr === 2 ? 'paired' : 'trips',
    suits: ns === 3 ? 'rainbow' : ns === 2 ? 'two-tone' : 'monotone',
    connected: nr === 3 && windows(v).length > 0,
  };
}
/** The server's texture names to the view's: suits rainbow / twotone / mono, pair, conn, high. */
function tex(t) {
  const s = String(t.suits || '').toLowerCase();
  return { high: t.high, pair: t.pairing, suits: s.startsWith('rain') ? 'rainbow' : s.startsWith('mono') ? 'mono' : 'twotone', conn: t.pairing === 'unpaired' && t.connected ? 'connected' : 'disconnected' };
}

/**
 * Report actions ({ key: 'check'|'call'|'fold'|'allin'|'bet 33'|'raise 55' }) in the redesign's form: bNN with the
 * amount, rNN, All-in with the chips behind; ordered most aggressive first with their colours.
 */
export function reportActs(list, { pot, behind, unit = unitSuffix() } = {}) {
  return orderActions(list.map((a) => {
    const [k, n] = String(a.key).split(' ');
    const size = Number(n);
    if (k === 'allin') return { key: a.key, kind: 'allin', size: 1e9, short: 'All-in', label: behind != null ? `All-in ${bb(behind, unit)}` : 'All-in' };
    // a bet that leaves under a chip behind is the all-in (a report saved before 2026-12-19 may key it "bet 607")
    if (k === 'bet' && pot != null && behind > 0 && (pot * size) / 100 >= Math.max(behind - 1, 0.9 * behind)) return { key: a.key, kind: 'allin', size: 1e9, short: 'All-in', label: `All-in ${bb(behind, unit)}` };
    if (k === 'bet' || k === 'raise') {
      const short = `${k === 'bet' ? 'b' : 'r'}${Math.round(size)}`;
      return { key: a.key, kind: k, size, short, label: pot != null ? `${short} (${bb((pot * size) / 100, unit)})` : short };
    }
    const name = { check: 'Check', call: 'Call', fold: 'Fold' }[k] || a.label || k;
    return { key: a.key, kind: k, size: 0, short: name, label: name };
  }));
}
const freqsOf = (acts, list) => {
  const out = new Array(acts.length).fill(0);
  for (const a of acts) out[a.index] = list?.find((x) => x.key === a.key)?.frequency ?? 0;
  return out;
};
/** Whether a report's EVs are prize money (a payout model), which no pot in chips divides. `model`: the page's, where the report names none. */
const inPrizes = (r, model) => (r.spot?.equity ? r.spot.equity.model !== 'chip_ev' : model === 'icm');

/** Two flop reports on the flops both have, `b` against `a`: per flop the share of bets of OOP and of IP after a check ([a, b]) and OOP's EV as
 *  a share of the pot, b's minus a's (null under a payout model in either); the averages of the bets' differences by the flops' weights. */
export function compareReports(a, b) {
  const bets = (list) => (list || []).filter((x) => /^(bet|raise|allin)/.test(x.key)).reduce((s, x) => s + (x.frequency ?? 0), 0);
  const share = (r, x) => (inPrizes(r) || !(r.spot?.pot > 0) || x.oop.ev == null ? null : x.oop.ev / r.spot.pot);
  const rows = (a.flops || []).map((x) => [x, (b.flops || []).find((y) => y.flop === x.flop)]).filter(([, y]) => y).map(([x, y]) => {
    const [sa, sb] = [share(a, x), share(b, y)];
    return { flop: x.flop, weight: x.weight, oop: [bets(x.oop.actions), bets(y.oop.actions)], ip: [bets(x.ip.actions_after_check), bets(y.ip.actions_after_check)], ev: sa == null || sb == null ? null : sb - sa };
  });
  const w = rows.reduce((s, x) => s + x.weight, 0);
  const mean = (k) => (w > 0 ? rows.reduce((s, x) => s + x.weight * (x[k][1] - x[k][0]), 0) / w : 0);
  return { rows, oop: mean('oop'), ip: mean('ip'), ev: rows.some((x) => x.ev != null) };
}

/** EQR = EV / (EQ x pot); null where it does not exist (no equity, no pot, no chip EV). */
export const eqrOf = (ev, eq, pot) => (ev == null || !(eq > 0) || !(pot > 0) ? null : ev / (eq * pot));

/** Keys of the actions in the rows (the same sizes on every flop), in first-seen order. */
function keysOf(rows, get) {
  const out = [];
  for (const x of rows) for (const a of get(x) || []) if (!out.some((o) => o.key === a.key)) out.push({ key: a.key });
  return out;
}

/** A flop report (postflop_report, report_queue's result, or the partial rows of a running one) as a doc. Its answer is in the chips of its spot; the doc's
 *  amounts are in `ctx.unit` (left out: the page's), by the spot's own big blind. */
export function fromFlopReport(r, ctx = {}) {
  const flops = r.flops || [];
  const { suffix: unit, per } = unitOf(r.spot, ctx.unit);
  const amount = (x) => (x == null ? null : x / per);
  const pot = amount(r.spot?.pot ?? ctx.pot);
  const behind = amount(r.spot?.stack ?? ctx.stack);
  // Under a payout model an EV is prize money, and the pot here is chips: no EQR is worked out of the two (the server's own, from the chip EV,
  // stands per flop).
  const prizes = inPrizes(r, ctx.model);
  const first = { actor: 'oop', acts: reportActs(r.oop_actions || keysOf(flops, (x) => x.oop?.actions), { pot, behind, unit }) };
  const reply = { actor: 'ip', acts: reportActs(r.ip_actions || keysOf(flops, (x) => x.ip?.actions_after_check), { pot, behind, unit }) };
  const rows = flops.map((x) => {
    const cards = String(x.flop).match(/[2-9TJQKA][cdhs]/gi) || [];
    const t = x.texture ? tex(x.texture) : tex(flopTexture(cards));
    const eq = x.oop?.equity ?? null;
    const [evO, evI] = [x.oop?.ev ?? null, x.ip?.ev ?? null].map(prizes ? (v) => v : amount);
    return {
      id: x.flop, cards, w: x.weight ?? 1, tex: t,
      first: freqsOf(first.acts, x.oop?.actions), reply: freqsOf(reply.acts, x.ip?.actions_after_check),
      p: { oop: { ev: evO, eq, eqr: x.oop?.eqr ?? (prizes ? null : eqrOf(evO, eq, pot)) }, ip: { ev: evI, eq: x.ip?.equity ?? (eq == null ? null : 1 - eq), eqr: x.ip?.eqr ?? (prizes ? null : eqrOf(evI, x.ip?.equity, pot)) } },
      settled: x.settled ?? null, warn: x.settle_warning || null, iterations: x.iterations ?? null,
    };
  });
  return {
    kind: 'flop', unit, pot, prizes, behind, first, reply, rows, partial: !!r.partial, cancelled: !!r.cancelled,
    n: rows.length, accuracy: r.spot?.accuracy ?? null, settleOn: r.spot?.settle !== false,
    unsettled: rows.filter((x) => x.settled === false).map((x) => x.id), skipped: skippedText(r),
    // Flops where the default bunching can be clearly wrong (the server's measure).
    unsure: flops.filter((x) => x.bunching_warning).map((x) => x.flop),
  };
}

/** The decision's actions in a postflop_node answer as report keys (bet 55, raise 33, allin, check, call, fold). */
const nodeKeys = (raw) => (raw?.actions || []).map((a) => ({
  key: a.allin ? 'allin' : a.action === 'bet' || a.action === 'raise' ? `${a.action} ${Math.round(a.pct_pot)}` : a.action,
  frequency: a.frequency,
}));

function sideValues(evRoot, eq, inv, pot, chip) {
  // The solve's EVs count from its root; GTO Wizard's count the pot from this street on (+ the chips put in since).
  // Under ICM the EVs are prize money: chips are not added to them.
  const ev = evRoot == null ? null : evRoot + (chip ? inv || 0 : 0);
  return { ev, eq: eq ?? null, eqr: chip ? eqrOf(ev, eq, pot) : null };
}
/** Weights: how often the card comes with these ranges, as a share of the mean: the deals (a turn card's ev_weight), else both players' combos
 *  after it, which forgets that no card is held twice (the river report; turn cards of before 2026-12-26). */
function normalise(rows) {
  const m = rows.reduce((s, x) => s + x.w, 0) / Math.max(1, rows.length);
  for (const x of rows) x.w = m > 0 ? x.w / m : 1;
  return rows;
}

/**
 * The turn report from two postflop_turn_cards answers on the line that ends at the turn card: `first` (after: ""),
 * OOP's first decision on every turn card, and `reply` (after: OOP's check), IP's decision after the check.
 * ctx: { pot0 (the solve's root pot), stack (its effective stack), line (the chance node's path), steps, model }.
 */
export function fromTurnCards(first, reply, ctx = {}) {
  const chip = ctx.model !== 'icm';
  const cards0 = first.cards || [];
  const pot = cards0[0]?.pot ?? ctx.pot ?? null;
  const inv = pot != null && ctx.pot0 != null ? (pot - ctx.pot0) / 2 : 0;
  const behind = ctx.stack != null ? ctx.stack - inv : null;
  const F = { actor: 'oop', acts: reportActs(keysOf(cards0, (x) => x.actions), { pot, behind }) };
  const R = { actor: 'ip', acts: reportActs(keysOf(reply?.cards || [], (x) => x.actions), { pot, behind }) };
  const byCard = new Map((reply?.cards || []).map((c) => [c.card, c]));
  const board = (String(first.board || ctx.board || '').match(/[2-9TJQKA][cdhs]/gi) || []);
  const rows = cards0.map((c) => {
    const rc = byCard.get(c.card);
    const oop = sideValues(c.ev, c.equity, inv, pot, chip);
    const ipEq = c.equity == null ? null : 1 - c.equity;
    // IP's own EV (other_ev); reports from before it: the pot minus OOP's, chip EV only.
    const ip = c.other_ev != null ? sideValues(c.other_ev, ipEq, inv, pot, chip)
      : { ev: chip && oop.ev != null ? pot - oop.ev : null, eq: ipEq, eqr: null };
    if (c.other_ev == null) ip.eqr = chip ? eqrOf(ip.ev, ip.eq, pot) : null;
    return {
      id: c.card, cards: [c.card], w: c.ev_weight ?? (c.combos || 0) * (rc?.combos || 1), groups: c.groups || cardGroups(board, c.card),
      first: freqsOf(F.acts, c.actions), reply: freqsOf(R.acts, rc?.actions), p: { oop, ip }, settled: null, warn: null,
    };
  });
  return { kind: 'turn', pot, behind, board, line: ctx.line ?? null, steps: ctx.steps || [], first: F, reply: R, rows: normalise(rows), n: rows.length, settle: ctx.settle || null, accuracy: ctx.accuracy ?? null, model: ctx.model || 'chip' };
}

/**
 * The river report from postflop_node answers: `chance` at the river card's chance node, `firstNodes` { card: answer }
 * (OOP's first river decision) and `replyNodes` { card: answer } (IP's after OOP checks). ctx as fromTurnCards.
 */
export function fromRiverNodes(chance, firstNodes, replyNodes = {}, ctx = {}) {
  const chip = ctx.model !== 'icm';
  const board = String(chance.board || ctx.board || '').match(/[2-9TJQKA][cdhs]/gi) || [];
  const cards = (chance.cards || Object.keys(firstNodes)).filter((c) => firstNodes[c]?.type === 'decision');
  const any = firstNodes[cards[0]] || {};
  const pot = any.pot ?? ctx.pot ?? null;
  const inv = any.invested ? any.invested.oop || 0 : pot != null && ctx.pot0 != null ? (pot - ctx.pot0) / 2 : 0;
  const behind = ctx.stack != null ? ctx.stack - inv : null;
  const F = { actor: 'oop', acts: reportActs(keysOf(cards.map((c) => firstNodes[c]), nodeKeys), { pot, behind }) };
  const R = { actor: 'ip', acts: reportActs(keysOf(cards.map((c) => replyNodes[c]).filter(Boolean), nodeKeys), { pot, behind }) };
  const rows = cards.map((card) => {
    const n = firstNodes[card];
    const pl = n.players || {};
    const vals = (k) => sideValues(pl[k]?.ev, pl[k]?.equity, n.invested?.[k] ?? inv, n.pot ?? pot, chip);
    return {
      id: card, cards: [card], w: (pl.oop?.combos || 0) * (pl.ip?.combos || 0), groups: cardGroups(board, card),
      first: freqsOf(F.acts, nodeKeys(n)), reply: freqsOf(R.acts, nodeKeys(replyNodes[card])),
      p: { oop: vals('oop'), ip: vals('ip') }, settled: null, warn: null,
    };
  });
  return { kind: 'river', pot, behind, board, line: ctx.line ?? null, steps: ctx.steps || [], first: F, reply: R, rows: normalise(rows), n: rows.length, settle: ctx.settle || null, accuracy: ctx.accuracy ?? null, model: ctx.model || 'chip' };
}

// ---------- the views: filters, sorting, averages ----------

/** Ranks of a row high first ('Ks7d2c' -> [1, 6, 11] as RANKS indexes). */
const rankIdx = (row) => row.cards.map((c) => RANKS.indexOf(c[0].toUpperCase())).sort((a, b) => a - b);

/**
 * Whether a row passes the filters: `slots` (picked ranks, '' = any; every picked rank must be on the flop, a
 * pair picked twice needs a pair), `pair` ('all'|'unpaired'|'paired'|'trips') and `conn` ('all'|'connected'|
 * 'disconnected') for flops.
 */
export function keepRow(row, { slots = [], pair = 'all', conn = 'all' } = {}) {
  if (row.tex) {
    if (pair !== 'all' && row.tex.pair !== pair) return false;
    if (conn !== 'all' && row.tex.conn !== conn) return false;
  }
  const have = row.cards.map((c) => c[0].toUpperCase());
  for (const r of slots.filter(Boolean)) {
    const i = have.indexOf(r);
    if (i < 0) return false;
    have.splice(i, 1);
  }
  return true;
}

/** The value a row shows: metric 'ev'|'eq'|'eqr' of side 'oop'|'ip'. */
export const valueOf = (row, side, metric) => row.p?.[side]?.[metric] ?? null;

/**
 * Sorted rows. sort: { key: 'board' (ranks high first) | 'val' (the metric, best first) | an action index
 * (its frequency, highest first), dir: 1 | -1 }; side: 'first'|'reply'.
 */
export function sortRows(rows, sort = { key: 'board', dir: 1 }, { side = 'first', who = 'oop', metric = 'ev' } = {}) {
  const dir = sort.dir || 1;
  const cmp = (x, y) => {
    if (sort.key === 'board') {
      const a = rankIdx(x), b = rankIdx(y);
      for (let i = 0; i < Math.max(a.length, b.length); i++) if (a[i] !== b[i]) return dir * ((a[i] ?? 99) - (b[i] ?? 99));
      return dir * String(x.id).localeCompare(String(y.id));
    }
    if (sort.key === 'val') return dir * ((valueOf(y, who, metric) ?? -Infinity) - (valueOf(x, who, metric) ?? -Infinity));
    return dir * ((y[side][sort.key] || 0) - (x[side][sort.key] || 0));
  };
  return rows.slice().sort(cmp);
}

/**
 * Weighted averages of rows: each action's frequency of both decisions, both players' EV and EQ, and EQR from the
 * averages (EV / (EQ x pot); none under a payout model, whose EVs are prize money); `unsettled` counts the rows the settled-root check flagged.
 */
export function average(rows, doc) {
  const W = rows.reduce((s, x) => s + x.w, 0);
  const avg = (get) => (W > 0 ? rows.reduce((s, x) => s + x.w * (get(x) ?? 0), 0) / W : null);
  const side = (k) => {
    const ev = rows.some((x) => x.p[k].ev != null) ? avg((x) => x.p[k].ev) : null;
    const eq = rows.some((x) => x.p[k].eq != null) ? avg((x) => x.p[k].eq) : null;
    const eqr = doc.prizes || rows.every((x) => x.p[k].eqr == null) ? null : eqrOf(ev, eq, doc.pot);
    return { ev, eq, eqr };
  };
  return {
    n: rows.length, w: W,
    first: doc.first.acts.map((a) => ({ a, f: avg((x) => x.first[a.index]) })).reduce((o, x) => { o[x.a.index] = x.f; return o; }, new Array(doc.first.acts.length).fill(0)),
    reply: doc.reply.acts.map((a) => ({ a, f: avg((x) => x.reply[a.index]) })).reduce((o, x) => { o[x.a.index] = x.f; return o; }, new Array(doc.reply.acts.length).fill(0)),
    p: { oop: side('oop'), ip: side('ip') },
    unsettled: rows.filter((x) => x.settled === false).length,
  };
}

/** The Flops / Cards tab's columns: flops by suits (rainbow, two-tone, monotone), cards by group (a card can be in two). */
export function columnsOf(doc, rows) {
  if (doc.kind === 'flop') {
    return [['rainbow', 'Rainbow flops'], ['twotone', 'Two-tone flops'], ['mono', 'Monotone flops']]
      .map(([key, title]) => ({ key, title, rows: rows.filter((x) => x.tex.suits === key) }));
  }
  return GROUPS.filter(([k]) => doc.rows.some((x) => x.groups.includes(k))).map(([key, title]) => ({ key, title, rows: rows.filter((x) => x.groups.includes(key)) }));
}

/**
 * The Textures / Groups tab's rows: flops by high card, pairing, suits, connectedness; cards by group. Each
 * { label, first (a section's first row), all (the "All" row), rows }; empty groups are left out.
 */
export function groupRowsOf(doc, rows) {
  const defs = doc.kind === 'flop'
    ? [['All flops', () => true, true, true]]
      .concat(['A', 'K', 'Q', 'J', 'T'].map((r, i) => [`${r === 'T' ? '10' : r}-high`, (x) => x.tex.high === r, i === 0]), [['9-high or lower', (x) => x.tex.high === '9 or lower']])
      .concat([['Unpaired', (x) => x.tex.pair === 'unpaired', true], ['Paired', (x) => x.tex.pair === 'paired'], ['Trips', (x) => x.tex.pair === 'trips']])
      .concat([['Rainbow', (x) => x.tex.suits === 'rainbow', true], ['Two-tone', (x) => x.tex.suits === 'twotone'], ['Monotone', (x) => x.tex.suits === 'mono']])
      .concat([['Connected', (x) => x.tex.conn === 'connected', true], ['Disconnected', (x) => x.tex.conn === 'disconnected']])
    : [['All cards', () => true, true, true]].concat(columnsOf(doc, doc.rows).map((c, i) => [c.title, (x) => x.groups.includes(c.key), i === 0]));
  return defs.map(([label, f, first, all]) => ({ label, first: !!first, all: !!all, rows: rows.filter(f) })).filter((g) => g.rows.length);
}

/** A row's value as the report writes it: EV "2.73bb", EQ / EQR "52.0%"; '–' where there is none. */
export function metricText(v, metric, model = 'chip', unit = unitSuffix()) {
  if (v == null || !Number.isFinite(v)) return '–';
  // Under a payout model an EV is prize money, which has no unit here.
  if (metric === 'ev') return `${v < 0 ? '−' : ''}${Math.abs(v).toFixed(2)}${model === 'icm' ? '' : unit}`;
  return `${(v * 100).toFixed(1)}%`;
}
/** A frequency in a mix bar: whole percent, "<1%" under one. */
export const barPct = (f) => (f > 0 && f < 0.005 ? '<1%' : `${Math.round(f * 100)}%`);
