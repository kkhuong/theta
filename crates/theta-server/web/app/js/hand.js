// A solved hand in the browser: its actions in words, the index of its decisions, its ranges. The table at a decision and after an
// action (stacks, bets, pot, who is all-in) is the solver's: `table` of the answer (detail "table" of nash and load).

import { RANKS } from './range.js';

/** @typedef {import('./simspremodel.js').TableState} TableState */
/** What an action token is. @typedef {{ kind: string, amount: number | null, token: string }} Token */
/** @typedef {{ action: string, all_in?: boolean, table?: TableState, [field: string]: any }} HandAction (any: what the view asked for besides) */
/** A decision of a nash answer. @typedef {{ type: string, path: string, street?: number, actions: HandAction[], table?: TableState, [field: string]: any }} HandNode (any: as above) */
/** A row of the tree. @typedef {{ key: string, decision: HandNode, index: number, action: HandAction, next: HandNode | null, childPath: string, cut: boolean, table?: TableState, children: () => Array<Entry | null> }} Entry */
/** @typedef {{ path: string, index: number }} Place */
/**
 * @typedef {{ version: unknown, byPath: Map<string, HandNode>, first: HandNode | null, entryOf: (path: string, index: number) => Entry | null, tableAt: (path: string) => TableState | null,
 *   roots: Array<Entry | null>, parentOf: (path: string) => Place | null, ancestorKeys: (path: string) => string[] }} HandTree
 */
/** A solved hand: its answer, a number that changes with it, its tree once asked for. @typedef {{ result?: { nodes?: Array<HandNode | (Omit<HandNode, 'actions'> & { actions?: undefined })>, selection?: { root?: string | null } } | null, version?: unknown, tree?: HandTree | null }} Hand */

// ---- actions ----

/** @type {Record<string, string>} */
const KINDS = { F: 'fold', X: 'check', C: 'call', R: 'raise', B: 'raise' };
/** 'R250' -> { kind: 'raise', amount: 250 }; kinds: fold, check, call, raise. @param {string} token @returns {Token} */
export function parseAction(token) {
  const t = token.trim();
  const amount = t.length > 1 ? Number(t.slice(1)) : null;
  const kind = KINDS[t[0]] || 'other';
  return { kind, amount: Number.isFinite(amount) ? amount : null, token: t };
}

/** The actions an edge label stands for: "F, X" is a fold and the check that follows by force. @param {string} label */
export const labelTokens = (label) => label.split(',').map((t) => t.trim()).filter(Boolean).map(parseAction);

/** @param {string} path @param {string} label */
export const joinPath = (path, label) => (path === '[]' ? `[${label}]` : `${path.slice(0, -1)}, ${label}]`);

/** @type {Record<string, string>} */
const ACTION_WORDS = { fold: 'Fold', check: 'Check', call: 'Call', raise: 'Raise', other: '?' };

/**
 * Colour slot of an action among its siblings, as HRC's action colours name them: 'fold',
 * 'check', 'call', 'allin' (a bet or raise of the whole stack: pass `allIn`), and 'bet1' to
 * 'bet8' for the other bets and raises from the smallest up.
 * @param {Array<{ action: string }>} actions @param {number} index @param {boolean} [allIn]
 */
export function actionSeries(actions, index, allIn = false) {
  const kind = parseAction(actions[index].action.split(',')[0]).kind;
  if (kind === 'fold' || kind === 'check' || kind === 'call') return kind;
  if (allIn) return 'allin';
  const raises = actions.map((a, i) => ({ i, k: parseAction(a.action.split(',')[0]) })).filter((x) => x.k.kind === 'raise');
  return `bet${Math.min(raises.findIndex((x) => x.i === index) + 1, 8)}`;
}

// ---- the tree ----

/**
 * Index of a result's decisions. Rows of the tree are actions: an entry is
 *   { key, decision, index, action, next, table, children() }
 * `decision` is the result node the action belongs to, `next` the decision it leads to (null at
 * an end of the hand), `cut` whether play goes on there but the file does not hold it (a viewer
 * save), `table` the table after the action.
 * Returns { roots, byPath: Map(path -> decision node), tableAt(path), entryOf(path, index),
 *           parentOf(path) -> { path, index } | null }.
 * @param {Hand} hand @returns {HandTree}
 */
