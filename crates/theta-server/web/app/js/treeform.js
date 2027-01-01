// theta app: the betting tree of a full preflop spot (ported from Classic's Betting Setup page):
// the preflop tree (the form's quick sizes, HRC's simple or advanced trees, or a tree script with
// its settings), what a player who may check or raise is offered, players per pot, betting after
// the flop (the quick size, off, simple, advanced) and the abstraction; HRC's settings files
// (*.preflop.js, *.postflop.js) and all the betting settings as JSON; the Preview of the tree
// (tree_preview) with its memory.
//
// Settings are kept in the spot form under `bet` with the nash argument names, so reading them
// is a copy. Labels, defaults and explanations come from the nash schema. Sizing texts are
// checked by the server (sizing_notation), as you type and again before a solve.
//
//   defaultBet()                                       the settings of a new form
//   bettingSection({ bet, mc, players, onChange, hand, quick })  a folding section; mc() says whether the
//                                                      engine is Monte Carlo, hand() gives the whole nash args
//   async betArgs(bet, { mc })                         { tree?, postflop?, abstraction?, max_active?, check_nodes };
//                                                      tree / postflop undefined = the form's quick settings
//   previewTree(nash)                                  the Preview dialog

import { SOLVER } from './defaults.js';
import { run, fs, schemaOf } from './api.js';
import { h, clear, fmt, field, num, select, button, toast, dialog, problemEl } from './ui.js';
import { fileIn } from './files.js';
import { popupMenu } from './menu.js';
import { sizesIn } from './typed.js';

const SYNTAX = {
  preflop: 'Preflop sizes, comma separated: "2.5bb" raise to 2.5 big blinds; "3x" three times the last bet or raise; "100%" a pot-sized raise; "all-in". "2.5bb + 1bb" adds 1 bb per limper or caller.',
  postflop: 'Postflop sizes, comma separated: "75%" of the pot; "75g" the geometric size closest to 75% pot; "2e" the geometric size that gets all-in in 2 bets; "3x" times the last bet or raise; "5bb"; "all-in"; "-" for none.',
};
const RAISES = ['Open', '3-bet', '4-bet', '5-bet'];
const FLATS = ['Limps', 'Opens', '3-bets', '4-bets', '5-bets'];
const GENERAL_SIZES = [
  ['Opens', [['sizes_open_others', 'General'], ['sizes_open_bu', 'BTN'], ['sizes_open_sb', 'SB'], ['sizes_open_bb', 'BB'], ['sizes_open_bb_vs_sb', 'BB vs SB']]],
  ['3-bets', [['sizes_3bet_ip', 'In position'], ['sizes_3bet_bb_vs_sb', 'BB vs SB'], ['sizes_3bet_bb_vs_other', 'BB vs others'], ['sizes_3bet_sb_vs_bb', 'SB vs BB'], ['sizes_3bet_sb_vs_other', 'SB vs others'], ['sizes_3bet_oop', 'Other OOP']]],
  ['4-bets', [['sizes_4bet_ip', 'In position'], ['sizes_4bet_oop', 'Out of position']]],
  ['5-bets', [['sizes_5bet_ip', 'In position'], ['sizes_5bet_oop', 'Out of position']]],
];
const BUCKETS = [64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384];
const DEFAULT_BUCKETS = [1024, 256, 256];
const CHECK_NODES = [['auto', 'Auto (HRC\'s choice)'], ['plain', 'No fold'], ['check_down', 'Fold, then checked down'], ['fold_tree', 'Fold with play after it, once'], ['fold', 'Fold wherever it arises']];

export function defaultBet() {
  return { tree: 'quick', post: 'quick', simple: null, general: null, script: { source: '', settings: {}, path: '' }, basic: null, generalPost: null, buckets: [...DEFAULT_BUCKETS], byClass: false, maxActive: '', checkNodes: 'auto' };
}

const variantOf = (schema, type) => (schema?.oneOf || []).find((v) => v.properties?.type?.const === type)?.properties || {};
function defaultsOf(def, skip = []) {
  return Object.fromEntries(Object.entries(def).filter(([k, v]) => k !== 'type' && !skip.includes(k) && 'default' in v && v.default !== null).map(([k, v]) => [k, structuredClone(v.default)]));
}
const POST_SKIP = ['postflop_max_bet', 'postflop_max_bet_total', 'postflop_max_raises_per_street', 'postflop_bet_increment', 'postflop_min_bet'];
const TREE_SKIP = ['max_bet', 'max_bet_total', 'max_raises_per_street', 'bet_increment', 'min_bet', 'seat_sizes', 'caller_extra'];

let schemaPromise = null;
const nashSchema = () => (schemaPromise ??= schemaOf('nash'));

/** Fills the settings objects that are still null from the schema's defaults. */
async function ensure(bet) {
  const s = await nashSchema();
  bet.simple ??= defaultsOf(variantOf(s.properties.tree, 'simple'), TREE_SKIP);
  bet.general ??= defaultsOf(variantOf(s.properties.tree, 'general'), TREE_SKIP);
  bet.basic ??= defaultsOf(variantOf(s.properties.postflop, 'basic'), POST_SKIP);
  bet.generalPost ??= defaultsOf(variantOf(s.properties.postflop, 'general'), POST_SKIP);
  bet.script ??= { source: '', settings: {}, path: '' };
  bet.buckets ??= [...DEFAULT_BUCKETS];
  return s;
}

