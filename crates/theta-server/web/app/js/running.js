// theta app: what the server works on (GET /api/jobs). A solve belongs to the server, not to the page that began it: the top bar says on every page and in every tab
// how many run, and the list behind it has each one, whoever began it: what it solves, how far and how good it is, Show and Stop. Nothing of it is kept here.
//
//   runningButton(open)   the button of the top bar; hidden while nothing runs. open(page): goes to a page, loaded again when it is the one on screen
import * as solver from './solve.js';
import { jobs, live } from './api.js';
import { spotFromArgs } from './files.js';
import { h, clear, fmt, button, dialog, store, toast } from './ui.js';
import { endReport } from './reportqueue.js';

/** @import { Work } from '#types/server' */

/** How often the top bar asks, ms: while something runs, and while nothing does. */
const SOON = 2000;
const LATER = 10000;

/** What each operation is called, and the page that shows it while it runs (`key`: where a page of jobs keeps the one it follows). @type {Record<string, { name: string, page?: string, key?: string }>} */
const KINDS = {
  nash: { name: 'Preflop solve', page: 'preflop' },
  load: { name: 'Preflop solve', page: 'preflop' },
  postflop_solve: { name: 'Postflop solve', page: 'postflop', key: 'postflop.job' },
  postflop_solve_multiway: { name: 'Multiway solve', page: 'multiway', key: 'multiway.job' },
  postflop_report: { name: 'Flop report' },
  postflop_resolve: { name: 'Postflop, solved further' },
  postflop_lock: { name: 'Nodelock' },
  postflop_trust: { name: 'Trust the read' },
  postflop_ladder: { name: 'Exploit ladder' },
  postflop_best_size: { name: 'Best size' },
  postflop_auto_sizing: { name: 'Auto sizes' },
  postflop_patterns: { name: 'Patterns' },
  fast_pack: { name: 'Fast pack' },
  my_hands: { name: 'My hands' },
  hand_histories: { name: 'Hand histories' },
  tune: { name: 'Measuring this computer' },
};
/** @param {Work} work */
const nameOf = (work) => KINDS[work.operation]?.name ?? work.operation.replaceAll('_', ' ');
/** The page that can show it. Of a call somebody waits for, the answer goes to them alone. @param {Work} work */
const pageOf = (work) => { const { page, key } = KINDS[work.operation] ?? {}; return !work.caller_waits && (work.kind === 'live' ? !key : work.kind === 'job' && key) ? page : undefined; };
/** @param {Work} work */
const stop = (work) => (work.kind === 'report' ? endReport(Number(work.id)) : work.kind === 'live' ? live.cancel(String(work.id)) : jobs.cancel(Number(work.id)));

/** How far it is and how good so far: "stopping · 1:20 · 340 iterations · 0.42% of the pot". (A postflop solve ends by its accuracy: how much of its most iterations
 *  are done says nothing.) @param {Work} work */
export function standing(work) {
  const progress = work.progress ?? {};
  const share_done = progress.fraction ?? (progress.deals && progress.total ? progress.deals / progress.total : null);
  const gain_pct_of_pot = progress.exploitability_pct ?? /** @type {{ max_gain_pct_pot?: number }} */ (progress).max_gain_pct_pot;
  return [
    work.stopping ? 'stopping' : work.state === 'waiting' ? 'waiting' : '',
    work.started ? fmt.time((Date.now() - work.started) / 1000) : '',
    progress.iterations != null ? `${fmt.num(progress.iterations, 0)} iterations` : share_done != null ? `${Math.round(share_done * 100)}%` : '',
    gain_pct_of_pot != null ? `${fmt.num(gain_pct_of_pot, 2)}% of the pot` : '',
    progress.ci != null ? `CI ${fmt.num(progress.ci, 2)}` : '',
  ].filter(Boolean).join(' · ');
}

/** Has its page follow it. @param {Work} work */
async function follow(work) {
  const { key } = KINDS[work.operation];
  if (!key) {
    const session = String(work.id);
    if (solver.shownSession() === session) return;
    const { arguments: args } = await live.asked(session);
    const from = typeof args.path === 'string' ? args.path : null;
    solver.showSession(session, from ? { engine: 'monte_carlo', open: from, name: work.about, args: {} } : { ...spotFromArgs(args, 'Preflop solve', null), work: args.work ?? null });
    return;
  }
  const id = Number(work.id);
  if (work.operation === 'postflop_solve_multiway' && !(await jobs.asked(id)).arguments.save) throw new Error('This solve writes no file, so it cannot be shown here.');
  if (store.get(key, /** @type {{ id?: number } | null} */ (null))?.id !== id) store.set(key, { id });
}

/** What runs or waits now, the newest first. @returns {Promise<Work[]>} */
const atWork = async () => (await jobs.list()).filter((work) => work.state === 'waiting' || work.state === 'running');

/** @param {(page: string) => unknown} open */
export function runningButton(open) {
  const opener = h('button', { type: 'button', class: 'bar-running', hidden: true, title: 'What is being solved' });
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;
  let began = 0;
  /** @type {((now: Work[]) => void) | null} */
  let drawList = null;
  async function look() {
    clearTimeout(timer);
    const now = await atWork().catch(() => []); // (A server that does not answer is said by the page that asks it something.)
    clearTimeout(timer);
    opener.hidden = !now.length;
    clear(opener, h('i', { class: 'bar-running-dot', 'aria-hidden': 'true' }), `${now.length} running`);
    drawList?.(now);
    timer = setTimeout(look, now.length || Date.now() < began + LATER ? SOON : LATER);
  }
  /** @param {() => unknown} act */
  const trying = (act) => async () => { try { await act(); } catch (error) { toast(error, 'error'); } };
  function list() {
    const rows = h('ul', { class: 'run-list' }, h('li', { class: 'muted' }, 'Loading…'));
    /** @param {Work} work */
    const row = (work) => {
      const page = pageOf(work);
      const show = async () => {
        await follow(work);
        rows.closest('dialog')?.querySelector(/** @type {'button'} */ ('header button'))?.click();
        open(/** @type {string} */ (page));
      };
      return h('li', null,
        h('span', { class: 'run-t' }, h('b', null, nameOf(work)), work.about ? h('span', null, work.about) : null, h('span', { class: 'small muted' }, standing(work))),
        page ? button('Show', trying(show), { kind: 'sm' }) : null,
        button(work.state === 'waiting' ? 'Remove' : 'Stop', trying(async () => { await stop(work); await look(); }), { kind: 'sm', disabled: work.stopping }));
    };
    drawList = (now) => clear(rows, now.length ? now.map(row) : h('li', { class: 'muted' }, 'Nothing is running.'));
    look();
    dialog({ title: 'Running', body: [rows], width: 560 }).then(() => { drawList = null; });
  }
  opener.addEventListener('click', list);
  // (A session is idle for a moment before it begins to build: looked at again soon.)
  window.addEventListener('theta-began', () => { began = Date.now(); look(); });
  look();
  return opener;
}
