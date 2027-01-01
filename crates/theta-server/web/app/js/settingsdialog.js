// theta app: the Settings dialog (⌘/Ctrl + , or the ⋯ menu) over settings.js: performance (threads,
// how often a full tree's working file is written), display (tournament equity unit, the question
// before leaving), advanced (theta's own preflop EQR, off by default), FGS depth rules (HRC's defaults, described by the server's fgs_depth), the
// saved-ranges and structures library files, and the tracker database for the tracker import.
//
//   openSettings(section?)  section: 'general' | 'tune' | 'fgs' | 'files' | 'tracker' (scrolls there)
//   fgsSettings()           { rules, enabled, depth, depth3way } as fgs_depth and nash take them
//   trackerSettings()       { type: 'PT4' | 'HM2', host, port, username, database } (no password)
//   HRC_FGS_RULES           HRC's depth rules: '2,4,3;5,7,2;2,10,1' (min players, max players, depth)

import { run } from './api.js';
import { settings, stopRule } from './settings.js';
import { STOP_RULE_HELP, STOP_RULES } from './stoprule.js';
import { h, clear, field, num, text, select, segmented, button, dialog, toast, showProblem } from './ui.js';
import { readable } from './refusals.js';
import { pickServerFile } from './filebrowser.js';
import * as desktop from './desktop.js';
import { tuneSection } from './tunesection.js';
import { trackerOffered } from './tracker.js';

export const HRC_FGS_RULES = '2,4,3;5,7,2;2,10,1';
const TRACKER_DEFAULTS = { type: 'PT4', host: 'localhost', port: 5432, username: 'postgres', database: '' };

/** The FGS depth settings as the operations take them; the rules are HRC's text "min,max,depth;…". */
export function fgsSettings() {
  return {
    rules: settings.get('fgsRules') || HRC_FGS_RULES,
    enabled: settings.get('fgsRulesEnabled') !== false,
    depth: Math.max(1, Number(settings.get('fgsDepth')) || 1),
    depth3way: Number(settings.get('fgsDepth3way') ?? 1),
  };
}

export const trackerSettings = () => ({ ...TRACKER_DEFAULTS, ...(settings.get('tracker') || {}) });

const readRules = (t) => String(t || '').split(';').map((r) => r.split(',').map(Number)).filter((r) => r.length === 3 && r.every(Number.isFinite)).map(([min, max, depth]) => ({ min, max, depth }));
const isElse = (r) => r.min <= 2 && r.max >= 10;

