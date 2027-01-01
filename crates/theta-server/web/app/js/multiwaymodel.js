// theta app: the 3-way page without the page: its form, the postflop_solve_multiway request it stands for and back, and a
// decision of the answer as the Sims screen's node (simsmodel.js). No DOM; tested in node (tests/multiway_form.rs).
//
// The server keeps no open 3-way spot: a solve writes its file, and every decision is read from that file by its line
// (postflop_load_multiway). A line: "x" check, "c" call, "f" fold, "b7.5" a total put in on the street, "/Ah" a card.
import { APP, SOLVER } from './defaults.js';
import { viewNow } from './answerunit.js';
import { AMOUNTS, blindFields, blindOf, exact, NO_MIN_BET, sayBlinds } from './amounts.js';
import { defaultsOf, readSettings, sendSettings } from './advancedmodel.js';
import { MULTIWAY_SETTINGS, menuOf, menuText } from './multiwaysettings.js';
import { bunchingFields, capOf, foldArgs, handBlinds, handLimits, limitArgs } from './postflopform.js';
import { PAYOUT_DEFAULTS, equityFields, numbersIn, round } from './payouts.js';
import { afterFlop, positionNamed, positionOf, seatOf } from './positions.js';
import { bb, boardCards, classOf, orderActions, postflopLabel, postflopShort, streetOf, unblocked } from './simsmodel.js';

/** @import { Arguments, Answers } from '#types/operations' */
/** @typedef {import('./amounts.js').Form} Form */
/** @typedef {import('./simsmodel.js').Num} Num */
/** A player of the form: his position, his name where it is another. @typedef {{ pos: string, name?: string, stack: number | string, range: string, put?: number | string, seat?: number }} Player */
/** A 3-way question, of a file or of the form. @typedef {Record<string, any>} Request (any: read field by field, of files of every version) */
/** A decision of an answer. @typedef {Partial<Extract<Answers['postflop_solve_multiway']['nodes'], unknown[]>[number]> & { path: string, table: Table, terminal?: unknown, cards?: string[] }} RawNode */
/** @typedef {{ actions: Array<{ to?: number, all_in?: boolean, pct_pot?: number | null }>, behind: number[], folded: boolean[], pot: number, pot_start: number, put: number[], spr: Num, to_call: number }} Table */
/**
 * A decision as the Sims screen draws it (simsmodel.js DecisionNode with three or more players: `p0`, `p1`, …).
 * @typedef {Omit<import('./simsmodel.js').DecisionNode, 'actorKey' | 'otherKey' | 'behind' | 'values' | 'cards'> & { actorKey: string, behind: Record<string, number>, values: Record<string, { ev: Num, combos: Num, folded: boolean }> }} MultiwayDecision
 * @typedef {{ path: string, board: string[], street: string, pot: number, potStart: number, raw: RawNode, type: 'terminal' | 'chance', cards?: string[] }} MultiwayOther
 */

export const MODELS = ['chip', 'icm', 'satellite', 'fgs'];

/** @type {Record<string, string>} */
const RANGES = {
  BB: '99-22,A9s-A2s,KTs-K7s,QTs-Q8s,JTs-J8s,T9s-T7s,98s-97s,87s-86s,76s-75s,65s-64s,54s,AJo-ATo,KQo-KTo,QJo-QTo,JTo',
  CO: 'JJ-22,AQs-A5s,KQs-K9s,QJs-Q9s,JTs-J9s,T9s,98s,87s,76s,AQo-AJo,KQo',
  BTN: 'TT-22,AJs-A2s,KJs-K9s,QJs-Q9s,JTs-J9s,T9s-T8s,98s,87s,76s,AJo-ATo,KQo-KJo',
};

