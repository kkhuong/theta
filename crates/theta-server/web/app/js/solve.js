// The calculations of the Studio: a spot is solved in a live session of the server
// (/api/live), enumerated (push or fold) or Monte Carlo (full hand). The session keeps
// the solved hand in memory; the results page reads the decisions it shows from it
// with `nodes`, so a big tree is never sent whole.
//
//   current            the spot on screen: { spot, run, session, engine, revision, ... } or null
//   solve(spot)        starts a calculation (replaces the current one)
//   cont(samples)      Monte Carlo: samples more on the same hand
//   cancel()           stops the run; the hand keeps what was done
//   view(path)         the decisions along `path` and below it: { nodes: Map, summary }
//   compare            the same spot under chip EV, when asked for: { session, state, ... }
//   on(fn)             fn(event) for 'state' | 'progress' | 'result' | 'compare'
//   iterate(opts)      enumerated: more iterations { iterations, reset, algorithm, seed }
//   applySteps(steps)  node commands (lock, unlock, set_strategy, ...): live steps on an
//                      enumerated hand, a live run on a Monte Carlo one
//   setDisplay(d)      the display unit of the views (null: the default, displayOf)

import { SOLVER, APP, UNTIL_SETTLED } from './defaults.js';
import { CLASS_NAMES } from './range.js';
import { fs, joinPath, live, run as call, schemaOf, unique } from './api.js';
import { settings, displayArg, studyMode } from './settings.js';
import { chipTwin, notSampledOn } from './preflopsettings.js';
import { asProblem, isOffline, problemOf } from './problem.js';
import { sleep, untilOver } from './follower.js';
import { store } from './ui.js';

/** Fast mode's sample count for Monte Carlo, from the server's nash schema (mode x-fast.mc_deals). */
async function fastDeals() {
  try { return (await schemaOf('nash'))?.properties?.mode?.['x-fast']?.mc_deals || SOLVER.fastDeals; } catch { return SOLVER.fastDeals; }
}

/** How often a Monte Carlo hand on the server is written to its work file (Settings). */
const autosave = () => Math.max(0, Math.round(Number(settings.get('autosaveMinutes')) * 60)) || 300;

/** A spot's arguments for a session that is only built: nothing is solved yet, so no rare spots either (finishRareSpots). */
const toBuild = ({ rare_spots: _, ...args }) => args;

const listeners = new Set();
export const on = (fn) => { listeners.add(fn); return () => listeners.delete(fn); };
const emit = (what) => { for (const fn of [...listeners]) { try { fn(what); } catch (e) { console.error(e); } } };

/** @type {Record<string, any> | null} (any: this file is not under the type checker yet) */
export let current = null;

/**
 * What a spot asks the server to show: big blinds for chip EV; for tournaments the unit chosen on
 * the page (setDisplay), else the Settings' equity display ('table': percent of the table's equity,
 * 'prizes' or never set: the prizes' own unit, $).
 */
let displayChoice = null;
export function setDisplay(d) { displayChoice = d || null; emit('result'); }
export const displayChosen = () => displayChoice;
export const displayOf = (args) => {
  if ((args.equity?.model || 'chip_ev') === 'chip_ev') return 'table_equity';
  if (displayChoice) return displayChoice;
  return displayArg();
};

const RANKS = '23456789TJQKA';
/** Class index (the grid's: pairs r*13+r, suited hi*13+lo, offsuit lo*13+hi) of "AhKd". */
function classIndex(cards) {
  const a = RANKS.indexOf(cards[0].toUpperCase());
  const b = RANKS.indexOf(cards[2].toUpperCase());
  const hi = Math.max(a, b);
  const lo = Math.min(a, b);
  if (hi === lo) return hi * 13 + hi;
  return cards[1] === cards[3] ? hi * 13 + lo : lo * 13 + hi;
}

/**
 * A decision given per hand (a postflop calculation's first street: "hands", one entry per
 * combo) as the 169 classes the pages draw: reach is the share of the class's combos that get
 * here, strategies and EVs are averages over its combos weighted by their reach.
 */
