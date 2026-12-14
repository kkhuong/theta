// What the views of a hand need beyond the strategies, and the operations on a
// solved hand (the node commands).
//
// Detail. Every result that a hand shows is asked for with `viewArgs()`:
// `detail` (per-hand EVs, reach, locks) and `display` (HRC's display unit).
// A result that came without them (from another module's `load`, say) is read
// again here, so a view can rely on `hand.result` carrying them once
// `hasDetail(hand)` is true:
//
//   node.reach[169]                      weight each hand class arrives with (0: HRC's grey cell)
//   node.frequency_lock                  { targets, actual, edge } of a frequency lock
//   action.ev[169], action.ev_vs_best    EV against the first / the best other action (null: none)
//   action.locked, combos, range_text
//   result.unit, result.stack_info       the display unit and the stack tooltips
//
// Operations. The server keeps the hand in memory as a live session. A Monte
// Carlo hand (mclive.js) takes a step as a run with load's arguments (`steps`),
// which gives what `load { path: hand.work, steps, save: hand.work }` gave; its
// working file is written by the server now and then. An enumerated hand
// (live.js) takes the steps on its solver. What was done is recorded as the hand's session
// (hand.session = { iterations, algorithm, seed, steps }), which is kept with
// the page; if the server no longer has the live session it is built again from
// the recorded one, once, which repeats exactly.
//
//   applySteps(hand, [{ lock: {..} }], { label })   changes the hand; resolves to the new result
//   queryHand(hand, { plots: [..] })                asks about the hand as it is (plots, export)
//   nodeRef(decision)                               a decision as steps name it

import { run } from './api.js';
import { liveApi, remember, withLive } from './live.js';
import { isMcLive, mcRun, mcView } from './mclive.js';
import { bus, hands, prefs, updateHand } from './state.js';
import { parseCards } from './widgets/cards.js';
import { rangeWarningText } from './widgets/rangewarn.js';
import { toast } from './widgets/toast.js';
import { setViewArgs } from './visible.js';

export const DETAIL = ['evs', 'reach', 'locks'];

export const DISPLAY_UNITS = [
  { id: 'table_equity', title: 'Table equity', hint: 'Chip EV in big blinds; tournaments in percent of the players\' equity before the hand (HRC\'s default)' },
  { id: 'regular_prizes', title: 'Regular prizes', hint: 'Chip EV in big blinds; tournaments in percent of the regular prizes' },
  { id: 'base', title: 'Base unit', hint: 'Chips, or the unit of the prizes ($)' },
];

/** HRC's Equity Display preference (Preferences > Display): percent of the table's equity or of the regular prizes. */
export const equityDisplay = () => (prefs.get('equityDisplay') === 'regular_prizes' ? 'regular_prizes' : 'table_equity');

/**
 * The display unit of the hand views: the Equity Display preference, unless "Base unit" was
 * chosen in a hand (kept under `display`, which a change of the preference clears).
 */
export const displayUnit = () => (prefs.get('display') === 'base' ? 'base' : equityDisplay());

/** The arguments every result of a hand is asked for with. */
export const viewArgs = () => ({ detail: DETAIL, display: displayUnit() });

/** Marks a result as made with the current view arguments. */
export function tagged(result, display = displayUnit()) {
  if (result && typeof result === 'object') result._view = display;
  return result;
}

export const hasDetail = (hand) => !!hand.result && hand.result._view === displayUnit();

/** The unit the equities and EVs of the hand's result are in ({ symbol, title, factor, columns, base }), or null. */
export const unitOf = (hand) => (hasDetail(hand) ? hand.result.unit || null : null);