/** @type {Form} */
export const DEFAULT_FORM = {
  board: 'Kh7d2c5s9h', pot: 7.5,
  players: [{ pos: 'BB', stack: 22.5, range: RANGES.BB, put: '' }, { pos: 'CO', stack: 22.5, range: RANGES.CO, put: '' }, { pos: 'BTN', stack: 22.5, range: RANGES.BTN, put: '' }],
  bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['66', 'a'] }, cap: APP.cap, cash: '', rake: '', rakeCap: '',
  iterations: '', accuracy: '', threads: 0, locks: [],
  bunching: 'auto', folded: null, lineFolded: null, bunchCount: '', dealt: '', potType: 'auto', depth: '', posGuess: false, foldedPut: '', blindsOf: '',
  ...PAYOUT_DEFAULTS, seated: true, ...AMOUNTS,
  ...defaultsOf(MULTIWAY_SETTINGS),
};
const KEPT = ['amounts', 'iterations', 'accuracy', 'threads', ...MULTIWAY_SETTINGS.filter((s) => s.how).map((s) => s.key)];

/** What a player is called: as the file or the call named him, else by his position. @param {{ pos: string, name?: string }} p */
export const nameOf = (p) => p.name || p.pos;

/** What a request says beside the players, the pot and the blinds that decides who can win which pot when one is all-in before the board, as form fields:
 *  the one list, read by requestFields and sent by requestOf (`seats`: seatsArg).
 *  @type {Record<string, (a: Request) => any>} (any: a form's field) */
export const POTS = {
  dealt: (a) => a.seats?.players ?? a.table_stacks?.length ?? '',
  deadSb: (a) => deadSmall(a),
  foldedPut: (a) => (a.folded_invested || []).join(' '),
  // Blinds nobody named: until they are changed they are not said, or the blinds of folded players would count.
  blindsOf: (a) => (a.big_blind == null && !a.cash ? 'nobody' : ''),
};
/** Nobody posted a small blind. The last to act after the flop sits right before the big blind only then. @param {Request} a */
const deadSmall = (a) => { const n = a.table_stacks?.length; return !!a.seats?.dead_sb || (n > 2 && a.players.at(-1).seat === n - 2); };
/** The positions a request says its players had: their seats', else the ones it names, in the order they act. @param {Request} a */
function saidPositions(a) {
  const n = a.table_stacks?.length;
  if (n && a.players.every((/** @type {Player} */ p) => p.seat != null)) return a.players.map((/** @type {{ seat: number }} */ p) => positionOf(p.seat, n, deadSmall(a)));
  const named = (a.seats?.in_pot || []).map((/** @type {unknown} */ x) => String(x).toUpperCase());
  return named.length === a.players.length ? named.sort((/** @type {string} */ x, /** @type {string} */ y) => afterFlop(x, a.seats?.players) - afterFlop(y, a.seats?.players)) : null;
}

/** Whether a player is all-in before the board: then what each put in before it says who can win which pot. @param {Form} f */
export const allInBefore = (f) => f.players.some((/** @type {Player} */ p) => String(p.stack) !== '' && Number(p.stack) === 0);

/** Puts the players into the order they act in after the flop and the positions where payouts and bunching read them. @param {Form} f */
export function settle(f) {
  f.players.sort((/** @type {Player} */ a, /** @type {Player} */ b) => afterFlop(a.pos, f.dealt) - afterFlop(b.pos, f.dealt));
  f.live = f.players.map((/** @type {Player} */ p) => p.pos);
  // Kept from before 2026-12-26, when nothing chosen was the CPU.
  if (!f.device) f.device = 'auto';
  // Tournament stacks are the seats': a player's own is his seat's.
  if (f.model !== 'chip') {
    const t = numbersIn(f.table);
    for (const p of f.players) { const s = seatOf(p.pos, t.length, f.deadSb); if (s >= 0 && t[s] >= 0) p.stack = t[s]; }
  }
  return f;
}
export const freshForm = () => settle(structuredClone(DEFAULT_FORM));

/** Runs `edit`, which moves players to other positions: a nodelock goes with its player ("No player 'CO'" otherwise), a name that is a position does not.
 *  @param {Form} f @param {() => void} edit */
