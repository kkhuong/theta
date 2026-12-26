// theta app: "Solved with": what a solve really used, folded under the accuracy line (usedmodel.js has the rows).
import { h, dialog } from './ui.js';
import { answerWarnings, usedRows } from './usedmodel.js';

/** An answer's warnings as lines by its accuracy: the serious ones stand out, the rest are quiet. */
export const warningLines = (r, shown) => answerWarnings(r, shown).map((w) => h('p', { class: `small pf-narrow ${w.serious ? 'warn-text' : 'muted'}` }, w.text));

/** Rows [name, value, reason] as a list; `open` writes the reasons out. */
export const usedList = (rows, open) => h('dl', { class: 'kv' }, rows.map(([k, v, tip]) => [h('dt', null, k), h('dd', { title: tip || null }, v, open && tip ? h('small', { class: 'fld-h used-tip' }, tip) : null)]));

export function usedSettings(r, args) {
  const rows = usedRows(r, args);
  return rows.length ? h('details', { class: 'used' }, h('summary', null, 'Solved with'), usedList(rows, false)) : null;
}

/** The same as a dialog, the reasons written out (the Sims screen; no tooltips on a phone). */
export const showUsed = (r, args) => dialog({ title: 'Solved with', body: usedList(usedRows(r, args), true), width: 460 });

/** Rows made elsewhere (a preflop hand's, usedmodel.js usedPreflop) in the same dialog. */
export const showUsedRows = (rows) => dialog({ title: 'Solved with', body: usedList(rows, true), width: 460 });
