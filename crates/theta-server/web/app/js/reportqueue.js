// theta app: the flop reports the server solves, waits for and has finished (report_queue), as the Flop report page and its dialog show them. The queue is the
// server's: a report goes on without the page that asked for it, and one that a restart interrupted begins again, so every report is listed, whoever began it, and
// each button is for the report it stands beside.
import { run } from './api.js';
import { h, toast } from './ui.js';

/** @import { Answers } from '#types/operations' */
/** One report of the queue. @typedef {{ id: number, label: string, stopping?: boolean, progress?: { fraction?: number | null, status?: string, elapsed_s?: number, remaining_s?: number, settle?: { settled?: boolean, movement_pp?: number } } | null }} Item */
/** One that is over. @typedef {{ id: number, label: string, ok: boolean, stopped: boolean | null, flops: number | null, error?: unknown }} Done */
/** @typedef {{ running: Item | null, waiting: Item[], done: Done[] }} Queue */

/** @type {Queue} */
export const EMPTY = { running: null, waiting: [], done: [] };

/** @returns {Promise<Queue>} */
export async function readQueue() {
  const q = /** @type {any} (any: the answer's shape is of every action together) */ (await run('report_queue', { action: 'list' }));
  return { running: q.running ?? null, waiting: q.waiting ?? [], done: q.done ?? [] };
}

/** Stops the report that runs, or takes one that waits out of the queue: that one, never another that runs by now. @param {number} id */
export async function endReport(id) {
  const { running } = await readQueue();
  await run('report_queue', { action: running?.id === id ? 'stop' : 'remove', id });
}

/** @param {number | undefined} s */
export const secs = (s) => {
  if (s === undefined || !Number.isFinite(s)) return '–';
  if (s < 60) return `${Math.round(s)}s`;
  const m = Math.floor(s / 60);
  return m >= 60 ? `${Math.floor(m / 60)}h ${m % 60}min` : `${m}:${String(Math.round(s % 60)).padStart(2, '0')}`;
};

/** What a running report says. @param {Item} x */
function progressOf(x) {
  const p = x.progress ?? {};
  const moving = p.settle?.settled === false && p.settle.movement_pp != null ? `, moving ${p.settle.movement_pp.toFixed(1)} pts` : '';
  return `${x.stopping ? 'stopping, ' : ''}${p.status || 'starting'}${p.remaining_s !== undefined && Number.isFinite(p.remaining_s) ? `, ${secs(p.remaining_s)} left` : ''}${moving}`;
}

/**
 * The queue as rows: what runs (Stop), what waits in its order (Remove), and under Finished what is over (Open), the newest first.
 * @param {Queue} q @param {{ changed: () => unknown, open: (id: number) => unknown, opened?: boolean, onToggle?: (open: boolean) => unknown }} options `changed`: a report was ended
 */
export function queueRows(q, { changed, open, opened = false, onToggle = () => {} }) {
  /** @param {string} text @param {string} title @param {() => unknown} go */
  const act = (text, title, go) => h('button', { type: 'button', class: 'sm-linkbtn', title, onclick: async () => { try { await go(); } catch (e) { toast(e, 'error'); } } }, text);
  /** @param {number} id */
  const end = async (id) => { await endReport(id); await changed(); };
  const rows = [];
  if (q.running) {
    const x = q.running;
    rows.push(h('li', { class: 'sr-prog' }, h('span', { class: 'sr-prog-bar', 'aria-hidden': 'true' }, h('span', { style: { width: `${Math.round((x.progress?.fraction || 0) * 100)}%` } })),
      h('span', null, h('b', null, x.label), ` ${progressOf(x)}`), act('Stop', `Stop this report: the flops done so far stay, under Finished.${q.waiting.length ? ' The next one begins.' : ''}`, () => end(x.id))));
  }
  q.waiting.forEach((x, i) => rows.push(h('li', { class: 'sr-prog' }, h('span', null, h('b', null, x.label), ` waits, ${i + 1} in the queue`), act('Remove', 'Take this report out of the queue', () => end(x.id)))));
  if (!rows.length && !q.done.length) return null;
  return h('div', { class: 'sr-queue', role: 'group', 'aria-label': 'Flop reports the server works on' }, rows.length ? h('ul', null, rows) : null,
    q.done.length ? h('details', { open: opened, ontoggle: (e) => onToggle(e.currentTarget.open) }, h('summary', null, `Finished (${q.done.length})`), h('ul', null, q.done.map((d) => h('li', { class: 'sr-prog' },
      h('span', null, h('b', null, d.label), d.ok ? ` ${d.flops ?? 0} flops${d.stopped ? ', stopped' : ''}` : ' failed'), d.ok && d.flops ? act('Open', 'Show this report', () => open(d.id)) : null)))) : null);
}