/** An EV as the views print it: more decimals for the small numbers of tournament units. */
export function formatEv(value, unit, { sign = true } = {}) {
  if (value == null || !Number.isFinite(value) || Math.abs(value) > 1e300) return '';
  const decimals = unit?.kind === 'chips' ? 1 : Math.abs(value) >= 100 ? 1 : Math.abs(value) >= 10 ? 2 : 3;
  const text = Math.abs(value).toLocaleString('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals });
  return (value < 0 ? '−' : sign ? '+' : '') + text;
}

/** A per-hand value of `detail` that is a number (the API gives null or f64::MAX where there is none). */
export const validEv = (v) => v != null && Number.isFinite(v) && Math.abs(v) < 1e300;

/** The later board cards of a postflop calculation, as `load` wants them. */
function runoutArgs(hand) {
  const fixed = hand.args.subtree?.board;
  if (!fixed || !hand.board) return {};
  const extra = parseCards(hand.board).slice(parseCards(fixed).length);
  return extra.length ? { runout: extra.join(' ') } : {};
}

export const sourceOf = (hand) => hand.work || hand.file?.path || null;

// ---- the session of an enumerated hand ----

export function sessionOf(hand) {
  hand.session ||= { iterations: hand.result?.iterations ?? 0, algorithm: hand.runOptions?.algorithm || 'fictitious_play', seed: hand.runOptions?.seed ?? 1, steps: [] };
  return hand.session;
}

/** What the hand shows while its live session is built again from the recorded one. */
function rebuilding(hand) {
  const say = (status) => {
    if (!hand.run) return;
    hand.run.status = status;
    bus.emit('run', hand);
  };
  const label = 'Repeating the calculation of the last session';
  return { onRebuild: () => say(`${label}...`), onProgress: (p) => say(`${label}${p.status ? `: ${p.status}` : '...'}`) };
}

/** Runs `fn(id)` on the live session of an enumerated hand (rebuilt from the recorded session if the server lost it). */
export const onLive = (hand, fn, options) => withLive(hand, () => enumeratedArgs(hand), fn, options || rebuilding(hand));

/** The arguments of `nash` that replay an enumerated hand's session, with further steps. */
export function enumeratedArgs(hand, steps = null, extra = {}) {
  const session = sessionOf(hand);
  const args = {
    ...hand.args, engine: 'enumerated', iterations: session.iterations, algorithm: session.algorithm, seed: session.seed,
    steps: steps || session.steps, ...viewArgs(), ...extra,
  };
  for (const key of Object.keys(args)) if (args[key] === undefined) delete args[key];
  if (!args.steps.length) delete args.steps;
  return args;
}

/** Consecutive runs that continue each other are one run; keeps a long session short. */
export function compactSteps(session) {
  const steps = [];
  for (const step of session.steps) {
    const last = steps[steps.length - 1];
    const it = step.iterate;
    if (it && !it.reset && it.iterations === 0) continue;
    if (it && !it.reset && last?.iterate && (it.algorithm ?? null) === (last.iterate.algorithm ?? null)) {
      steps[steps.length - 1] = { iterate: { ...last.iterate, iterations: last.iterate.iterations + it.iterations } };
    } else if (it && !it.reset && !steps.length && (!it.algorithm || it.algorithm === session.algorithm)) {
      session.iterations += it.iterations;
    } else {
      steps.push(step);
    }
  }
  session.steps = steps;
}

/** A decision as `steps`, `plots` and `locks` name it: its path without the brackets. */
export const nodeRef = (decision) => decision.path.slice(1, -1);

function busy(hand, label) {
  if (hand.run) throw new Error('This hand is being calculated; wait for the calculation or cancel it.');
  hand.run = { state: 'running', control: {}, startedAt: Date.now(), status: label, fraction: null, quiet: true };
  bus.emit('run', hand);
  bus.emit('hand', hand);
  return () => {
    hand.run = null;
    bus.emit('run', hand);
    bus.emit('hand', hand);
  };
}

/**
 * Applies steps to the solved hand and shows the result. `label` is what the hand says while
 * it works. Rejects (and changes nothing) if the server refuses a step.
 */
export async function applySteps(hand, steps, { label = 'Applying the change...', extra = {} } = {}) {
  if (hand.viewer) throw new Error('A hand opened for viewing cannot be changed. Load it instead.');
  if (!hand.result) throw new Error('The hand has no tree yet.');
  const done = busy(hand, label);
  try {
    let result;
    let warned = '';
    if (hand.engine === 'monte_carlo') {
      result = (await mcRun(hand, { steps, ...viewArgs(), ...runoutArgs(hand), ...extra })).result;
      warned = rangeWarningText(result);
    } else {
      // One request on the solver the server keeps: the steps, and the hand after them.
      const answer = await onLive(hand, (id) => liveApi.steps(id, { steps, wait: true, view: { ...viewArgs(), ...extra } }));
      const session = sessionOf(hand);
      session.steps = [...session.steps, ...steps];
      remember(hand, hand.live.id, answer.revision);
      result = answer.result;
      warned = rangeWarningText(answer.last);
    }
    updateHand(hand, { result: tagged(result), dirty: true });
    // What the range parser ignored in a lock or a pasted range.
    if (warned) toast(warned, 'error');
    return result;
  } finally {
    done();
  }
}

/** Asks about the hand as it is, without changing it: `extra` holds `plots`, `export` and the like. */
export async function queryHand(hand, extra, { label = 'Calculating...' } = {}) {
  if (isMcLive(hand)) return mcView(hand, { ...runoutArgs(hand), ...extra });
  if (hand.engine === 'monte_carlo') {
    const source = sourceOf(hand);
    if (!source) throw new Error('The hand has no file to read.');
    return run('load', { path: source, ...runoutArgs(hand), ...extra });
  }
  const done = busy(hand, label);
  try {
    return (await onLive(hand, (id) => liveApi.result(id, { ...viewArgs(), ...extra }))).result;
  } finally {
    done();
  }
}

// ---- results that came without detail ----

const fetching = new Map();

/** Reads the hand's result again with detail and the display unit, if it lacks them. */
export function ensureDetail(hand) {
  if (!hand.result || hand.run || hand.loading || hasDetail(hand) || !hands.has(hand.id)) return;
  const display = displayUnit();
  const stamp = `${hand.version}/${display}`;
  if (fetching.get(hand.id) === stamp || hand.detailFailed === stamp) return;
  let request;
  if (isMcLive(hand)) {
    request = mcView(hand, { detail: DETAIL, display, ...runoutArgs(hand) });
  } else if (hand.engine === 'monte_carlo') {
    const source = sourceOf(hand);
    if (!source) return;
    request = run('load', { path: source, detail: DETAIL, display, ...runoutArgs(hand) });
  } else {
    request = onLive(hand, (id) => liveApi.result(id, { detail: DETAIL, display }), {}).then((answer) => answer.result);
  }
  fetching.set(hand.id, stamp);
  request.then((result) => {
    if (fetching.get(hand.id) !== stamp) return;
    fetching.delete(hand.id);
    if (`${hand.version}/${displayUnit()}` !== stamp || hand.run || !hands.has(hand.id)) return;
    updateHand(hand, { result: tagged(result, display) });
  }, (e) => {
    fetching.delete(hand.id);
    hand.detailFailed = stamp;
    console.error(e);
    bus.emit('status', `${hand.name}: EVs and locks could not be read (${e.message})`);
  });
}

/** Chooses the display unit: the two percent units are the Equity Display preference itself. */
export function setDisplayUnit(id) {
  if (id === 'base') {
    prefs.set('display', 'base');
    return;
  }
  prefs.set('equityDisplay', id === 'regular_prizes' ? 'regular_prizes' : 'table_equity');
  prefs.set('display', null);
}

/**
 * Calls `fn` after the colours of the page changed (the Theme button, Preferences > Colors, or the system's scheme),
 * for what is drawn on a canvas or as an image. Returns a function that unsubscribes.
 */
export function onThemeChange(fn) {
  const later = () => setTimeout(fn, 0);
  const off = bus.on('prefs', (key) => { if (key === 'theme' || key === 'colors') later(); });
  const media = window.matchMedia('(prefers-color-scheme: dark)');
  media.addEventListener('change', later);
  return () => {
    off();
    media.removeEventListener('change', later);
  };
}

export function registerDetail() {
  setViewArgs((hand) => ({ ...viewArgs(), ...runoutArgs(hand) }));
  bus.on('hand', (hand) => ensureDetail(hand));
  bus.on('prefs', (key) => {
    if (key !== 'display' && key !== 'equityDisplay') return;
    for (const hand of hands.values()) ensureDetail(hand);
  });
}