function perClass(node) {
  const hands = node.hands;
  if (!Array.isArray(hands) || !Array.isArray(node.actions)) return node;
  const n = hands.length;
  if (n === 169) return node;
  const cls = hands.map(classIndex);
  const at = new Map(hands.map((c, h) => [c, h]));
  const combos = (k) => (Math.floor(k / 13) === k % 13 ? 6 : Math.floor(k / 13) > k % 13 ? 4 : 12);
  const reach = Array.isArray(node.reach) && node.reach.length === n ? node.reach : hands.map(() => 1);
  // Without per-hand strategies the action's range says it: each combo's weight is its reach
  // times how often it takes the action.
  const strategyOf = (a) => {
    if (Array.isArray(a.strategy) && a.strategy.length === n) return a.strategy;
    const out = new Array(n).fill(0);
    for (const part of String(a.range || '').split(',')) {
      const [combo, weight] = part.trim().split(':');
      const h = at.get(combo);
      if (h == null) continue;
      const w = weight == null ? 1 : Number(weight);
      out[h] = reach[h] > 0 ? Math.min(1, w / reach[h]) : 0;
    }
    return out;
  };
  // Combos without a strategy (the server's `unsolved`) are left out; a class of nothing else has none.
  const missing = new Set(String(node.unsolved?.hands || '').split(',').map((c) => at.get(c.trim().split(':')[0])));
  const all = new Float64Array(169);
  const sum = new Float64Array(169);
  for (let h = 0; h < n; h++) { all[cls[h]] += reach[h]; if (!missing.has(h)) sum[cls[h]] += reach[h]; }
  const unsolved = node.unsolved ? { ...node.unsolved, hands: CLASS_NAMES.filter((_, k) => all[k] > 0 && !(sum[k] > 0)).join(', ') } : undefined;
  const avg = (values) => {
    if (!Array.isArray(values) || values.length !== n) return values;
    const out = new Array(169).fill(null);
    const acc = new Float64Array(169);
    for (let h = 0; h < n; h++) if (!missing.has(h) && values[h] != null && Number.isFinite(values[h])) acc[cls[h]] += reach[h] * values[h];
    for (let k = 0; k < 169; k++) if (sum[k] > 0) out[k] = acc[k] / sum[k];
    return out;
  };
  return {
    ...node,
    perHand: { hands, reach },
    ...(unsolved ? { unsolved } : {}),
    reach: Array.from(all, (x, k) => Math.min(1, x / combos(k))),
    actions: node.actions.map((a) => ({ ...a, strategy: avg(strategyOf(a)).map((x) => x ?? 0), ev: avg(a.ev), ev_vs_best: avg(a.ev_vs_best), played: avg(a.played) })),
  };
}

/** All paths from the root down to `path`: "[]", "[F]", "[F, R250]". */
export function prefixes(path) {
  const inner = path.slice(1, -1).trim();
  if (!inner) return ['[]'];
  const parts = inner.split(/,\s*(?![^[]*\])/);
  // Actions like "F, X" are one edge label, so split on the labels the tree uses: the server
  // answers "missing" for names that reach nothing, which do no harm.
  const out = ['[]'];
  for (let i = 1; i <= parts.length; i++) out.push(`[${parts.slice(0, i).join(', ')}]`);
  return out;
}

function newRun(spot) {
  return { spot, state: 'starting', progress: null, error: null, session: null, revision: 0, started: Date.now(), summary: null, cancelled: false, compare: null };
}

/** Follows the session until it is idle, or another run is on screen. */
async function waitIdle(id, run, { onTick } = {}) {
  const isLeft = () => run !== current && run.role !== 'compare';
  const status = await untilOver({
    ask: () => live.status(id),
    isOver: ({ state }) => isLeft() || state === 'failed' || state === 'idle',
    onAnswer: (answer) => {
      Object.assign(run, { silent: false, progress: answer.progress || null, saveWaits: !!answer.save_waits, state: answer.state });
      onTick?.(answer);
    },
    onSilence: () => { if (!isLeft()) { run.silent = true; onTick?.(null); } },
    stopAgain: async () => { if (run.stop_unheard) await stop(run); },
  });
  run.silent = false;
  if (status.state === 'failed' && !isLeft()) throw problemOf(status);
  return status;
}
/** Tells the server to stop the run; told again by `waitIdle` where it did not hear it. */
async function stop(run) { run.stop_unheard = await live.cancel(run.session).then(() => false, isOffline); }

/** Starts the calculation of a spot; resolves when it is over (also after a cancel). */
// Hooks an interface may set (Lab does):
//   memoryGuard({ bytes, total, available }) -> Promise<boolean>: asked when a full-hand tree
//     needs more than 70% of the machine's memory; false leaves everything as it was.
//   planner({ run, rate, buildSeconds, samples, deals }) -> called once, a few seconds into the
//     sampling of a full-hand solve, with how fast it goes. It may set run.stopAt (fewer samples)
//     or call cancel(); the sampling goes on meanwhile.
let memoryGuard = null;
let planner = null;
export function setMemoryGuard(fn) { memoryGuard = fn; }
export function setPlanner(fn) { planner = fn; }

/** The memory a full-hand tree needs and the machine's: { bytes, total, available } (bytes 0 if unknown). */
export async function memoryOf(args) {
  const est = await call('nash', { ...args, engine: 'monte_carlo', estimate_only: true });
  const bytes = est.memory?.own?.bytes || est.memory?.bytes || 0;
  const server = await fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json()).catch(() => null);
  return { bytes, total: server?.memory?.total || 0, available: server?.memory?.available || 0 };
}

/** True when a full-hand tree fits, or the user chose to run it anyway. */
export async function memoryOk(args, known = null) {
  const m = known || await memoryOf(args);
  if (!m.total || !m.bytes || m.bytes <= m.total * 0.7) return true;
  return memoryGuard ? memoryGuard(m) : true;
}

export async function solve(spot) {
  if (spot.engine === 'monte_carlo' && !spot.open && !spot.memoryChecked) {
    try {
      if (!(await memoryOk(spot.args))) return;
    } catch {
      /* the estimate failed: the solve itself says why */
    }
  }
  if (current?.session) {
    // (Another tab's: it stays there.)
    if (!current.shared) {
      if (['running', 'building', 'starting'].includes(current.state)) await live.cancel(current.session).catch(() => {});
      live.close(current.session);
    }
    if (current.compare?.session) live.close(current.compare.session);
  }
  const run = newRun(spot);
  current = run;
  emit('state');
  try {
    if (spot.engine === 'monte_carlo') await solveMc(run);
    else await solveEnumerated(run);
    if (run !== current) return;
    run.state = 'idle';
    run.finished = Date.now();
    await autosaveRun(run);
  } catch (error) {
    if (run !== current) return;
    run.state = 'failed';
    run.error = asProblem(error);
    // (A hand that was refused is not the one on screen. One that is lost, or whose server is away, may still be found again.)
    if (!isOffline(error) && !lostSession(error)) store.set(KEY, null);
  }
  remember();
  emit('state');
  emit('result');
}

