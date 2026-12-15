// Live sessions of Monte Carlo hands: the server keeps the hand in memory
// (/api/live, crates/theta-api/src/nash/live/mc.rs) instead of reading its working
// .hrcz and writing it again for every run, look and node command.
//
// The working file (hand.work) stays the durable form of the hand: the server
// writes it on Save, every few minutes while the hand has changes (Preferences >
// General Performance, "Write the working file every"), and when it drops the
// session for its limits. If the server no longer has the session (restart,
// expiry, more hands than it keeps) the hand is read again from that file, once
// (or from the hand's own file, or built from its settings if neither exists).
//
//   hand.live = { id, revision }        the session (as for an enumerated hand)
//
//   mcSession(hand, opts)               the id of the hand's session; reattaches or reads the hand again
//   onMc(hand, fn)                      fn(id), once more on a fresh session if the server lost it meanwhile
//   mcRun(hand, args, opts)             a run (load's arguments: iterations, steps, add_branch, solve_branch, ..)
//                                       with progress, looks at the hand while it runs, cancel; resolves to load's result
//   mcView(hand, view)                  what load shows of the hand as it is (detail, display, runout, export, ..)
//   mcSave(hand, body)                  writes the hand: { path, viewer }, or nothing for the working file
//   mcReopen(hand)                      after the working file was changed by an operation: read it again
//   handPath(hand)                      the path the operations that read a hand take: live:<id>, or a viewed file

import { fs, joinPath, live as api } from './api.js';
import { remember, settle } from './live.js';
import { prefs, setStatus } from './state.js';
import { noteRequest, queryNodes, visibleNodes } from './visible.js';

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** A hand that is kept as a live Monte Carlo session (not one opened for viewing). */
export const isMcLive = (hand) => !!hand && hand.engine === 'monte_carlo' && !hand.viewer;

/** How often the server writes a hand with changes to its working file (Preferences); 0 never. */
export const autosaveSeconds = () => Math.max(0, Math.round(Number(prefs.get('autosaveMinutes') ?? 5) * 60));

async function workPathOf(hand) {
  if (hand.work) return hand.work;
  const info = await fs.info();
  hand.work = joinPath(info.work, `${hand.id}.hrcz`, info.separator);
  return hand.work;
}

const exists = (path) => fs.stat(path).then((s) => s.exists && !s.dir, () => false);

const attaching = new WeakMap();

/**
 * The hand's live session: the one it remembers if the server still has it, otherwise a new one
 * read from the working file (or the hand's file, or built from its settings). `onProgress` and
 * `control` (control.cancel()) watch and stop the reading; `fresh` builds the hand from its
 * settings even if a file exists (a new hand).
 */
export function mcSession(hand, { onProgress, control, fresh = false } = {}) {
  const running = attaching.get(hand);
  if (running) return running;
  const promise = (async () => {
    const known = hand.live?.id;
    if (known && !fresh) {
      try {
        const status = await api.status(known);
        if (status.engine === 'monte_carlo' && status.state !== 'failed') {
          if (status.state === 'building') await settle(known, { onProgress });
          return known;
        }
      } catch (e) {
        if (e?.status !== 404) throw e;
      }
    }
    const work = await workPathOf(hand);
    let source = null;
    if (!fresh) {
      if (await exists(work)) source = work;
      else if (hand.file?.path && /\.(hrcz|theta)$/i.test(hand.file.path) && (await exists(hand.file.path))) source = hand.file.path;
    }
    const args = source
      ? { path: source, work, autosave_seconds: autosaveSeconds() }
      : { ...hand.args, engine: 'monte_carlo', iterations: 0, work, autosave_seconds: autosaveSeconds() };
    for (const key of Object.keys(args)) if (args[key] === undefined) delete args[key];
    if (hand.live?.id) api.close(hand.live.id);
    const id = await api.create(args);
    hand.live = { id, revision: null };
    if (control) {
      control.cancel = () => {
        control.cancelled = true;
        return api.cancel(id).catch(() => {});
      };
      if (control.cancelled) control.cancel();
    }
    let status;
    try {
      status = await settle(id, { onProgress });
    } catch (e) {
      hand.live = null;
      throw e;
    }
    remember(hand, id, status.revision);
    if (known && !fresh) {
      const from = source === work ? 'its working file' : source ? 'its file' : 'its settings: the results were not written yet';
      setStatus(`${hand.name}: the server no longer had the hand in memory; it was read again from ${from}`);
    }
    return id;
  })();
  attaching.set(hand, promise);
  const done = () => { if (attaching.get(hand) === promise) attaching.delete(hand); };
  promise.then(done, done);
  return promise;
}

