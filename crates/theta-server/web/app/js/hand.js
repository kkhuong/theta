// The hand model: what a hand in the workspace is, and everything derived from
// the result of `nash` / `load` without asking the server again.
//
// A hand (kept in state.hands):
//   id, name
//   engine      'enumerated' | 'monte_carlo'
//   args        the nash arguments that set the hand up (stacks, blinds, equity, tree, postflop,
//               abstraction, subtree ..), without run options
//   notes       remarks of hand_config for a hand whose tree could not be restored
//   result      the last result of nash / load (without `full`: every decision with its actions,
//               each with frequency and range text), or null before the first calculation; of a
//               Monte Carlo hand only the decisions on screen (visible.js)
//   openRows    Set of the decision paths whose rows the tree view shows (visible.js)
//   version     counts the results; views compare it to know when to redraw
//   file        { path } where the user opened or saved the hand, or null
//   work        path of the server-side .hrcz that holds the solved state of a Monte Carlo hand
//               (in the server's work directory until the hand is saved somewhere), or null
//   viewer      true for a hand opened read-only (View Hand, .hrcv): no sampling
//   dirty       true when the state on screen is not in `file`
//   run         null, or the calculation in progress (jobs.js): { state, progress, .. }
//   runOptions  the settings of the last run dialog
//   selection   { path: '[F, R250]', action: 0 }  the selected decision and action
//   board       cards chosen for the postflop rows ('' = none)
//   tree        cache of handTree(hand)

let handCount = 0;
const newHandId = () => ++handCount;

export function createHand(fields) {
  return {
    id: newHandId(), name: 'Hand', engine: 'enumerated', args: {}, notes: [], result: null, version: 0,
    file: null, work: null, viewer: false, dirty: false, run: null, runOptions: null,
    selection: { path: '[]', action: 0 }, board: '', tree: null,
    ...fields,
  };
}

// ---- seats ----

/** Position names for stacks in action order, as the API names them. */
export function seatNames(players, skipSb = false) {
  const blinds = skipSb || players === 2 ? 1 : 2;
  return Array.from({ length: players }, (_, i) => {
    const fromEnd = players - 1 - i;
    if (fromEnd === 0) return 'BB';
    if (players === 2 || (fromEnd === 1 && !skipSb)) return 'SB';
    return ['BU', 'CO', 'HJ', 'LJ'][fromEnd - blinds] ?? (i === 0 ? 'UTG' : `UTG+${i}`);
  });
}

export const seatsOf = (hand) => hand.result?.seats || seatNames((hand.args.stacks || []).length, hand.args.skip_sb);

const MODEL_NAMES = { chip_ev: 'Chip EV', icm: 'ICM', fgs: 'FGS', mtt_icm: 'MTT ICM' };
export const modelName = (args) => MODEL_NAMES[args.equity?.model || 'chip_ev'] || args.equity?.model;

/** "3 players, 14.2 BB average, ICM, Monte Carlo" */
export function handSummary(hand) {
  const { stacks = [], big_blind: bb } = hand.args;
  const parts = [`${stacks.length} players`];
  if (stacks.length && bb > 0) parts.push(`${(stacks.reduce((a, b) => a + b, 0) / stacks.length / bb).toFixed(1)} BB average`);
  parts.push(modelName(hand.args), hand.engine === 'monte_carlo' ? 'Monte Carlo' : 'Enumerated');
  if (hand.args.subtree) parts.push(`postflop calculation on ${hand.args.subtree.board}`);
  return parts.join(', ');
}

/** The unit of the equities of nash / load: chips for chip EV, the prizes' unit otherwise. */
export const equityUnit = (hand) => ((hand.args.equity?.model || 'chip_ev') === 'chip_ev' ? 'chips' : 'prize units');

// ---- actions ----

/** 'R250' -> { kind: 'raise', amount: 250 }; kinds: fold, check, call, raise. */
export function parseAction(token) {
  const t = token.trim();
  const amount = t.length > 1 ? Number(t.slice(1)) : null;
  const kind = { F: 'fold', X: 'check', C: 'call', R: 'raise', B: 'raise' }[t[0]] || 'other';
  return { kind, amount: Number.isFinite(amount) ? amount : null, token: t };
}

