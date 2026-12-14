// Calculations in the background. The server runs a job per request
// (POST /api/jobs/<operation>); this module polls it, keeps the hand's `run`
// up to date and puts the result into the hand.
//
//   runJob('nash', args, { onProgress, control })   one job; resolves to its result
//   startRun(hand, options)                          HRC's "Run Nash Calculation" for a hand
//   cancelRun(hand)                                  stops it; what was sampled is kept
//   runs                                             the hands that are calculating now
//
// Events: 'run' (hand) on every progress report and when a run starts or ends.
//
// Runs are not split: the server keeps the hand in memory as a live session
// (Monte Carlo: mclive.js, enumerated: live.js), the run goes on there in one
// piece, and a refresh every `refreshSeconds` reads the hand as it is between
// two chunks of deals (two iterations). A Monte Carlo hand is written to its
// working file by the server now and then; what an enumerated run has done is
// recorded in the hand's session (detail.js) with every refresh.

import { fs, jobs, joinPath } from './api.js';
import { compactSteps, enumeratedArgs, onLive, sessionOf, tagged, viewArgs } from './detail.js';
import { attach, forgetLive, liveApi, lost, remember, settle, startLive } from './live.js';
import { mcRun, mcSession, mcView } from './mclive.js';
import { bus, hands, prefs, saveSession, setStatus, updateHand } from './state.js';

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * Starts a job and waits for it. `control` is an object the caller keeps:
 * control.cancel() asks the server to stop the sampling (the job then ends
 * normally, with `cancelled: true` in its result). Rejects if the job fails.
 */
export async function runJob(operation, args, { onProgress, control = {} } = {}) {
  const id = await jobs.start(operation, args);
  control.cancel = () => {
    control.cancelled = true;
    return jobs.cancel(id).catch(() => {});
  };
  if (control.cancelled) control.cancel();
  let wait = 120;
  try {
    for (;;) {
      await sleep(wait);
      wait = Math.min(wait + 60, 500);
      const status = await jobs.status(id);
      if (status.progress) onProgress?.(status.progress);
      if (status.state === 'done') return status.result;
      // Stopped while it built its tree or loaded its hand, a job has no result: an error that says so.
      if (status.state === 'failed') throw Object.assign(new Error(status.error), { stopped: !!control.cancelled && /stopped before there was a result$/.test(status.error) });
    }
  } finally {
    jobs.forget(id);
  }
}

/** Hands with a calculation in progress. */
export const runs = new Set();

export async function workPath(hand) {
  const info = await fs.info();
  return joinPath(info.work, `${hand.id}.hrcz`, info.separator);
}

/** Deals a Monte Carlo result holds: every deal passes the first decision. */
export const dealsOf = (result) => result?.nodes?.find((n) => n.type === 'decision')?.visits ?? 0;

function setRun(hand, patch) {
  hand.run = patch ? { ...(hand.run || {}), ...patch } : null;
  bus.emit('run', hand);
}

/**
 * Runs a calculation on a hand. Options (the run dialog collects them):
 *   Monte Carlo: mode 'samples' | 'ci', samples (deals), targetCi, maxSamples (deals), threads,
 *                sampling, refreshSeconds (0 = one job), reset 'none' | 'sums' | 'all' (HRC's Reset
 *                Strategies and Reset Regret, before the first sample)
 *   enumerated:  iterations, algorithm, seed, refreshSeconds, how 'restart' (from uniform ranges,
 *                forgetting locks and edits) | 'continue' (HRC's unchecked "Reset": go on from the
 *                ranges there) | 'reset' (HRC's "Reset": go on, taking large steps again)
 * Resolves when the run is over (also after a cancel); rejects on an error.
 */
export async function startRun(hand, options) {
  if (hand.run) throw new Error('This hand is already being calculated.');
  if (hand.viewer) throw new Error('A hand opened for viewing cannot be calculated. Load it instead.');
  const control = {};
  runs.add(hand);
  setRun(hand, { state: 'starting', control, startedAt: Date.now(), status: 'Starting...', fraction: 0, options });
  bus.emit('hand', hand);
  try {
    // HRC's "Only one sampling job at a time": a second Monte Carlo run waits for the first.
    while (hand.engine === 'monte_carlo' && prefs.get('singleSamplingJob') !== false && !control.cancelled) {
      const ahead = [...runs].find((other) => other !== hand && other.engine === 'monte_carlo' && other.run && other.run.state !== 'queued');
      if (!ahead) break;
      setRun(hand, { state: 'queued', status: `Waiting for "${ahead.name}": only one sampling job at a time (Preferences)`, fraction: null });
      await sleep(400);
    }
    if (control.cancelled) {
      setStatus(`${hand.name}: calculation stopped before it started`);
      return;
    }
    setRun(hand, { state: 'starting', status: 'Starting...', fraction: 0 });
    if (hand.engine === 'monte_carlo') await runMonteCarlo(hand, options, control);
    else await runEnumerated(hand, options, control);
    setStatus(control.cancelled ? `${hand.name}: calculation stopped` : `${hand.name}: calculation finished`);
  } catch (e) {
    // Stopped before the part had a result (runJob): the hand is as the part before left it.
    if (!e.stopped) throw e;
    setStatus(`${hand.name}: calculation stopped`);
  } finally {
    runs.delete(hand);
    setRun(hand, null);
    bus.emit('hand', hand);
  }
}