/**
 * The desktop app saves every finished Monte Carlo hand on its own (files.js autosave): into the
 * Sims folder, exact (f32), into the same file again after more sampling or a lock. A file opened
 * and not changed is not saved again.
 */
async function autosaveRun(run) {
  if (run !== current || run.spot.engine !== 'monte_carlo' || !run.session || run.saved !== false || run.state !== 'idle') return;
  const { autosave } = await import('./files.js');
  const path = await autosave({
    kind: 'preflop', name: run.spot.name || 'Hand', path: run.autosaved || null,
    write: (p) => live.save(run.session, { path: p, overwrite: true }),
  });
  if (!path || run !== current) return;
  run.autosaved = path;
  if (!run.spot.file) run.spot.file = path;
  run.saved = true;
}

async function solveEnumerated(run) {
  const { spot } = run;
  if (spot.open) {
    // A saved hand: as it was, and it goes on from there.
    run.session = await live.create({ path: spot.open });
    run.saved = true;
    run.state = 'building';
    emit('state');
    const status = await waitIdle(run.session, run, { onTick: () => emit('progress') });
    run.revision = status.revision;
    run.iterations = status.iterations;
    return;
  }
  // The study mode (settings.js): Fast runs the server's Fast iterations unless the spot names a number;
  // the result then says how accurate it is (accuracy).
  const iterations = spot.iterations ? { iterations: spot.iterations } : {};
  run.session = await live.create({ ...spot.args, ...iterations, mode: spot.mode || studyMode() });
  run.state = 'building';
  emit('state');
  remember();
  const status = await waitIdle(run.session, run, { onTick: () => emit('progress') });
  run.revision = status.revision;
  run.iterations = status.iterations;
  run.cancelled = !!status.last?.cancelled;
}

// (A .theta: HRC's format has no place for what the hand is built from, and a hand opened again from it would be another.)
async function workFile(spot) {
  if (spot.work) return spot.work;
  const info = await fs.info();
  spot.work = joinPath(info.work, `preflop-${unique()}.theta`, info.separator);
  return spot.work;
}

async function solveMc(run) {
  const { spot } = run;
  // An opened file is shown from the file itself, a few decisions at a time, as long as it is
  // only looked at; the whole hand is loaded when it is sampled further (ensureSession).
  if (spot.open && !spot.loadWhole) {
    try {
      const first = await call('load', { path: spot.open, lazy: true, nodes: { open: [], depth: 0 } });
      run.file = spot.open;
      run.deals = first.deals;
      run.state = 'idle';
      return;
    } catch (e) {
      if (run !== current) return;
      if (!/^lazy:/.test(e.message || '')) throw e;
      // A postflop calculation or an old file: loaded whole, as before.
    }
  }
  const work = await workFile(spot);
  if (!spot.open && notSampledOn(spot.args)) { await solveValued(run, work); return; }
  const create = spot.open
    ? { path: spot.open, work, autosave_seconds: autosave() }
    : { ...toBuild(spot.args), engine: 'monte_carlo', iterations: 0, work, autosave_seconds: autosave(), mode: spot.mode || studyMode() };
  run.deals = (await begin(run, create)).deals;
  if (spot.open) {
    // An opened file: show it as it is; the user samples more with Continue.
    run.state = 'idle';
    return;
  }
  const deals = await dealsOf(spot);
  await sample(run, deals, spot.targetCi, { threads: Number(settings.get('threads')) || 0 });
  run.saved = false;
}

/** How many hands a sampled solve deals: the spot's own number, Fast mode's, else UNTIL_SETTLED. (A CI to stop at goes with a number: the most.) @param {any} spot */
const dealsOf = async (spot) => spot.iterations || ((spot.mode || studyMode()) === 'fast' ? await fastDeals() : spot.targetCi ? APP.deals : UNTIL_SETTLED);
/** Begins the session of a run and waits until it has done what it was created for. Resolves to its status. */
async function begin(run, create) {
  run.session = await live.create(create);
  run.created = Date.now();
  run.state = 'building';
  emit('state');
  remember();
  return waitIdle(run.session, run, { onTick: () => emit('progress') });
}


/** A hand with exact flop values (or the leaf net's): the rounds and every deal in one go, as nash does it (the values are not kept). */
async function solveValued(run, work) {
  const { spot } = run;
  const iterations = await dealsOf(spot);
  run.target = iterations;
  const { postflop } = spot.args;
  run.userTarget = !!spot.targetCi;
  run.valuing = true;
  const status = await begin(run, {
    ...spot.args, engine: 'monte_carlo', threads: Number(settings.get('threads')) || 0, work, autosave_seconds: 0, mode: spot.mode || studyMode(),
    ...(iterations === UNTIL_SETTLED ? { postflop: { round_iterations: APP.deals, ...postflop } } : { iterations }),
    ...(spot.targetCi ? { target_ci: spot.targetCi, ci_interval: Math.max(500_000, Math.round(iterations / 20)) } : {}),
  });
  run.revision = status.revision;
  run.deals = status.deals;
  run.cancelled = !!run.cancelled;
  run.saved = false;
}

