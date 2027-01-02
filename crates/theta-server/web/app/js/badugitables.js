// theta app: the trained Badugi tables this computer has and can fetch (badugi_tables, badugi_table_get), under Badugi study and
// Badugi Play.
//
//   badugiTables(onGot)   a button that opens the list; onGot(file) once one has come

import { run } from './api.js';
import { h, clear, button, runJob, showProblem, clearProblem } from './ui.js';

/** @typedef {{ file: string, players: number | null, stack_bb: number | null, passes: number | null, bytes: number, download_bytes: number | null, here: 'yes' | 'no' | 'other' }} File */

const mb = (/** @type {number} */ bytes) => `${Math.max(1, Math.round(bytes / 1e6))} MB`;
/** What a file is, in a player's words. @param {File} f */
const named = (f) => (f.players ? `${f.players}-max, ${f.stack_bb ? `${f.stack_bb}bb` : 'deep'}` : 'Draw 1 solver for deep 3-max to 6-max');

/** @param {(file: File) => unknown} onGot */
export function badugiTables(onGot) {
  const errEl = h('div', { hidden: true });
  const listEl = h('div', { class: 'bt-list' });
  const panel = h('div', { class: 'bt-panel', hidden: true }, h('p', { class: 'small muted' }, 'Trained strategies to study and play against. Each is fetched once and stays on this computer.'), errEl, listEl);
  const open = button('Get tables', () => { panel.hidden = !panel.hidden; if (!panel.hidden) load(); }, { kind: 'ghost' });
  /** The one being fetched: one at a time. @type {{ file: string, said: HTMLElement, job: { cancel: () => Promise<void> } } | null} */
  let fetching = null;
  /** @type {File[]} */
  let files = [];

  async function load() {
    clearProblem(errEl);
    if (!files.length) clear(listEl, [h('p', { class: 'small muted' }, 'Looking…')]);
    try {
      files = /** @type {{ files: File[] }} */ (/** @type {unknown} */ (await run('badugi_tables', {}))).files;
      paint();
    } catch (e) {
      if (!files.length) clear(listEl);
      showProblem(errEl, e);
    }
  }

  function paint() {
    clear(listEl, files.map((f) => {
      const now = fetching?.file === f.file ? fetching : null;
      return h('div', { class: 'bt-row' }, h('b', null, named(f)),
        h('span', { class: 'small muted' }, f.passes ? `${(f.passes / 1e6).toFixed(1)} million passes` : ''),
        now ? h('span', { class: 'bt-do' }, now.said, button('Stop', () => now.job.cancel(), { kind: 'ghost' }))
          : f.here === 'yes' ? h('span', { class: 'bt-do small muted' }, 'On this computer')
            : h('span', { class: 'bt-do' }, button(`${f.here === 'other' ? 'Update' : 'Get'}, ${mb(f.download_bytes ?? f.bytes)}`, () => get(f), { disabled: !!fetching })));
    }));
  }

  /** @param {File} f */
  async function get(f) {
    if (fetching) return;
    clearProblem(errEl);
    const said = h('span', { class: 'small', role: 'status' }, 'Starting…');
    const job = runJob('badugi_table_get', { table: f.file }, (p) => { if (p.status) said.textContent = p.status; });
    fetching = { file: f.file, said, job };
    paint();
    try {
      const r = /** @type {{ here: boolean }} */ (/** @type {unknown} */ (await job.promise));
      if (r.here) { f.here = 'yes'; onGot(f); }
    } catch (e) { showProblem(errEl, e); } finally {
      fetching = null;
      paint();
    }
  }

  return { button: open, panel };
}
