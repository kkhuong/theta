// theta app: what the server works on for a page, as one state. The page is drawn from it (`draw`) and keeps no flag of its own: whether Solve can be pressed, Stop is
// there, the progress bar moves and the top bar says something all follow from it.
//
//   const solve = createSolve({ operation, key, form, draw, fail })
//   solve.begin(question, { doing, carried, before, sent, shown })   the page's solve: it belongs to the server, and a page that is opened later follows it
//   solve.follow({ fill, shown })                                    that page: resolves to whether there is one (or one that is broken and was said to be)
//   solve.during(about, async (ask) => ...)                          any other work, on the spot that is open: `ask` runs an operation; the page is at work until the
//                                                                    whole of it is over, showing the answer too. Throws what went wrong, and while something else
//                                                                    is at work: one at a time, or Stop would end one and leave the other
//   solve.stop(), solve.leave()                                      leave: another page is shown. The server works on, and nothing is drawn any more
import { button, fmt, progressBar, runJob, store, watchJob } from './ui.js';
import { jobs } from './api.js';
import { asking, notSolved, WAIT } from './formandsolve.js';
import { SILENT, untilOver } from './follower.js';
import { asProblem, isOffline, Problem } from './problem.js';

/** @import { Operation, Progress } from '#types/server' */

/** `doing`: what is said until the server reports. `question`: of the page's own solve.
 *  @typedef {{ doing: string, started: number, question?: unknown }} About */
/** Nothing was asked yet; the server was asked; it works; it was told to stop; it does not answer; and how the last work ended.
 *  @typedef {{ state: 'none' } | { state: 'done' } | { state: 'failed' | 'lost', problem: Problem }} AtRest */
/** @typedef {{ state: 'asked' | 'running' | 'stopping' | 'silent', about: About, report: Progress | null }} AtWork */
/** @typedef {AtRest | AtWork} Solve */
/** The arguments or the answer of an operation (any: whoever asks it knows which). @typedef {any} OfOperation */
/** @typedef {(operation: Operation, question: OfOperation) => Promise<OfOperation>} Ask */
/** @typedef {(answer: OfOperation, ask: Ask, say: (doing: string) => void) => Promise<unknown>} Show */
/** What is kept of the page's solve, for the page that is opened next. `own`: the form of this tab is the one it began from; `asked`: the question in the form's words.
 *  @typedef {{ id: number, own?: boolean, asked?: unknown, [carried: string]: unknown }} Kept */

/** @type {(now: Solve) => now is AtWork} */
export const isAtWork = (now) => 'about' in now;
/** Whether there is a report to draw: none came yet, or nobody answers, and `drawControls` has said so. @type {(now: Solve) => now is AtWork & { report: Progress }} */
export const hasReport = (now) => isAtWork(now) && now.report != null && now.state !== 'silent';

/** Solve, Stop and the progress bar of a page that does not work yet; `drawControls` draws them. @param {{ start: () => unknown, stop: () => unknown }} page */
export function solveControls({ start, stop }) {
  const controls = { solve_button: button('Solve', start, { kind: 'primary', keys: '⌘↵' }), stop_button: button('Stop', stop, { ico: 'stop' }), bar: progressBar() };
  controls.stop_button.hidden = true;
  controls.bar.el.hidden = true;
  return controls;
}

/** Solve, Stop and the progress bar of a page, as far as they are the same on every page.
 *  @param {{ solve_button: HTMLButtonElement, stop_button: HTMLElement, bar: { el: HTMLElement, set: (share: number | null, text: string) => void } }} controls @param {Solve} now */
export function drawControls({ solve_button, stop_button, bar }, now) {
  const is_busy = isAtWork(now);
  solve_button.disabled = is_busy;
  stop_button.hidden = !is_busy;
  bar.el.hidden = !is_busy;
  if (is_busy && !hasReport(now)) bar.set(null, now.state === 'silent' ? `${SILENT}, ${fmt.time((Date.now() - now.about.started) / 1000)}` : now.about.doing);
}

/** The solves that were begun and have no number yet, by where it will be kept: a page that is left at once and opened again waits for it. @type {Map<string, Promise<void>>} */
const beginning = new Map();
/** What somebody waits for who is gone. @returns {Promise<never>} */
const never = () => new Promise(() => {});

/**
 * @param {{ operation: 'postflop_solve' | 'postflop_solve_multiway', key: string, form: string, draw: (now: Solve) => unknown, fail: (why: unknown) => unknown }} page
 *   operation: the page's own solve; key, form: where its number and the page's form are kept (ui.js store); fail: says what went wrong with it
 */