function fgsSection(saves) {
  const now = fgsSettings();
  const depth3 = num(now.depth3way, { min: 0, max: 99, step: 1, label: 'Results from 3-way pots starting at depth' });
  const enabled = h('input', { type: 'checkbox', checked: now.enabled });
  const fallback = num(now.depth, { min: 0, max: 20, step: 1, label: 'Default depth' });
  let rules = [];
  const body = h('tbody');
  const note = h('p', { class: 'small muted', role: 'status' });
  function load(t, depth) {
    const all = readRules(t);
    const last = all[all.length - 1];
    rules = all.filter((r, i) => !(i === all.length - 1 && isElse(r)));
    fallback.value = last && isElse(last) ? last.depth : depth;
    draw();
  }
  const rulesText = () => {
    readable(body);
    return [...rules.map((r) => `${r.min},${r.max},${r.depth}`), `2,10,${Number(fallback.value) || 0}`].join(';');
  };
  function draw() {
    clear(body);
    rules.forEach((rule, i) => {
      const cell = (key, min, max, label) => {
        const el = num(rule[key], { min, max, step: 1, label: `${label} of rule ${i + 1}`, width: '64px' });
        el.addEventListener('input', () => { rule[key] = Number(el.value); describe(); });
        return h('td', null, el);
      };
      const move = (by) => { rules.splice(i + by, 0, rules.splice(i, 1)[0]); draw(); };
      body.append(h('tr', null, cell('min', 2, 10, 'Fewest players'), cell('max', 2, 10, 'Most players'), cell('depth', 0, 20, 'Depth'),
        h('td', null, h('span', { class: 'row', style: { gap: '2px' } },
          button('↑', () => move(-1), { kind: 'ghost sm', title: `Move rule ${i + 1} up`, disabled: i === 0 }),
          button('↓', () => move(1), { kind: 'ghost sm', title: `Move rule ${i + 1} down`, disabled: i === rules.length - 1 }),
          button('Remove', () => { rules.splice(i, 1); draw(); }, { kind: 'ghost sm', title: `Remove rule ${i + 1}` })))));
    });
    if (!rules.length) body.append(h('tr', null, h('td', { colSpan: 4, class: 'small muted' }, 'No rules: the default depth is used for every number of players.')));
    describe();
  }
  let seq = 0;
  async function describe() {
    const mine = ++seq;
    try {
      const args = { rules: rulesText(), enabled: enabled.checked, depth: Number(fallback.value) || 1 };
      const per = await Promise.all([2, 3, 4, 5, 6, 7, 8, 9, 10].map((players) => run('fgs_depth', { players, ...args })));
      if (mine !== seq) return;
      note.textContent = `${enabled.checked ? per[0].rules.map((r) => r.text).join('; ') : 'Rules off'}. Auto depth by players: ${per.map((r, i) => `${i + 2}: ${r.depth}`).join(', ')}.`;
    } catch (e) { if (mine === seq) note.textContent = e.message; }
  }
  enabled.addEventListener('change', describe);
  fallback.addEventListener('input', describe);
  load(now.rules, now.depth);
  saves.push(async () => {
    for (const [i, r] of rules.entries()) {
      if (![r.min, r.max, r.depth].every(Number.isInteger) || r.min < 2 || r.max > 10 || r.min > r.max || r.depth < 0 || r.depth > 20) throw new Error(`Depth rule ${i + 1}: players are 2 to 10 (fewest not above most), the depth 0 to 20.`);
    }
    const d3 = Number(depth3.value);
    if (!Number.isInteger(d3) || d3 < 0) throw new Error('3-way pots from depth: a whole number, 0 or more.');
    const t = rulesText();
    await run('fgs_depth', { players: 2, rules: t });
    settings.set('fgsRules', t);
    settings.set('fgsRulesEnabled', enabled.checked);
    settings.set('fgsDepth', Math.max(1, Number(fallback.value) || 1));
    settings.set('fgsDepth3way', d3);
  });
  return h('section', { class: 'sh-sec', 'data-section': 'fgs' },
    h('h3', { class: 'sec-t' }, 'Future game simulation (FGS)'),
    h('p', { class: 'small muted' }, 'The defaults of the spot setup; each spot keeps the depth it was solved with.'),
    field('Results from 3-way pots starting at depth', depth3, '1 (HRC\'s default) simulates 3-way pots of this hand and ends them by ICM in the simulated hands after it; 0 always ends them by ICM.'),
    h('label', { class: 'chk' }, enabled, ' Depth rules (auto depth by players at the table)'),
    h('table', { class: 'tbl sh-rules' }, h('thead', null, h('tr', null, h('th', null, 'Players from'), h('th', null, 'Players to'), h('th', null, 'Depth'), h('th', null, h('span', { class: 'sr-only' }, 'Tools')))), body),
    h('div', { class: 'row' },
      button('Add rule', () => { rules.push({ min: 2, max: 10, depth: 1 }); draw(); }, { kind: 'sm' }),
      button('Restore HRC\'s defaults', async () => {
        try { const d = (await run('fgs_depth', { players: 2 })).defaults; enabled.checked = d.enabled; depth3.value = d.depth_3way; load(d.rules, d.depth); } catch (e) { toast(e, 'error'); }
      }, { kind: 'sm' })),
    field('Default depth (else, or rules off)', fallback), note);
}