export function handTree(hand) {
  if (hand.tree && hand.tree.version === hand.version) return hand.tree;
  const all = (hand.result?.nodes || []).filter((n) => n.type === 'decision');
  // A viewer save ends one street after the first: the decisions there are named but empty ("cut").
  const nodes = /** @type {HandNode[]} */ (all.filter((n) => Array.isArray(n.actions)));
  const cut = new Set(all.filter((n) => !Array.isArray(n.actions)).map((n) => n.path));
  const byPath = new Map(nodes.map((n) => [n.path, n]));
  /** @type {Map<string, Place>} */
  const parents = new Map();
  for (const node of nodes) {
    node.actions.forEach((action, index) => {
      const child = joinPath(node.path, action.action);
      if (byPath.has(child)) parents.set(child, { path: node.path, index });
    });
  }
  // A postflop calculation starts below the root: its first decision has a longer path. A result
  // that holds a part of the tree (visible.js) names it.
  const root = hand.result?.selection?.root;
  const first = (root != null ? byPath.get(root) : nodes.find((n) => !parents.has(n.path))) || null;
  /** @type {Map<string, Entry>} */
  const entries = new Map();
  /** @param {string} path @param {number} index @returns {Entry | null} */
  function entryOf(path, index) {
    const id = `${path}#${index}`;
    const had = entries.get(id);
    if (had) return had;
    const decision = byPath.get(path);
    if (!decision || !decision.actions[index]) return null;
    const action = decision.actions[index];
    const childPath = joinPath(path, action.action);
    const next = byPath.get(childPath) || null;
    /** @type {Entry} */
    const entry = {
      key: id, decision, index, action, next, childPath, cut: cut.has(childPath),
      table: action.table,
      children: () => (next ? next.actions.map((_, i) => entryOf(childPath, i)) : []),
    };
    entries.set(id, entry);
    return entry;
  }

  hand.tree = {
    version: hand.version, byPath, first, entryOf,
    tableAt: (path) => byPath.get(path)?.table || null,
    roots: first ? first.actions.map((_, i) => entryOf(first.path, i)) : [],
    parentOf: (path) => parents.get(path) || null,
    /** Keys of the tree rows from the top down to the decision at `path`. @param {string} path */
    ancestorKeys(path) {
      /** @type {string[]} */
      const keys = [];
      for (let at = parents.get(path); at; at = parents.get(at.path)) keys.unshift(`${at.path}#${at.index}`);
      return keys;
    },
  };
  return hand.tree;
}

/** What an action row shows: HRC's Action and Amt [BB] columns. @param {Pick<Entry, 'action' | 'decision'>} entry @param {number} bigBlind */
export function describeEntry(entry, bigBlind) {
  const tokens = labelTokens(entry.action.action);
  const first = tokens[0];
  const before = entry.decision;
  let word = ACTION_WORDS[first.kind];
  let allIn = false;
  if (first.kind === 'raise') {
    allIn = !!entry.action.all_in;
    if (allIn) word = 'All-in';
    else if ((before.street ?? 0) > 0 && !((before.table?.to_call ?? 0) > 0)) word = 'Bet';
  }
  const rest = tokens.slice(1).map((t) => ACTION_WORDS[t.kind]).join(', ');
  return {
    word: rest ? `${word}, ${rest.toLowerCase()}` : word,
    amount: first.amount,
    amountBb: first.amount != null && bigBlind > 0 ? first.amount / bigBlind : null,
    kind: first.kind,
    allIn,
  };
}

export const STREETS = ['Preflop', 'Flop', 'Turn', 'River'];

// ---- range notation ----

const CLASS_RE = /^([2-9TJQKA])([2-9TJQKA])([so]?)(?:(\+)|-([2-9TJQKA])([2-9TJQKA])[so]?)?$/;
const COMBO_RE = /^([2-9TJQKA][shdc])([2-9TJQKA][shdc])$/;

/** The place of a class in the grid's order (range.js). @param {number} hi @param {number} lo @param {boolean} [suited] */
const classIndex = (hi, lo, suited = true) => (suited ? hi * 13 + lo : lo * 13 + hi);

/**
 * Reads a range as the results write it ("22+, A2s+, K8o-K2o, T9o:0.549", or combos
 * "9d8d:0.684, TdTc"). Returns { classes: Float64Array(169) in the grid's class order,
 * combos: [{ hand: '9d8d', weight }] }. A later entry replaces an earlier one, as in the API.
 * @param {string | null | undefined} text
 */
export function parseRange(text) {
  const classes = new Float64Array(169);
  /** @type {Array<{ hand: string, weight: number }>} */
  const combos = [];
  for (const raw of String(text || '').split(',')) {
    const entry = raw.trim();
    if (!entry) continue;
    const [spec, w] = entry.split(':');
    const weight = w === undefined ? 1 : Number(w);
    const combo = COMBO_RE.exec(spec);
    if (combo) {
      combos.push({ hand: combo[1] + combo[2], weight });
      continue;
    }
    const m = CLASS_RE.exec(spec);
    if (!m) continue;
    let hi = RANKS.indexOf(m[1]);
    let lo = RANKS.indexOf(m[2]);
    if (hi < lo) [hi, lo] = [lo, hi];
    const suits = m[3] === 's' ? [true] : m[3] === 'o' ? [false] : hi === lo ? [true] : [true, false];
    if (hi === lo) {
      const to = m[4] ? 12 : m[5] ? RANKS.indexOf(m[5]) : hi;
      for (let r = Math.min(hi, to); r <= Math.max(hi, to); r++) classes[classIndex(r, r)] = weight;
    } else {
      let to = lo;
      if (m[4]) to = hi - 1;
      else if (m[5]) to = Math.min(RANKS.indexOf(m[5]), RANKS.indexOf(m[6]));
      for (let k = Math.min(lo, to); k <= Math.max(lo, to); k++) for (const s of suits) classes[classIndex(hi, k, s)] = weight;
    }
  }
  return { classes, combos };
}