/** The answer of a request on the run's session; until then its progress, told as `event` and to `each`. `run`: the hand on screen, or its chip EV twin. */
async function follow(run, request, { event = 'progress', each } = {}) {
  const shown = () => run === current || run === current?.compare;
  let finished = false;
  request.then(() => { finished = true; }, () => { finished = true; });
  let wait = 200;
  while (!finished) {
    await Promise.race([request.catch(() => {}), sleep(wait)]);
    wait = Math.min(wait + 150, 700);
    if (finished || !shown()) break;
    const status = await live.status(run.session).catch(() => null);
    if (status && !finished) {
      run.progress = status.progress;
      run.saveWaits = !!status.save_waits;
      each?.(status.progress || {});
      emit(event);
    }
  }
  return request;
}

async function sample(run, iterations, targetCi, { reset = null, sampling = null, threads = 0, branch = null } = {}) {
  forgetSpots(run);
  run.state = 'running';
  run.cancelled = false;
  emit('state');
  const untilSettled = iterations === UNTIL_SETTLED && !branch;
  const body = { ...(untilSettled ? { until_settled: true } : { iterations }), wait: true, nodes: { open: [], depth: 0 } };
  if (reset && reset !== 'none') body.reset = reset;
  // The hand's own Advanced settings, unless this run says otherwise: the server keeps none of them between runs.
  if (sampling || run.spot.args?.sampling) body.sampling = sampling || run.spot.args.sampling;
  for (const k of ['runouts', 'seed']) if (run.spot.args?.[k] != null) body[k] = run.spot.args[k];
  if (threads) body.threads = threads;
  // Selected subtree: only deals that reach the decision, from it down (HRC's Solve Selected Branch).
  if (branch) { body.iterations = 0; body.solve_branch = { node: branch, iterations, reset: reset || 'none' }; delete body.reset; }
  run.target = iterations;
  // The convergence indicator is only estimated towards a target: without one of the user's a
  // target that is never reached keeps it measured, about twenty times a run.
  if (!untilSettled) {
    body.target_ci = targetCi || 0.001;
    body.ci_interval = Math.max(500_000, Math.round(iterations / 20));
  }
  run.userTarget = !!targetCi;
  run.stopAt = null;
  run.trimmed = false;
  const started = Date.now();
  if (run.sampledFrom == null) run.sampledFrom = started;
  const answer = await follow(run, live.run(run.session, body), { each: (p) => {
    // Fewer samples than asked for: stop once they are done.
    if (run.stopAt && p.deals >= run.stopAt && !run.trimmed) {
      run.trimmed = true;
      live.cancel(run.session).catch(() => {});
    }
    // A few seconds of sampling tell how long the rest takes.
    if (planner && !untilSettled && !run.planned && !p.building && p.deals_per_second > 0 && Date.now() - started > 2500) {
      run.planned = true;
      try {
        planner({ run, rate: p.deals_per_second, buildSeconds: ((run.sampledFrom || started) - (run.created || started)) / 1000, samples: iterations, deals: p.deals || 0 });
      } catch (e) { console.error(e); }
    }
  } });
  run.revision = answer.revision;
  run.cancelled = (!!answer.last?.cancelled || run.cancelled) && !run.trimmed;
  run.ci = untilSettled ? null : answer.result?.ci ?? answer.last?.ci ?? run.ci;
  run.deals = answer.deals ?? answer.result?.iterations;
  if (!branch && !run.cancelled) await finishRareSpots(run, body);
}

/** Deals aimed at rare spots, `rare_spots` as the server takes it: the answer. */
const dealToSpots = (run, rare_spots, { seed, threads }) => follow(run, live.run(run.session, { iterations: 0, rare_spots, seed, threads, wait: true, nodes: { open: [], depth: 0 } }));

/** The pass over the rare spots, when the spot's settings have it: a run of its own, so it also follows a solve that was told to stop at fewer samples. */
async function finishRareSpots(run, how) {
  const { rare_spots } = run.spot.args || {};
  if (!rare_spots || run !== current) return;
  run.progress = null;
  const answer = await dealToSpots(run, rare_spots, how);
  run.revision = answer.revision;
  // (The solve itself was done: what a stop left is said with the pass.)
  run.cancelled = false;
  const pass = answer.result?.rare_spots;
  if (pass) { run.passed = { ...pass, refused: pass.refused.length }; emit('passed'); }
}

/**
 * A hand shown from its file gets its live session: the whole hand is read into memory, as it
 * must be to sample it further. Its view stays on screen meanwhile.
 */
async function ensureSession(run) {
  if (run.session || !run.file) return;
  run.state = 'building';
  run.loading = true;
  run.progress = null;
  emit('state');
  try {
    const work = await workFile(run.spot);
    run.session = await live.create({ path: run.file, work, autosave_seconds: autosave() });
    run.created = Date.now();
    const opened = await waitIdle(run.session, run, { onTick: () => emit('progress') });
    run.deals = opened.deals;
  } catch (e) {
    // Stopped while the hand was being read: it is shown from the file again (cont).
    if (!run.cancelled) throw e;
  } finally {
    run.loading = false;
  }
}

