// theta app: the 3-way page without the page: its form, the postflop_solve_multiway request it stands for and back, and a
// decision of the answer as the Sims screen's node (simsmodel.js). No DOM; tested in node (tests/multiway_form.rs).
//
// The server keeps no open 3-way spot: a solve writes its file, and every decision is read from that file by its line
// (postflop_load_multiway). A line: "x" check, "c" call, "f" fold, "b7.5" a total put in on the street, "/Ah" a card.
import { AMOUNTS, blindOf, inUnit, locksKept } from './amounts.js';
import { defaultsOf, readSettings, sendSettings } from './advancedmodel.js';
import { MULTIWAY_SETTINGS, menuOf, menuText } from './multiwaysettings.js';
import { bunchingFields, capOf, foldArgs, handLimits, inBb, limitArgs } from './postflopform.js';
import { PAYOUT_DEFAULTS, POSITIONS, equityFields, numbersIn, positionOf, seatOf } from './payouts.js';
import { bb, boardCards, classOf, orderActions, postflopLabel, postflopShort, streetOf, unblocked } from './simsmodel.js';

const round = (x) => Math.round(x * 1e4) / 1e4;
export const MODELS = ['chip', 'icm', 'satellite', 'fgs'];

const RANGES = {
  BB: '99-22,A9s-A2s,KTs-K7s,QTs-Q8s,JTs-J8s,T9s-T7s,98s-97s,87s-86s,76s-75s,65s-64s,54s,AJo-ATo,KQo-KTo,QJo-QTo,JTo',
  CO: 'JJ-22,AQs-A5s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,AQo-AJo,KQo',
  BTN: 'TT-22,AJs-A2s,KJs-K9s,QJs-Q9s,JTs-J9s,T9s-T8s,98s,87s,76s,AJo-ATo,KQo-KJo',
};

export const DEFAULT_FORM = {
  board: 'Kh7d2c5s9h', pot: 7.5,
  players: [{ pos: 'BB', stack: 22.5, range: RANGES.BB, put: '' }, { pos: 'CO', stack: 22.5, range: RANGES.CO, put: '' }, { pos: 'BTN', stack: 22.5, range: RANGES.BTN, put: '' }],
  bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['66', 'a'] }, cap: 2, cash: '', rake: '', rakeCap: '',
  iterations: '', accuracy: '', threads: 0, locks: [],
  bunching: 'auto', folded: null, lineFolded: null, bunchCount: '', dealt: '', potType: 'auto', depth: '', posGuess: false,
  ...PAYOUT_DEFAULTS, seated: true, ...AMOUNTS,
  ...defaultsOf(MULTIWAY_SETTINGS),
};
const KEPT = ['amounts', 'blindChips', 'iterations', 'accuracy', 'threads', ...MULTIWAY_SETTINGS.filter((s) => s.how).map((s) => s.key)];

/** After the flop the small blind acts first, then the big blind, then the others in order, the button last. */
const order = (pos) => (pos === 'SB' ? -2 : pos === 'BB' ? -1 : -POSITIONS.indexOf(pos) + 20);

/** Puts the players into the order they act in after the flop and the positions where payouts and bunching read them. */
export function settle(f) {
  f.players.sort((a, b) => order(a.pos) - order(b.pos));
  f.live = f.players.map((p) => p.pos);
  // Kept from before 2026-12-26, when nothing chosen was the CPU.
  if (!f.device) f.device = 'auto';
  // Tournament stacks are the seats': a player's own is his seat's.
  if (f.model !== 'chip') {
    const t = numbersIn(f.table);
    for (const p of f.players) { const s = seatOf(p.pos, t.length, f.deadSb); if (s >= 0 && t[s] > 0) p.stack = t[s]; }
  }
  return f;
}
export const freshForm = () => settle(structuredClone(DEFAULT_FORM));

/** Runs `edit`, which moves players to other positions: a nodelock goes with its player ("No player 'CO'" otherwise). */
export function moving(f, edit) {
  const was = f.players.map((p) => [p, p.pos]);
  edit();
  f.locks = (f.locks || []).map((l) => { const p = was.find((x) => x[1] === l.player)?.[0]; return p && f.players.includes(p) ? { ...l, player: p.pos } : l; });
}