/** The actions an edge label stands for: "F, X" is a fold and the check that follows by force. */
export const labelTokens = (label) => label.split(',').map((t) => t.trim()).filter(Boolean).map(parseAction);

export const joinPath = (path, label) => (path === '[]' ? `[${label}]` : `${path.slice(0, -1)}, ${label}]`);

const ACTION_WORDS = { fold: 'Fold', check: 'Check', call: 'Call', raise: 'Raise', other: '?' };

/**
 * Colour slot of an action among its siblings, as HRC's action colours name them: 'fold',
 * 'check', 'call', 'allin' (a bet or raise of the whole stack: pass `allIn`), and 'bet1' to
 * 'bet8' for the other bets and raises from the smallest up.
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
 *   { key, decision, index, action, next, state, children() }
 * `decision` is the result node the action belongs to, `next` the decision it leads to (null at
 * an end of the hand), `cut` whether play goes on there but the file does not hold it (a viewer
 * save), `state` the table after the action (see replay below).
 * Returns { roots, byPath: Map(path -> decision node), stateOf(path), entryOf(path, index),
 *           parentOf(path) -> { path, index } | null }.
 */
export function handTree(hand) {
  if (hand.tree && hand.tree.version === hand.version) return hand.tree;
  const all = (hand.result?.nodes || []).filter((n) => n.type === 'decision');
  // A viewer save ends one street after the first: the decisions there are named but empty ("cut").
  const nodes = all.filter((n) => Array.isArray(n.actions));
  const cut = new Set(all.filter((n) => !Array.isArray(n.actions)).map((n) => n.path));
  const byPath = new Map(nodes.map((n) => [n.path, n]));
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
  const states = new Map();
  const start = initialState(hand.args);

  function stateOf(path) {
    if (states.has(path)) return states.get(path);
    const node = byPath.get(path);
    const parent = parents.get(path);
    let state;
    if (!parent) {
      state = start;
      // The actions before a postflop calculation's start are in its path; nobody says who made them.
      if (node && path !== '[]') state = replayUnknown(start, path.slice(1, -1), node.street ?? 0);
    } else {
      const before = byPath.get(parent.path);
      state = applyLabel(stateOf(parent.path), before.player, before.actions[parent.index].action, node?.street);
    }
    states.set(path, state);
    return state;
  }

  const entries = new Map();
  function entryOf(path, index) {
    const id = `${path}#${index}`;
    if (entries.has(id)) return entries.get(id);
    const decision = byPath.get(path);
    if (!decision || !decision.actions[index]) return null;
    const action = decision.actions[index];
    const childPath = joinPath(path, action.action);
    const next = byPath.get(childPath) || null;
    const entry = {
      key: id, decision, index, action, next, childPath, cut: cut.has(childPath),
      get before() {
        return stateOf(path);
      },
      get state() {
        return next ? stateOf(childPath) : applyLabel(stateOf(path), decision.player, action.action, null);
      },
      children: () => (next ? next.actions.map((_, i) => entryOf(childPath, i)) : []),
    };
    entries.set(id, entry);
    return entry;
  }

  hand.tree = {
    version: hand.version, byPath, first, stateOf, entryOf,
    roots: first ? first.actions.map((_, i) => entryOf(first.path, i)) : [],
    parentOf: (path) => parents.get(path) || null,
    /** Keys of the tree rows from the top down to the decision at `path`. */
    ancestorKeys(path) {
      const keys = [];
      for (let at = parents.get(path); at; at = parents.get(at.path)) keys.unshift(`${at.path}#${at.index}`);
      return keys;
    },
  };
  return hand.tree;
}