export function moving(f, edit) {
  /** @type {Array<[Player, string, string]>} */
  const was = f.players.map((/** @type {Player} */ p) => [p, nameOf(p), p.pos]);
  edit();
  for (const [p, name, pos] of was) if (p.pos !== pos && positionNamed(name)) delete p.name;
  f.locks = (f.locks || []).map((/** @type {{ player: string }} */ l) => { const p = was.find((x) => x[1] === l.player)?.[0]; return p && f.players.includes(p) ? { ...l, player: nameOf(p) } : l; });
}

/** The form after a spot came in (as postflopform.js spotForm): the whole form is the spot's; how to solve stays.
 *  @param {Form | null | undefined} form @param {Form} spot */
export function spotForm(form, spot) {
  const f = structuredClone(DEFAULT_FORM);
  for (const k of KEPT) if (form?.[k] !== undefined) f[k] = form[k];
  for (const [k, v] of Object.entries(spot)) if (v != null) f[k] = structuredClone(v);
  return settle(f);
}

/** @param {string} arg @param {string} message @returns {never} */
const fail = (arg, message) => { throw Object.assign(new Error(message), { arg }); };

/** The form as postflop_solve_multiway takes it; throws a readable error with the setting's name. @param {Form} form */
export function requestOf(form) {
  const f = settle(structuredClone(form));
  const board = String(f.board || '').replace(/\s+/g, '');
  if (!/^([2-9TJQKA][shdc]){3,5}$/i.test(board)) fail('board', 'Pick 3 to 5 board cards.');
  if (!(Number(f.pot) > 0)) fail('pot', 'Enter the pot.');
  if (new Set(f.live).size < f.live.length) fail('players', `Two players are in the ${f.live.find((/** @type {string} */ p, /** @type {number} */ i) => f.live.indexOf(p) !== i)}.`);
  /** @type {string[]} */
  const names = f.players.map(nameOf);
  if (new Set(names).size < names.length) fail('players', `Two players are called ${names.find((p, i) => names.indexOf(p) !== i)}.`);
  const { equity, table, rake, caps } = limitArgs({ ...f, maxBet: '', maxRaises: '', increment: '', minBet: f.minBet === NO_MIN_BET ? f.minBet : '' });
  const early = allInBefore(f);
  /** @param {Player} p */
  const said = (p) => String(p.put ?? '').trim() !== '';
  if (early && f.players.some(said) && !f.players.every(said)) fail('players', 'A player is all-in before the board: say what each player put in before it, or of nobody.');
  const players = f.players.map((/** @type {Player} */ p, /** @type {number} */ i) => {
    if (!(Number(p.stack) >= 0) || String(p.stack) === '') fail('players', `${p.pos}: enter a stack, 0 for a player who is all-in already.`);
    if (!String(p.range || '').trim()) fail('players', `${p.pos}: enter a range.`);
    // What a player put in before the flop: his stack at the start of the hand (bounties, FGS). Not said: equal shares.
    const put = String(p.put ?? '').trim() === '' ? (blindOf(f) === 1 ? round : exact)(Number(f.pot) / f.players.length) : Number(p.put);
    if (!(put >= 0)) fail('players', `${p.pos}: chips put in before the flop, at least 0.`);
    // (With a player all-in, shares nobody typed are the server's to fill in: typed, the big blind's would have an ante in it.)
    return { name: nameOf(p), stack: Number(p.stack), range: p.range, ...((early ? said(p) : equity) ? { invested: put } : {}), ...(equity ? { seat: table?.seats?.[i] } : {}) };
  });
  const n = board.length / 2;
  /** @type {Arguments['postflop_solve_multiway']} */
  const args = {
    board, pot: Number(f.pot), players, bets: Object.fromEntries(['flop', 'turn', 'river'].slice(n - 3).map((s) => [s, menuOf(f.bets[s][0], f.bets[s][1], s[0].toUpperCase() + s.slice(1))])),
    cap: capOf(f.cap, APP.cap), round_to: APP.multiwayRoundTo,
  };
  const its = Number(f.iterations); const acc = Number(f.accuracy);
  if (its > 0) args.iterations = Math.round(its);
  // Under tournament payouts the solver runs every iteration: its accuracy is not a share of the pot.
  if (acc > 0 && !equity) args.target_exploitability = acc;
  if (f.threads > 0) args.threads = Math.round(f.threads);
  if (rake) args.rake = { fraction: rake.fraction, cap: rake.cap ?? undefined };
  if (caps) args.caps = caps;
  if (equity) {
    args.equity = equity;
    args.table_stacks = table?.table_stacks;
    if (equity.model === 'fgs') {
      if (table?.moving_button) args.moving_button = true;
    }
  }
  Object.assign(args, foldArgs(f));
  const foldedPut = numbersIn(f.foldedPut);
  if (foldedPut.some((x) => !(x >= 0))) fail('folded_invested', 'What folded players put in: numbers of at least 0, one for each.');
  if (early && foldedPut.length) args.folded_invested = foldedPut;
  if (f.locks?.length) args.locks = f.locks;
  const out = sayBlinds(f, sendSettings(MULTIWAY_SETTINGS, f, args));
  if (early && f.blindsOf === 'nobody' && out.small_blind === 0.5 && out.big_blind === 1) {
    delete out.small_blind; delete out.big_blind;
    // (Its bets keep to the big blind all the same.)
    out.caps = { min_bet: 1, ...out.caps };
  }
  return out;
}

