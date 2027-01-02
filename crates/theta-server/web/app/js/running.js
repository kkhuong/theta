// theta app: what the server works on (GET /api/jobs). A solve belongs to the server, not to the page that began it: the top bar says on every page and in every tab
// how many run, and the list behind it has each one, whoever began it: what it solves, how far and how good it is, Show and Stop. Nothing of it is kept here.
//
//   runningButton(open)   the button of the top bar; hidden while nothing runs. open(page): goes to a page, loaded again when it is the one on screen
import * as solver from './solve.js';
import { jobs, live, run } from './api.js';
import { spotFromArgs } from './files.js';
import { h, clear, dismissDialog, fmt, button, dialog, store, toast } from './ui.js';
import { endReport } from './reportqueue.js';
import { unitOf } from './answerunit.js';
import { unitText } from './amounts.js';
import { isUnsolved, PREFLOP_FORMS } from './formandsolve.js';
import { asProblem } from './problem.js';

/** @import { Work } from '#types/server' */

/** How often the top bar asks, ms: while something runs, and while nothing does. */
const SOON = 2000;
const LATER = 10000;
/** A call that is answered within this time, ms, is not listed. */
const AT_ONCE = 1500;

/** What each operation is called, and the page that shows it while it runs (`key`: where a page of jobs keeps the one it follows; `form`: and its form).
 *  @type {Record<string, { name: string, page?: string, key?: string, form?: string }>} */
