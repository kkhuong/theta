// Live sessions: the server keeps the solver of an enumerated hand in memory
// (/api/live, crates/theta-server/src/live.rs), so a refresh during a run reads
// the hand as it is, a node command is one step on it and "continue" adds
// iterations, instead of everything being calculated again from the first run.
//
// The durable form of such a hand stays its recorded session (detail.js:
// hand.session = { iterations, algorithm, seed, steps }), kept with the page.
// The server may lose the live session at any time (restart, expiry after an
// hour without use, more hands than it keeps); it is then rebuilt once from the
// recorded session, which repeats exactly:
//
//   hand.live = { id, revision }     the session and the state of it that hand.session describes
//
//   attach(hand, argsOf, opts)       the id of the hand's live session; builds it if the server has none
//   withLive(hand, argsOf, fn, opts) fn(id), once more on a fresh session if the server lost it meanwhile
//   settle(id, opts)                 polls until the session is idle; resolves to its status
//   startLive(hand, args)            a new session for the hand (its tree, first run and steps go on in the background)
//   remember(hand, id, revision)     hand.session now describes revision `revision`
//   forgetLive(hand)                 closes the hand's session on the server
//
// `argsOf()` gives the arguments of `nash` that replay the recorded session.

import { live as api } from './api.js';
import { bus, saveSession } from './state.js';

export { api as liveApi };

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** The server no longer has the session (404), or the session broke down (409 on an idle hand). */
export const lost = (e) => e?.status === 404 || e?.status === 409;

export function remember(hand, id, revision) {
  hand.live = { id, revision };
  saveSession();
}

export function forgetLive(hand) {
  const id = hand.live?.id;
  hand.live = null;
  return id ? api.close(id) : Promise.resolve();
}

/**
 * Polls a session until it is neither building nor running and resolves to its status.
 * `onProgress(progress, status)` gets every report; `onTick(status)` is awaited between polls
 * while it runs (for a look at the hand). Rejects, and closes the session, if it failed.
 */
export async function settle(id, { onProgress, onTick } = {}) {
  let wait = 40;
  for (;;) {
    const status = await api.status(id);
    if (status.progress) onProgress?.(status.progress, status);
    if (status.state === 'idle') return status;
    if (status.state === 'failed') {
      api.close(id);
      throw new Error(status.error || 'The calculation failed.');
    }
    await onTick?.(status);
    await sleep(wait);
    wait = Math.min(wait + 40, 400);
  }
}

/** Starts a session for the hand from `nash` arguments; the caller watches it with settle(). */
export async function startLive(hand, args) {
  await forgetLive(hand);
  const id = await api.create(args);
  // Until the caller has seen it settle, the recorded session does not describe it.
  hand.live = { id, revision: null };
  return id;
}

const attaching = new WeakMap();

/**
 * The hand's live session. If the server still has the one the hand remembers, in the state the
 * recorded session describes, that is it; otherwise one is built from `argsOf()` (the replay of
 * the recorded session), which `onProgress` and `control` (control.cancel(), control.cancelled)
 * can watch and stop. Resolves to the id, or to null if the rebuild was cancelled.
 */
export function attach(hand, argsOf, { onProgress, onRebuild, control } = {}) {
  const running = attaching.get(hand);
  if (running) return running;
  const promise = (async () => {
    const known = hand.live;
    if (known?.id && known.revision != null) {
      try {
        const status = await api.status(known.id);
        if (status.state === 'idle' && status.revision === known.revision) return known.id;
      } catch (e) {
        if (!lost(e)) throw e;
      }
    }
    onRebuild?.();
    const id = await startLive(hand, argsOf());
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
    if (status.last?.cancelled || status.last?.error) {
      // Not the recorded session: stopped on the way, or a step of it was refused.
      await forgetLive(hand);
      if (status.last.error) throw new Error(status.last.error);
      return null;
    }
    remember(hand, id, status.revision);
    return id;
  })();
  attaching.set(hand, promise);
  const done = () => { if (attaching.get(hand) === promise) attaching.delete(hand); };
  promise.then(done, done);
  return promise;
}

/**
 * Runs `fn(id)` on the hand's live session. If the server turns out to have lost the session,
 * it is rebuilt from the recorded one and `fn` runs once more. Rejects if a rebuild was cancelled.
 */
export async function withLive(hand, argsOf, fn, options = {}) {
  for (let attempt = 0; ; attempt += 1) {
    const id = await attach(hand, argsOf, options);
    if (id == null) throw new Error('The calculation of the hand was stopped while it was repeated.');
    try {
      return await fn(id);
    } catch (e) {
      if (!lost(e) || attempt > 0) throw e;
      // Was it only busy? Then it is not lost.
      const status = await api.status(id).catch(() => null);
      if (status && status.state !== 'failed') throw e;
      hand.live = null;
    }
  }
}

export function registerLive() {
  // A hand that is closed gives its memory back.
  bus.on('hand-removed', (hand) => { forgetLive(hand); });
}