export function cancelRun(hand) {
  if (!hand.run) return;
  setRun(hand, { state: 'cancelling', status: 'Stopping...' });
  hand.run.control.cancelled = true;
  hand.run.control.cancel?.();
}

async function runEnumerated(hand, options, control) {
  const total = options.iterations;
  const before = sessionOf(hand);
  const ran = before.iterations > 0 || before.steps.length > 0;
  const how = ran ? options.how || 'restart' : 'restart';
  const refresh = options.refreshSeconds ?? prefs.get('refreshSeconds');
  const started = Date.now();
  const unit = () => hand.result?.unit?.symbol || '';
  // The server keeps the solver (live.js): the run goes on there in one piece, and a refresh
  // reads the hand as it is between two iterations. `record(did)` writes down what the run has
  // done so far in the hand's session, the form that survives the server.
  let id;
  let record;
  if (how === 'restart') {
    const session = { iterations: 0, algorithm: options.algorithm, seed: options.seed ?? 1, steps: [] };
    hand.session = session;
    id = await startLive(hand, enumeratedArgs(hand, null, { iterations: total }));
    record = (did) => { session.iterations = did; };
  } else {
    const step = { iterate: { iterations: total, reset: how === 'reset', algorithm: options.algorithm, seed: options.seed } };
    const label = 'Repeating the calculation of the last session';
    try {
      id = await onLive(hand, async (live) => {
        await liveApi.steps(live, { steps: [step] });
        return live;
      }, {
        control,
        onRebuild: () => setRun(hand, { state: 'running', status: `${label}...`, fraction: null }),
        onProgress: (p) => setRun(hand, { state: control.cancelled ? 'cancelling' : 'running', status: `${label}${p.status ? `: ${p.status}` : '...'}`, fraction: null, elapsedMs: Date.now() - started }),
      });
    } catch (e) {
      if (control.cancelled) return;
      throw e;
    }
    const session = sessionOf(hand);
    const base = session.steps;
    // The run is on its way: until it is recorded, the session does not describe the server's hand.
    hand.live.revision = null;
    record = (did) => { session.steps = did > 0 || step.iterate.reset ? [...base, { iterate: { ...step.iterate, iterations: did } }] : base; };
  }
  saveSession();
  control.cancel = () => {
    control.cancelled = true;
    return liveApi.cancel(id).catch(() => {});
  };
  if (control.cancelled) control.cancel();

  let lookAt = Date.now() + refresh * 1000;
  const look = async () => {
    const begun = Date.now();
    const answer = await liveApi.result(id, viewArgs());
    record(answer.progress?.iteration ?? 0);
    updateHand(hand, { result: tagged(answer.result), dirty: true, loadError: null });
    // Reading the hand holds the iterations up for as long: it must stay a small share of the time.
    lookAt = Date.now() + Math.max(refresh * 1000, (Date.now() - begun) * 4);
  };
  let status;
  try {
    status = await settle(id, {
      onProgress(p) {
        const exploit = p.max_exploit != null ? `  \u00b7  Max. Exploit${unit() ? ` [${unit()}]` : ''}: ${Number(p.max_exploit).toFixed(4)}` : '';
        setRun(hand, {
          state: control.cancelled ? 'cancelling' : 'running', fraction: p.iteration / total, elapsedMs: Date.now() - started,
          status: `Iteration ${p.iteration}/${total}${exploit}`, exploit: p.max_exploit ?? hand.run?.exploit,
        });
      },
      onTick: async () => { if (refresh > 0 && Date.now() >= lookAt) await look(); },
    });
    if (status.last?.error) throw new Error(status.last.error);
    record(status.last?.cancelled ? status.last.partial ?? 0 : total);
    compactSteps(sessionOf(hand));
    const answer = await liveApi.result(id, viewArgs());
    remember(hand, id, answer.revision);
    updateHand(hand, { result: tagged(answer.result), dirty: true, loadError: null });
  } catch (e) {
    // The hand keeps what the last refresh showed, and its session says how to get there again.
    hand.live = null;
    saveSession();
    // Closed while it ran: nothing to report.
    if (!hands.has(hand.id) && lost(e)) return;
    if (e?.status === 404) throw new Error('The server no longer has this calculation (was it restarted?). The hand is as the last refresh showed it; run the calculation again to go on from there.');
    throw e;
  }
}

