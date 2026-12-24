// theta app: "Solved with": what a solve really used, folded under the accuracy line (usedmodel.js has the rows).
import { h, dialog } from './ui.js';
import { usedRows } from './usedmodel.js';

const list = (rows, open) => h('dl', { class: 'kv' }, rows.map(([k, v, tip]) => [h('dt', null, k), h('dd', { title: tip || null }, v, open && tip ? h('small', { class: 'fld-h used-tip' }, tip) : null)]));

export function usedSettings(r, args) {
  const rows = usedRows(r, args);
  return rows.length ? h('details', { class: 'used' }, h('summary', null, 'Solved with'), list(rows, false)) : null;
}

/** The same as a dialog, the reasons written out (the Sims screen; no tooltips on a phone). */
export const showUsed = (r, args) => dialog({ title: 'Solved with', body: list(usedRows(r, args), true), width: 460 });