function fileField(key, label, hint, exts) {
  const input = text(settings.get(key) || '', { mono: true, label, placeholder: 'default' });
  const browse = button('Browse…', async () => {
    const p = await pickServerFile({ title: label, exts, save: true, name: input.value.split(/[\\/]/).pop() || '' });
    if (p) input.value = p;
  }, { kind: 'sm' });
  return { el: field(label, h('span', { class: 'row sh-file' }, input, browse), hint), save: () => settings.set(key, input.value.trim()) };
}

function trackerSection(saves) {
  const now = trackerSettings();
  const type = select([['PT4', 'PokerTracker 4'], ['HM2', 'Hold\'em Manager 2 (limited)']], now.type, null, { label: 'Tracker' });
  const host = text(now.host, { label: 'PostgreSQL host' });
  const port = num(now.port, { min: 1, max: 65535, step: 1, label: 'PostgreSQL port' });
  const user = text(now.username, { label: 'User name' });
  const database = text(now.database, { label: 'Database name' });
  const command = h('pre', { class: 'mono sh-pre', tabindex: 0, 'aria-label': 'theta-tracker command' });
  const read = () => ({ type: type.value, host: host.value.trim() || 'localhost', port: Number(port.value) || 5432, username: user.value.trim() || 'postgres', database: database.value.trim() });
  const drawCmd = () => { try { command.textContent = `theta-tracker databases '${JSON.stringify({ ...read(), password: 'YOUR PASSWORD' })}'`; } catch (e) { command.textContent = e.message; } };
  for (const el of [type, host, port, user, database]) { el.addEventListener('input', drawCmd); el.addEventListener('change', drawCmd); }
  drawCmd();
  saves.push(() => {
    const p = Number(port.value);
    if (!Number.isInteger(p) || p < 1 || p > 65535) throw new Error('PostgreSQL port: a port number (the default is 5432).');
    settings.set('tracker', read());
  });
  return h('section', { class: 'sh-sec', 'data-section': 'tracker' },
    h('h3', { class: 'sec-t' }, 'Tracker database'),
    h('p', { class: 'note' }, 'The page cannot reach a database: the separate program theta-tracker (cargo feature "postgres") runs the query. The password is never stored here; put it in the command.'),
    h('div', { class: 'grid2' }, field('Tracker', type), field('Database', database)),
    h('div', { class: 'grid3' }, field('Host', host), field('Port', port), field('User', user)),
    command);
}