/** Stopped while the hand was being read: shown from the file again. */
function backToFile(run) {
  if (run.session) live.close(run.session);
  run.session = null;
  run.state = 'idle';
  run.cancelled = false;
  emit('state');
}

// ---------- rare spots: solved when they are opened ----------

/** Whether deals can be aimed at a spot of the hand on screen now. (run.small: its file has the strategies only, nothing to deal on from.) */
export const canAim = (run = current) => run?.state === 'idle' && !run.aiming && !run.small && !!(run.session || run.file)
  && (run.spot.engine || run.engine) === 'monte_carlo' && !notSampledOn(run.spot.args);

/** The hand goes on or is changed: what was done for its spots before says nothing of it any more. */
function forgetSpots(run) { run.aimed = null; }

/**
 * Solves the rare spot at `path` with deals of its own, and first the unsolved ones on the way to it (load's rare_spots: the server knows
 * which and how many deals). What became of it stays in run.aimed (by path): the server's rare_spots, { stopped }, or { error }.
 */
export async function solveRareSpot(path) {
  const run = current;
  if (!canAim(run)) return;
  const wasStopped = run.cancelled;
  run.aimed ??= new Map();
  run.aiming = path;
  run.cancelled = false;
  try {
    await ensureSession(run);
    if (run !== current) return;
    if (run.cancelled) { backToFile(run); return; }
    run.state = 'running';
    run.progress = null;
    emit('state');
    const answer = await dealToSpots(run, { node: path }, { seed: run.spot.args?.seed, threads: Number(settings.get('threads')) || 0 });
    run.revision = answer.revision;
    // (Stopped before it began: the answer says nothing of them.)
    run.aimed.set(path, { deals_each: 0, learned: 0, finished: 0, refused: [], left: 0, ...answer.result.rare_spots, stopped: !!answer.result.cancelled });
    run.saved = false;
    remember();
  } catch (e) {
    run.aimed.set(path, { error: asProblem(e).message });
  } finally {
    run.aiming = null;
    run.cancelled = wasStopped;
    if (run.state !== 'failed') run.state = 'idle';
  }
  emit('state');
  emit('result');
  await autosaveRun(run);
}

/** A decision came on screen: one that is not solved yet is solved, once. A hand shown from its file has to be read whole before that, which can
 * take a while and much memory: there the note's button asks for it. */
export function opened(node) {
  if (node?.solvable && node.mark === 'not_solved_yet' && current?.session && canAim(current) && !current.aimed?.has(node.path)) solveRareSpot(node.path);
}

/**
 * Monte Carlo: more samples on the hand on screen. opts: { reset: 'none' | 'sums' | 'all',
 * sampling: 'pruned' | 'explore' | 'plain', threads, branch: a decision path (selected subtree) }.
 */
export async function cont(iterations, targetCi, opts = {}) {
  const run = current;
  if (!run || run.spot.engine !== 'monte_carlo' || run.state !== 'idle') return;
  if (notSampledOn(run.spot.args)) throw new Error(notSampledOn(run.spot.args));
  try {
    run.cancelled = false; // (Said of the run before, by its Stop.)
    await ensureSession(run);
    if (run !== current) return;
    if (run.cancelled) { backToFile(run); return; }
    await sample(run, iterations, targetCi, { threads: Number(settings.get('threads')) || 0, ...opts });
    run.state = 'idle';
    run.saved = false;
    await autosaveRun(run);
  } catch (e) {
    run.state = 'failed';
    run.error = asProblem(e);
  }
  remember();
  emit('state');
  emit('result');
}

export async function cancel() {
  const run = current;
  if (run?.loading) run.cancelled = true;
  if (!run?.session) return;
  run.cancelled = true;
  await stop(run);
  if (run.compare?.session && run.compare.state !== 'idle') await live.cancel(run.compare.session).catch(() => {});
}

/** The session on screen. @returns {string | null} */
export const shownSession = () => current?.session ?? null;
export const busy = () => !!current && ['starting', 'building', 'running'].includes(current.state);

const cache = new Map();

/**
 * The decisions on the line `path` and the decisions one step below it, plus the summary
 * (seats, EVs, unit, CI). Uses the compare session with `which = 'compare'`.
 */
export async function view(path, which = 'main', { fresh = false } = {}) {
  const run = which === 'compare' ? current?.compare : current;
  const fromFile = !run?.session && run?.file;
  if (!run?.session && !fromFile) throw new Error('Nothing is calculated yet.');
  const display = which === 'compare' ? 'table_equity' : displayOf(current.spot.args);
  const key = `${run.session || run.file}|${run.revision}|${path}|${display}`;
  if (cache.has(key) && !fresh) return cache.get(key);
  const promise = (async () => {
    const open = prefixes(path);
    const ask = { detail: ['evs', 'reach', 'locks', 'eq', 'table'], display, nodes: { open, selected: path, depth: 1 } };
    const answer = fromFile ? { result: await call('load', { path: run.file, lazy: true, ...ask }) } : await live.result(run.session, ask);
    const result = answer.result;
    const nodes = new Map((result.nodes || []).filter((n) => n.type === 'decision').map((n) => [n.path, perClass(n)]));
    if (answer.iterations != null && which === 'main') current.iterations = answer.iterations;
    if (which === 'main' && result.ci != null) current.ci = result.ci;
    if (which === 'main') run.small = result.file_info?.contents === 'strategy';
    return { result, nodes, root: result.selection?.root || '[]' };
  })();
  cache.set(key, promise);
  promise.catch(() => cache.delete(key));
  if (cache.size > 200) cache.delete(cache.keys().next().value);
  return promise;
}

