// "Import from Database" (HRC's tracker import wizard), as far as it goes
// without a database: the page builds the filter, shows the SQL HRC sends for
// it (tracker_import) and the theta-tracker command that runs it, and converts
// what the database returned (rows of the query, or the output of theta-tracker)
// into an import tab. The page itself cannot connect to PostgreSQL: that is the
// separate theta-tracker program, and it has never been run against a real
// tracker database.

import { fs, run } from '../api.js';
import { registerCommand } from '../commands.js';
import { h, copyText, debounce, field, showError, store, uid } from '../dom.js';
import { pickFile } from '../widgets/filepicker.js';
import { openModal } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';
import { createRangeWarnings } from '../widgets/rangewarn.js';
import { openImport } from './import.js';
import { openPreferences, trackerSettings } from './preferences.js';
import { pickSavedRange } from './tool-ranges.js';

const STORE_KEY = 'pie.trackerFilter';
/** HRC's dialog starts with 5000 results and no other filter in use. */
const DEFAULTS = { since: '', until: '', minBuyin: '', maxBuyin: '', effectiveBb: '', minBb: '', maxBb: '', playersMin: '', playersMax: '', hero: '', range: '', limit: '5000', timeOffset: '0', marked: false };

export async function trackerImportDialog() {
  const saved = { ...DEFAULTS, ...store.get(STORE_KEY) };
  const number = (key, attrs) => h('input', { type: 'number', step: 'any', value: saved[key], ...attrs });
  const since = h('input', { type: 'date', value: saved.since });
  const until = h('input', { type: 'date', value: saved.until });
  const minBuyin = number('minBuyin', { min: 0 });
  const maxBuyin = number('maxBuyin', { min: 0 });
  const effectiveBb = number('effectiveBb', { min: 0, step: 1 });
  const minBb = number('minBb', { min: 0 });
  const maxBb = number('maxBb', { min: 0 });
  const playersMin = number('playersMin', { min: 2, max: 10, step: 1 });
  const playersMax = number('playersMax', { min: 2, max: 10, step: 1 });
  const hero = number('hero', { min: 0, step: 1 });
  const range = h('input', { type: 'text', value: saved.range, spellcheck: false, autocomplete: 'off', placeholder: 'Any cards' });
  const rangeWarnings = createRangeWarnings();
  const limit = number('limit', { min: 1, step: 1 });
  const timeOffset = number('timeOffset', { step: 1 });
  const marked = h('input', { type: 'checkbox', checked: !!saved.marked });
  const sql = h('pre', { class: 'output mono tracker-sql', tabIndex: 0, 'aria-label': 'SQL query' });
  const command = h('pre', { class: 'output mono tracker-sql', tabIndex: 0, 'aria-label': 'theta-tracker command' });
  const pasted = h('textarea', { rows: 5, spellcheck: false, placeholder: 'Paste the JSON here: the rows of the query as an array of objects, or what "theta-tracker import" printed', 'aria-label': 'Rows or hands as JSON' });
  const which = h('p', { class: 'hint' });
  const pt4Only = [minBuyin, maxBuyin, effectiveBb, minBb, maxBb, playersMin, playersMax, hero, range, marked];

  const settings = () => trackerSettings();
  const tracker = () => (settings().type === 'HM2' ? 'hem2' : 'pt4');
  const value = (input) => (input.value.trim() === '' ? undefined : Number(input.value));

  /** The filter as the tracker_import operation and theta-tracker take it. */
  function filter() {
    const f = { since: since.value || undefined, until: until.value || undefined, limit: value(limit), time_offset: value(timeOffset) };
    if (tracker() === 'pt4') {
      Object.assign(f, {
        min_buyin: value(minBuyin), max_buyin: value(maxBuyin), effective_bb: value(effectiveBb), min_bb: value(minBb), max_bb: value(maxBb),
        players_min: value(playersMin), players_max: value(playersMax), hero: value(hero), range: range.value.trim() || undefined, marked_only: marked.checked || undefined,
      });
    }
    for (const key of Object.keys(f)) if (f[key] === undefined || Number.isNaN(f[key])) delete f[key];
    return f;
  }
  const remember = () => store.set(STORE_KEY, {
    since: since.value, until: until.value, minBuyin: minBuyin.value, maxBuyin: maxBuyin.value, effectiveBb: effectiveBb.value, minBb: minBb.value, maxBb: maxBb.value,
    playersMin: playersMin.value, playersMax: playersMax.value, hero: hero.value, range: range.value, limit: limit.value, timeOffset: timeOffset.value, marked: marked.checked,
  });

  let sequence = 0;
  const refresh = debounce(async () => {
    const mine = ++sequence;
    const s = settings();
    const pt4 = tracker() === 'pt4';
    for (const el of pt4Only) el.disabled = !pt4;
    which.replaceChildren(`Tracker: ${pt4 ? 'PokerTracker 4' : 'HoldemManager 2 [Limited Support]'}, database "${s.database || '(not set)'}" on ${s.host}:${s.port} as ${s.username}. `,
      h('button', { type: 'button', class: 'link', onclick: async () => { await openPreferences('tracker'); refresh(); } }, 'Tracker Database settings...'),
      pt4 ? '' : ' Hold\'em Manager 2 takes only the dates, the time offset and the number of results; the other filters are PokerTracker 4\'s.');
    try {
      const result = await run('tracker_import', { tracker: tracker(), ...filter() });
      if (mine !== sequence) return;
      sql.textContent = result.sql;
      rangeWarnings.show(result);
      const quote = (text) => `'${text.replace(/'/g, `'\\''`)}'`;
      command.textContent = `theta-tracker import ${tracker()} ${quote(JSON.stringify({ ...s, password: 'YOUR PASSWORD' }))} ${quote(JSON.stringify({ ...filter(), include_text: true }))} > tracker-hands.json`;
      modal?.showError('');
    } catch (e) {
      if (mine === sequence) { sql.textContent = ''; command.textContent = ''; rangeWarnings.clear(); modal?.showError(e.message); }
    }
  }, 200);
  for (const el of [since, until, minBuyin, maxBuyin, effectiveBb, minBb, maxBb, playersMin, playersMax, hero, range, limit, timeOffset, marked]) el.addEventListener('input', refresh);

  /** Keeps what the database returned in a file of the server, so that the import tab survives a reload. */
  async function importJson(text) {
    let data;
    try {
      data = JSON.parse(text);
    } catch (e) {
      throw new Error(`This is not JSON: ${e.message}`);
    }
    const rows = Array.isArray(data) ? data : Array.isArray(data.rows) ? data.rows : null;
    const hands = !Array.isArray(data) && Array.isArray(data.hands) ? data.hands : null;
    if (!rows && !hands) throw new Error('The JSON must be an array of rows, {"rows": [..]}, or the output of "theta-tracker import" ({"hands": [..]}).');
    if (rows) {
      if (!rows.length) throw new Error('The query returned no rows.');
      // A first look, so that a wrong column name is reported here and not in the import tab.
      await run('tracker_import', { tracker: tracker(), rows: rows.slice(0, 1), time_offset: value(timeOffset) || 0 });
    }
    const kept = { tracker: tracker(), time_offset: value(timeOffset) || 0, ...(rows ? { rows } : { hands, log: data.log }) };
    const sent = await fs.upload(`tracker-${tracker()}-${Date.now()}.json`, JSON.stringify(kept));
    remember();
    return openImport({ source: sent.path, tracker: tracker(), title: `Import from Database: ${tracker() === 'pt4' ? 'PT4' : 'HM2'}${settings().database ? ` (${settings().database})` : ''}` });
  }

  const copyButton = (label, source) => h('button', { type: 'button', class: 'small', onclick: async () => toast((await copyText(source.textContent)) ? `${label}: copied` : 'The browser refused to copy') }, label);
  const id = uid('tr');
  const body = h('div', { class: 'tracker-import' },
    h('div', { class: 'note warn' }, 'This page cannot connect to a tracker database. It builds the query HRC sends; the query is run by the separate program theta-tracker (crates/theta-tracker, cargo feature "postgres"), or by you in a PostgreSQL client. That program has never been run against a real PokerTracker 4 or Hold\'em Manager 2 database: only the query text and the conversion of rows are checked against HRC. Give what the database returned to step 3.'),
    which,
    h('h3', null, '1. Select filter settings for the hand import'),
    h('div', { class: 'tracker-groups' },
      h('fieldset', null, h('legend', null, 'Tournament'),
        h('div', { class: 'field-row two' }, field('Since', since), field('Until', until)),
        h('div', { class: 'field-row two' }, field('Min. Buyin', minBuyin, 'Including the fee.'), field('Max. Buyin', maxBuyin))),
      h('fieldset', null, h('legend', null, 'Hand Details'),
        field('Max. Eff. BB', effectiveBb, 'Actual behaviour of this filter is tracker dependent. PT4 appears to use the smallest stack size in most (but not all) cases.'),
        h('div', { class: 'field-row two' }, field('Min. BB Level', minBb), field('Max. BB Level', maxBb)),
        h('div', { class: 'field-row two' }, field('Min. Players', playersMin), field('Max. Players', playersMax))),
      h('fieldset', null, h('legend', null, 'Hero'),
        field('Filter Hero (player id)', hero, 'The hero\'s id_player in the tracker; empty uses the tracker\'s own hero flag. HRC searches the players by name in the database, which this page cannot do.'),
        field('Filter Cards', range, 'A range in HRC notation: hands in which the hero held one of these.'), rangeWarnings.el,
        h('div', { class: 'tool-row' }, h('button', { type: 'button', class: 'small', onclick: async () => { const r = await pickSavedRange().catch(() => null); if (r) { range.value = r.range; refresh(); } } }, 'Saved ranges...'))),
      h('fieldset', null, h('legend', null, 'Misc'),
        h('div', { class: 'field-row two' }, field('Max. Results', limit), field('Time Offset (Hours)', timeOffset)),
        field('Only Marked Hands', marked, 'Hands with a note or tag.'))),
    h('h3', null, '2. Run the query'),
    h('p', { class: 'hint' }, 'With theta-tracker (put your password into the settings; the output file is what step 3 takes):'), command,
    h('div', { class: 'tool-row' }, copyButton('Copy command', command)),
    h('p', { class: 'hint' }, 'Or run the SQL in a PostgreSQL client and export the rows as JSON:'), sql,
    h('div', { class: 'tool-row' }, copyButton('Copy SQL', sql)),
    h('h3', { id }, '3. Import what the database returned'),
    pasted,
    h('div', { class: 'tool-row' }, h('button', {
      type: 'button', class: 'small',
      async onclick() {
        const path = await pickFile({ title: 'Rows or hands from the tracker database', filters: [{ label: 'JSON', ext: ['json'] }] });
        if (!path) return;
        try {
          const tab = await importJson(await fs.readText(path));
          modal.close(tab);
        } catch (e) { modal.showError(e.message); }
      },
    }, 'Read a JSON file...'), h('span', { class: 'hint' }, 'A file on the server\'s machine, or sent up with Upload in the file dialog.')));

  const modal = openModal({
    title: 'Import from Database', width: 900, body, className: 'tracker-modal',
    buttons: [{ label: 'Close', value: null }, {
      label: 'Import the pasted JSON', primary: true,
      async onClick(m) {
        if (!pasted.value.trim()) { m.showError('Paste the rows or the output of theta-tracker into the box of step 3, or read a JSON file.'); return false; }
        return importJson(pasted.value);
      },
    }],
  });
  refresh();
  return modal.result;
}

export function registerTrackerImport() {
  registerCommand({ id: 'file.importTracker', title: 'Import from Tracker Database...', menu: 'File', group: 2, order: 50, description: 'Build HRC\'s query for PokerTracker 4 or Hold\'em Manager 2 and import what it returned', run: () => trackerImportDialog() });
}
