// Preferences: HRC's preference pages (Window > Preferences), kept per browser
// in localStorage through `prefs` of state.js and read from there by the rest
// of the page.
//
//   openPreferences('fgs')            the dialog, on one of its pages
//   applyColors()                     puts the colour preferences onto the page (called at start)
//   fgsPrefs()                        { rules, enabled, depth, depth3way } for fgs_depth and nash
//   displayArg()                      the `display` argument of nash / load for the Equity Display
//   trackerSettings()                 the tracker database settings, as theta-tracker takes them
//
// Keys (state.js has the defaults): threads, refreshSeconds, autosaveMinutes, singleSamplingJob,
// memoryMonitor, confirmLeave, theme, infoPopup, equityDisplay, fgsRulesEnabled,
// fgsRules, fgsDepth, fgsDepth3way, defaultHandConfig, lastDir, importDir,
// structureLibrary, rangesLibrary, colors ({name: '#rrggbb'}), tracker ({..}).

import { fs, joinPath, run } from '../api.js';
import { registerCommand } from '../commands.js';
import { h, clear, field, uid } from '../dom.js';
import { HAND_FILTERS } from '../files.js';
import { equityDisplay } from '../detail.js';
import { bus, prefs } from '../state.js';
import { pickFile } from '../widgets/filepicker.js';
import { openModal } from '../widgets/modal.js';
import { createTabs } from '../widgets/tabs.js';
import { toast } from '../widgets/toast.js';

// ---- what other modules read ----

export const fgsPrefs = () => ({
  rules: prefs.get('fgsRules'), enabled: prefs.get('fgsRulesEnabled') !== false,
  depth: Number(prefs.get('fgsDepth')) || 1, depth3way: Number(prefs.get('fgsDepth3way') ?? 1),
});

/** The `display` argument of nash, load, export and line_stats for the Equity Display preference. */
export const displayArg = equityDisplay;

const TRACKER_DEFAULTS = { type: 'PT4', host: 'localhost', port: 5432, username: 'postgres', database: '' };
/** The tracker database settings without a password, which this page never stores. */
export const trackerSettings = () => ({ ...TRACKER_DEFAULTS, ...(prefs.get('tracker') || {}) });

/** The ranges library file: the preference, else theta-ranges.json in the workspace directory. */
export async function rangesLibraryPath() {
  const chosen = prefs.get('rangesLibrary');
  if (chosen) return chosen;
  const info = await fs.info();
  return joinPath(info.workspace, 'theta-ranges.json', info.separator);
}

/** The structure library file: the preference, else theta-structures.json in the workspace directory. */
export async function structuresLibraryPath() {
  const chosen = prefs.get('structureLibrary');
  if (chosen) return chosen;
  const info = await fs.info();
  return joinPath(info.workspace, 'theta-structures.json', info.separator);
}

/** The arguments a new hand starts from: HRC's "Default Hand Config", if one is set and readable. */
export async function defaultHandArgs() {
  const path = prefs.get('defaultHandConfig');
  if (!path) return null;
  try {
    const config = await run('hand_config', { path });
    return { args: config.nash, notes: [`Settings from the default hand config ${path} (Preferences > Calculation Defaults).`, ...(config.notes || [])] };
  } catch (e) {
    bus.emit('error', `The default hand config ${path} could not be read: ${e.message}`);
    return null;
  }
}

// ---- colours ----

/** HRC's colour preferences: [key, label, CSS custom properties it sets]. */
const ACTION_COLORS = [
  ['fold', 'Fold', ['--act-fold']], ['check', 'Check', ['--act-check']], ['call', 'Call', ['--act-call']],
  ['allin', 'All-In', ['--act-allin']], ['inactive', 'Inactive', ['--act-inactive']],
];
const BET_NAMES = ['1st', '2nd', '3rd', '4th', '5th', '6th', '7th', '8th'];
const BET_COLORS = BET_NAMES.map((name, i) => [`bet${i + 1}`, `${name} Bet`, [`--act-bet${i + 1}`]]);
const MAP_COLORS = [['mapLargest', 'Bet Largest', []], ['mapSmallest', 'Bet Smallest', []]];
const FONT_COLORS = [
  ['fontSelected', 'Font color selected', ['--on-fill', ...['fold', 'call', 'check', 'allin', ...BET_NAMES.map((_, i) => `bet${i + 1}`)].map((n) => `--on-act-${n}`), ...BET_NAMES.map((_, i) => `--on-series-${i + 1}`)]],
  ['fontUnselected', 'Font color unselected', ['--cell-text']],
];
const COLORMAPS = [
  ['evHigh', 'EV High', ['--pos']], ['evMiddle', 'EV Middle', ['--mid']], ['evLow', 'EV Low', ['--neg']],
  ['rangeHigh', 'Range High', ['--range-high']], ['rangeLow', 'Range Low', ['--range-low']],
];
const ALL_COLORS = [...ACTION_COLORS, ...BET_COLORS, ...MAP_COLORS, ...FONT_COLORS, ...COLORMAPS];