export async function openSettings(section = null) {
  const saves = [];
  const threads = num(settings.get('threads'), { min: 0, step: 1, label: 'Threads' });
  const autosave = num(settings.get('autosaveMinutes'), { min: 1, max: 120, step: 1, label: 'Write the working file every (minutes)' });
  let mode = settings.get('studyMode') === 'fast' ? 'fast' : 'default';
  const modeSeg = segmented([['default', 'Default', 'Exact solves (0.5 % of the pot postflop), as always'], ['fast', 'Fast', 'Fast answers for a tournament break: about 1.5 % of the pot or 60 s, a simpler tree where needed']], mode, (v) => { mode = v; }, { label: 'Study mode' });
  let rule = stopRule();
  const ruleSeg = segmented(STOP_RULES, rule, (v) => { rule = v; }, { label: 'Accuracy holds for' });
  let unit = settings.get('equityDisplay');
  const unitSeg = segmented([['base', 'Prize money', 'In the prizes\' unit ($)'], ['table', 'Table equity %', 'The prizes still in play as 100%'], ['prizes', 'Regular prizes %', 'Share of all the regular prizes']], unit, (v) => { unit = v; }, { label: 'Tournament equity as' });
  const leave = h('input', { type: 'checkbox', checked: settings.get('confirmLeave') !== false });
  const pfEqr = h('input', { type: 'checkbox', checked: settings.get('preflopEqr') === true });
  const ranges = fileField('rangesLibrary', 'Saved ranges file', 'Empty: theta-ranges.json in the theta folder.', ['json']);
  const structures = fileField('structuresLibrary', 'Tournament structures file', 'Empty: theta-structures.json in the theta folder.', ['json']);
  saves.push(() => {
    const t = Number(threads.value);
    if (!Number.isInteger(t) || t < 0) throw new Error('Threads: a whole number, 0 for every core.');
    const a = Number(autosave.value);
    if (!(a >= 1)) throw new Error('Working file: at least every minute.');
    settings.set('threads', t);
    settings.set('autosaveMinutes', a);
    settings.set('equityDisplay', unit);
    settings.set('confirmLeave', leave.checked);
    settings.set('preflopEqr', pfEqr.checked);
    settings.set('studyMode', mode);
    settings.set('accuracyOf', rule);
    ranges.save();
    structures.save();
  });
  const err = h('p', { class: 'err', hidden: true, role: 'alert' });
  const body = h('div', { class: 'sh-settings' },
    h('section', { class: 'sh-sec', 'data-section': 'general' },
      h('h3', { class: 'sec-t' }, 'Study mode'),
      field('Mode', modeSeg, 'Fast: postflop stops at about 1.5 % of the pot or after 60 s (fewer bet sizes when the full tree would take longer), preflop runs fewer iterations; every answer says how accurate it is, and Exact solves it fully. Spots of a fast pack answer at once. Default: today\'s exact solves. Remembered on this device.'),
      field('Accuracy holds for', ruleSeg, STOP_RULE_HELP),
      h('h3', { class: 'sec-t' }, 'Performance'),
      h('div', { class: 'grid2' }, field('Threads for solves', threads, '0: every core of the machine'), field('Working file every (min)', autosave, 'A full tree being solved is written to its working file this often')),
      h('h3', { class: 'sec-t' }, 'Display'),
      field('Tournament equity as', unitSeg, 'Chip EV games are always in chips or big blinds.'),
      h('label', { class: 'chk' }, leave, ' Ask before closing or leaving the page while a solve runs'),
      h('h3', { class: 'sec-t' }, 'Advanced'),
      h('label', { class: 'chk', title: 'GTO Wizard shows no EQ or EQR before the flop. theta can show its own preflop EQR: EV against folding as a share of the pot / (EQ x pot).' }, pfEqr, ' Show EQR before the flop (theta\'s own; GTO Wizard has none)')),
    tuneSection(),
    fgsSection(saves),
    h('section', { class: 'sh-sec', 'data-section': 'files' }, h('h3', { class: 'sec-t' }, 'Library files'), ranges.el, structures.el, simsField()),
    trackerOffered() ? trackerSection(saves) : null,
    err);
  // The dialog resolves on a button; Save validates first and keeps the dialog open on an error.
  for (;;) {
    const p = dialog({ title: 'Settings', body, width: 640, dirty: true, buttons: [['Cancel', null], ['Save', true, 'primary']] });
    if (section) setTimeout(() => body.querySelector(`[data-section="${section}"]`)?.scrollIntoView({ block: 'start' }), 0);
    section = null;
    const ok = await p;
    if (!ok) return false;
    try {
      for (const s of saves) await s();
      toast('Settings saved');
      return true;
    } catch (e) {
      showProblem(err, e);
    }
  }
}

/** The desktop app's Sims folder (every finished solve is saved there): shown, changed with the system's folder panel. */
function simsField() {
  if (!desktop.isDesktop()) return null;
  const where = h('span', { class: 'mono small' }, '…');
  desktop.ready().then((r) => { where.textContent = r?.sims_dir || ''; }).catch(() => {});
  const change = button('Change…', async () => {
    try { const dir = await desktop.chooseSimsFolder(); if (dir) where.textContent = dir; } catch (e) { toast(e, 'error'); }
  }, { kind: 'sm' });
  const show = button('Show', () => desktop.showSimsFolder().catch(() => {}), { kind: 'ghost sm' });
  return field('Sims folder', h('div', { class: 'row', style: { alignItems: 'center', gap: '8px' } }, where, change, show), 'Every finished solve is saved here');
}