async function runMonteCarlo(hand, options, control) {
  const fresh = !hand.result;
  const reset = fresh ? 'none' : options.reset || 'none';
  const base = fresh || reset === 'all' ? 0 : dealsOf(hand.result);
  const byCi = options.mode === 'ci';
  const total = byCi ? options.maxSamples : options.samples;
  const args = {
    iterations: total, threads: options.threads ?? prefs.get('threads'), sampling: options.sampling || 'pruned', reset,
    ...viewArgs(), ...(byCi ? { target_ci: options.targetCi } : {}),
  };
  const refresh = options.refreshSeconds ?? prefs.get('refreshSeconds');
  const started = Date.now();
  let shown = 0;
  const show = (result) => updateHand(hand, { result: tagged(result), dirty: true, loadError: null });
  const answer = await mcRun(hand, args, {
    control,
    onProgress(p) {
      const state = control.cancelled ? 'cancelling' : 'running';
      const elapsedMs = Date.now() - started;
      if (p.building) {
        setRun(hand, { state, status: p.status, fraction: null, elapsedMs });
      } else if (byCi) {
        shown = Math.max(shown, p.fraction ?? 0);
        setRun(hand, {
          state, fraction: shown, status: p.status, ci: p.ci, targetCi: p.target_ci, deals: base + p.deals, speed: p.deals_per_second,
          eta: p.eta, timeLeftMs: p.time_left_ms, elapsedMs,
        });
      } else {
        // The first seconds of a run (the threads start) say nothing about its speed.
        const speed = p.deals_per_second;
        const known = speed > 0 && p.elapsed_ms >= 3000;
        setRun(hand, {
          state, fraction: p.deals / total, deals: base + p.deals, total: base + total, speed, elapsedMs,
          timeLeftMs: known ? ((total - p.deals) / speed) * 1000 : null,
          status: `${(p.deals / 1e6).toFixed(2)} / ${(total / 1e6).toFixed(2)} mio. samples, ${(speed / 1e6).toFixed(2)} mio./s`,
        });
      }
    },
    look: refresh > 0 ? { seconds: refresh, view: viewArgs, onResult: show } : null,
  });
  if (answer.result.ci != null) hand.ci = answer.result.ci;
  show(answer.result);
}

/**
 * Brings back an enumerated hand after a reload (its results are in no file). If the server
 * still has the hand's live session, the hand is read from it; otherwise the recorded session
 * is calculated again, which repeats exactly. Resolves to whether that ran to its end; stopped,
 * the hand is left with its tree and an empty session.
 */
export async function replaySession(hand) {
  const control = {};
  const started = Date.now();
  const label = 'Repeating the calculation of the last session';
  runs.add(hand);
  setRun(hand, { state: 'running', control, startedAt: started, status: 'Reading the hand...', fraction: null, options: {}, restoring: true });
  bus.emit('hand', hand);
  try {
    const plain = !sessionOf(hand).steps.length;
    const id = await attach(hand, () => enumeratedArgs(hand), {
      control,
      onRebuild: () => setRun(hand, { status: `${label}...` }),
      onProgress: (p) => setRun(hand, {
        state: control.cancelled ? 'cancelling' : 'running', fraction: plain ? p.fraction ?? null : null, elapsedMs: Date.now() - started,
        status: `${label}${p.status ? `: ${p.status}` : '...'}`,
      }),
    });
    if (id == null) {
      await buildTree(hand);
      return false;
    }
    const answer = await liveApi.result(id, viewArgs());
    updateHand(hand, { result: tagged(answer.result) });
    return true;
  } finally {
    runs.delete(hand);
    setRun(hand, null);
    bus.emit('hand', hand);
  }
}

/**
 * Builds the tree of a new hand without sampling, as HRC's wizard does on Finish:
 * the editor then shows the tree with its starting strategies.
 */
export async function buildTree(hand) {
  if (hand.engine === 'monte_carlo') {
    // The server builds the hand and keeps it (mclive.js); its working file is written at once.
    await mcSession(hand, { fresh: true });
    const result = await mcView(hand, viewArgs());
    updateHand(hand, { result: tagged(result), work: hand.work });
  } else {
    await forgetLive(hand);
    hand.session = { iterations: 0, algorithm: 'fictitious_play', seed: 1, steps: [] };
    const id = await attach(hand, () => enumeratedArgs(hand));
    const answer = await liveApi.result(id, viewArgs());
    updateHand(hand, { result: tagged(answer.result) });
  }
}