/** Runs `fn(id)` on the hand's session; if the server turns out to have lost it, once more on a new one. */
export async function onMc(hand, fn, options) {
  for (let attempt = 0; ; attempt += 1) {
    const id = await mcSession(hand, options);
    try {
      return await fn(id);
    } catch (e) {
      if (attempt > 0 || (e?.status !== 404 && e?.status !== 409)) throw e;
      if (e.status === 409) {
        // Busy is not lost; a session that broke down is.
        const status = await api.status(id).catch(() => null);
        if (status && status.state !== 'failed') throw e;
      }
      hand.live = null;
    }
  }
}

/**
 * The view with `nodes` (visible.js): what is on screen, or for a call that asks for something
 * else (an export, a plot, a check) no decision but the first. `nodes: null` asks for every decision.
 */
function withNodes(hand, view) {
  if ('nodes' in view) {
    if (view.nodes != null) return view;
    const { nodes, ...rest } = view;
    return rest;
  }
  const query = view.export || view.plots || view.check_branch || view.save_viewer;
  return { ...view, nodes: query ? queryNodes() : visibleNodes(hand) };
}

/** What load shows of the hand as it is (also during a run: between two chunks of deals). */
export async function mcView(hand, view = {}) {
  const asked = withNodes(hand, view);
  const result = (await onMc(hand, (id) => api.result(id, asked))).result;
  return asked.nodes ? noteRequest(result, asked.nodes) : result;
}

/**
 * A run on the hand: `args` are load's arguments without path and save. `onProgress(progress,
 * status)` gets the progress while it runs; with `look: { seconds, view, onResult }` the hand is
 * read every `seconds` (a look holds the sampling up for as long as it takes: never more than a
 * fifth of the time). `control.cancel()` stops the sampling, which keeps what it has. Resolves
 * to { result, text, ...status } of the run; rejects if it was refused.
 */
export function mcRun(hand, args, { onProgress, control = {}, look } = {}) {
  return onMc(hand, async (id) => {
    hand.live.revision = null;
    let finished = false;
    const asked = withNodes(hand, args);
    const request = api.run(id, { ...asked, wait: true });
    request.then(() => { finished = true; }, () => { finished = true; });
    control.cancel = () => {
      control.cancelled = true;
      return api.cancel(id).catch(() => {});
    };
    if (control.cancelled) control.cancel();
    let wait = 60;
    let lookAt = look ? Date.now() + look.seconds * 1000 : Infinity;
    while (!finished) {
      await Promise.race([request.catch(() => {}), sleep(wait)]);
      wait = Math.min(wait + 60, 400);
      if (finished) break;
      const status = await api.status(id).catch(() => null);
      if (finished || !status) continue;
      if (status.progress) onProgress?.(status.progress, status);
      if (look && look.seconds > 0 && Date.now() >= lookAt && status.state === 'running') {
        const begun = Date.now();
        const view = withNodes(hand, look.view());
        const answer = await api.result(id, view).catch(() => null);
        if (answer && !finished) look.onResult(view.nodes ? noteRequest(answer.result, view.nodes) : answer.result);
        lookAt = Date.now() + Math.max(look.seconds * 1000, (Date.now() - begun) * 4);
      }
    }
    const answer = await request;
    remember(hand, id, answer.revision);
    if (asked.nodes && answer.result) noteRequest(answer.result, asked.nodes);
    return answer;
  });
}

/** Writes the hand: `{ path }` to a file, `{ path, viewer: true }` as a viewer save, nothing for the working file. */
export function mcSave(hand, body = {}) {
  return onMc(hand, (id) => api.save(id, body));
}

/** The working file was changed by an operation (change_abstraction, add_postflop_data): read it again. */
export async function mcReopen(hand) {
  const id = hand.live?.id;
  hand.live = null;
  if (id) await api.close(id);
  await mcSession(hand);
}

/** The path an operation that reads the hand takes: `live:<id>`, or the file of a hand opened for viewing. */
export async function handPath(hand) {
  if (!isMcLive(hand)) return hand?.work || hand?.file?.path || null;
  return `live:${await mcSession(hand)}`;
}