/** The form after a spot came in (as postflopform.js spotForm): the whole form is the spot's; how to solve stays. */
export function spotForm(form, spot) {
  const f = structuredClone(DEFAULT_FORM);
  for (const k of KEPT) if (form?.[k] !== undefined) f[k] = form[k];
  for (const [k, v] of Object.entries(spot)) if (v != null) f[k] = structuredClone(v);
  return settle(f);
}

const fail = (arg, message) => { throw Object.assign(new Error(message), { arg }); };

/** The form as postflop_solve_multiway takes it; throws a readable error with the setting's name. */
export function requestOf(form) {
  const f = settle(structuredClone(form));
  const board = String(f.board || '').replace(/\s+/g, '');
  if (!/^([2-9TJQKA][shdc]){3,5}$/i.test(board)) fail('board', 'Pick 3 to 5 board cards.');
  if (!(Number(f.pot) > 0)) fail('pot', 'Enter the pot.');
  if (new Set(f.live).size < f.live.length) fail('players', `Two players are in the ${f.live.find((p, i) => f.live.indexOf(p) !== i)}.`);
  const { equity, table, rake, caps } = limitArgs({ ...f, maxBet: '', maxRaises: '', increment: '', minBet: '' });
  const players = f.players.map((p, i) => {
    if (!(Number(p.stack) > 0)) fail('players', `${p.pos}: enter a stack above 0.`);
    if (!String(p.range || '').trim()) fail('players', `${p.pos}: enter a range.`);
    // What a player put in before the flop: his stack at the start of the hand (bounties, FGS). Not said: equal shares.
    const put = String(p.put ?? '').trim() === '' ? (blindOf(f) ? Number(f.pot) / f.players.length : round(Number(f.pot) / f.players.length)) : Number(p.put);
    if (!(put >= 0)) fail('players', `${p.pos}: chips put in before the flop, at least 0.`);
    return { name: p.pos, stack: Number(p.stack), range: p.range, ...(equity ? { invested: put, seat: table.seats[i] } : {}) };
  });
  const n = board.length / 2;
  const args = {
    board, pot: Number(f.pot), players, bets: Object.fromEntries(['flop', 'turn', 'river'].slice(n - 3).map((s) => [s, menuOf(f.bets[s][0], f.bets[s][1], s[0].toUpperCase() + s.slice(1))])),
    cap: capOf(f.cap, 2), round_to: 0.01,
  };
  const its = Number(f.iterations); const acc = Number(f.accuracy);
  if (its > 0) args.iterations = Math.round(its);
  // Under tournament payouts the solver runs every iteration: its accuracy is not a share of the pot.
  if (acc > 0 && !equity) args.target_exploitability = acc;
  if (f.threads > 0) args.threads = Math.round(f.threads);
  if (rake) args.rake = rake;
  if (caps) args.caps = caps;
  if (equity) {
    args.equity = equity;
    args.table_stacks = table.table_stacks;
    if (equity.model === 'fgs') {
      args.blinds = { big_blind: table.big_blind, small_blind: table.small_blind, ante: table.ante, ...(table.ante_type ? { ante_type: table.ante_type } : {}) };
      if (table.moving_button) args.moving_button = true;
    }
  }
  Object.assign(args, foldArgs(f));
  if (f.locks?.length) args.locks = f.locks;
  return inUnit(f, sendSettings(MULTIWAY_SETTINGS, f, args));
}

