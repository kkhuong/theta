// theta app: "Solved with": what a solve really used, folded under the accuracy line (usedmodel.js has the rows).
import { h, dialog, toast } from './ui.js';
import { answerWarnings, usedRows } from './usedmodel.js';

/** @typedef {import('./usedmodel.js').Said} Said */
/** @typedef {import('./usedmodel.js').UsedRow} UsedRow */

/** An answer's warnings as lines by its accuracy: the serious ones stand out, the rest are quiet. @param {any} r (any: an answer of any operation) */
export const warningLines = (r) => saidLines(answerWarnings(r));
/** Lines of [{ text, serious, file }] (usedmodel.js): what is serious and what an opened file says in amber. @param {Said[]} list */
export const saidLines = (list) => list.map((w) => h('p', { class: `small pf-narrow ${w.serious || w.file ? 'warn-text' : 'muted'}` }, w.text));
/** The Sims screen opens over those lines: what stands out in them is said in passing too. @param {Said[]} list */
export const sayInPassing = (list) => { for (const w of list) if (w.serious || w.file) toast(w.text); };

/** Rows [name, value, reason, whether it stands out] as a list; `open` writes the reasons out. @param {UsedRow[]} rows @param {boolean} open */
export const usedList = (rows, open) => h('dl', { class: 'kv' }, rows.map(([k, v, tip, loud]) => [h('dt', null, k), h('dd', { title: tip || null, class: loud ? 'warn-text' : null }, v, open && tip ? h('small', { class: 'fld-h used-tip' }, tip) : null)]));

/** @param {any} r @param {any} args (any: the answer and the question of any solve) */
export function usedSettings(r, args) {
  const rows = usedRows(r, args);
  return rows.length ? h('details', { class: 'used' }, h('summary', null, 'Solved with'), usedList(rows, false)) : null;
}

/** The same as a dialog, the reasons written out (the Sims screen; no tooltips on a phone). @param {any} r @param {any} args (any: as above) */
export const showUsed = (r, args) => dialog({ title: 'Solved with', body: usedList(usedRows(r, args), true), width: 460 });

/** Rows made elsewhere (a preflop hand's, usedmodel.js usedPreflop) in the same dialog. @param {UsedRow[]} rows */
export const showUsedRows = (rows) => dialog({ title: 'Solved with', body: usedList(rows, true), width: 460 });
