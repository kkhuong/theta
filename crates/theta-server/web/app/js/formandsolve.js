// theta app: a page's form and the solve it shows are one question, or the page says that they are two (stale.js). Here: what has to be known before one of them
// is replaced by another one's.
//
//   wasAsked(form)        the form as it is kept now (ui.js store) is the question of a solve
//   isUnsolved(form)      it was changed since, or never solved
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

/** @param {string} form */
export const wasAsked = (form) => store.set('asked.forms', { ...asked(), [form]: textOf(form) });
/** @param {string} key */
export function letSolveGo(key) {
  if (store.get(key, null) == null) return;
  store.set(key, null);
  toast('The solve goes on: see “running” at the top.');
}
/** @param {string} form */
export const isUnsolved = (form) => store.get(form, null) != null && asked()[form] !== textOf(form);