/** A request (a saved file's) as form fields; `note` says what the form cannot hold. */
export function requestFields(a, bigBlind = a.blinds?.big_blind || a.seats?.big_blind || 1) {
  const n = a.table_stacks?.length;
  const live = a.players.map((p) => p.seat);
  // The last to act after the flop sits right before the big blind only after a dead small blind.
  const deadSb = n > 2 && (live.at(-1) === n - 2 || !!a.seats?.dead_sb);
  const names = a.players.map((p, i) => (POSITIONS.includes(p.name) ? p.name : p.name === 'BU' ? 'BTN' : n ? positionOf(live[i], n, deadSb) : null));
  const known = names.every(Boolean);
  const free = ['BB', 'CO', 'BTN', 'HJ'];
  const pos = names.map((x, i) => (known ? x : free[i]));
  const at = n ? { table: { stacks: a.table_stacks, seats: live, deadSb, ...(a.blinds || {}), moving_button: a.moving_button } } : null;
  const eq = a.equity && a.equity.model !== 'chip_ev' ? a.equity : null;
  // Without seats the tournament stacks are the players' in action order, then the others: seated as far as that goes.
  let note = null;
  let model = {};
  if (eq && at) ({ note = null, ...model } = equityFields({ ...eq }, { ...at, table: { ...at.table, seats: live.slice(0, 2) } }, bigBlind));
  else if (eq) note = 'chip EV: this spot does not say who sits where';
  delete model.oopPos; delete model.ipPos;
  const street = (s) => menuText(a.bets?.[s] || (a.bets?.bet ? a.bets : null));
  const rake = a.rake || a.equity?.rake;
  const folds = bunchingFields(a.bunching, a.seats);
  const method = ['separable', 'exact'].includes(folds.bunching) ? folds.bunching : null;
  // The 3-way solver has the marginal method only, whatever was asked.
  if (method) folds.bunching = 'auto';
  return {
    note: [note || (known ? null : 'the players\' positions are not in the file'), method && `bunching is marginal with three or more players (the file asks for ${method})`].filter(Boolean).join('; ') || null,
    fields: {
      board: String(a.board).replace(/\s+/g, ''), pot: inBb(a.pot, bigBlind),
      players: a.players.map((p, i) => ({ pos: pos[i], stack: inBb(p.stack, bigBlind), range: p.range, put: p.invested != null ? inBb(p.invested, bigBlind) : '' })),
      bets: Object.fromEntries(['flop', 'turn', 'river'].map((s) => [s, street(s)])), cap: a.cap ?? 4,
      rake: rake?.fraction > 0 ? round(rake.fraction * 100) : '', rakeCap: rake?.cap ? inBb(rake.cap, bigBlind) : '',
      ...folds, posGuess: !known,
      locks: locksKept(a.locks || [], bigBlind), iterations: a.iterations ?? '', accuracy: a.target_exploitability ?? '',
      // Without a unit of its own the solver bets whole chips.
      ...readSettings(MULTIWAY_SETTINGS, { ...a, round_to: a.round_to ?? 1 }, bigBlind), ...model, seated: true,
    },
  };
}

/** The players of a preflop line that reaches the flop, for flopSpot: `st` the hand's state after it, `live` their places in
 *  the order they act after the flop, `range(i)` a player's range as text, `seats` the positions' names. */
export const livePlayers = ({ args, st, live, seats, range }) => live.map((i) => ({ seat: i, pos: seats[i], stack: st.stacks[i], put: args.stacks[i] - st.stacks[i], range: range(i) }));

/**
 * The flop spot after a preflop line three or four players see: as form fields. `args` the nash request (chips); `players`
 * [{ seat (its place), pos, stack, put, range }] in chips; `table` every seat's chips after the line; `folded` (lineFolds).
 */
export function flopSpot({ args, pot, players, table, folded = null }) {
  const big = args.big_blind;
  const at = { table: { stacks: table, seats: players.slice(0, 2).map((p) => p.seat), deadSb: !!args.skip_sb, small_blind: args.small_blind, ante: args.ante, ante_type: args.ante_type, moving_button: args.moving_button, straddle: args.straddle } };
  const supported = !['continuation'].includes(args.equity?.model) && !args.equity?.milestone;
  const { note = null, oopPos: _, ipPos: __, ...model } = supported ? equityFields(args.equity, at, big) : { note: 'chip EV: 3-way solves have no such payout model' };
  const pos = (p) => (p.pos === 'BU' ? 'BTN' : p.pos);
  return {
    note,
    fields: { board: '', pot: inBb(pot, big), players: players.map((p) => ({ pos: pos(p), stack: inBb(p.stack, big), range: p.range, put: inBb(p.put, big) })), folded, lineFolded: folded, ...handLimits(args), ...model, seated: true },
  };
}

