// Parts of the Betting Setup page: HRC's per-tab settings files and the grid
// of a tree script's settings.
//
// HRC saves the configuration of its Preflop and of its Postflop tab into
// files "*.preflop.js" and "*.postflop.js": a first line
//   CONFIGURATION_ID = "preflop.settings.simple";
// and one `NAME = <json>;` line per setting. Those are the `preflop` and
// `postflop` members of a hand's `treeconfig`, so the hand_config operation
// turns them into the `tree` and `postflop` arguments of nash and back.
//
//   settingsText('preflop', nashArgs)          the text HRC would save for the tab
//   settingsFromText('preflop', text, args)    { tree } or { postflop, abstraction } of such a file
//   createScriptSettings()                     the grid of a script's settings

import { run } from '../api.js';
import { h, clear, debounce, duration } from '../dom.js';
import { runJob } from '../jobs.js';

const NAMES = { preflop: 'Preflop', postflop: 'Postflop' };
/** A hand to hang the betting settings on: hand_config wants whole arguments. */
const carrier = (args) => ({ stacks: [1500, 1500, 1500], big_blind: 100, small_blind: 50, engine: 'monte_carlo', ...args });

/** The text of HRC's settings file for one tab; throws when the tab has no configuration to save. */
export async function settingsText(kind, { tree, postflop }) {
  const config = (await run('hand_config', { nash: carrier({ tree, postflop: postflop || { type: 'off' } }) })).settings.treeconfig;
  if (config.mode === 'basic') throw new Error(kind === 'preflop' ? 'Push or fold has no settings to save.' : 'Postflop betting is off: there are no settings to save.');
  if (config.mode !== 'ui') throw new Error(kind === 'preflop' ? 'A scripted tree is saved as its script, not as a settings file.' : 'These postflop settings cannot be written as an HRC settings file: with a push-or-fold or scripted tree before the flop HRC has no postflop configuration.');
  const part = config[kind];
  if (!part?.settings) throw new Error(`${NAMES[kind]} betting is off: there are no settings to save.`);
  return `CONFIGURATION_ID = ${JSON.stringify(part.id)};\n${Object.entries(part.settings).map(([name, value]) => `${name} = ${JSON.stringify(value)};\n`).join('')}`;
}

/** `NAME = <json>;` statements of a settings file as an object. */
export function parseAssignments(text) {
  const starts = [...text.matchAll(/^[ \t]*(?:var[ \t]+)?([A-Za-z_][A-Za-z0-9_]*)[ \t]*=(?!=)/gm)];
  const out = {};
  starts.forEach((m, i) => {
    const end = i + 1 < starts.length ? starts[i + 1].index : text.length;
    const raw = text.slice(m.index + m[0].length, end).trim().replace(/;$/, '').trim();
    try {
      out[m[1]] = JSON.parse(raw);
    } catch {
      throw new Error(`the value of ${m[1]} is not JSON: ${raw.slice(0, 60)}`);
    }
  });
  return out;
}

/** The nash arguments a settings file stands for: { tree } for a preflop file, { postflop } for a postflop one. */
export async function settingsFromText(kind, text) {
  const { CONFIGURATION_ID: id, ...settings } = parseAssignments(text);
  if (typeof id !== 'string') throw new Error('the file does not start with CONFIGURATION_ID: it is not an HRC settings file');
  if (!id.startsWith(`${kind}.settings.`)) throw new Error(`this is a ${id.split('.')[0]} configuration ("${id}"), not a ${kind} one`);
  // A whole hand configuration with this tab's part replaced; the other tab's part is not read.
  const base = (await run('hand_config', { nash: carrier({ tree: { type: 'simple' }, postflop: { type: 'off' } }) })).settings;
  base.treeconfig[kind] = Object.keys(settings).length ? { id, settings } : { id };
  const result = await run('hand_config', { settings: base });
  if (kind === 'preflop') {
    if (!result.nash.tree) throw new Error((result.notes || []).join(' ') || `"${id}" is not a configuration this program knows`);
    return { tree: result.nash.tree };
  }
  return { postflop: result.nash.postflop || { type: 'off' } };
}

/** `var NAME = <literal>;` at the top level of a script: the settings it offers, with their defaults as text. */
export function scriptVariables(source) {
  const found = [];
  for (const m of source.matchAll(/^(?:var|let)[ \t]+([A-Za-z_$][\w$]*)[ \t]*=[ \t]*([^\n]*?);?[ \t]*(?:\/\/[^\n]*)?$/gm)) {
    const value = m[2].trim();
    if (value && !found.some((f) => f.name === m[1])) found.push({ name: m[1], fallback: value });
  }
  return found;
}

/**
 * The settings of a tree script as a grid of Name and Value, as HRC shows them. The rows are the
 * script's own `var NAME = value;` lines (an empty value keeps the script's default) and any
 * setting added by hand. get() returns { NAME: value } of the rows that have a value.
 */
