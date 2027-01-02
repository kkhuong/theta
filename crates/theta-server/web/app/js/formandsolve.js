// theta app: a page's form and the solve it shows are one question, or the page says that they are two (stale.js). Here: what has to be known before one of them
// is replaced by another one's.
//
//   wasAsked(form)        the form as it is kept now (ui.js store) is the question of a solve
//   asking(form)          the same for a solve that begins: call what it returns once the server has taken it (`taken` of ui.js runJob)
//   isUnsolved(form)      it was changed since, or never solved
//   notSolved(form)       a solve of it failed
//   PREFLOP_FORMS[kind]   where the Preflop page keeps the form of each kind of game
//   letSolveGo(key)       the page shows something else from now on than the solve it followed (`key`: where it keeps its number)
import { store, toast } from './ui.js';

/** A page that shows a solve at work opens nothing in its place. */
export const WAIT = 'Wait for the solve to finish (or stop it).';

/** @type {Record<string, string>} */
export const PREFLOP_FORMS = { tournament: 'preflop.tForm', cash: 'preflop.cForm', quick: 'preflop.qForm' };

/** The unit a form is shown in is no part of its question. @param {string} form */
const textOf = (form) => JSON.stringify(store.get(form, null), (key, value) => (key === 'amounts' || key === 'chipsTyped' ? undefined : value));
/** @returns {Record<string, string>} */
const asked = () => store.get('asked.forms', {});

/** @param {string} form @returns {() => void} */
export function asking(form) {
  const text = textOf(form);
  return () => store.set('asked.forms', { ...asked(), [form]: text });
}
/** @param {string} form */
export const wasAsked = (form) => asking(form)();
/** A solve of it failed: refused, lost, or broken off by an error. What was typed is not solved, even if the solve had begun. @param {string} form */
export const notSolved = (form) => store.set('asked.forms', { ...asked(), [form]: '' });
/** Where each page keeps what it solved last: a form from before these notes were kept counts as solved beside one. @type {Record<string, string>} */
const SOLVED = { 'postflop.form': 'postflop.solvedArgs', 'multiway.form': 'multiway.last', 'preflop.tForm': 'preflop.current', 'preflop.cForm': 'preflop.current', 'preflop.qForm': 'preflop.current' };
/** @param {string} key */
export function letSolveGo(key) {
  if (store.get(key, null) == null) return;
  store.set(key, null);
  toast('The solve goes on: see “running” at the top.');
}
/** @param {string} form */
export const isUnsolved = (form) => store.get(form, null) != null && (asked()[form] === undefined ? store.get(SOLVED[form], null) == null : asked()[form] !== textOf(form));