/** Per-combo strategies of a postflop decision on a board (Monte Carlo): averaged into the 169 classes. */
export async function boardView(path, actions, board) {
  const run = current;
  const ask = (action) => ({ export: { format: 'csv', node: path, action, board }, nodes: { open: [], depth: 0 } });
  const exports = await Promise.all(actions.map((_, action) => (run.session
    ? live.result(run.session, ask(action)).then((a) => a.result.export.content)
    : call('load', { path: run.file, lazy: true, ...ask(action) }).then((r) => r.export.content))));
  return exports;
}

/** Starts the same spot under chip EV, for the side-by-side comparison. */
export async function startCompare() {
  const run = current;
  if (!run || run.compare) return;
  const spot = run.spot;
  const args = chipTwin(spot.args);
  const cmp = { role: 'compare', state: 'building', session: null, revision: 0, progress: null, error: null };
  run.compare = cmp;
  emit('compare');
  try {
    if (spot.engine === 'monte_carlo') {
      const info = await fs.info();
      const work = joinPath(info.work, `preflop-cmp-${unique()}.theta`, info.separator);
      const samples = Math.max(200_000, Math.min(run.deals || spot.iterations || APP.deals, 50_000_000));
      const whole = !!notSampledOn(args);
      cmp.session = await live.create({ ...(whole ? args : toBuild(args)), engine: 'monte_carlo', iterations: whole ? samples : 0, work, autosave_seconds: 0 });
      const built = await waitIdle(cmp.session, cmp, { onTick: () => emit('compare') });
      cmp.revision = built.revision;
      if (!whole) {
        cmp.state = 'running';
        emit('compare');
        const own = Object.fromEntries(['sampling', 'runouts', 'seed'].filter((k) => args[k] != null).map((k) => [k, args[k]]));
        const answer = await follow(cmp, live.run(cmp.session, { iterations: samples, ...own, wait: true, nodes: { open: [], depth: 0 } }), { event: 'compare' });
        cmp.revision = answer.revision;
      }
    } else {
      cmp.session = await live.create({ ...args, iterations: spot.iterations || SOLVER.iterations });
      const status = await waitIdle(cmp.session, cmp, { onTick: () => emit('compare') });
      cmp.revision = status.revision;
    }
    cmp.state = 'idle';
  } catch (e) {
    cmp.state = 'failed';
    cmp.error = asProblem(e).message;
  }
  emit('compare');
}

export function stopCompare() {
  const run = current;
  if (!run?.compare) return;
  if (run.compare.session) {
    live.cancel(run.compare.session).catch(() => {});
    live.close(run.compare.session);
  }
  run.compare = null;
  emit('compare');
}

const extOf = (p) => (/\.([A-Za-z0-9]+)$/.exec(p)?.[1] || '').toLowerCase();

/**
 * Writes the hand to `path` (an enumerated one: a .theta): theta's format for .theta (or no extension), HRC's for
 * .hrcz. `overwrite`: a file that is there is replaced without a question. `precision` "strategy16" (a .theta only) keeps the average strategies in 16 bits.
 */
export async function saveHand(path, { precision = null, overwrite = false } = {}) {
  const run = current;
  const small = precision === 'strategy16';
  if (!run?.session && run?.file) {
    // Shown from its file and not changed: the file is the hand, copied or converted.
    if (path === run.file) return;
    if (extOf(path) === extOf(run.file) && !small) await call('duplicate_hand', { path: run.file, to: path, overwrite });
    else await call('convert', { input: run.file, output: path, overwrite, ...(small ? { precision } : {}) });
    run.spot.file = path;
    return;
  }
  if (!run?.session) throw new Error('Nothing to save.');
  await live.save(run.session, { path, overwrite, ...(small ? { precision } : {}) });
  run.spot.file = path;
  run.saved = true;
}

/** Pio export of a decision: the file's text. */
export async function pioExport(path, output) {
  const run = current;
  if (run.spot.engine === 'monte_carlo') {
    const { run: call } = await import('./api.js');
    return call('pio_export', { path: run.session ? `live:${run.session}` : run.file, node: path, output });
  }
  const answer = await live.result(run.session, { pio_export: { node: path.slice(1, -1), output }, nodes: { open: [], depth: 0 } });
  return answer.result.pio_export;
}

/** The server lost the session (restart, expiry): say so plainly. */
export const lostSession = (e) => e?.status === 404;

// ---------- after a reload ----------

const KEY = 'preflop.current';
/** This page load and its reloads: who began a session may close it. */
const begun = new Set(begunBefore());
/** @returns {string[]} none where the browser keeps nothing */
function begunBefore() { try { return JSON.parse(sessionStorage.getItem('theta.preflop.begun') || '[]'); } catch { return []; } }