/** The sizing texts that are in use, by kind, with where they are (for the error message). */
function sizingsInUse(bet, mc) {
  const out = { preflop: [], postflop: [] };
  if (bet.tree === 'simple') bet.simple.preflop_sizes.forEach((t, i) => { if (t && t !== 'all-in') out.preflop.push([t, `${RAISES[i]} sizing`]); });
  if (bet.tree === 'general') for (const [group, list] of GENERAL_SIZES) for (const [k, name] of list) { if (bet.general[k]) out.preflop.push([bet.general[k], `${group}: ${name}`]); }
  if (mc && bet.tree !== 'script' && bet.post === 'general') {
    for (const [k, v] of Object.entries(bet.generalPost)) if (Array.isArray(v) && (typeof v[0] === 'string' || typeof v[1] === 'string')) v.forEach((t, i) => { if (t) out.postflop.push([t, `${k.replace('postflop_', '').replace(/_/g, ' ')} (${i ? 'multiway' : '2-way'})`]); });
  }
  return out;
}

/** The nash arguments of the betting settings; checks every sizing in use with the server. */
export async function betArgs(bet, { mc }) {
  await ensure(bet);
  const used = sizingsInUse(bet, mc);
  for (const kind of ['preflop', 'postflop']) {
    if (!used[kind].length) continue;
    const answers = (await run('sizing_notation', { [kind]: used[kind].map((x) => x[0]) }))[kind];
    const bad = answers.findIndex((a) => !a.valid);
    if (bad >= 0) throw new Error(`${used[kind][bad][1]}: "${used[kind][bad][0]}" is not a sizing. ${SYNTAX[kind]}`);
  }
  const out = { check_nodes: bet.checkNodes || 'auto' };
  const limit = String(bet.maxActive ?? '').trim();
  if (limit !== '') {
    const n = Number(limit);
    if (!Number.isInteger(n) || n < 2 || (!mc && n > 3)) throw new Error(mc ? 'Max players per pot: a whole number of at least 2.' : 'Max players per pot: the enumerated engine allows 2 or 3.');
    out.max_active = n;
  }
  if (bet.tree === 'simple') out.tree = { type: 'simple', ...structuredClone(bet.simple), preflop_sizes: bet.simple.preflop_sizes.map((x) => x || 'all-in') };
  else if (bet.tree === 'general') {
    const g = structuredClone(bet.general);
    for (const [, list] of GENERAL_SIZES) for (const [k] of list) if (!g[k]) delete g[k];
    out.tree = { type: 'general', ...g };
  } else if (bet.tree === 'script') {
    if (!bet.script.source.trim()) throw new Error('Scripted tree: load or enter a tree building script.');
    out.tree = { type: 'script', source: bet.script.source, settings: scriptSettingsOf(bet.script) };
  }
  if (mc && bet.tree !== 'script') {
    if (bet.post === 'off') out.postflop = { type: 'off' };
    else if (bet.post === 'basic') out.postflop = { type: 'basic', ...structuredClone(bet.basic) };
    else if (bet.post === 'general') out.postflop = { type: 'general', ...structuredClone(bet.generalPost) };
  }
  const postOn = mc && (bet.tree === 'script' || bet.post !== 'off');
  if (postOn && (bet.byClass || bet.buckets.join(',') !== DEFAULT_BUCKETS.join(','))) out.abstraction = bet.byClass ? 'classes' : bet.buckets.join(',');
  return out;
}

// ---------- script settings ----------

