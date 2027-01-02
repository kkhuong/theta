// theta app: import from a tracker database (HRC's "Import from Database", as far as it goes without
// a database). The dialog builds the filter, shows the SQL HRC sends for it (tracker_import) and the
// theta-tracker command that runs it; then it takes what the database returned (the query's rows as
// JSON, or what "theta-tracker import" printed), pasted, from this computer or from the theta
// folder. The page itself cannot reach PostgreSQL: that is the separate theta-tracker program,
// which has never been run against a real tracker database.
//
//   trackerImportDialog() -> { tracker, time_offset, rows, title } | { hands, title } | null

import { run, fs } from './api.js';
import { h, field, num, button, dialog, store, toast, copyText, showProblem } from './ui.js';
import { atEveryEdit } from './refusals.js';
import { settings } from './settings.js';
import { pickServerFile } from './filebrowser.js';

const DEFAULTS = { since: '', until: '', minBuyin: '', maxBuyin: '', effectiveBb: '', minBb: '', maxBb: '', playersMin: '', playersMax: '', hero: '', range: '', limit: '5000', timeOffset: '0', marked: false };

/** What the database returned, as JSON text: rows of the query, {rows}, or theta-tracker's {hands}. */
export function parseTrackerJson(text) {
  let data;
  try { data = JSON.parse(text); } catch (e) { throw new Error(`This is not JSON: ${e.message}`); }
  const rows = Array.isArray(data) ? data : Array.isArray(data?.rows) ? data.rows : null;
  const hands = !Array.isArray(data) && Array.isArray(data?.hands) ? data.hands : null;
  if (!rows && !hands) throw new Error('The JSON must be an array of rows, {"rows": [..]}, or the output of "theta-tracker import" ({"hands": [..]}).');
  if (rows && !rows.length) throw new Error('The query returned no rows.');
  return { rows, hands };
}

/** Whether the pages offer it: no, until it has read a real tracker database once. Whoever tests it sets `theta.tracker.offered` to true in the browser's storage. */
export const trackerOffered = () => store.get('tracker.offered', false) === true;

const TRACKER = { type: 'PT4', host: 'localhost', port: 5432, username: 'postgres', database: '' };
/** The tracker's database as Settings has it: { type: 'PT4' | 'HM2', host, port, username, database }, no password. */
export const trackerSettings = () => ({ ...TRACKER, ...(settings.get('tracker') || {}) });