/** A request (a saved file's) as form fields, in its own chips with its blinds; `note` says what the form cannot hold. @param {Request} a */
export function requestFields(a) {
  const n = a.table_stacks?.length;
  /** @type {number[]} */
  const live = a.players.map((/** @type {Player} */ p) => p.seat);
  const pots = Object.fromEntries(Object.entries(POTS).map(([k, read]) => [k, read(a)]));
  const { deadSb } = pots;
  const said = saidPositions(a);
  /** @type {Array<string | null>} */
  const names = said || a.players.map((/** @type {{ name: string }} */ p) => positionNamed(p.name));
  // Positions in another order than the one they act in are only names: sorted by them it would be another game.
  const known = names.every((x, i) => x && (i === 0 || afterFlop(names[i - 1] ?? '', pots.dealt) < afterFlop(x, pots.dealt)));
  const free = names.length === 4 ? ['BB', 'HJ', 'CO', 'BTN'] : ['BB', 'CO', 'BTN'];
  const pos = names.map((x, i) => (known ? x : free[i]));
  // Positions that are only names say nothing of who posted what: with a player all-in before the board that is another game.
  const guessed = !known || (!said && a.players.some((/** @type {Player} */ p) => Number(p.stack) === 0));
  const at = n ? { table: { stacks: a.table_stacks, seats: live, early: live, deadSb, moving_button: a.moving_button } } : null;
  const eq = a.equity && a.equity.model !== 'chip_ev' ? a.equity : null;
  // Without seats the tournament stacks are the players' in action order, then the others: seated as far as that goes.
  let note = null;
  /** @type {Form} */
  let model = {};
  if (eq && at) ({ note = null, ...model } = equityFields({ ...eq }, { ...at, table: { ...at.table, seats: live.slice(0, 2) } }, 1));
  else if (eq) note = 'chip EV: this spot does not say who sits where';
  delete model.oopPos; delete model.ipPos;
  /** @param {string} s */
  const street = (s) => menuText(a.bets?.[s] || (a.bets?.bet ? a.bets : null));
  const rake = a.rake || a.equity?.rake;
  const folds = bunchingFields(a.bunching, a.seats);
  const method = ['separable', 'exact'].includes(folds.bunching) ? folds.bunching : null;
  // The 3-way solver has the marginal method only, whatever was asked.
  if (method) folds.bunching = 'auto';
  return {
    note: [note || (!guessed ? null : 'the players\' positions are not in the file'), method && `bunching is marginal with three or more players (the file asks for ${method})`].filter(Boolean).join('; ') || null,
    fields: {
      board: String(a.board).replace(/\s+/g, ''), pot: a.pot,
      players: a.players.map((/** @type {Player & { invested?: number }} */ p, /** @type {number} */ i) => ({ pos: pos[i], ...(p.name && p.name !== pos[i] ? { name: p.name } : {}), stack: p.stack, range: p.range, put: p.invested ?? '' })),
      bets: Object.fromEntries(['flop', 'turn', 'river'].map((s) => [s, street(s)])), cap: a.cap ?? SOLVER.multiway.cap,
      rake: rake?.fraction > 0 ? round(rake.fraction * 100) : '', rakeCap: rake?.cap || '',
      ...folds, ...pots, posGuess: guessed,
      locks: a.locks || [], iterations: a.iterations ?? '', accuracy: a.target_exploitability ?? '',
      // Without a unit of its own the solver bets whole chips.
      ...readSettings(MULTIWAY_SETTINGS, { ...a, round_to: a.round_to ?? SOLVER.multiway.roundTo }), ...model, seated: true, ...blindFields(a),
    },
  };
}