/** What an action row shows: HRC's Action and Amt [BB] columns. */
export function describeEntry(entry, bigBlind) {
  const tokens = labelTokens(entry.action.action);
  const first = tokens[0];
  const before = entry.decision;
  let word = ACTION_WORDS[first.kind];
  let allIn = false;
  if (first.kind === 'raise') {
    const table = entry.before;
    const facing = Math.max(...table.bets) > table.bets[before.player];
    // All-in: the whole stack, or a bet that covers everyone still in the hand (the effective stack).
    const after = entry.state;
    const p = before.player;
    const covered = Math.max(0, ...after.stacks.map((s, i) => (i === p || after.folded[i] ? 0 : s + after.bets[i])));
    allIn = !!after.allIn?.[p] || (covered > 0 && after.bets[p] >= covered);
    if (allIn) word = 'All-in';
    else if ((before.street ?? 0) > 0 && !facing) word = 'Bet';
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

// ---- replaying a line on the table ----

/**
 * The table before the first decision: blinds, antes, straddles and a splash pot posted.
 * { stacks, start, bets (this street), paid (earlier streets and antes), folded, allIn, pot, street,
 *   last: [{ player, kind, amount, street }], dead }
 */
export function initialState(args) {
  const stacks = [...(args.stacks || [])];
  const n = stacks.length;
  const state = { start: [...stacks], stacks, bets: new Array(n).fill(0), paid: new Array(n).fill(0), folded: new Array(n).fill(false), allIn: new Array(n).fill(false), street: 0, dead: 0, history: [], skipSb: !!args.skip_sb };
  if (n < 2) return finish(state);
  const bb = n - 1;
  const sb = args.skip_sb ? null : n - 2;
  const post = (seat, amount, into) => {
    const paid = Math.min(state.stacks[seat], amount);
    state.stacks[seat] -= paid;
    into[seat] += paid;
  };
  const blinds = () => {
    if (sb != null) post(sb, args.small_blind || 0, state.bets);
    post(bb, args.big_blind || 0, state.bets);
  };
  const ante = args.ante || 0;
  const bbAnte = () => {
    const dead = Math.min(ante, state.stacks[bb]);
    state.stacks[bb] -= dead;
    state.dead += dead;
  };
  if (args.ante_type === 'bb_ante_first') { bbAnte(); blinds(); }
  else if (args.ante_type === 'bb_blind_first') { blinds(); bbAnte(); }
  else {
    for (let seat = 0; seat < n; seat++) post(seat, ante, state.paid);
    blinds();
  }
  // A splash pot: dead money nobody pays (crates/theta-preflop/src/betting.rs, HandSetup::splash).
  if (args.splash > 0) state.dead += args.splash;
  const straddle = (seat, to) => post(seat, to - state.bets[seat], state.bets);
  const button = Math.max(0, n - (args.skip_sb || n === 2 ? 2 : 3));
  if (args.straddle === 'single') straddle(0, 2 * args.big_blind);
  else if (args.straddle === 'double') { straddle(0, 2 * args.big_blind); if (n > 1) straddle(1, 4 * args.big_blind); }
  else if (args.straddle === 'button') straddle(button, 2 * args.big_blind);
  return finish(state);
}

function finish(state) {
  state.allIn = state.stacks.map((s, i) => s <= 0 && !state.folded[i]);
  state.pot = state.dead + state.bets.reduce((a, b) => a + b, 0) + state.paid.reduce((a, b) => a + b, 0);
  return state;
}

/** The seat that acts first after the flop (theta-preflop's `first_after_flop`): the small blind; the big blind heads-up and with a dead small blind. */
export const firstAfterFlop = (n, skipSb) => (n === 2 || skipSb ? n - 1 : n - 2);

/** A seat's place in the order of play after the flop: 0 acts first, the button last. */
export const postflopPlace = (n, skipSb, seat) => (seat + n - firstAfterFlop(n, skipSb)) % n;

const copy = (s) => ({ ...s, stacks: [...s.stacks], bets: [...s.bets], paid: [...s.paid], folded: [...s.folded], history: [...s.history] });

function nextStreet(state) {
  for (let i = 0; i < state.bets.length; i++) {
    state.paid[i] += state.bets[i];
    state.bets[i] = 0;
  }
  state.street += 1;
}

function applyToken(state, player, token) {
  const top = Math.max(...state.bets);
  let amount = 0;
  if (token.kind === 'fold') state.folded[player] = true;
  else if (token.kind === 'call') {
    amount = Math.min(state.stacks[player], token.amount ?? top - state.bets[player]);
    state.stacks[player] -= amount;
    state.bets[player] += amount;
  } else if (token.kind === 'raise') {
    // A raise names the total the player has in front of him on this street.
    amount = Math.min(state.stacks[player], Math.max(0, (token.amount ?? 0) - state.bets[player]));
    state.stacks[player] -= amount;
    state.bets[player] += amount;
  }
  state.history.push({ player, kind: token.kind, amount: token.kind === 'raise' ? state.bets[player] : amount, street: state.street, facing: top > state.bets[player] - amount });
}

/** The table after `player` took the action(s) of `label`; `street` is the next decision's, if any. */
function applyLabel(before, player, label, street) {
  const state = copy(before);
  let actor = player;
  labelTokens(label).forEach((token, i) => {
    if (i > 0) {
      // A forced follow-up belongs to the next player still in the hand.
      const n = state.stacks.length;
      for (let step = 1; step <= n; step++) {
        const p = (actor + step) % n;
        if (!state.folded[p] && state.stacks[p] > 0) { actor = p; break; }
      }
    }
    applyToken(state, actor, token);
  });
  while (street != null && state.street < street) nextStreet(state);
  return finish(state);
}

/** A line whose actors are not known (the start of a postflop calculation): only the pot is right. */
function replayUnknown(start, line, street) {
  const state = copy(start);
  const n = state.stacks.length;
  let actor = 0;
  let acted = 0;
  const postflopFirst = firstAfterFlop(n, state.skipSb);
  for (const token of labelTokens(line)) {
    let guard = 0;
    while ((state.folded[actor] || state.stacks[actor] <= 0) && guard++ < n) actor = (actor + 1) % n;
    applyToken(state, actor, token);
    acted += 1;
    if (token.kind === 'raise') acted = 1;
    actor = (actor + 1) % n;
    const live = state.stacks.map((s, i) => !state.folded[i] && s > 0).filter(Boolean).length;
    const top = Math.max(...state.bets);
    const level = state.bets.every((b, i) => state.folded[i] || state.stacks[i] <= 0 || b === top);
    if (level && acted >= live && state.street < street) {
      nextStreet(state);
      actor = postflopFirst;
      acted = 0;
    }
  }
  while (state.street < street) nextStreet(state);
  return finish(state);
}

export const STREETS = ['Preflop', 'Flop', 'Turn', 'River'];

// ---- range notation ----

const RANK = '23456789TJQKA';
const CLASS_RE = /^([2-9TJQKA])([2-9TJQKA])([so]?)(?:(\+)|-([2-9TJQKA])([2-9TJQKA])[so]?)?$/;
const COMBO_RE = /^([2-9TJQKA][shdc])([2-9TJQKA][shdc])$/;

const classIndex = (hi, lo, suited) => (hi === lo ? hi * 13 + hi : suited ? hi * 13 + lo : lo * 13 + hi);

/**
 * Reads a range as the results write it ("22+, A2s+, K8o-K2o, T9o:0.549", or combos
 * "9d8d:0.684, TdTc"). Returns { classes: Float64Array(169) in the grid's class order,
 * combos: [{ hand: '9d8d', weight }] }. A later entry replaces an earlier one, as in the API.
 */
export function parseRange(text) {
  const classes = new Float64Array(169);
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
    let hi = RANK.indexOf(m[1]);
    let lo = RANK.indexOf(m[2]);
    if (hi < lo) [hi, lo] = [lo, hi];
    const suits = m[3] === 's' ? [true] : m[3] === 'o' ? [false] : hi === lo ? [true] : [true, false];
    if (hi === lo) {
      const to = m[4] ? 12 : m[5] ? RANK.indexOf(m[5]) : hi;
      for (let r = Math.min(hi, to); r <= Math.max(hi, to); r++) classes[classIndex(r, r)] = weight;
    } else {
      let to = lo;
      if (m[4]) to = hi - 1;
      else if (m[5]) to = Math.min(RANK.indexOf(m[5]), RANK.indexOf(m[6]));
      for (let k = Math.min(lo, to); k <= Math.max(lo, to); k++) for (const s of suits) classes[classIndex(hi, k, s)] = weight;
    }
  }
  return { classes, combos };
}

/** The hand class of a combo: 'AsKs' -> 'AKs', '9d9c' -> '99', 'Td9c' -> 'T9o'. */
export function classOfCombo(hand) {
  let [r1, s1, r2, s2] = hand;
  if (RANK.indexOf(r1) < RANK.indexOf(r2)) [r1, r2] = [r2, r1];
  return r1 === r2 ? r1 + r2 : r1 + r2 + (s1 === s2 ? 's' : 'o');
}

/** Combos a class has in a full deck. */
export const classCombos = (name) => (name.length === 2 ? 6 : name[2] === 's' ? 4 : 12);