const KINDS = {
  nash: { name: 'Preflop solve', page: 'preflop' },
  load: { name: 'Preflop solve', page: 'preflop' },
  postflop_solve: { name: 'Postflop solve', page: 'postflop', key: 'postflop.job', form: 'postflop.form' },
  postflop_solve_multiway: { name: 'Multiway solve', page: 'multiway', key: 'multiway.job', form: 'multiway.form' },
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

/** "Kh7d2c9s, BB and BTN, pot 10bb, 60bb behind", in the unit of the page that shows it. @param {Work} work */
export function aboutOf({ operation, about, amounts }) {
  if (!amounts) return about ?? '';
  const { form } = KINDS[operation] ?? {};
  // (Without its big blind nobody knows what its chips are.)
  const { per, suffix } = amounts.big_blind ? unitOf(amounts, form ? unitText(store.get(form, null)) : undefined) : { per: 1, suffix: '' };
  const amount = (/** @type {number} */ chips) => fmt.amount(Math.round((chips / per) * 100) / 100);
  const { pot, least_behind: least, most_behind: most } = amounts;
  const behind = least == null || most == null ? '' : `${least === most ? '' : `${amount(least)} to `}${amount(most)}${suffix} behind`;
  return [about, `pot ${amount(pot)}${suffix}`, behind].filter(Boolean).join(', ');
}

/** How far it is and how good so far: "stopping · 1:20 · 340 iterations · 0.42% of the pot". (A postflop solve ends by its accuracy: how much of its most iterations
 *  are done says nothing.) @param {Work} work */
export function standing(work) {
  const progress = work.progress ?? {};
  const share_done = progress.fraction ?? (progress.deals && progress.total ? progress.deals / progress.total : null);
  const gain_pct_of_pot = progress.exploitability_pct ?? /** @type {{ max_gain_pct_pot?: number }} */ (progress).max_gain_pct_pot;
  return [
    work.stopping ? 'stopping' : work.state === 'waiting' ? 'waiting' : '',
    work.started ? fmt.time((Date.now() - work.started) / 1000) : '',
    progress.iterations != null ? fmt.count(progress.iterations, 'iteration') : share_done != null ? `${Math.round(share_done * 100)}%` : '',
    gain_pct_of_pot != null ? `${fmt.share(gain_pct_of_pot)} of the pot` : '',
    progress.ci != null ? `CI ${fmt.num(progress.ci, 2)}` : '',
  ].filter(Boolean).join(' · ');
}

/** What stands on its page goes: asked first where nothing else has it. @param {string} form @returns {Promise<boolean>} */
async function mayReplace(form) {
  const lost = isUnsolved(form) ? 'The spot you typed there is not solved, and goes.' : form.startsWith('preflop.') && solver.unsaved() ? 'The hand on that page is not saved, and goes.' : '';
  return !lost || !!await dialog({ title: 'Show this solve instead?', body: h('p', null, lost), buttons: [['Cancel', false], ['Show', true, 'primary']] });
}

/** Has its page follow it, and fill its form from the question the server keeps; false: the person did not want it. @param {Work} work @returns {Promise<boolean>} */
async function follow(work) {
  const { key, form } = KINDS[work.operation];
  if (!key || !form) {
    const session = String(work.id);
    if (solver.shownSession() === session) return true;
    const { arguments: asked } = await live.asked(session);
    const from = typeof asked.path === 'string' ? asked.path : null;
    const { work: work_file = null, ...args } = from ? (await run('hand_config', { path: from })).nash : asked;
    const spot = { ...spotFromArgs(args, (from && work.about) || 'Preflop solve', null), work: work_file };
    if (!await mayReplace(PREFLOP_FORMS[spot.kind])) return false;
    solver.showSession(session, from ? { ...spot, engine: 'monte_carlo', open: from } : spot);
    return true;
  }
  const id = Number(work.id);
  if (work.operation === 'postflop_solve_multiway' && !(await jobs.asked(id)).arguments.save) throw new Error('This solve writes no file, so it cannot be shown here.');
  if (followedNow(key) === id) return true;
  if (!await mayReplace(form)) return false;
  store.set(key, { id });
  return true;
}
/** The job a page of this tab follows, or will when it is opened. @param {string} key */
const followedNow = (key) => store.get(key, /** @type {{ id?: number } | null} */ (null))?.id;
/** @returns {{ key: string, page: string, id: number }[]} */
const allFollowed = () => Object.values(KINDS).flatMap(({ key, page }) => { const id = key && followedNow(key); return key && page && id ? [{ key, page, id }] : []; });

/** What runs or waits now, the newest first. A solve of this tab that the server has no more is said to be lost. @returns {Promise<Work[]>} */
async function atWork() {
  const followed = allFollowed();
  const session = solver.runningSession();
  const all = await jobs.list();
  // (The page that follows it says so itself.)
  const isShown = (/** @type {string} */ page) => location.hash.startsWith(`#/${page}`);
  for (const { key, page, id } of followed) {
    if (isShown(page) || all.some((work) => work.kind === 'job' && work.id === id) || followedNow(key) !== id) continue;
    store.set(key, null);
    await jobs.asked(id).catch((why) => toast(why, 'error'));
  }
  if (session && !isShown('preflop') && !all.some((work) => work.id === session) && solver.runningSession() === session) {
    solver.lost();
    await live.asked(session).catch((why) => toast(why, 'error'));
  }
  return all.filter((work) => work.state === 'waiting' || work.state === 'running');
}

/** @param {(page: string) => unknown} open */
export function runningButton(open) {
  const opener = h('button', { type: 'button', class: 'bar-running', hidden: true, title: 'What is being solved' });
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;
  let began = 0;
  /** The calls that somebody waits for, and when each was seen first: one that is answered at once (the size of a tree) is no line, it would push the others about.
   *  @type {Map<Work['id'], number>} */
  let waited = new Map();
  /** @type {((now: Work[] | null, why?: unknown) => void) | null} */
  let drawList = null;
  let newest = 0; // the look that was begun last: an older one that is answered later draws nothing
  async function look() {
    clearTimeout(timer);
    const mine = ++newest;
    /** @type {Work[] | null} */
    let now = null;
    let any = false;
    try {
      const all = await atWork();
      if (mine !== newest) return;
      waited = new Map(all.filter((work) => work.caller_waits).map((work) => [work.id, waited.get(work.id) ?? Date.now()]));
      now = all.filter((work) => !work.caller_waits || Date.now() - (waited.get(work.id) ?? 0) > AT_ONCE);
      any = all.length > 0;
      opener.hidden = !now.length;
      clear(opener, h('i', { class: 'bar-running-dot', 'aria-hidden': 'true' }), `${now.length} running`);
      drawList?.(now);
    } catch (why) { if (mine !== newest) return; drawList?.(null, why); } // (What ran goes on perhaps: the button stays as it was.)
    clearTimeout(timer);
    timer = setTimeout(look, any || !opener.hidden || Date.now() < began + LATER ? SOON : LATER);
  }
  /** @param {() => unknown} act */
  const trying = (act) => async () => { try { await act(); } catch (error) { toast(error, 'error'); } };
  function list() {
    const rows = h('ul', { class: 'run-list' }, h('li', { class: 'muted' }, 'Loading…'));
    let drawn = ''; // the lines that are there, without how far each is: they stay under the finger that presses one
    /** @param {Work[]} now */
    const linesOf = (now) => JSON.stringify(now.map(({ progress: _progress, ...line }) => line));
    /** @param {Work} work */
    const row = (work) => {
      const page = pageOf(work);
      const show = async () => {
        if (!await follow(work)) return;
        const list = rows.closest('dialog');
        if (list) dismissDialog(list);
        open(/** @type {string} */ (page));
      };
      return h('li', null,
        h('span', { class: 'run-t' }, h('b', null, nameOf(work)), aboutOf(work) ? h('span', null, aboutOf(work)) : null, h('span', { class: 'small muted run-standing' }, standing(work))),
        page ? button('Show', trying(show), { kind: 'sm' }) : null,
        button(work.state === 'waiting' ? 'Remove' : 'Stop', trying(async () => { await stop(work); await look(); }), { kind: 'sm', disabled: work.stopping }));
    };
    drawList = (now, why) => {
      if (now?.length && linesOf(now) === drawn) { rows.querySelectorAll('.run-standing').forEach((line, at) => { line.textContent = standing(now[at]); }); return; }
      drawn = now ? linesOf(now) : '';
      clear(rows, now?.length ? now.map(row) : h('li', { class: 'muted' }, now ? 'Nothing is running.' : asProblem(why).message));
    };
    look();
    dialog({ title: 'Running', body: [rows], width: 560 }).then(() => { drawList = null; });
  }
  opener.addEventListener('click', list);
  // (A session is idle for a moment before it begins to build: looked at again soon.)
  window.addEventListener('theta-began', () => { began = Date.now(); look(); });
  look();
  return opener;
}