export function createSolve({ operation, key, form, draw, fail }) {
  /** @type {Solve} */
  let now = { state: 'none' };
  let is_left = false;
  let is_stopped = false;
  /** What is followed now. @type {ReturnType<typeof runJob> | null} */
  let job = null;
  /** The page's own solve, which the next page follows. @type {ReturnType<typeof runJob> | null} */
  let own = null;

  /** @param {Solve} next */
  function change(next) {
    now = next;
    if (!is_left) draw(now);
  }
  /** @param {Progress} report */
  function heard(report) {
    if (!isAtWork(now)) return;
    // (Of a silence nothing new is known: the last report stays.)
    if (report.status === SILENT) change({ ...now, state: 'silent' });
    else change({ ...now, state: is_stopped ? 'stopping' : 'running', report });
  }
  /** @param {ReturnType<typeof runJob>} begun */
  async function toItsEnd(begun) {
    job = begun;
    if (is_stopped) begun.cancel();
    try { return await begun.promise; } finally { job = null; }
  }

  /** @template Outcome @param {Omit<About, 'started'> & { started?: number }} about @param {(ask: Ask, say: (doing: string) => void) => Promise<Outcome>} act @returns {Promise<Outcome>} */
  async function during(about, act) {
    if (isAtWork(now)) throw new Problem(WAIT);
    is_stopped = false;
    change({ state: 'asked', about: { started: Date.now(), ...about }, report: null });
    /** @type {Ask} */
    const ask = (asked, question) => toItsEnd(runJob(asked, question, heard));
    const say = (/** @type {string} */ doing) => { if (isAtWork(now)) change({ ...now, state: 'asked', about: { ...now.about, doing }, report: null }); };
    try {
      const outcome = await act(ask, say);
      change({ state: 'done' });
      return outcome;
    } catch (why) {
      const problem = asProblem(why);
      change({ state: problem.code === 'gone' ? 'lost' : 'failed', problem });
      throw why;
    }
  }

  /** The page's own solve to its end, and what becomes of its number then. @param {Omit<About, 'started'> & { started?: number }} about
   *  @param {() => Promise<ReturnType<typeof runJob>>} start @param {Show} shown */
  async function ownSolve(about, start, shown) {
    try {
      await during(about, async (ask, say) => {
        own = await start();
        if (is_left) own.leave();
        const answer = await toItsEnd(own);
        if (is_left) return never(); // (The next page shows it.)
        await shown(answer, ask, say);
      });
      store.set(key, null);
    } catch (why) {
      if (!isOffline(why)) {
        notSolved(form);
        if (!is_left) store.set(key, null);
      }
      if (!is_left) fail(why);
    }
  }

  /**
   * @param {unknown} question as the form has it
   * @param {{ doing: string, carried?: object, before?: Promise<unknown> | null, sent?: () => Promise<OfOperation> | OfOperation, shown: Show }} how
   *   carried: kept beside the number; before: has to be over first; sent: what the server is asked, if it is more than the question; shown: shows
   *   the answer
   */
  async function begin(question, { doing, carried = {}, before = null, sent = () => question, shown }) {
    if (isAtWork(now)) { fail(new Problem(WAIT)); return; }
    const taken = asking(form);
    let hasNumber = () => {};
    beginning.set(key, new Promise((resolve) => { hasNumber = () => { beginning.delete(key); resolve(); }; }));
    await ownSolve({ doing, question }, async () => {
      await before;
      const begun = runJob(operation, await sent(), heard);
      begun.taken.then(taken);
      begun.id.then((id) => { store.set(key, { id, own: true, ...carried }); hasNumber(); });
      begun.promise.catch(() => {}).then(hasNumber); // (Refused: it gets none.)
      return begun;
    }, shown).finally(hasNumber);
  }

  /**
   * @param {{ fill: (question: OfOperation, kept: Kept) => { asked: unknown, carried?: object }, shown: (answer: OfOperation, ask: Ask, say: (doing: string) => void, followed: { question: OfOperation, asked: OfOperation }) => Promise<unknown> }} how
   *   fill: puts the question into the form where it is another tab's, and says it in the form's words
   * @returns {Promise<boolean>}
   */
  async function follow({ fill, shown }) {
    await beginning.get(key);
    const kept = store.get(key, /** @type {Kept | null} */ (null));
    if (kept?.id == null) return false;
    const { id } = kept;
    if (isAtWork(now)) return true;
    try {
      // (A server that is away when the page is opened: the page waits at work, as one does that stays.)
      const silence = { doing: 'Solving…', started: Date.now() };
      const { operation: its_operation, arguments: question } = await untilOver({
        ask: () => jobs.asked(id), isOver: () => true, isLeft: () => is_left, onSilence: () => change({ state: isAtWork(now) && is_stopped ? 'stopping' : 'silent', about: silence, report: null }),
      });
      if (its_operation !== operation) throw new Error('This is another calculation.');
      const { started } = (await jobs.list().catch(() => [])).find((listed) => listed.kind === 'job' && listed.id === id) ?? {};
      if (is_left) return true;
      // (Stop, pressed while nobody answered, is told now.)
      const was_stopped = isAtWork(now) && is_stopped;
      now = { state: 'none' };
      const { asked, carried = {} } = fill(question, kept);
      store.set(key, { id, own: true, asked, ...carried });
      ownSolve({ doing: 'Solving…', question: asked, started: started ?? Date.now() }, async () => watchJob(operation, id, heard), (answer, ask, say) => shown(answer, ask, say, { question, asked }));
      if (was_stopped) stop();
      return true;
    } catch (why) {
      if (is_left) return true;
      if (!isOffline(why)) store.set(key, null);
      if (isAtWork(now)) change({ state: 'failed', problem: asProblem(why) });
      fail(why);
      return false;
    }
  }

  function stop() {
    if (!isAtWork(now)) return;
    is_stopped = true;
    change({ ...now, state: 'stopping' });
    job?.cancel();
  }

  return {
    get now() { return now; },
    get isBusy() { return isAtWork(now); },
    get isLeft() { return is_left; },
    begin,
    follow,
    during,
    stop,
    leave() {
      is_left = true;
      own?.leave();
    },
  };
}