/** The players of a preflop line that reaches the flop, for flopSpot: `st` the hand's state after it, `live` their places in
 *  the order they act after the flop, `range(i)` a player's range as text, `seats` the positions' names.
 *  @param {{ args: { stacks: number[] }, st: { stacks: number[] }, live: number[], seats: string[], range: (i: number) => string }} options */
export const livePlayers = ({ args, st, live, seats, range }) => live.map((i) => ({ seat: i, pos: seats[i], stack: st.stacks[i], put: args.stacks[i] - st.stacks[i], range: range(i) }));

/**
 * The flop spot after a preflop line three or four players see: as form fields. `args` the nash request (chips); `players`
 * [{ seat (its place), pos, stack, put, range }] in chips; `table` every seat's chips after the line; `folded` (lineFolds).
 * @param {{ args: Request, pot: number, players: Array<Player & { seat: number }>, table: number[], folded?: any }} options (any: lineFolds')
 */
export function flopSpot({ args, pot, players, table, folded = null }) {
  const at = { table: { stacks: table, seats: players.slice(0, 2).map((p) => p.seat), deadSb: !!args.skip_sb, moving_button: args.moving_button, straddle: args.straddle } };
  const supported = !['continuation'].includes(args.equity?.model) && !args.equity?.milestone;
  const { note = null, oopPos: _, ipPos: __, ...model } = supported ? equityFields(args.equity, at, 1) : { note: 'chip EV: 3-way solves have no such payout model' };
  return {
    note,
    fields: { board: '', pot, players: players.map((p) => ({ pos: positionNamed(p.pos) || p.pos, stack: p.stack, range: p.range, put: p.put })), folded, lineFolded: folded, ...handLimits(args), ...model, ...handBlinds(args, 'roundTo'), seated: true },
  };
}

// ---------- the answer: decisions as the Sims screen's nodes ----------

/** @param {string | null | undefined} path */
export const stepsOf = (path) => (path ? String(path).split('-') : []);
/** @param {string[]} steps */
export const joinSteps = (steps) => steps.join('-');

/** @type {Record<string, string>} */
const PASSIVE = { x: 'check', c: 'call', f: 'fold' };

/** A report of a decision (`nodes[]` or `lines[]` of the answer) as the Sims screen's node.
 *  @param {RawNode} raw @param {{ board: string, players: Array<{ pos: string }>, locks?: Array<{ line?: string | null }> }} ctx @returns {MultiwayDecision | MultiwayOther} */