const rgbOf = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const hexOf = (rgb) => '#' + rgb.map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, '0')).join('');
const mix = (a, b, t) => hexOf(rgbOf(a).map((v, i) => v + (rgbOf(b)[i] - v) * t));
/** Black or white, whichever reads better on the colour (WCAG relative luminance). */
function onColor(hex) {
  const [r, g, b] = rgbOf(hex).map((v) => { const c = v / 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 ? '#000000' : '#ffffff';
}
const isHex = (text) => /^#[0-9a-f]{6}$/i.test(text || '');

let applied = [];

/** Puts the colour preferences onto the page as CSS custom properties; a colour that is not set keeps the theme's. */
export function applyColors() {
  const style = document.documentElement.style;
  for (const name of applied) style.removeProperty(name);
  applied = [];
  const set = (name, value) => { style.setProperty(name, value); applied.push(name); };
  const colors = { ...(prefs.get('colors') || {}) };
  // HRC's "Use colormap for coloring bets": the bets run from the smallest to the largest colour.
  if (colors.useMap && isHex(colors.mapSmallest) && isHex(colors.mapLargest)) {
    BET_NAMES.forEach((_, i) => { colors[`bet${i + 1}`] = mix(colors.mapSmallest, colors.mapLargest, i / (BET_NAMES.length - 1)); });
  }
  for (const [key, , names] of ALL_COLORS) {
    if (!isHex(colors[key])) continue;
    for (const name of names) set(name, colors[key]);
    // Text on a chosen action colour stays readable, unless the font colour is chosen too.
    if (/^(fold|check|call|allin|bet\d)$/.test(key) && !isHex(colors.fontSelected)) set(`--on-act-${key}`, onColor(colors[key]));
  }
}

/** The colour a CSS custom property has right now, as #rrggbb (for the colour inputs). */
function currentColor(name) {
  const probe = h('span', { hidden: true });
  probe.style.color = `var(${name}, #808080)`;
  document.body.append(probe);
  const rgb = getComputedStyle(probe).color.match(/[\d.]+/g) || [128, 128, 128];
  probe.remove();
  return hexOf(rgb.slice(0, 3).map(Number));
}

// ---- the dialog ----

const number = (attrs) => h('input', { type: 'number', ...attrs });
const check = (checked) => h('input', { type: 'checkbox', checked: !!checked });
const radioGroup = (label, options, value) => {
  const name = uid('radio');
  const inputs = options.map(([v]) => h('input', { type: 'radio', name, id: uid('r'), value: v, checked: v === value }));
  return {
    el: h('fieldset', { class: 'choices pref-radios' }, h('legend', null, label),
      options.map(([, text, hint], i) => h('div', { class: 'field check' }, inputs[i], h('label', { for: inputs[i].id }, text), hint ? h('p', { class: 'hint' }, hint) : null))),
    value: () => inputs.find((i) => i.checked)?.value ?? value,
  };
};

/** A path with Browse and Clear. */
function pathField(label, value, hint, pick) {
  const input = h('input', { type: 'text', value: value || '', spellcheck: false, autocomplete: 'off', placeholder: 'Not set' });
  const browse = h('button', { type: 'button', class: 'small', onclick: async () => { const path = await pick(); if (path) input.value = path; } }, 'Browse...');
  const clearButton = h('button', { type: 'button', class: 'small', onclick: () => { input.value = ''; } }, 'Clear');
  const el = field(label, input, hint);
  el.append(h('div', { class: 'tool-row' }, browse, clearButton));
  return { el, value: () => input.value.trim() || null };
}

function performancePage(save) {
  const threads = number({ min: 0, max: 512, step: 1, value: prefs.get('threads') });
  const refresh = number({ min: 0, step: 1, value: prefs.get('refreshSeconds') });
  const autosave = number({ min: 0, step: 1, value: prefs.get('autosaveMinutes') });
  const single = check(prefs.get('singleSamplingJob'));
  const background = h('input', { type: 'checkbox', checked: true, disabled: true });
  const monitor = check(prefs.get('memoryMonitor') !== false);
  const cores = h('span');
  fetch('api/server').then((r) => r.json()).then((s) => { if (s.cores) cores.textContent = ` Detected cores: ${s.cores}.`; }, () => {});
  save.push(() => {
    const n = Number(threads.value);
    if (!Number.isInteger(n) || n < 0) { threads.focus(); throw new Error('Worker threads: enter a whole number, 0 for automatic.'); }
    const r = Number(refresh.value);
    if (!Number.isFinite(r) || r < 0) { refresh.focus(); throw new Error('Refresh: enter a number of seconds, 0 for never.'); }
    prefs.set('threads', n);
    const a = Number(autosave.value);
    if (!Number.isFinite(a) || a < 0) { autosave.focus(); throw new Error('Working file: enter a number of minutes, 0 for only on Save.'); }
    prefs.set('refreshSeconds', r);
    prefs.set('autosaveMinutes', a);
    prefs.set('singleSamplingJob', single.checked);
    prefs.set('memoryMonitor', monitor.checked);
  });
  const threadsField = field('Worker threads (0 = Automatic)', threads, 'Number of worker threads used per calculation; the run dialog starts with it. There is typically no need to change it.');
  threadsField.querySelector('.hint').append(cores);
  return h('div', null,
    field('Run jobs in background', background, 'Always on here: every calculation is a job of the server, shown in the status line, and the page stays usable while it runs.'),
    field('Only one sampling job at a time', single, 'Execute only one Monte Carlo sampling job at a time; a second one waits for the first. Building a hand\'s tree is not affected.'),
    threadsField,
    field('Refresh views every (seconds)', refresh, 'While a fixed number of samples runs, the tree and the ranges are redrawn this often. 0: only at the end.'),
    field('Write the working file every (minutes)', autosave, 'The server keeps an open Monte Carlo hand in memory and writes it to its working file this often while it has changes (and when it has to let the hand go), so that a restart of the server loses at most this much. 0: only on Save. For hands opened from now on.'),
    field('Memory monitor in the status line', monitor, 'Shows the memory of the server process and what the machine has free, as HRC shows its heap.'));
}

function fgsPage(save) {
  const now = fgsPrefs();
  const depth3 = number({ min: 0, max: 99, step: 1, value: now.depth3way });
  const enabled = check(now.enabled);
  const fallback = number({ min: 0, max: 20, step: 1, value: now.depth });
  /** [{ min, max, depth }] without the "Else" rule, which is the default depth. */
  let rules = [];
  const body = h('tbody');
  const note = h('p', { class: 'hint', role: 'status' });

  const read = (text) => text.split(';').map((r) => r.split(',').map(Number)).filter((r) => r.length === 3 && r.every(Number.isFinite)).map(([min, max, depth]) => ({ min, max, depth }));
  const isElse = (r) => r.min <= 2 && r.max >= 10;
  function load(text, depth) {
    const all = read(text);
    const last = all[all.length - 1];
    rules = all.filter((r, i) => !(i === all.length - 1 && isElse(r)));
    fallback.value = last && isElse(last) ? last.depth : depth;
    draw();
  }
  const rulesText = () => [...rules.map((r) => `${r.min},${r.max},${r.depth}`), `2,10,${Number(fallback.value) || 0}`].join(';');

  function draw() {
    clear(body);
    rules.forEach((rule, i) => {
      const input = (key, min, max, label) => {
        const el = number({ min, max, step: 1, value: rule[key], 'aria-label': `${label} of rule ${i + 1}`, class: 'pref-rule-input' });
        el.addEventListener('input', () => { rule[key] = Number(el.value); describe(); });
        return el;
      };
      const move = (by) => { rules.splice(i + by, 0, rules.splice(i, 1)[0]); draw(); };
      body.append(h('tr', null,
        h('td', null, input('min', 2, 10, 'Fewest players')), h('td', null, input('max', 2, 10, 'Most players')), h('td', null, input('depth', 0, 20, 'Depth')),
        h('td', null, h('div', { class: 'tool-row tight' },
          h('button', { type: 'button', class: 'small', disabled: i === 0, 'aria-label': `Move rule ${i + 1} up`, onclick: () => move(-1) }, '↑'),
          h('button', { type: 'button', class: 'small', disabled: i === rules.length - 1, 'aria-label': `Move rule ${i + 1} down`, onclick: () => move(1) }, '↓'),
          h('button', { type: 'button', class: 'small', 'aria-label': `Remove rule ${i + 1}`, onclick: () => { rules.splice(i, 1); draw(); } }, 'Remove')))));
    });
    if (!rules.length) body.append(h('tr', null, h('td', { colSpan: 4, class: 'hint' }, 'No rules: the default depth is used for every number of players.')));
    describe();
  }

  /** Asks the server how it reads the rules: HRC's list texts and the depth per number of players. */
  let sequence = 0;
  async function describe() {
    const mine = ++sequence;
    try {
      const result = await run('fgs_depth', { players: 2, rules: rulesText(), enabled: enabled.checked, depth: Number(fallback.value) || 1 });
      const per = await Promise.all([3, 4, 5, 6, 7, 8, 9, 10].map((players) => run('fgs_depth', { players, rules: rulesText(), enabled: enabled.checked, depth: Number(fallback.value) || 1 })));
      if (mine !== sequence) return;
      const depths = [result, ...per].map((r, i) => `${i + 2}: ${r.depth}`).join(', ');
      note.textContent = `${enabled.checked ? result.rules.map((r) => r.text).join('; ') : 'Rules off'}. Auto Depth by players: ${depths}.`;
    } catch (e) {
      if (mine === sequence) note.textContent = e.message;
    }
  }
  for (const el of [enabled, fallback]) el.addEventListener('input', describe);
  load(now.rules, now.depth);

  save.push(async () => {
    for (const [i, r] of rules.entries()) {
      if (![r.min, r.max, r.depth].every(Number.isInteger) || r.min < 2 || r.max > 10 || r.min > r.max || r.depth < 0 || r.depth > 20) throw new Error(`Depth rule ${i + 1}: players are 2 to 10 (fewest not above most), the depth 0 to 20.`);
    }
    const d3 = Number(depth3.value);
    if (!Number.isInteger(d3) || d3 < 0) { depth3.focus(); throw new Error('Results from 3-way pots starting at depth: enter a whole number, 0 or more.'); }
    const text = rulesText();
    await run('fgs_depth', { players: 2, rules: text });
    prefs.set('fgsRules', text);
    prefs.set('fgsRulesEnabled', enabled.checked);
    prefs.set('fgsDepth', Math.max(1, Number(fallback.value) || 1));
    prefs.set('fgsDepth3way', d3);
  });
  return h('div', null,
    h('p', { class: 'hint' }, 'Future Game Simulation \'FGS\'. These are the defaults of the hand setup; each hand keeps the depth it was set up with.'),
    field('Results from 3-way pots starting at depth', depth3, 'The depth at which 3-way pots are ended by ICM estimates instead of further simulation. 1 (default) simulates 3-way pots of the initial hand and ends them by ICM in the simulated hands after it; 0 always ends them by ICM; 99 simulates them down to the calculation depth.'),
    h('h3', null, 'Automatic depth selection'),
    field('Enable depth rules', enabled, 'The first matching rule gives the calculation depth of a hand set to "Auto Depth"; rules higher up have priority. The default depth applies if no rule matches, and for every hand when the rules are off.'),
    h('div', { class: 'table-wrap' }, h('table', { class: 'data pref-rules' },
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Players from'), h('th', { scope: 'col' }, 'Players to'), h('th', { scope: 'col' }, 'Depth'), h('th', { scope: 'col' }, h('span', { class: 'offscreen' }, 'Tools')))), body)),
    h('div', { class: 'tool-row' },
      h('button', { type: 'button', class: 'small', onclick: () => { rules.push({ min: 2, max: 10, depth: 1 }); draw(); } }, 'Add rule'),
      h('button', { type: 'button', class: 'small', onclick: async () => { const d = await run('fgs_depth', { players: 2 }); enabled.checked = d.defaults.enabled; depth3.value = d.defaults.depth_3way; load(d.defaults.rules, d.defaults.depth); } }, 'Restore HRC\'s defaults')),
    field('Default depth (Else)', fallback), note);
}

function displayPage(save) {
  const popup = check(prefs.get('infoPopup') !== false);
  const unit = radioGroup('Display tournament equity as percentage of', [
    ['table_equity', 'Table Equity', 'Normalize the sum of EQPre values to 100%.'],
    ['regular_prizes', 'Total Regular Prizes', 'Percent of the regular prize pool; with bounties the values of a table add up to more or less than its share.'],
  ], displayArg());
  const theme = h('select', null, [['system', 'As the system'], ['light', 'Light'], ['dark', 'Dark']].map(([v, t]) => h('option', { value: v }, t)));
  theme.value = prefs.get('theme') || 'system';
  const leave = check(prefs.get('confirmLeave') !== false);
  save.push(() => {
    prefs.set('infoPopup', popup.checked);
    if (unit.value() !== displayArg()) {
      prefs.set('equityDisplay', unit.value());
      // The hand views follow: their own choice of "Base unit" gives way to a new preference.
      prefs.set('display', null);
    }
    prefs.set('confirmLeave', leave.checked);
    if (theme.value !== prefs.get('theme')) {
      prefs.set('theme', theme.value);
      if (theme.value === 'system') delete document.documentElement.dataset.theme;
      else document.documentElement.dataset.theme = theme.value;
    }
  });
  return h('div', null,
    field('Theme', theme, 'The Theme button at the top right switches it too.'),
    field('Show info-popup grid for the strategy table', popup, 'Whether hovering over a line of the strategy table opens the interactive info-popup grid.'),
    unit.el,
    h('p', { class: 'hint' }, 'The unit of the equities and EVs of every hand (Players, range grid, Quick Graph, plots, exports) and of Quick Analyze. "Display unit" in a hand\'s Players tab and in the Hand menu changes the same setting, and can also switch to the base unit (chips or $). Chip EV hands are always shown in big blinds.'),
    field('Ask before leaving the page', leave, 'Closing the browser tab or reloading asks first while a calculation is running or a hand has calculated results that are not saved (HRC\'s "Do you want to close the program?"). Nothing is asked while every open hand is saved or has not been calculated.'));
}

function colorsPage(save) {
  const stored = { ...(prefs.get('colors') || {}) };
  const rows = [];
  const useMap = check(stored.useMap);
  function row([key, label, names]) {
    const set = isHex(stored[key]);
    const input = h('input', { type: 'color', value: set ? stored[key] : names[0] ? currentColor(names[0]) : '#808080', 'aria-label': label });
    const custom = h('input', { type: 'checkbox', checked: set, id: uid('c'), 'aria-label': `Use an own colour for ${label}` });
    input.addEventListener('input', () => { custom.checked = true; });
    rows.push({ key, input, custom });
    return h('div', { class: 'pref-color' }, custom, h('label', { for: custom.id }, label), input);
  }
  const group = (title, list, hint) => h('fieldset', null, h('legend', null, title), hint ? h('p', { class: 'hint' }, hint) : null, h('div', { class: 'pref-colors' }, list.map(row)));
  const collect = () => {
    const colors = { useMap: useMap.checked };
    for (const r of rows) if (r.custom.checked) colors[r.key] = r.input.value;
    return colors;
  };
  save.push(() => {
    const colors = collect();
    if (colors.useMap && !(colors.mapLargest && colors.mapSmallest)) throw new Error('Colors: tick and choose "Bet Largest" and "Bet Smallest" to use the colormap for bets.');
    prefs.set('colors', Object.keys(colors).length > 1 || colors.useMap ? colors : null);
    applyColors();
  });
  const reset = h('button', { type: 'button', class: 'small', onclick: () => { for (const r of rows) r.custom.checked = false; useMap.checked = false; } }, 'Use the theme\'s colours for all');
  return h('div', null,
    h('p', { class: 'hint' }, 'A ticked colour replaces the theme\'s in both the light and the dark theme; an unticked one follows the theme. Colours apply when the dialog is closed with OK.'),
    group('Action Colors', ACTION_COLORS, 'The colours of actions in the tree, the strategy table, the action bars and the range grid. Check follows Call unless it has a colour of its own; All-In is a bet or raise of the whole stack; Inactive is the part of a hand\'s cell that no action fills.'),
    h('fieldset', null, h('legend', null, 'Bets'),
      field('Use colormap for coloring bets', useMap, 'Colours the different raise and bet sizes along a colormap from the smallest to the largest bet, instead of the single colours below.'),
      h('div', { class: 'pref-colors' }, MAP_COLORS.map(row)), h('div', { class: 'pref-colors' }, BET_COLORS.map(row)),
      h('p', { class: 'hint' }, 'The 1st bet is the smallest bet or raise of a decision that is not all-in, the 8th also stands for any beyond it.')),
    group('Range Font Colors', FONT_COLORS, 'The colours of the hand names in the range grid: on a filled part of a cell, and on an empty one.'),
    group('Range Colormaps', COLORMAPS, 'EV High, Middle and Low colour values above, at and below zero: the EV modes of a hand\'s range grid, of the tree\'s strategy column and of the range editor, the equities by hand in Range Equity and the EQDiff grid of Quick Analyze. Range High and Low colour the weight of a hand in the range tools.'),
    h('div', { class: 'tool-row' }, reset));
}

function defaultsPage(save) {
  const config = pathField('Default Hand Config', prefs.get('defaultHandConfig'),
    'Pick a saved hand or hand config file with your favorite settings. A new hand starts in the hand setup with the settings of this file.',
    () => pickFile({ title: 'Default Hand Config', filters: [HAND_FILTERS[1]] }));
  save.push(async () => {
    const path = config.value();
    if (path) await run('hand_config', { path });
    prefs.set('defaultHandConfig', path);
  });
  return h('div', null, config.el,
    h('p', { class: 'hint' }, 'Without one, a new hand starts with three stacks of 1500 and the calculation mode used last.'));
}

function directoriesPage(save) {
  const where = h('p', { class: 'hint' }, 'Files are on the machine the server runs on.');
  fs.info().then((info) => { where.textContent = `Files are on the machine the server runs on. Its workspace directory is ${info.workspace} (theta-server http --workspace DIR); hands that are not saved yet are kept in ${info.work}.`; }, () => {});
  const dir = (title) => () => pickFile({ mode: 'dir', title });
  const start = pathField('File dialogs start in', prefs.get('lastDir'), 'The folder used last; empty for the workspace directory. It follows every file that is opened or saved.', dir('File dialogs start in'));
  const histories = pathField('Hand-history folder', prefs.get('importDir'), 'Where "Import from Hand History Files" starts; empty for the folder used last.', dir('Hand-history folder'));
  const structures = pathField('Structure library file', prefs.get('structureLibrary'), 'The custom structures of the hand setup and the Structure Manager, in HRC\'s format (its structuredata/custom.json can be used directly). Empty: theta-structures.json in the workspace directory.',
    () => pickFile({ mode: 'save', title: 'Structure library file', okLabel: 'Use this file', filters: [{ label: 'Structure libraries', ext: ['json'] }], name: 'theta-structures.json', confirmReplace: false }));
  const ranges = pathField('Ranges library file', prefs.get('rangesLibrary'), 'The saved ranges of the Saved Ranges manager, in HRC\'s format (its rangesdata/custom.json). Empty: theta-ranges.json in the workspace directory.',
    () => pickFile({ mode: 'save', title: 'Ranges library file', okLabel: 'Use this file', filters: [{ label: 'Ranges libraries', ext: ['json'] }], name: 'theta-ranges.json', confirmReplace: false }));
  save.push(async () => {
    for (const [f, label] of [[start, 'File dialogs start in'], [histories, 'Hand-history folder']]) {
      const path = f.value();
      if (!path) continue;
      const stat = await fs.stat(path);
      if (!stat.exists || !stat.dir) throw new Error(`${label}: ${path} is not a folder on the server's machine.`);
    }
    prefs.set('lastDir', start.value());
    prefs.set('importDir', histories.value());
    prefs.set('structureLibrary', structures.value());
    prefs.set('rangesLibrary', ranges.value());
  });
  return h('div', null, where, start.el, histories.el, structures.el, ranges.el);
}

function trackerPage(save) {
  const now = trackerSettings();
  const type = h('select', null, h('option', { value: 'PT4' }, 'PokerTracker 4'), h('option', { value: 'HM2' }, 'HoldemManager 2 [Limited Support]'));
  type.value = now.type;
  const host = h('input', { type: 'text', value: now.host, spellcheck: false, autocomplete: 'off' });
  const port = number({ min: 1, max: 65535, step: 1, value: now.port });
  const user = h('input', { type: 'text', value: now.username, spellcheck: false, autocomplete: 'off' });
  const database = h('input', { type: 'text', value: now.database, spellcheck: false, autocomplete: 'off' });
  const command = h('pre', { class: 'output mono pref-command' });
  const read = () => ({ type: type.value, host: host.value.trim() || 'localhost', port: Number(port.value) || 5432, username: user.value.trim() || 'postgres', database: database.value.trim() });
  const draw = () => {
    const json = JSON.stringify({ ...read(), password: 'YOUR PASSWORD' });
    command.textContent = `theta-tracker databases '${json}'\npie-tracker test '${json}'`;
  };
  for (const el of [type, host, port, user, database]) el.addEventListener('input', draw);
  draw();
  save.push(() => {
    const p = Number(port.value);
    if (!Number.isInteger(p) || p < 1 || p > 65535) { port.focus(); throw new Error('PostgreSQL port: enter a port number (the default is 5432).'); }
    prefs.set('tracker', read());
  });
  return h('div', null,
    h('div', { class: 'note warn' }, 'This page cannot reach a database. The connection to PokerTracker 4 or Hold\'em Manager 2 is in the separate program theta-tracker (crates/theta-tracker, built with the cargo feature "postgres"), and it has never been run against a real tracker database. The settings here are used to write its command lines for you; "Select Database" and "Test Settings" are the two commands below. The password is never stored by this page: put it into the command yourself.'),
    field('Tracker Type', type),
    h('div', { class: 'field-row two' },
      field('PostgreSQL Host', host, 'Use \'localhost\' or \'127.0.0.1\' if the PSQL database runs on the machine theta-tracker is started on.'),
      field('PostgreSQL Port', port, 'The default port is 5432.')),
    h('div', { class: 'field-row two' },
      field('PSQL Username', user, 'The default username is \'postgres\'.'),
      field('Database Name', database, '"theta-tracker databases" lists the databases of the server.')),
    h('p', { class: 'hint' }, 'Select Database, then Test Settings:'), command);
}

const PAGES = [
  ['performance', 'General Performance', performancePage],
  ['fgs', 'Future Game Sim.', fgsPage],
  ['display', 'Display', displayPage],
  ['colors', 'Colors', colorsPage],
  ['defaults', 'Calculation Defaults', defaultsPage],
  ['directories', 'Directories', directoriesPage],
  ['tracker', 'Tracker Database', trackerPage],
];

export function openPreferences(page) {
  /** Each page adds a function that checks and stores its inputs; pages never shown add none. */
  const save = [];
  const tabs = createTabs({ label: 'Preference pages', className: 'pref-tabs', tabs: PAGES.map(([id, title, create]) => ({ id, title, create: () => create(save) })) });
  const modal = openModal({
    title: 'Preferences', width: 820, className: 'pref-modal',
    body: h('div', null, tabs.el, h('p', { class: 'hint pref-foot' }, 'Preferences are kept in this browser (localStorage), not on the server: another browser or a private window has its own.')),
    buttons: [
      { label: 'Cancel', value: false },
      {
        label: 'OK', primary: true,
        async onClick() {
          for (const fn of save) await fn();
          toast('Preferences saved');
          return true;
        },
      },
    ],
  });
  tabs.show(PAGES.some((p) => p[0] === page) ? page : 'performance');
  return modal.result;
}

export function registerPreferences() {
  applyColors();
  bus.on('prefs', (key) => { if (key === 'theme') applyColors(); });
  registerCommand({ id: 'tools.preferences', title: 'Preferences...', menu: 'Tools', group: 8, order: 10, keys: 'Ctrl+,', description: 'Performance, FGS depth rules, display, colours, defaults, directories, tracker database', run: () => openPreferences() });
}