export function createScriptSettings() {
  /** [{ name, value: text, fallback: text | null }] */
  let rows = [];
  const body = h('tbody');
  const note = h('p', { class: 'hint' });
  const table = h('table', { class: 'data script-settings', 'aria-label': 'Script settings' },
    h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Setting'), h('th', { scope: 'col' }, 'Value'), h('th', { scope: 'col' }, 'In the script'), h('th', { scope: 'col' }, h('span', { class: 'offscreen' }, 'Remove')))), body);

  const parse = (text) => {
    const t = text.trim();
    try { return JSON.parse(t); } catch { /* not JSON: try a quoted or a bare string */ }
    try { return JSON.parse(t.replace(/'/g, '"')); } catch { return t; }
  };
  const show = (value) => JSON.stringify(value);

  function draw() {
    clear(body);
    rows.forEach((row, i) => {
      const own = row.fallback == null;
      const name = h('input', { type: 'text', value: row.name, spellcheck: false, autocomplete: 'off', readOnly: !own, 'aria-label': `Name of setting ${i + 1}`, placeholder: 'NAME' });
      name.addEventListener('input', () => { row.name = name.value.trim(); });
      const value = h('input', { type: 'text', value: row.value, spellcheck: false, autocomplete: 'off', 'aria-label': `Value of ${row.name || `setting ${i + 1}`}`, placeholder: own ? 'a number, text, true, [1, 2]' : `default ${row.fallback}` });
      value.addEventListener('input', () => { row.value = value.value; });
      body.append(h('tr', null, h('td', null, name), h('td', null, value), h('td', { class: 'mono' }, own ? 'not declared' : row.fallback),
        h('td', null, own ? h('button', { type: 'button', class: 'small', 'aria-label': `Remove setting ${row.name}`, onclick: () => { rows.splice(i, 1); draw(); } }, 'Remove')
          : h('button', { type: 'button', class: 'small', disabled: row.value === '', title: 'Use the script\'s own value', onclick: () => { row.value = ''; draw(); } }, 'Default'))));
    });
    if (!rows.length) body.append(h('tr', null, h('td', { colSpan: 4, class: 'hint' }, 'The script declares no settings (top-level "var NAME = value;" lines). Add one by hand if it reads a variable.')));
    note.textContent = rows.some((r) => r.fallback != null) ? 'A value replaces the script\'s "var NAME = .." default; an empty one keeps it. Values are JSON: 2.5, true, "text", [1, 2].' : '';
  }

  /** Rereads the script's declarations; values typed so far are kept by name. */
  function setSource(source) {
    const declared = scriptVariables(source || '');
    const typed = new Map(rows.map((r) => [r.name, r.value]));
    const extra = rows.filter((r) => r.fallback == null && !declared.some((d) => d.name === r.name));
    rows = [...declared.map((d) => ({ name: d.name, fallback: d.fallback, value: typed.get(d.name) ?? '' })), ...extra];
    draw();
  }

  const el = h('div', { class: 'script-settings-box' },
    h('div', { class: 'table-wrap' }, table),
    h('div', { class: 'tool-row' }, h('button', { type: 'button', class: 'small', onclick: () => { rows.push({ name: '', value: '', fallback: null }); draw(); body.lastChild?.querySelector('input')?.focus(); } }, 'Add setting')),
    note);
  draw();

  return {
    el,
    setSource: debounce(setSource, 250),
    /** Shows the settings of loaded arguments for a script. */
    set(settings, source) {
      rows = Object.entries(settings || {}).map(([name, value]) => ({ name, value: show(value), fallback: null }));
      setSource(source || '');
    },
    get() {
      const out = {};
      for (const row of rows) {
        if (row.value.trim() === '') continue;
        if (!/^[A-Za-z_$][\w$]*$/.test(row.name)) throw new Error(`Script settings: "${row.name}" is not a variable name.`);
        out[row.name] = parse(row.value);
      }
      return out;
    },
  };
}

/**
 * HRC's equity model job of the wizard ("Prepare Equity Calculation", "Calculating Equity
 * Model", "Applying Equity Results"): the hand and its equity model are checked by the server
 * as a job, so that a deep FGS model shows that it is working and can be given up.
 * `ui.setBusy(text)` shows the step, `ui.cancel` is a button that is shown while it runs.
 * Rejects with the server's message, or with `cancelled: true` when the user gave up.
 */
export async function equityModelJob(nash, ui) {
  const started = Date.now();
  const control = {};
  let step = 'Prepare Equity Calculation';
  const show = () => ui.setBusy(`${step}... ${duration(Date.now() - started)}`);
  const timer = setInterval(show, 500);
  let giveUp;
  const cancelled = new Promise((_, reject) => { giveUp = () => reject(Object.assign(new Error('The equity calculation was cancelled.'), { cancelled: true })); });
  const onCancel = () => { control.cancel?.(); giveUp(); };
  ui.cancel.hidden = false;
  ui.cancel.addEventListener('click', onCancel);
  show();
  try {
    step = 'Calculating Equity Model';
    show();
    // Giving up cancels the job: tree_preview stops a Future Game Simulation that is under way.
    const job = runJob('tree_preview', { nash }, { control, onProgress: (p) => { if (p?.status) step = `Calculating Equity Model: ${p.status}`; } });
    job.catch(() => {});
    await Promise.race([job, cancelled]);
    step = 'Applying Equity Results';
    show();
  } finally {
    clearInterval(timer);
    ui.cancel.hidden = true;
    ui.cancel.removeEventListener('click', onCancel);
  }
}