export function multiwayNode(raw, ctx) {
  const t = raw.table;
  /** @param {number} i */
  const key = (i) => `p${i}`;
  const board = [...boardCards(ctx.board), ...stepsOf(raw.path).filter((x) => x[0] === '/').map((x) => x.slice(1))];
  const at = { path: raw.path, board, street: streetOf(board.length), pot: t.pot, potStart: t.pot_start, raw };
  if (raw.terminal) return { ...at, type: 'terminal' };
  if (raw.cards) return { ...at, type: 'chance', cards: raw.cards };
  const actor = raw.player ?? '';
  const i = ctx.players.findIndex((p) => p.pos === actor);
  const others = ctx.players.map((_, j) => j).filter((j) => j !== i && !t.folded[j]);
  const actions = orderActions((raw.actions ?? []).map((token, k) => {
    const { to = 0, all_in: allin = false, pct_pot = null } = t.actions[k];
    const action = PASSIVE[token] || (Math.max(...t.put) > 0 ? 'raise' : 'bet');
    const a = { action, allin, amount: token === 'c' ? t.to_call : to, to, street_to: to, pct_pot };
    return { kind: allin ? 'allin' : action, size: to, token, label: postflopLabel(a, t.behind[i] + t.put[i]), short: postflopShort(a), freq: raw.frequencies?.[k], ev: null, raw: a };
  }));
  /** @type {MultiwayDecision['cells']} */
  const cells = {};
  for (const [cls, c] of Object.entries(raw.classes || {})) if (c.combos > 0) cells[cls] = { cls, combos: c.combos, strategy: c.strategy, ev: c.ev, equity: null, eqr: null, actionEv: [], share: c.combos / Math.max(1, unblocked(cls, board)) };
  const hands = Object.entries(raw.strategy || {}).map(([combo, strategy]) => ({ combo, cls: classOf(combo), weight: 1, strategy, ev: raw.hand_ev?.[combo] ?? null, equity: null, eqr: null, actionEv: [] }));
  return {
    ...at, type: 'decision', actorKey: key(i), actor, other: others.map((j) => ctx.players[j].pos).join(', '),
    toCall: t.to_call, behind: Object.fromEntries(t.behind.map((x, j) => [key(j), x])),
    stacks: [i, ...others].map((j) => [ctx.players[j].pos, t.behind[j]]), spr: t.spr,
    locked: (ctx.locks || []).some((l) => (l.line || '') === raw.path),
    actions, cells, hands, combos: raw.range_combos?.[i] ?? 0,
    values: Object.fromEntries(ctx.players.map((p, j) => [key(j), { ev: raw.ev?.[j] ?? null, combos: raw.range_combos?.[j] ?? null, folded: t.folded[j] }])),
  };
}
/** A decision's strategy as nodelock ranges per action ("AA,AKs:0.45,AhKd:0.2"), to change and lock: { token: text }. A class whose
 *  suits play differently is written combo by combo: its average would be another strategy.
 *  @param {Pick<MultiwayDecision, 'hands' | 'cells' | 'actions'>} node */
export function strategyRanges(node) {
  /** @type {Record<string, string>} */
  const out = {};
  /** @param {string} name @param {number} v */
  const part = (name, v) => { const x = Math.round(v * 1000) / 1000; return x < 0.001 ? '' : x >= 0.999 ? name : `${name}:${x}`; };
  /** @type {Record<string, MultiwayDecision['hands']>} */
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

/** The accuracy of the answer in words: the largest gain of a player who changes alone.
 *  @param {{ players?: Array<{ name: string, best_response_gain_pct_pot?: Num, best_response_gain: number }> }} r */
export function gainsText(r) {
  const players = r.players || [];
  if (!players.length) return '';
  const pct = players.every((p) => p.best_response_gain_pct_pot != null);
  const most = Math.max(...players.map((p) => (pct ? p.best_response_gain_pct_pot ?? 0 : p.best_response_gain)));
  return `nobody gains more than ${most.toPrecision(2)} ${pct ? '% of the pot' : 'in prizes'} alone`;
}

/** postflop_load_multiway's arguments to go on with a saved solution; `target` blank: the one it was solved with;
 * `device`: the one chosen for that solve (none: auto).
 *  @param {string} file @param {unknown} iterations @param {unknown} [target] @param {Arguments['postflop_load_multiway']['device'] | null} [device] */
export function furtherArgs(file, iterations, target = '', device = null) {
  const n = Number(iterations);
  if (!Number.isInteger(n) || n < 1) throw new Error('More iterations: a whole number of at least 1.');
  /** @type {Arguments['postflop_load_multiway']} */
  const out = { file, iterations: n };
  if (String(target ?? '').trim() !== '') {
    if (!(Number(target) > 0)) throw new Error('Stop at: a percentage of the pot above 0, or blank.');
    out.target_exploitability = Number(target);
  }
  if (device) out.device = device;
  return out;
}