/** Keeps the spot on screen and its session, from the moment it runs: a reload, or Continue in a new tab, finds it again. */
function remember() {
  const run = current;
  if (!run || run.state === 'failed') return;
  store.set(KEY, { spot: run.spot, session: run.session, ci: run.ci ?? null, cancelled: run.cancelled, runs: busy() });
  if (!run.session || run.shared || begun.has(run.session)) return;
  begun.add(run.session);
  try { sessionStorage.setItem('theta.preflop.begun', JSON.stringify([...begun].slice(-20))); } catch { /* storage refused */ }
}

/** Shows a session of the server that another tab began, or that no page shows any more. `spot`: what it solves; the page's form takes it over (`filled`).
 *  @param {string} session @param {object} spot */
export function showSession(session, spot) {
  current = null;
  store.set(KEY, { spot, session, ci: null, cancelled: false, fills_form: true, runs: true });
}

/** The session that ran when it was seen last; `lost`: the server has it no more. (A file it was written to can still bring its hand back.) @returns {string | null} */
export const runningSession = () => { const kept = store.get(KEY, null); return kept?.runs ? kept.session : null; };
export const lost = () => store.set(KEY, { ...store.get(KEY, {}), runs: false });

/** What `restore` will show: its spot, and whether the form has to be filled from it. @returns {{ spot: any, fills_form?: boolean } | null} (any: solve()'s spot) */
export const toRestore = () => (current ? null : store.get(KEY, null));
/** The form has it. */
export const formFilled = () => store.set(KEY, { ...store.get(KEY, {}), fills_form: undefined });

/**
 * After a reload: the calculation that was on screen, from the server's live session if it still
 * has it; a Monte Carlo hand otherwise from its working file. Resolves to whether there was one; throws where it ran and is lost.
 */
export async function restore() {
  const saved = store.get(KEY, null);
  if (!saved?.spot || current) return false;
  const run = newRun(saved.spot);
  Object.assign(run, { session: saved.session, shared: !begun.has(saved.session) });
  current = run;
  try {
    const status = await untilOver({ ask: () => live.status(saved.session), isOver: () => true, onSilence: () => { run.silent = true; if (run === current) emit('state'); } });
    if (run !== current) return true;
    run.silent = false;
    if (status.state === 'failed') throw problemOf(status);
    Object.assign(run, { revision: status.revision, state: status.state === 'idle' ? 'idle' : status.state, ci: saved.ci, cancelled: saved.cancelled, iterations: status.iterations, deals: status.deals });
    emit('state');
    if (run.state !== 'idle') {
      const over = await waitIdle(run.session, run, { onTick: () => emit('progress') });
      if (run !== current) return true;
      Object.assign(run, { state: 'idle', revision: over.revision, iterations: over.iterations, deals: over.deals, cancelled: run.cancelled || !!over.last?.cancelled });
      if (run.spot.engine === 'monte_carlo') run.saved = false;
      remember();
      emit('state');
    }
    // (Reloaded between the building of the tree and its first sample.)
    if (run.spot.engine === 'monte_carlo' && !run.spot.open && !run.deals && !run.cancelled) await cont(await dealsOf(run.spot), run.spot.targetCi);
    emit('result');
    return true;
  } catch (why) {
    if (run !== current) return true;
    if (isOffline(why)) {
      // (Its session is kept: the page opened again finds it.)
      Object.assign(run, { state: 'failed', error: why, silent: false });
      emit('state');
      return true;
    }
    current = null;
    emit('state');
    // Shown from its file: shown from it again.
    if (!saved.session && saved.spot.open) {
      solve(saved.spot);
      return true;
    }
    if (saved.spot.engine === 'monte_carlo' && saved.spot.work) {
      const exists = await fs.stat(saved.spot.work).then((x) => x.exists, () => false);
      if (exists) {
        solve({ ...saved.spot, open: saved.spot.work, work: null });
        return true;
      }
    }
    if (!saved.session || !saved.runs) return false;
    store.set(KEY, null);
    throw why;
  }
}

// ---------- more iterations and node commands ----------

/** Waits until the session is idle again, keeping the run's progress up to date. */
async function settle(run) {
  run.state = 'running';
  emit('state');
  const status = await waitIdle(run.session, run, { onTick: () => emit('progress') });
  run.revision = status.revision;
  run.iterations = status.iterations;
  if (status.deals != null) run.deals = status.deals;
  run.cancelled = !!status.last?.cancelled;
  if (status.last?.ci != null) run.ci = status.last.ci;
  heard(status.last);
  return status;
}

/** What became of steps (a session's `last`): throws the refusal of one, for it changed nothing; else what there is to say of them. @param {{ error?: unknown, warnings?: Array<{ message: string }> } | null | undefined} last */
function heard(last) {
  if (last?.error) throw problemOf(last);
  return last?.warnings || [];
}

/** Enumerated: more iterations ({ iterations, reset: true | false, algorithm, seed }). */
export async function iterate({ iterations = SOLVER.iterations, reset = false, algorithm = null, seed = null } = {}) {
  const run = current;
  if (!run?.session || run.spot.engine === 'monte_carlo' || busy()) return;
  const step = { iterations, reset };
  if (algorithm) step.algorithm = algorithm;
  if (seed != null && Number.isFinite(seed)) step.seed = seed;
  try {
    await live.steps(run.session, { steps: [{ iterate: step }] });
    await settle(run);
    run.state = 'idle';
  } catch (e) {
    run.state = 'failed';
    run.error = asProblem(e);
  }
  remember();
  emit('state');
  emit('result');
}