/** `var NAME = <literal>;` at the top level of a script: the settings it offers, with their defaults as text. */
function scriptVariables(source) {
  const found = [];
  for (const m of String(source || '').matchAll(/^(?:var|let)[ \t]+([A-Za-z_$][\w$]*)[ \t]*=[ \t]*([^\n]*?);?[ \t]*(?:\/\/[^\n]*)?$/gm)) {
    const value = m[2].trim();
    if (value && !found.some((f) => f.name === m[1])) found.push({ name: m[1], fallback: value });
  }
  return found;
}
const parseValue = (text) => {
  const t = String(text).trim();
  try { return JSON.parse(t); } catch { /* not JSON */ }
  try { return JSON.parse(t.replace(/'/g, '"')); } catch { return t; }
};
/** The settings a script is given: the rows that have a value. Throws on a bad name. */
function scriptSettingsOf(script) {
  const out = {};
  for (const [name, text] of Object.entries(script.settings || {})) {
    if (String(text).trim() === '') continue;
    if (!/^[A-Za-z_$][\w$]*$/.test(name)) throw new Error(`Script settings: "${name}" is not a variable name.`);
    out[name] = parseValue(text);
  }
  return out;
}

// ---------- HRC's settings files ----------

/** A hand to hang the betting settings on: hand_config wants whole arguments. */
const carrier = (args) => ({ stacks: [1500, 1500, 1500], big_blind: 100, small_blind: 50, ante: 0, engine: 'monte_carlo', ...args });

/** `NAME = <json>;` statements of a settings file as an object. */
function parseAssignments(text) {
  const starts = [...text.matchAll(/^[ \t]*(?:var[ \t]+)?([A-Za-z_][A-Za-z0-9_]*)[ \t]*=(?!=)/gm)];
  const out = {};
  starts.forEach((m, i) => {
    const end = i + 1 < starts.length ? starts[i + 1].index : text.length;
    const raw = text.slice(m.index + m[0].length, end).trim().replace(/;$/, '').trim();
    try { out[m[1]] = JSON.parse(raw); } catch { throw new Error(`the value of ${m[1]} is not JSON: ${raw.slice(0, 60)}`); }
  });
  return out;
}

async function settingsText(kind, { tree, postflop }) {
  const config = (await run('hand_config', { nash: carrier({ tree, postflop: postflop || { type: 'off' } }) })).settings.treeconfig;
  if (config.mode === 'basic') throw new Error(kind === 'preflop' ? 'Push or fold has no settings to save.' : 'Postflop betting is off: there are no settings to save.');
  if (config.mode !== 'ui') throw new Error(kind === 'preflop' ? 'A scripted tree is saved as its script, not as a settings file.' : 'These postflop settings cannot be written as an HRC settings file.');
  const part = config[kind];
  if (!part?.settings) throw new Error(`${kind === 'preflop' ? 'Preflop' : 'Postflop'} betting is off: there are no settings to save.`);
  return `CONFIGURATION_ID = ${JSON.stringify(part.id)};\n${Object.entries(part.settings).map(([name, value]) => `${name} = ${JSON.stringify(value)};\n`).join('')}`;
}

async function settingsFromText(kind, text) {
  const { CONFIGURATION_ID: id, ...settings } = parseAssignments(text);
  if (typeof id !== 'string') throw new Error('the file does not start with CONFIGURATION_ID: it is not an HRC settings file');
  if (!id.startsWith(`${kind}.settings.`)) throw new Error(`this is a ${id.split('.')[0]} configuration ("${id}"), not a ${kind} one`);
  const base = (await run('hand_config', { nash: carrier({ tree: { type: 'simple' }, postflop: { type: 'off' } }) })).settings;
  base.treeconfig[kind] = Object.keys(settings).length ? { id, settings } : { id };
  const result = await run('hand_config', { settings: base });
  if (kind === 'preflop') {
    if (!result.nash.tree) throw new Error((result.notes || []).join(' ') || `"${id}" is not a configuration this program knows`);
    return { tree: result.nash.tree };
  }
  return { postflop: result.nash.postflop || { type: 'off' } };
}

/** Puts nash tree / postflop / abstraction / max_active / check_nodes arguments into the settings. */
export async function setBetFrom(bet, { tree, postflop, abstraction, max_active, check_nodes } = {}) {
  const s = await ensure(bet);
  if (tree) {
    if (tree.type === 'simple') { bet.tree = 'simple'; bet.simple = { ...defaultsOf(variantOf(s.properties.tree, 'simple'), TREE_SKIP), ...pick(tree, TREE_SKIP) }; }
    else if (tree.type === 'general') { bet.tree = 'general'; bet.general = { ...defaultsOf(variantOf(s.properties.tree, 'general'), TREE_SKIP), ...pick(tree, TREE_SKIP) }; }
    else if (tree.type === 'script') { bet.tree = 'script'; bet.script = { source: tree.source || '', path: '', settings: Object.fromEntries(Object.entries(tree.settings || {}).map(([k, v]) => [k, JSON.stringify(v)])) }; }
  }
  if (postflop) {
    if (postflop.type === 'off') bet.post = 'off';
    else if (postflop.type === 'basic') { bet.post = 'basic'; bet.basic = { ...defaultsOf(variantOf(s.properties.postflop, 'basic'), POST_SKIP), ...pick(postflop, POST_SKIP) }; }
    else if (postflop.type === 'general') { bet.post = 'general'; bet.generalPost = { ...defaultsOf(variantOf(s.properties.postflop, 'general'), POST_SKIP), ...pick(postflop, POST_SKIP) }; }
  }
  if (abstraction != null) {
    const text = String(abstraction);
    bet.byClass = text === 'classes';
    if (/^\d+(,\s*\d+){0,2}$/.test(text)) { const parts = text.split(',').map(Number); bet.buckets = [0, 1, 2].map((i) => parts[i] ?? parts[0]); }
  }
  if (max_active !== undefined) bet.maxActive = max_active ?? '';
  if (check_nodes) bet.checkNodes = check_nodes;
}
const pick = (o, skip) => Object.fromEntries(Object.entries(o).filter(([k]) => k !== 'type' && !skip.includes(k)));

// ---------- the section ----------

/** A sizing text box checked by the server as you type; the notation it keeps shows beside it. */
function sizingInput(kind, value, onChange, { label, placeholder = '' }) {
  const input = h('input', { type: 'text', class: 'mono', value: value ?? '', spellcheck: 'false', autocomplete: 'off', placeholder, 'aria-label': label, title: SYNTAX[kind] });
  const note = h('span', { class: 'sz-note', 'aria-live': 'polite' });
  let seq = 0;
  let timer = null;
  const check = () => {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const t = input.value.trim();
      const mine = ++seq;
      if (!t) { note.textContent = ''; input.removeAttribute('aria-invalid'); note.classList.remove('bad'); return; }
      try {
        const [a] = (await run('sizing_notation', { [kind]: [t] }))[kind];
        if (mine !== seq) return;
        input.setAttribute('aria-invalid', String(!a.valid));
        note.classList.toggle('bad', !a.valid);
        note.textContent = a.valid ? (a.notation !== t ? `= ${a.notation}` : '') : 'not a sizing';
      } catch { /* the server will say at Solve */ }
    }, 250);
  };
  input.addEventListener('input', () => { onChange(input.value.trim() || null); check(); });
  if (value) check();
  return h('span', { class: 'sz' }, input, note);
}

const checkbox = (label, checked, onChange, title) => h('label', { class: 'check', title: title || null }, h('input', { type: 'checkbox', checked: !!checked, onchange: (e) => onChange(e.target.checked) }), label);

/** Asks for a file path (a bare name is in the theta folder). */
async function askPath(title, value, hint) {
  const input = h('input', { type: 'text', class: 'mono', value: value || '', 'aria-label': 'File' });
  const ok = await dialog({ title, body: [field('File (a bare name is in the theta folder)', input), hint ? h('p', { class: 'small muted' }, hint) : null], buttons: [['Cancel', null], ['OK', true, 'primary']] });
  if (!ok || !input.value.trim()) return null;
  return fileIn(input.value.trim());
}

export function bettingSection({ bet, mc, players = () => 9, onChange = () => {}, hand, quick = 'the sizes above' }) {
  const body = h('div', { class: 'bt-body' }, h('p', { class: 'small muted' }, 'Loading the settings…'));
  const changed = () => onChange();
  let schema = null;

  function flatsRow(values, set, label) {
    return h('div', { class: 'bt-flats', role: 'group', 'aria-label': label }, FLATS.map((name, i) => h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, name),
      num(values[i] ?? 0, { min: 0, max: 9, step: 1, label: `${label}: ${name}`, onInput: (v) => { values[i] = Math.max(0, Math.min(9, Math.round(v || 0))); set(values); } }))));
  }

  function preflopBox() {
    const def = (t) => variantOf(schema.properties.tree, t);
    const help = (t, k) => def(t)[k]?.description || '';
    if (bet.tree === 'simple') {
      const s = bet.simple;
      return h('div', { class: 'bt-box' },
        h('div', { class: 'bt-sizes' }, RAISES.map((r, i) => [h('span', { class: 'fld-l' }, r), sizingInput('preflop', s.preflop_sizes[i] === 'all-in' ? '' : s.preflop_sizes[i], (v) => { s.preflop_sizes[i] = v || 'all-in'; changed(); }, { label: `${r} sizing`, placeholder: 'all-in' })])),
        h('div', { class: 'fld' }, h('span', { class: 'fld-l', title: help('simple', 'allowed_flats_per_raise') }, 'Flat calls allowed against'), flatsRow(s.allowed_flats_per_raise, (v) => { s.allowed_flats_per_raise = v; changed(); }, 'Flats')),
        h('div', { class: 'grid2' }, field('All-in threshold (%)', num(s.preflop_allin_threshold, { min: 0, max: 100, onInput: (v) => { s.preflop_allin_threshold = v ?? SOLVER.allinThreshold; changed(); } }), help('simple', 'preflop_allin_threshold')),
          h('div', { class: 'fld' }, checkbox('Add SB complete', s.allow_sb_complete, (v) => { s.allow_sb_complete = v; changed(); }, help('simple', 'allow_sb_complete')))));
    }
    if (bet.tree === 'general') {
      const g = bet.general;
      return h('div', { class: 'bt-box' },
        GENERAL_SIZES.map(([group, list]) => h('div', { class: 'bt-group' }, h('div', { class: 'fld-l' }, group),
          h('div', { class: 'bt-sizes' }, list.map(([k, name]) => [h('span', { class: 'small' }, name), sizingInput('preflop', g[k], (v) => { g[k] = v; changed(); }, { label: `${group}: ${name}`, placeholder: 'none' })])))),
        h('div', { class: 'fld' }, h('span', { class: 'fld-l', title: help('general', 'allowed_flats_per_raise') }, 'Flat calls allowed against'), flatsRow(g.allowed_flats_per_raise, (v) => { g.allowed_flats_per_raise = v; changed(); }, 'Flats')),
        h('div', { class: 'grid2' },
          field('All-in threshold (%)', num(g.preflop_allin_threshold, { min: 0, max: 100, onInput: (v) => { g.preflop_allin_threshold = v ?? SOLVER.allinThreshold; changed(); } }), help('general', 'preflop_allin_threshold')),
          field('Add all-in below SPR', num(g.preflop_add_allin_spr, { onInput: (v) => { g.preflop_add_allin_spr = v ?? SOLVER.addAllinSpr; changed(); } }), help('general', 'preflop_add_allin_spr'))),
        h('div', { class: 'bt-checks' },
          checkbox('Add SB complete', g.allow_sb_complete, (v) => { g.allow_sb_complete = v; changed(); }, help('general', 'allow_sb_complete')),
          checkbox('Cold calls', g.allow_cold_calls, (v) => { g.allow_cold_calls = v; changed(); }, help('general', 'allow_cold_calls')),
          checkbox('Closing flats', g.allow_flats_closing_action, (v) => { g.allow_flats_closing_action = v; changed(); }, help('general', 'allow_flats_closing_action'))),
        h('details', { class: 'bt-help' }, h('summary', null, 'Sizing syntax'), h('p', { class: 'small muted' }, SYNTAX.preflop)));
    }
    if (bet.tree === 'script') return scriptBox();
    return h('p', { class: 'small faint' }, `Opens and 3-bets: ${quick}.`);
  }

  function scriptBox() {
    const sc = bet.script;
    const ta = h('textarea', { class: 'mono bt-script', rows: 10, spellcheck: 'false', 'aria-label': 'Tree building script', placeholder: 'function getSizingsPreflop(ctx) { ... }' }, sc.source);
    const grid = h('div', { class: 'bt-settings' });
    const fileLine = h('span', { class: 'small faint' }, sc.path || '');
    const drawGrid = () => {
      const declared = scriptVariables(sc.source);
      const names = [...declared.map((d) => d.name), ...Object.keys(sc.settings).filter((k) => !declared.some((d) => d.name === k))];
      clear(grid, h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Setting'), h('th', null, 'Value'), h('th', null, 'In the script'), h('th', null, h('span', { class: 'sr-only' }, 'Actions')))),
        h('tbody', null, names.length ? names.map((name) => {
          const d = declared.find((x) => x.name === name);
          const own = !d;
          const nameIn = own ? h('input', { type: 'text', class: 'mono', value: name, 'aria-label': 'Setting name', onchange: (e) => { const v = sc.settings[name]; delete sc.settings[name]; sc.settings[e.target.value.trim()] = v; changed(); drawGrid(); } }) : h('span', { class: 'mono' }, name);
          const val = h('input', { type: 'text', class: 'mono', value: sc.settings[name] ?? '', placeholder: own ? 'a number, text, true, [1, 2]' : `default ${d.fallback}`, 'aria-label': `Value of ${name}`, oninput: (e) => { sc.settings[name] = e.target.value; changed(); } });
          return h('tr', null, h('td', null, nameIn), h('td', null, val), h('td', { class: 'mono small' }, own ? 'not declared' : d.fallback),
            h('td', null, own ? button('Remove', () => { delete sc.settings[name]; changed(); drawGrid(); }, { kind: 'ghost sm' }) : button('Default', () => { delete sc.settings[name]; changed(); drawGrid(); }, { kind: 'ghost sm', disabled: !String(sc.settings[name] ?? '').trim() })));
        }) : h('tr', null, h('td', { colspan: 4, class: 'small faint' }, 'The script declares no settings (top-level "var NAME = value;").')))),
      button('Add setting', () => { let k = 'NAME'; let i = 1; while (k in sc.settings) k = `NAME${++i}`; sc.settings[k] = ''; changed(); drawGrid(); }, { kind: 'ghost sm' }));
    };
    let t = null;
    ta.addEventListener('input', () => { sc.source = ta.value; changed(); clearTimeout(t); t = setTimeout(drawGrid, 300); });
    const load = async (path) => {
      try { sc.source = await fs.readText(path); sc.path = path; ta.value = sc.source; fileLine.textContent = path; changed(); drawGrid(); toast('Script read'); } catch (e) { toast(e, 'error'); }
    };
    drawGrid();
    return h('div', { class: 'bt-box' },
      h('p', { class: 'small muted' }, 'A tree building script as HRC loads them (JavaScript): it decides the preflop and the postflop betting.'),
      h('div', { class: 'row' },
        button('Load script…', async () => { const p = await askPath('Load a tree building script', sc.path, 'A .js file HRC loads as a tree script.'); if (p) load(p); }, { kind: 'sm' }),
        button('Reload', () => (sc.path ? load(sc.path) : toast('No script file has been loaded')), { kind: 'ghost sm' }),
        button('Clear', () => { sc.source = ''; sc.path = ''; sc.settings = {}; ta.value = ''; fileLine.textContent = ''; changed(); drawGrid(); }, { kind: 'ghost sm' }), fileLine),
      ta, h('div', { class: 'fld-l' }, 'Script settings'), grid);
  }

  /** The 2-way / multiway table of one postflop variant, from its schema. */
  function postTable(type, values) {
    const def = variantOf(schema.properties.postflop, type);
    const rows = [];
    const names = ['2-way', 'multiway'];
    for (const [key, spec] of Object.entries(def)) {
      if (key === 'type' || key === 'postflop_allow_donk_prev_aggression' || POST_SKIP.includes(key)) continue;
      const title = spec.title || key;
      if (key === 'postflop_allow_donk') {
        const state = (i) => (values.postflop_allow_donk?.[i] ? 'always' : (values.postflop_allow_donk_prev_aggression?.[i] ?? true) ? 'limited' : 'never');
        const cells = [0, 1].map((i) => select([['always', 'Always'], ['limited', 'After own aggression'], ['never', 'Never']], state(i), (v) => {
          values.postflop_allow_donk = [...(values.postflop_allow_donk || [false, false])];
          values.postflop_allow_donk_prev_aggression = [...(values.postflop_allow_donk_prev_aggression || [true, true])];
          values.postflop_allow_donk[i] = v === 'always';
          values.postflop_allow_donk_prev_aggression[i] = v !== 'never';
          changed();
        }, { label: `Donk bets, ${names[i]}` }));
        rows.push(h('tr', { title: spec.description || '' }, h('th', { scope: 'row' }, 'Donk bets'), cells.map((c) => h('td', null, c))));
        continue;
      }
      if (key === 'postflop_force_checkdown_after') {
        const n = Math.max(2, Math.min(players() || 9, Number(bet.maxActive) || 10));
        const list = values[key] || spec.default;
        const picks = list.slice(0, n - 1).map((v, i) => h('label', { class: 'small' }, `${i + 2}-way `, select([['0', 'Preflop'], ['1', 'Flop'], ['2', 'Turn'], ['3', 'River']], String(v), (x) => { values[key] = [...(values[key] || spec.default)]; values[key][i] = Number(x); changed(); }, { label: `Final betting round in ${i + 2}-way pots` })));
        rows.push(h('tr', { title: spec.description || '' }, h('th', { scope: 'row' }, title), h('td', { colspan: 2 }, h('div', { class: 'bt-checkdown' }, picks))));
        continue;
      }
      const d = spec.default;
      if (!Array.isArray(d) || d.length !== 2) continue;
      const v = values[key] ?? structuredClone(d);
      values[key] = v;
      let cells;
      if (Array.isArray(d[0])) {
        cells = [0, 1].map((i) => h('input', { type: 'text', class: 'mono', value: (v[i] || []).join(', '), placeholder: 'e.g. 33, 66', 'aria-label': `${title}, ${names[i]}`,
          oninput: (e) => { const list = sizesIn(e.target.value); if (list.some((x) => !Number.isFinite(x))) { e.target.setAttribute('aria-invalid', 'true'); return; } e.target.removeAttribute('aria-invalid'); v[i] = list; changed(); } }));
      } else if (typeof d[0] === 'number') {
        const unlimited = key === 'postflop_max_bets_per_street';
        cells = [0, 1].map((i) => num(unlimited && v[i] === -1 ? '' : v[i], { label: `${title}, ${names[i]}`, onInput: (x) => { v[i] = x == null ? (unlimited ? -1 : d[i]) : x; changed(); } }));
        if (unlimited) cells.forEach((c) => { c.placeholder = 'no limit'; });
      } else if (typeof d[0] === 'boolean') {
        cells = [0, 1].map((i) => h('input', { type: 'checkbox', checked: !!v[i], 'aria-label': `${title}, ${names[i]}`, onchange: (e) => { v[i] = e.target.checked; changed(); } }));
      } else {
        cells = [0, 1].map((i) => sizingInput('postflop', v[i], (x) => { v[i] = x; changed(); }, { label: `${title}, ${names[i]}`, placeholder: d[i] == null ? 'default' : '' }));
      }
      rows.push(h('tr', { title: spec.description || '' }, h('th', { scope: 'row' }, title), cells.map((c) => h('td', null, c))));
    }
    return h('div', { class: 'bt-table' }, h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Setting'), h('th', null, '2-way'), h('th', null, 'Multiway'))), h('tbody', null, rows)),
      type === 'general' ? h('details', { class: 'bt-help' }, h('summary', null, 'Sizing syntax'), h('p', { class: 'small muted' }, SYNTAX.postflop)) : null);
  }

  function postBox() {
    if (!mc()) return h('p', { class: 'small faint' }, 'Betting after the flop needs the Monte Carlo engine; the enumerated engine stops at the flop.');
    if (bet.tree === 'script') return h('p', { class: 'small faint' }, 'The script decides the betting after the flop.');
    const type = select([['quick', 'As above (one size)'], ['off', 'Off: checked down'], ['basic', 'Simple'], ['general', 'Advanced']], bet.post, (v) => { bet.post = v; changed(); draw(); }, { label: 'Betting after the flop' });
    const parts = [field('Betting after the flop', type)];
    if (bet.post === 'basic') parts.push(postTable('basic', bet.basic));
    if (bet.post === 'general') parts.push(postTable('general', bet.generalPost));
    if (bet.post !== 'off') {
      parts.push(h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Abstraction (hands that share a strategy after the flop)'),
        h('div', { class: 'grid3' }, ['Flop', 'Turn', 'River'].map((st, i) => field(`${st} buckets`, select(BUCKETS.map((b) => [b, `${b}${b === DEFAULT_BUCKETS[i] ? ' (default)' : ''}`]), bet.buckets[i], (v) => { bet.buckets[i] = Number(v); changed(); }, { label: `${st} buckets` })))),
        checkbox('Group hands by preflop class instead (no abstraction files needed)', bet.byClass, (v) => { bet.byClass = v; changed(); draw(); }),
        h('p', { class: 'small faint' }, 'More buckets: finer strategies, more memory, more samples to converge. Buckets use HRC\'s abstraction files.')));
    }
    return h('div', null, parts);
  }

  function tools() {
    const loadKind = async (kind) => {
      const p = await askPath(`Load ${kind} settings`, '', `An HRC settings file (*.${kind}.js).`);
      if (!p) return;
      try {
        const loaded = await settingsFromText(kind, await fs.readText(p));
        await setBetFrom(bet, loaded);
        if (kind === 'postflop' && loaded.postflop?.type === 'off') bet.post = 'off';
        changed(); draw(); toast(`${kind === 'preflop' ? 'Preflop' : 'Postflop'} settings loaded`);
      } catch (e) { toast(`${p}: ${e.message}`, 'error'); }
    };
    const saveKind = async (kind) => {
      try {
        const a = await betArgs(bet, { mc: true });
        const text = await settingsText(kind, { tree: a.tree, postflop: a.postflop });
        const p = await askPath(`Save ${kind} settings`, `unnamed.${kind}.js`, 'HRC\'s settings file for this tab; HRC and this page load it.');
        if (!p) return;
        await fs.write(p, text, true);
        toast(`Saved ${p}`);
      } catch (e) { toast(e, 'error'); }
    };
    const resetKind = async (kind) => {
      const s = await nashSchema();
      if (kind === 'preflop') { bet.simple = defaultsOf(variantOf(s.properties.tree, 'simple'), TREE_SKIP); bet.general = defaultsOf(variantOf(s.properties.tree, 'general'), TREE_SKIP); bet.script = { source: '', settings: {}, path: '' }; }
      else { bet.basic = defaultsOf(variantOf(s.properties.postflop, 'basic'), POST_SKIP); bet.generalPost = defaultsOf(variantOf(s.properties.postflop, 'general'), POST_SKIP); bet.buckets = [...DEFAULT_BUCKETS]; bet.byClass = false; }
      changed(); draw();
    };
    const loadAll = async () => {
      const p = await askPath('Load all betting settings', 'betting.json', 'A JSON file "Save all" wrote (or nash arguments with tree / postflop).');
      if (!p) return;
      try {
        const saved = JSON.parse(await fs.readText(p));
        const from = saved.nash || saved;
        if (!from.tree && !from.postflop) throw new Error('the file has neither "tree" nor "postflop"');
        await setBetFrom(bet, from);
        changed(); draw(); toast('Betting settings loaded');
      } catch (e) { toast(`${p}: ${e.message}`, 'error'); }
    };
    const saveAll = async () => {
      try {
        const a = await betArgs(bet, { mc: true });
        const p = await askPath('Save all betting settings', 'betting.json');
        if (!p) return;
        await fs.write(p, JSON.stringify(a, null, 2), true);
        toast(`Saved ${p}`);
      } catch (e) { toast(e, 'error'); }
    };
    const resetAll = async () => {
      const ok = await dialog({ title: 'Reset the betting settings', body: h('p', null, 'Put every betting setting back to its default?'), buttons: [['Cancel', null], ['Reset', true, 'primary']] });
      if (!ok) return;
      const fresh = defaultBet();
      Object.assign(bet, fresh, { tree: bet.tree, post: bet.post });
      await ensure(bet);
      changed(); draw();
    };
    return h('div', { class: 'bt-tools row' },
      button('Preview tree', async () => { try { previewTree(await hand()); } catch (e) { toast(e, 'error'); } }, { kind: 'sm', title: 'The tree these settings build, its decisions and memory, without solving' }),
      menuLike('Settings files', [
        ['Load preflop settings…', () => loadKind('preflop')], ['Save preflop settings…', () => saveKind('preflop')], ['Reset preflop', () => resetKind('preflop')],
        ['Load postflop settings…', () => loadKind('postflop')], ['Save postflop settings…', () => saveKind('postflop')], ['Reset postflop', () => resetKind('postflop')],
        ['Load all settings (JSON)…', loadAll], ['Save all settings (JSON)…', saveAll], ['Reset all to defaults…', resetAll],
      ]));
  }

  function draw() {
    if (!schema) return;
    const preflopType = select([['quick', 'Quick (the sizes above)'], ['simple', 'Simple (HRC)'], ['general', 'Advanced (HRC, by position)'], ['script', 'Scripted']], bet.tree, (v) => { bet.tree = v; changed(); draw(); }, { label: 'Preflop tree' });
    clear(body,
      h('div', { class: 'grid2' },
        field('When a player may check or raise', select(CHECK_NODES, bet.checkNodes, (v) => { bet.checkNodes = v; changed(); }, { label: 'Check nodes' }), schema.properties.check_nodes?.description?.split('. ')[0]),
        field('Max players per pot', num(bet.maxActive, { min: 2, max: 10, step: 1, label: 'Max players per pot', onInput: (v) => { bet.maxActive = v ?? ''; changed(); } }), mc() ? 'blank: every player' : 'enumerated: 2 or 3 (blank 3)')),
      h('div', { class: 'bt-part' }, h('div', { class: 'sec-t' }, 'Preflop'), field('Preflop tree', preflopType), preflopBox()),
      h('div', { class: 'bt-part' }, h('div', { class: 'sec-t' }, 'After the flop'), postBox()),
      tools());
  }

  nashSchema().then((s) => ensure(bet).then(() => { schema = s; draw(); })).catch((e) => clear(body, problemEl(e)));
  const el = h('details', { class: 'sec-more bt' }, h('summary', null, 'Betting tree', h('span', { class: 'small faint' }, ` ${bet.tree === 'quick' ? 'quick sizes' : bet.tree}${mc() && bet.tree !== 'script' ? `, postflop ${bet.post === 'quick' ? 'one size' : bet.post}` : ''}`)), body);
  return el;
}