// ---------- the answer: decisions as the Sims screen's nodes ----------

export const stepsOf = (path) => (path ? String(path).split('-') : []);
export const joinSteps = (steps) => steps.join('-');

/**
 * Where a line leads: { board, street, pot, potStart, behind [], put [] (on this street), folded [], actor (index), over,
 * chance }. `ctx`: { board, pot, players [{ pos, stack }] } of the spot, in the order they act.
 */
export function replay(path, ctx) {
  const n = ctx.players.length;
  const s = { board: boardCards(ctx.board), pot: ctx.pot, potStart: ctx.pot, behind: ctx.players.map((p) => p.stack), put: Array(n).fill(0), folded: Array(n).fill(false), actor: 0, chance: false, over: false };
  let acted = Array(n).fill(false);
  const can = (i) => !s.folded[i] && s.behind[i] > 1e-9;
  const next = (from) => {
    const top = Math.max(...s.put);
    const others = () => s.folded.filter((x) => !x).length;
    if (others() < 2) { s.over = true; s.actor = -1; return; }
    for (let k = 1; k <= n; k++) {
      const i = (from + k) % n;
      if (can(i) && (!acted[i] || s.put[i] < top - 1e-9)) {
        // Alone with chips against players all-in, nothing to call: nothing to decide.
        if (s.put[i] >= top - 1e-9 && [...Array(n).keys()].filter(can).length < 2) break;
        s.actor = i; return;
      }
    }
    s.actor = -1;
    if (s.board.length === 5) s.over = true; else s.chance = true;
  };
  const start = () => { acted = Array(n).fill(false); s.put = Array(n).fill(0); s.potStart = s.pot; s.chance = false; next(n - 1); };
  start();
  for (const t of stepsOf(path)) {
    if (t[0] === '/') { s.board = [...s.board, t.slice(1)]; start(); continue; }
    const i = s.actor;
    if (i < 0) throw new Error(`${path}: nobody acts at "${t}"`);
    acted[i] = true;
    if (t === 'f') s.folded[i] = true;
    else if (t !== 'x') {
      const to = t === 'c' ? Math.min(Math.max(...s.put), s.put[i] + s.behind[i]) : Number(t.slice(1));
      const more = to - s.put[i];
      s.put[i] = to; s.behind[i] = round(s.behind[i] - more); s.pot = round(s.pot + more);
    }
    next(i);
  }
  s.street = streetOf(s.board.length);
  return s;
}

