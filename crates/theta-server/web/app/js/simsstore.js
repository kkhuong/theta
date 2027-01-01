// theta app: what the Sims home lists besides the recent files: the tournaments set up in the Quick MTT form
// (one entry a tournament, its stages by players left) and how to start a new spot on the Preflop page.
// No DOM; the storage is ui.js's store (this browser, or the desktop app's web view).
//
//   tournaments()              [{ key, name, entries, paid, stages: [left, ...], form, at }], newest first
//   noteTournament(form)       records a solved Quick MTT form (preflop.js), keyed by name (or entries + paid)
//   forgetTournament(key)
//   startPreflop(kind, form?)  the Preflop page opens with this game ('quick' | 'tournament' | 'cash') and form
//   tournamentLine(t)          "2,891 entries · 436 paid · 5 saved stages"
//   when(ms, now?)             "21:40" today, "Dec 18" this year, "Dec 18, 2025" before

import { store } from './ui.js';
import { placesPaid, defaultQuick } from './tourney.js';

/** @typedef {import('./amounts.js').Form} Form */
/** A tournament this browser remembers. @typedef {{ key: string, name: string, entries: number, paid: number, stages?: number[], form: Form, at: number }} Tournament */

const KEY = 'sims.tournaments';
const MAX = 24;

/** @param {unknown} x */
const num = (x) => (typeof x === 'number' ? x : Number(String(x ?? '').trim()));
/** @param {number} n */
const grouped = (n) => (Number.isFinite(n) ? Math.round(n).toLocaleString('en-US') : '–');

/** @returns {Tournament[]} */
export const tournaments = () => store.get(KEY, []);

/** The key of a tournament: its name, else its size (entries and places paid). @param {Form | null | undefined} form */
export function tournamentKey(form) {
  const name = String(form?.name || '').trim();
  return name ? `n:${name.toLowerCase()}` : `e:${num(form?.entries)}:${placesPaid(form || {})}`;
}

/** @param {Form | null | undefined} form */
export function noteTournament(form, now = Date.now()) {
  if (!form) return;
  const key = tournamentKey(form);
  const list = tournaments();
  const old = list.find((t) => t.key === key);
  const left = Math.round(num(form.left));
  const stages = [...new Set([left, ...(old?.stages || [])])].filter(Number.isFinite).sort((a, b) => b - a);
  const entry = {
    key, name: String(form.name || '').trim(), entries: num(form.entries), paid: placesPaid(form), stages,
    form: structuredClone(form), at: now,
  };
  store.set(KEY, [entry, ...list.filter((t) => t.key !== key)].slice(0, MAX));
}

/** @param {string} key */
export function forgetTournament(key) {
  store.set(KEY, tournaments().filter((t) => t.key !== key));
}

/** @param {Tournament} t */
export function tournamentFacts(t) {
  return [['Entries', grouped(t.entries)], ['Paid', t.paid ? grouped(t.paid) : 'none'], ['Saved stages', String(t.stages?.length || 0)]];
}

/** @param {Tournament} t */
export function tournamentLine(t) {
  const n = t.stages?.length || 0;
  return [`${grouped(t.entries)} entries`, t.paid ? `${grouped(t.paid)} paid` : 'no payouts', `${n} saved stage${n === 1 ? '' : 's'}`].join(', ');
}

/** The Preflop page reads its game and forms from the store when it opens (spotform.js). @param {string} kind @param {Form | null} [form] */
export function startPreflop(kind, form = null) {
  store.set('preflop.kind', kind);
  store.set('preflop.show', 'setup'); // the setup (the tournament setup for 'quick'), not the last solve
  if (kind === 'quick') store.set('preflop.qForm', form || defaultQuick());
  location.hash = '#/preflop';
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
/** @param {number | null | undefined} ms */
export function when(ms, now = Date.now()) {
  if (!Number.isFinite(ms)) return '';
  const d = new Date(ms);
  const n = new Date(now);
  if (d.toDateString() === n.toDateString()) return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  const day = `${MONTHS[d.getMonth()]} ${d.getDate()}`;
  return d.getFullYear() === n.getFullYear() ? day : `${day}, ${d.getFullYear()}`;
}