/** A ▾ button with a list of commands. */
function menuLike(label, items) {
  const b = button(`${label} ▾`, null, { kind: 'ghost sm' });
  b.setAttribute('aria-haspopup', 'menu');
  b.addEventListener('click', () => popupMenu(b, items.map(([l, fn]) => ({ label: l, run: fn }))));
  return b;
}

// ---------- preview ----------

const bytes = (b) => (b == null ? '–' : b >= 1e9 ? `${fmt.num(b / 1e9, 2)} GB` : b >= 1e6 ? `${fmt.num(b / 1e6, 1)} MB` : `${fmt.num(b / 1e3, 0)} KB`);

/** The Preview dialog: the tree of actions (expand a decision to see what follows), counts per street and, for Monte Carlo, the memory. */
export async function previewTree(nash) {
  const out = h('div', { class: 'bt-preview' }, h('p', { class: 'small muted' }, 'Building the tree…'));
  const shown = dialog({ title: 'Preview of the tree', body: out, width: 760 });
  const started = Date.now();
  try {
    const p = await run('tree_preview', { nash });
    const decisions = p.decisions || [];
    const childOf = new Map(decisions.filter((d) => d.parent).map((d) => [`${d.parent[0]}#${d.parent[1]}`, d.index]));
    const rowsOf = (d) => decisions[d].actions.map((a, i) => {
      const child = childOf.get(`${d}#${i}`);
      const label = h('span', { class: 'bt-act' }, h('b', null, `${a.label.trim()}${a.all_in ? ' (all-in)' : ''}`), a.kind === 'fold' || a.kind === 'check' ? '' : ` ${String(a.amount_text || '').trim()} bb`,
        h('span', { class: 'faint' }, ` ${decisions[d].position}, ${decisions[d].street_name}`));
      if (child == null) return h('li', { class: 'bt-leaf' }, label);
      const det = h('details', null, h('summary', null, label));
      det.addEventListener('toggle', () => { if (det.open && det.childElementCount === 1) det.append(h('ul', null, rowsOf(child))); }, { once: false });
      return h('li', null, det);
    });
    const c = p.counts || {};
    const stats = [['Preflop decisions', c.preflop], ['Flop decisions', c.flop], ['Turn decisions', c.turn], ['River decisions', c.river], ['Decisions in total', c.decisions], ['Ends', c.ends], ['Nodes', c.nodes]];
    const table = h('table', { class: 'tbl bt-stats' }, h('tbody', null, stats.map(([k, v]) => h('tr', null, h('th', { scope: 'row' }, k), h('td', { class: 'num' }, fmt.num(v, 0))))));
    clear(out,
      h('p', { class: 'small faint' }, `Built in ${fmt.num(Date.now() - started, 0)} ms.`),
      h('div', { class: 'bt-prev-cols' }, h('div', { class: 'bt-tree', role: 'tree', 'aria-label': 'Decisions' }, decisions.length ? h('ul', null, rowsOf(0)) : h('p', { class: 'small' }, 'The tree is empty: nobody has a decision.')), h('div', null, table)));
    if (nash.engine === 'monte_carlo') {
      const m = (await run('nash', { ...nash, estimate_only: true })).memory;
      const tree = m.own?.bytes ?? m.allocated_bytes ?? m.bytes;
      const tables = m.tables?.bytes ?? 0;
      const need = m.total?.bytes ?? (tree != null ? tree + tables : null);
      const body = table.tBodies[0];
      body.append(h('tr', { class: 'bt-need' }, h('th', { scope: 'row' }, 'Memory needed'), h('td', { class: 'num' }, h('b', null, bytes(need)))),
        h('tr', null, h('th', { scope: 'row' }, '  Tree'), h('td', { class: 'num' }, bytes(tree))),
        ...Object.entries(m.own?.streets || {}).map(([st, s]) => h('tr', null, h('th', { scope: 'row' }, `    ${st}`), h('td', { class: 'num' }, bytes(s.bytes)))),
        m.own?.ends ? h('tr', null, h('th', { scope: 'row' }, '    ends'), h('td', { class: 'num' }, bytes(m.own.ends.bytes))) : '',
        h('tr', null, h('th', { scope: 'row' }, '  Lookup tables (shared)'), h('td', { class: 'num' }, bytes(tables))),
        ...(m.tables?.parts || []).map((x) => h('tr', null, h('th', { scope: 'row' }, `    ${x.name}`), h('td', { class: 'num' }, bytes(x.bytes)))),
        m.bytes != null ? h('tr', { class: 'faint', title: 'HRC\'s own formula for the tree (its Java process), without lookup tables.' }, h('th', { scope: 'row' }, 'HRC\'s estimate of the tree'), h('td', { class: 'num' }, `${m.size || ''} (${bytes(m.bytes)})`)) : '');
      try {
        const s = await fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json());
        const avail = s.memory?.available;
        if (avail) {
          body.append(h('tr', null, h('th', { scope: 'row' }, 'Free on the server\'s machine'), h('td', { class: 'num' }, bytes(avail))));
          if (need > avail) out.append(h('p', { class: 'err' }, `This tree needs about ${bytes(need)}; the machine has ${bytes(avail)} free. Fewer sizes, flats or buckets make it smaller.`));
        }
      } catch { /* no server figures */ }
    }
  } catch (e) {
    clear(out, problemEl(e));
  }
  return shown;
}