export async function trackerImportDialog() {
  const saved = { ...DEFAULTS, ...store.get('import.trackerFilter', {}) };
  const s = trackerSettings();
  const tracker = s.type === 'HM2' ? 'hem2' : 'pt4';
  const n = (key, label, attrs = {}) => { const el = num(saved[key], { label, ...attrs }); return el; };
  const since = h('input', { type: 'date', value: saved.since, 'aria-label': 'Since' });
  const until = h('input', { type: 'date', value: saved.until, 'aria-label': 'Until' });
  const minBuyin = n('minBuyin', 'Min. buy-in', { min: 0 });
  const maxBuyin = n('maxBuyin', 'Max. buy-in', { min: 0 });
  const effectiveBb = n('effectiveBb', 'Max. effective BB', { min: 0, step: 1 });
  const minBb = n('minBb', 'Min. BB level', { min: 0 });
  const maxBb = n('maxBb', 'Max. BB level', { min: 0 });
  const playersMin = n('playersMin', 'Min. players', { min: 2, max: 10, step: 1 });
  const playersMax = n('playersMax', 'Max. players', { min: 2, max: 10, step: 1 });
  const hero = n('hero', 'Hero (player id)', { min: 0, step: 1 });
  const range = h('input', { type: 'text', class: 'mono', value: saved.range, spellcheck: 'false', autocomplete: 'off', placeholder: 'Any cards', 'aria-label': 'Hero cards (a range)' });
  const limit = n('limit', 'Max. results', { min: 1, step: 1 });
  const timeOffset = n('timeOffset', 'Time offset (hours)', { step: 1 });
  const marked = h('input', { type: 'checkbox', checked: !!saved.marked });
  const sql = h('pre', { class: 'mono sh-pre', tabindex: 0, 'aria-label': 'SQL query' });
  const command = h('pre', { class: 'mono sh-pre', tabindex: 0, 'aria-label': 'theta-tracker command' });
  const warn = h('p', { class: 'small', role: 'status' });
  const pasted = h('textarea', { class: 'mono', rows: 5, spellcheck: 'false', placeholder: 'Paste the JSON: the rows of the query as an array of objects, or what "theta-tracker import" printed', 'aria-label': 'Rows or hands as JSON' });
  const errEl = h('p', { class: 'err', hidden: true, role: 'alert' });
  const fileIn = h('input', { type: 'file', accept: '.json', hidden: true });
  const pt4Only = [minBuyin, maxBuyin, effectiveBb, minBb, maxBb, playersMin, playersMax, hero, range, marked];
  for (const el of pt4Only) el.disabled = tracker !== 'pt4';
  const value = (input) => (String(input.value).trim() === '' ? undefined : Number(input.value));
  function filter() {
    const f = { since: since.value || undefined, until: until.value || undefined, limit: value(limit), time_offset: value(timeOffset) };
    if (tracker === 'pt4') {
      Object.assign(f, {
        min_buyin: value(minBuyin), max_buyin: value(maxBuyin), effective_bb: value(effectiveBb), min_bb: value(minBb), max_bb: value(maxBb),
        players_min: value(playersMin), players_max: value(playersMax), hero: value(hero), range: range.value.trim() || undefined, marked_only: marked.checked || undefined,
      });
    }
    for (const k of Object.keys(f)) if (f[k] === undefined) delete f[k];
    return f;
  }
  /** The filter for the next time; a number that is refused when the dialog is closed leaves the one before it. */
  const remember = () => {
    const numbers = { minBuyin, maxBuyin, effectiveBb, minBb, maxBb, playersMin, playersMax, hero, limit, timeOffset };
    const read = Object.entries(numbers).filter(([, field]) => field.dataset.unread === undefined).map(([name, field]) => [name, field.value]);
    store.set('import.trackerFilter', { ...saved, since: since.value, until: until.value, range: range.value, marked: marked.checked, ...Object.fromEntries(read) });
  };
  let seq = 0;
  let timer = null;
  const refresh = () => {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const mine = ++seq;
      try {
        const r = await run('tracker_import', { tracker, ...filter() });
        if (mine !== seq) return;
        sql.textContent = r.sql;
        warn.textContent = (r.range_warnings || []).map((w) => (typeof w === 'string' ? w : w.warning || w.message || JSON.stringify(w))).join(' ');
        const quote = (t) => `'${t.replace(/'/g, `'\\''`)}'`;
        command.textContent = `theta-tracker import ${tracker} ${quote(JSON.stringify({ ...s, password: 'YOUR PASSWORD' }))} ${quote(JSON.stringify({ ...filter(), include_text: true }))} > tracker-hands.json`;
        errEl.hidden = true;
      } catch (e) {
        if (mine === seq) { sql.textContent = ''; command.textContent = ''; showProblem(errEl, e); }
      }
    }, 200);
  };
  atEveryEdit([since, until, minBuyin, maxBuyin, effectiveBb, minBb, maxBb, playersMin, playersMax, hero, range, limit, timeOffset, marked], refresh);
  refresh();
  let fromFile = null;
  fileIn.addEventListener('change', async () => { const f = fileIn.files?.[0]; fileIn.value = ''; if (f) { pasted.value = await f.text(); toast(`${f.name} read`); } });
  const body = [
    h('p', { class: 'note' }, 'This page cannot connect to a tracker database. It builds the query HRC sends; theta-tracker (cargo feature "postgres") or a PostgreSQL client runs it. theta-tracker has never been run against a real tracker database.'),
    h('p', { class: 'small muted' }, `Tracker: ${tracker === 'pt4' ? 'PokerTracker 4' : 'Hold\'em Manager 2 (dates, time offset and the number of results only)'}, database "${s.database || '(not set)'}" on ${s.host}:${s.port} as ${s.username}. `,
      h('a', { href: '#', onclick: (e) => { e.preventDefault(); import('./settingsdialog.js').then((x) => x.openSettings('tracker')); } }, 'Tracker settings…')),
    h('div', { class: 'sec-t' }, '1. The filter'),
    h('div', { class: 'grid4' }, field('Since', since), field('Until', until), field('Min. buy-in', minBuyin, 'With the fee'), field('Max. buy-in', maxBuyin)),
    h('div', { class: 'grid4' }, field('Max. eff. BB', effectiveBb), field('Min. BB level', minBb), field('Max. BB level', maxBb), field('Max. results', limit)),
    h('div', { class: 'grid4' }, field('Min. players', playersMin), field('Max. players', playersMax), field('Hero (player id)', hero, 'Empty: the tracker\'s hero'), field('Time offset (h)', timeOffset)),
    field('Hero\'s cards (a range in HRC notation)', range), warn,
    h('label', { class: 'chk small' }, marked, ' Only marked hands (a note or a tag)'),
    h('div', { class: 'sec-t' }, '2. Run the query'),
    h('p', { class: 'small muted' }, 'With theta-tracker (put your password in the command; its output is what step 3 takes):'), command,
    h('div', { class: 'row' }, button('Copy command', () => copyText(command.textContent, 'Command copied'), { kind: 'sm', ico: 'copy', starts: true })),
    h('p', { class: 'small muted' }, 'Or run the SQL in a PostgreSQL client and export the rows as JSON:'), sql,
    h('div', { class: 'row' }, button('Copy SQL', () => copyText(sql.textContent, 'SQL copied'), { kind: 'sm', ico: 'copy', starts: true })),
    h('div', { class: 'sec-t' }, '3. What the database returned'),
    pasted,
    h('div', { class: 'row' }, fileIn, button('From this computer…', () => fileIn.click(), { kind: 'sm' }),
      button('From the theta folder…', async () => {
        const p = await pickServerFile({ title: 'Rows or hands from the tracker', exts: ['json'] });
        if (!p) return;
        try { pasted.value = await fs.readText(p); fromFile = p; toast(`${p.split(/[\\/]/).pop()} read`); } catch (e) { toast(e, 'error'); }
      }, { kind: 'sm' })),
    errEl,
  ];
  for (;;) {
    const ok = await dialog({ title: 'Import from a tracker database', body, width: 860, buttons: [['Close', null], ['Import', true, 'primary']] });
    if (!ok) { remember(); return null; }
    try {
      if (!pasted.value.trim()) throw new Error('Paste the rows or the output of theta-tracker into step 3, or read a JSON file.');
      const { rows, hands } = parseTrackerJson(pasted.value);
      // A first look, so that a wrong column name is said here.
      if (rows) await run('tracker_import', { tracker, rows: rows.slice(0, 1), time_offset: value(timeOffset) || 0 });
      remember();
      const title = `${tracker === 'pt4' ? 'PT4' : 'HM2'}${s.database ? ` (${s.database})` : ''}${fromFile ? ` ${fromFile.split(/[\\/]/).pop()}` : ''}`;
      return rows ? { tracker, time_offset: value(timeOffset) || 0, rows, title } : { hands, title };
    } catch (e) {
      showProblem(errEl, e);
    }
  }
}