/** Goes on as an answer's quality says would help (qualitynote.js): more deals, or more iterations of the exact engine. */
export function goOn(todo) {
  const iterations = todo.iterations || 0;
  return current?.spot.engine === 'monte_carlo' ? cont(iterations) : iterate({ iterations });
}

/**
 * Node commands on the hand: steps of nash (lock, unlock, set_strategy, frequency_lock,
 * best_response, prune, prune_children, reset). Enumerated: live steps, then `iterations` more
 * (0: none). Monte Carlo: a live run with the steps (the hand is loaded first when it is shown from
 * its file), then `iterations` more deals when asked. Resolves to what the server says of them (its warnings), throws on refusal.
 */
export async function applySteps(steps, { iterations = 0 } = {}) {
  const run = current;
  if (!run) throw new Error('Solve or open a hand first.');
  if (busy()) throw new Error('Wait for the solve to finish (or stop it).');
  const mc = run.spot.engine === 'monte_carlo';
  let said = [];
  // Before anything is changed: a node change is worth nothing when the others cannot adapt to it.
  if (mc && iterations > 0 && notSampledOn(run.spot.args)) throw new Error(notSampledOn(run.spot.args));
  try {
    if (mc) {
      await ensureSession(run);
      if (!run.session) throw new Error('The hand could not be loaded for changes.');
      run.state = 'running';
      forgetSpots(run);
      emit('state');
      const answer = await live.run(run.session, { steps, wait: true, nodes: { open: [], depth: 0 } });
      run.revision = answer.revision;
      said = heard(answer.last);
      if (iterations > 0) await sample(run, iterations, null, { threads: Number(settings.get('threads')) || 0 });
    } else {
      if (!run.session) throw new Error('Locks need a solve in this session (solve again).');
      const all = iterations > 0 ? [...steps, { iterate: { iterations, reset: true } }] : steps;
      await live.steps(run.session, { steps: all });
      said = heard((await settle(run)).last);
    }
    run.state = 'idle';
    run.saved = false;
    await autosaveRun(run);
  } catch (e) {
    run.state = 'idle';
    emit('state');
    throw e;
  }
  remember();
  emit('state');
  emit('result');
  return said;
}

/** What the hand on screen was solved with (usedmodel.js usedPreflop takes it with the answer). */
export const solvedWith = (result) => { const r = current; return r && { args: r.spot.args || {}, engine: r.spot.engine, result: result || {}, did: { deals: r.deals ?? result?.iterations, iterations: r.iterations ?? result?.iterations, ci: r.ci ?? result?.ci, stopped: r.cancelled } }; };

/** The hand as operations take it: 'live:<id>' for a Monte Carlo session, else its file. */
export function handPath() {
  const run = current;
  if (!run) return null;
  if (run.session && run.spot.engine === 'monte_carlo') return `live:${run.session}`;
  // (An enumerated hand may have gone on since its file was written.)
  if (run.spot.engine !== 'monte_carlo') return null;
  return run.file || run.spot.open || null;
}

/** True when a full tree was solved or changed since it was last saved. */
export const unsaved = () => !!current && current.spot.engine === 'monte_carlo' && !!current.session && current.saved === false;

/**
 * Decisions for the tree view: each of `open` and the decisions `depth` levels below it, as the
 * 169 classes ({ nodes: Map, result, root }). Not cached: the tree asks when it opens rows.
 */
export async function nodesView(open, depth = 1) {
  const run = current;
  const fromFile = !run?.session && run?.file;
  if (!run?.session && !fromFile) throw new Error('Nothing is calculated yet.');
  const ask = { detail: ['evs', 'reach', 'locks', 'eq', 'table'], display: displayOf(run.spot.args), nodes: { open: open.length ? open : ['[]'], depth } };
  const answer = fromFile ? { result: await call('load', { path: run.file, lazy: true, ...ask }) } : await live.result(run.session, ask);
  const result = answer.result;
  const nodes = new Map((result.nodes || []).filter((n) => n.type === 'decision').map((n) => [n.path, perClass(n)]));
  return { result, nodes, root: result.selection?.root || '[]' };
}

/** A viewer save (.hrcv) shown from its file: per-combo strategies of a decision on a board (json_export). */
export async function viewerCombos(path, board) {
  const run = current;
  const exported = await call('json_export', { path: run.file, scope: 'selected', nodes: [path.slice(1, -1)], board });
  const textValue = exported.files?.['nodes/0.json'];
  if (!textValue) throw new Error('The viewer save has no strategies for this decision.');
  const node = JSON.parse(textValue);
  const combos = Object.entries(node.hands || {}).filter(([n]) => n.length === 4);
  if (!combos.length) throw new Error('The viewer save holds the tree here, but not the strategies (it keeps those of its first street). Open the complete save (.theta or .hrcz) to see this decision.');
  return combos.map(([hand, v]) => ({ hand, reach: v.weight, strategy: v.played, ev: v.evs }));
}