/** A report of a decision (`nodes[]` or `lines[]` of the answer) as the Sims screen's node. */
export function multiwayNode(raw, ctx) {
  const s = replay(raw.path, ctx);
  const key = (i) => `p${i}`;
  const out = { path: raw.path, board: s.board, street: s.street, pot: s.pot, potStart: s.potStart, raw };
  if (raw.terminal) return { ...out, type: 'terminal' };
  if (raw.cards) return { ...out, type: 'chance', cards: raw.cards };
  const i = s.actor;
  const top = Math.max(...s.put);
  const live = ctx.players.map((_, j) => j).filter((j) => !s.folded[j]);
  const eff = Math.min(s.behind[i], Math.max(...live.filter((j) => j !== i).map((j) => s.behind[j] + s.put[j])));
  Object.assign(out, {
    type: 'decision', actorKey: key(i), actor: ctx.players[i].pos, other: live.filter((j) => j !== i).map((j) => ctx.players[j].pos).join(', '),
    toCall: round(Math.min(top - s.put[i], s.behind[i])), behind: Object.fromEntries(s.behind.map((x, j) => [key(j), x])),
    stacks: [i, ...live.filter((j) => j !== i)].map((j) => [ctx.players[j].pos, s.behind[j]]), spr: s.potStart > 0 ? eff / s.potStart : null,
    locked: (ctx.locks || []).some((l) => (l.line || '') === raw.path),
  });
  out.actions = orderActions(raw.actions.map((t, k) => {
    const to = t[0] === 'b' ? Number(t.slice(1)) : 0;
    const allin = to > 0 && to >= s.put[i] + s.behind[i] - 1e-6;
    const action = t === 'x' ? 'check' : t === 'c' ? 'call' : t === 'f' ? 'fold' : top > 0 ? 'raise' : 'bet';
    // The size as the 2-way screens name it: a bet as a share of the pot, a raise of the pot after calling.
    const base = s.pot + (top - s.put[i]);
    const a = { action, allin, amount: t === 'c' ? out.toCall : to, to, street_to: to, pct_pot: to > 0 ? ((to - top) / base) * 100 : null };
    return { kind: allin ? 'allin' : action, size: to, token: t, label: postflopLabel(a, s.behind[i] + s.put[i]), short: postflopShort(a), freq: raw.frequencies[k], ev: null, raw: a };
  }));
  const board = s.board;
  out.cells = {};
  for (const [cls, c] of Object.entries(raw.classes || {})) if (c.combos > 0) out.cells[cls] = { cls, combos: c.combos, strategy: c.strategy, ev: c.ev, equity: null, eqr: null, actionEv: [], share: c.combos / Math.max(1, unblocked(cls, board)) };
  out.hands = Object.entries(raw.strategy || {}).map(([combo, strategy]) => ({ combo, cls: classOf(combo), weight: 1, strategy, ev: raw.hand_ev?.[combo] ?? null, equity: null, eqr: null, actionEv: [] }));
  out.combos = raw.range_combos?.[i] ?? 0;
  out.values = Object.fromEntries(ctx.players.map((p, j) => [key(j), { ev: raw.ev?.[j] ?? null, combos: raw.range_combos?.[j] ?? null, folded: s.folded[j] }]));
  return out;
}
/** A decision's strategy as nodelock ranges per action ("AA,AKs:0.45,AhKd:0.2"), to change and lock: { token: text }. A class whose
 *  suits play differently is written combo by combo: its average would be another strategy. */
export function strategyRanges(node) {
  const out = {};
  const part = (name, v) => { const x = Math.round(v * 1000) / 1000; return x < 0.001 ? '' : x >= 0.999 ? name : `${name}:${x}`; };
  const byClass = {};
  for (const x of node.hands || []) (byClass[x.cls] ??= []).push(x);
  for (const a of node.actions) {
    out[a.token] = Object.values(node.cells).flatMap((c) => {
      const suits = byClass[c.cls] || [];
      const one = suits.every((x) => Math.abs(x.strategy[a.index] - suits[0].strategy[a.index]) < 0.002);
      return one ? part(c.cls, c.strategy[a.index]) : suits.map((x) => part(x.combo, x.strategy[a.index]));
    }).filter(Boolean).join(',');
  }
  return out;
}

/** The accuracy of the answer in words: the largest gain of a player who changes alone. */
export function gainsText(r) {
  const gains = (r.players || []).map((p) => [p.name, p.best_response_gain_pct_pot ?? null, p.best_response_gain]);
  const pct = gains.every((g) => g[1] != null);
  const most = gains.reduce((a, b) => ((pct ? b[1] : b[2]) > (pct ? a[1] : a[2]) ? b : a), gains[0]);
  return most ? `nobody gains more than ${pct ? `${most[1].toPrecision(2)} % of the pot` : `${most[2].toPrecision(2)} in prizes`} alone` : '';
}

/** postflop_load_multiway's arguments to go on with a saved solution; `target` blank: the one it was solved with;
 * `device`: the one chosen for that solve (none: auto). */
export function furtherArgs(file, iterations, target = '', device = null) {
  const n = Number(iterations);
  if (!Number.isInteger(n) || n < 1) throw new Error('More iterations: a whole number of at least 1.');
  const out = { file, iterations: n };
  if (String(target ?? '').trim() !== '') {
    if (!(Number(target) > 0)) throw new Error('Stop at: a percentage of the pot above 0, or blank.');
    out.target_exploitability = Number(target);
  }
  if (device) out.device = device;
  return out;
}
