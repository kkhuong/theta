// theta app: what the server works on (GET /api/jobs). A solve belongs to the server, not to the page that began it: the top bar says on every page and in every tab
// how many run, and the list behind it shows each one, opens it on its page and stops it.
//
//   runningButton(open)   the button of the top bar; hidden while nothing runs. open(page): goes to a page, loaded again when it is the one on screen
import * as solver from './solve.js';
import { jobs, live } from './api.js';
import { spotFromArgs } from './files.js';
import { h, clear, fmt, dialog, store, toast } from './ui.js';
import { endReport } from './reportqueue.js';

/** @import { Running } from '#types/server' */

/** How often the top bar asks, ms: while something runs, and while nothing does. */
const SOON = 2000;
const LATER = 10000;
const AT_WORK = ['waiting', 'running', 'stopping'];

/** What each operation is called, and the page that shows it while it runs (`key`: where a page of jobs keeps the one it follows). @type {Record<string, { name: string, page?: string, key?: string }>} */
const KINDS = {
  nash: { name: 'Preflop solve', page: 'preflop' },
  load: { name: 'Preflop solve', page: 'preflop' },
  postflop_solve: { name: 'Postflop solve', page: 'postflop', key: 'postflop.job' },
  postflop_solve_multiway: { name: '3-way solve', page: 'multiway', key: 'multiway.job' },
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
/** @param {Running} x */
const nameOf = (x) => KINDS[x.operation]?.name ?? x.operation.replaceAll('_', ' ');
/** @param {Running} x */
const endIt = (x) => (x.kind === 'report' ? endReport(Number(x.id)) : x.kind === 'live' ? live.cancel(String(x.id)) : jobs.cancel(Number(x.id)));

/** Has the page of `x` show it. @param {Running} x */
async function follow(x) {
  const { key } = KINDS[x.operation];
  if (key) { store.set(key, { id: x.id }); return; }
  const session = String(x.id);
  if (solver.shownSession() === session) return;
  const { arguments: args } = await live.asked(session);
  if (args.path) solver.follow(session, { engine: 'monte_carlo', open: args.path, name: args.path.split(/[\\/]/).pop(), args: {} });
  else solver.follow(session, { ...spotFromArgs(args, 'Preflop solve', null), work: args.work ?? null });
}

/** What runs or waits now, the newest first. @returns {Promise<Running[]>} */
export const atWork = async () => (await jobs.list()).filter((x) => AT_WORK.includes(x.state));

/** @param {(page: string) => unknown} open */
export function runningButton(open) {
  const button = h('button', { type: 'button', class: 'bar-running', hidden: true, title: 'What Theta works on now: show or stop it' });
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;
  let began = 0;
  /** @type {Running[]} */
  let now = [];
  /** @type {(() => void) | null} */
  let drawList = null;
  async function look() {
    clearTimeout(timer);
    try { now = await atWork(); } catch { now = []; } // (A server that does not answer is said by the page that asks it something.)
    button.hidden = !now.length;
    clear(button, h('i', { class: 'bar-running-dot', 'aria-hidden': 'true' }), `${now.length} running`);
    drawList?.();
    timer = setTimeout(look, now.length || Date.now() < began + LATER ? SOON : LATER);
  }
  function list() {
    const rows = h('ul', { class: 'run-list' });
    drawList = () => clear(rows, now.length ? now.map((x) => {
      const p = x.progress ?? {};
      const done = p.deals && p.total ? p.deals / p.total : p.fraction;
      const { page } = KINDS[x.operation] ?? {};
      const show = page && (x.kind === 'live') === (page === 'preflop');
      return h('li', null,
        h('span', { class: 'run-t' }, h('b', null, nameOf(x)), h('span', { class: 'small muted' }, [x.state === 'running' ? '' : x.state, x.started ? `for ${fmt.time((Date.now() - x.started) / 1000)}` : '', done != null ? `${Math.round(done * 100)}%` : '', p.iterations == null && p.deals ? `${fmt.num(p.deals / 1e6, 1)} million samples` : (p.status || '').split(':')[0]].filter(Boolean).join(', '))),
        show ? h('button', { type: 'button', class: 'btn sm', onclick: async () => {
          try { await follow(x); } catch (e) { toast(e, 'error'); return; }
          rows.closest('dialog')?.querySelector(/** @type {'button'} */ ('header button'))?.click();
          open(page);
        } }, 'Show') : null,
        h('button', { type: 'button', class: 'btn sm', disabled: x.state === 'stopping', onclick: async () => { try { await endIt(x); await look(); } catch (e) { toast(e, 'error'); } } }, x.state === 'waiting' ? 'Remove' : 'Stop'));
    }) : h('li', { class: 'muted' }, 'Nothing runs now.'));
    drawList();
    dialog({ title: 'What Theta works on', body: [rows, h('p', { class: 'small muted' }, 'A solve goes on when its page or tab is closed. What is stopped keeps what it has.')], width: 560 }).then(() => { drawList = null; });
  }
  button.addEventListener('click', list);
  // (A session is idle for a moment before it begins to build: looked at again soon.)
  window.addEventListener('theta-began', () => { began = Date.now(); look(); });
  look();
  return Object.assign(button, { look });
}
