// theta app: player models (operations model_list / model_get / model_save / model_copy /
// model_delete / model_from_vault, nash `models`, preflop_trust, postflop_play_as_model).
//
//   modelsPage()                       Manage models (#/models): the presets and saved profiles,
//                                      an editor with every number's evidence, copy, delete, and
//                                      a profile built from VAULT (read-only)
//   seatModelsSection(state, seats, onChange)  the preflop setup's "Player models": a model per
//                                      seat, the hero, trust the read
//   preflopModelsPanel(result, path, opts)     the side panel's models box: what this decision
//                                      used (model numbers and evidence), the trust readout, Sweep
//   playAsModelSection(opts)           the postflop "Play as model" box (lock a model onto a player)
//   evidenceBadge(x)                   measured (n) / estimated / equilibrium
//
// While player models are paused (paused.js) nobody puts one on: the sections are not there, modelsArg sends none, and a spot
// that has one already says so with the button that takes it off (modelOnNote).
//
// Ideas from GTOpen's Manage models, evidence badges and Play as model (github.com/MatthewPDingle/
// GTOpen, Apache-2.0); reimplemented.

import { pageAdvanced } from './pageadvanced.js';
import { AS_MODEL_SETTINGS, VAULT_SETTINGS } from './pagesettings.js';
import { run } from './api.js';
import { GROUPS, seatLabels } from './positions.js';
import { h, clear, fmt, field, num, text, select, button, toast, dialog, progressBar, runJob, store, problemEl } from './ui.js';
import { trustPanel } from './exploit.js';
import { MODELS_PAUSED, isPaused, linkTo } from './paused.js';

const PRE_ACTIONS = ['fold', 'call', 'raise', 'allin'];
const PRE_SIZES = [['raise_to_bb', 'open bb'], ['raise_x', 're-raise x']];
const SPOT_LABELS = {
  rfi: 'First in', vs_limp: 'Vs limpers', vs_open: 'Vs open', cold_vs_3bet: 'Cold vs 3-bet', vs_3bet: 'Vs 3-bet',
  vs_4bet: 'Vs 4-bet+', limp_vs_raise: 'Limp, raised', call_vs_raise: 'Called, re-raised', any: 'Any spot',
};
const STAT_LABELS = {
  cbet: 'C-bet', lead: 'Lead', stab: 'Stab', fold_to_bet: 'Fold to bet', raise_vs_bet: 'Raise vs bet',
  fold_to_raise: 'Fold to raise', reraise: 'Re-raise', bet_size_pct: 'Bet size % pot', raise_size_pct: 'Raise size % pot',
};

let listCache = null;
/** The model list (presets and saved), cached until an edit. */
export async function listModels(force = false) {
  if (!listCache || force) listCache = (await run('model_list', {})).models || [];
  return listCache;
}

/** A small badge for a number's evidence. */
export function evidenceBadge(x) {
  if (!x || x.value == null) return h('span', { class: 'ev-b eq', title: 'No number: the seat plays theta\'s equilibrium here' }, 'EQ');
  if (x.evidence === 'measured') return h('span', { class: 'ev-b ms', title: `Measured in hand histories: seen ${x.n} times` }, `n ${fmt.num(x.n, 0)}`);
  return h('span', { class: 'ev-b es', title: x.note || 'Estimated: typed in, a preset, or worked out from other numbers' }, 'est');
}

const pctOf = (x) => (x?.value == null ? '' : Math.round(x.value * 1000) / 10);

// ---------- Manage models ----------

export function modelsPage() {
  let models = [];
  let current = null; // { name, profile, dirty, isNew }
  const listEl = h('div', { class: 'md-list', role: 'listbox', 'aria-label': 'Player models' });
  const editEl = h('div', { class: 'md-edit' });
  const el = h('div', { class: 'page' }, h('div', { class: 'page-in' },
    h('div', { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center' } },
      h('h1', null, 'Player models'),
      h('div', { class: 'row', style: { gap: '4px' } },
        button('New', () => newModel(), { kind: 'sm', title: 'An empty profile: every number at equilibrium until you type one' }),
        button('From a hand database…', () => fromVault(), { kind: 'sm', title: 'Measure a player or the population in a database of the program VAULT (read-only)' }))),
    h('p', { class: 'small muted' }, 'A model is a saved opponent: preflop frequencies by position and spot, postflop tendencies by street. Every number says where it comes from: measured (with how often the decision was seen), estimated, or nothing (the seat plays theta\'s equilibrium there). Give seats models on the Preflop page; lock one onto a player on the Postflop page (Play as model). Study only: no HUD, no live use.'),
    h('div', { class: 'md-cols' }, listEl, editEl)));

  async function load(selectName) {
    try {
      models = await listModels(true);
    } catch (e) { clear(listEl, problemEl(e)); return; }
    drawList();
    const want = selectName || current?.name || store.get('models.last', models[0]?.name);
    if (want) open(want);
  }

  function drawList() {
    clear(listEl, models.map((m) => {
      const b = h('button', { type: 'button', class: 'md-item', role: 'option', 'aria-selected': String(current?.name === m.name) },
        h('b', null, m.name), h('span', { class: `pill${m.kind === 'vault' ? ' accent' : ''}` }, m.kind),
        h('span', { class: 'small faint' }, `${m.evidence.measured} measured, ${m.evidence.estimated} est.`));
      b.addEventListener('click', () => open(m.name));
      return b;
    }));
  }

  async function open(name) {
    if (current?.dirty && !(await dialog({ title: 'Discard changes?', body: [h('p', null, `${current.name} has unsaved changes.`)], buttons: [['Keep editing', false], ['Discard', true, 'danger']] }))) return;
    try {
      const r = await run('model_get', { name });
      current = { name, profile: r.profile, dirty: false, isNew: false };
      store.set('models.last', name);
      drawList();
      drawEditor();
    } catch (e) { toast(e, 'error'); }
  }

  function newModel() {
    current = { name: '', profile: { description: '', preflop: {}, postflop: {} }, dirty: true, isNew: true };
    drawList();
    drawEditor();
  }

  function touch() { current.dirty = true; saveBtn.disabled = false; }
  const saveBtn = button('Save', () => save(), { kind: 'primary sm' });

  function drawEditor() {
    const p = current.profile;
    const preset = p.kind === 'preset';
    saveBtn.disabled = !current.dirty || preset;
    const nameIn = text(current.name, { label: 'Name', onInput: (v) => { current.name = v.trim(); touch(); } });
    nameIn.disabled = !current.isNew;
    const desc = text(p.description || '', { label: 'Description', onInput: (v) => { p.description = v; touch(); } });
    desc.disabled = preset;
    const head = h('div', { class: 'row', style: { alignItems: 'flex-end' } },
      field('Name', nameIn), field('Description', desc),
      h('div', { class: 'row', style: { gap: '4px' } },
        saveBtn,
        button('Copy…', () => copy(), { kind: 'sm', title: preset ? 'Presets are read-only: copy one to edit it' : 'Save a copy under a new name' }),
        !preset && !current.isNew ? button('Delete', () => remove(), { kind: 'sm danger' }) : null));
    const src = p.source?.vault;
    const source = src ? h('p', { class: 'small muted' }, `From VAULT (read-only): ${src.who}, ${fmt.num(src.hands, 0)} hands, ${fmt.num(src.decisions, 0)} decisions${Object.keys(src.filters || {}).length ? `, ${Object.entries(src.filters).map(([k, v]) => `${k} ${v}`).join(', ')}` : ''}; numbers seen under ${src.min_n} times left out.`)
      : preset ? h('p', { class: 'small muted' }, 'A preset: estimated, typical values for this type of player, not measured. Copy it to make your own.') : null;
    const corr = p.corrections ? Object.entries(p.corrections).flatMap(([pos, spots]) => Object.entries(spots).map(([spot, t]) => ({ pos, spot, t }))) : [];
    const corrNote = corr.length ? h('p', { class: 'small muted' }, `Raise corrections (file version ${p.version || 2}): ${corr.length} situations, `,
      `${corr.reduce((a, x) => a + (x.t.cells?.length || 0), 0)} cells by raiser, size faced and stack`,
      corr.some((x) => x.t.hands?.length) ? `, hand groups in ${corr.filter((x) => x.t.hands?.length).length}` : '',
      '. Used when the model plays a seat facing a raise; an edited number above is corrected on top of the edit.') : null;
    clear(editEl, head, source, corrNote, preTable(p, preset), postTable(p, preset));
  }

  function numCell(get, set, { pct = true, readOnly, label }) {
    const x = get();
    const inp = num(pct ? pctOf(x) : x?.value ?? '', { min: 0, max: pct ? 100 : 1000, step: pct ? 1 : 0.1, width: '58px', label,
      onInput: (v) => {
        // An edited number is an estimate: it no longer matches what was measured.
        set(v == null ? null : { value: pct ? v / 100 : v, evidence: 'estimated' });
        badge.replaceWith(badge = evidenceBadge(get()));
        touch();
      } });
    inp.disabled = readOnly;
    let badge = evidenceBadge(x);
    return h('td', null, h('span', { class: 'md-num' }, inp, badge));
  }

  function preTable(p, ro) {
    p.preflop ||= {};
    const rows = [];
    for (const [pos, spots] of Object.entries(p.preflop)) {
      for (const spot of Object.keys(spots)) {
        const e = spots[spot];
        rows.push(h('tr', null, h('td', null, h('b', null, pos)), h('td', null, SPOT_LABELS[spot] || spot),
          PRE_ACTIONS.map((a) => numCell(() => e[a], (v) => { if (v) e[a] = v; else delete e[a]; }, { readOnly: ro, label: `${pos} ${spot} ${a} %` })),
          PRE_SIZES.map(([k]) => numCell(() => e[k], (v) => { if (v) e[k] = v; else delete e[k]; }, { pct: false, readOnly: ro, label: `${pos} ${spot} ${k}` })),
          h('td', null, ro ? null : h('button', { type: 'button', class: 'btn ghost sm', 'aria-label': 'Remove row', onclick: () => { delete spots[spot]; if (!Object.keys(spots).length) delete p.preflop[pos]; touch(); drawEditor(); } }, '×'))));
      }
    }
    let pos = 'any';
    let spot = 'rfi';
    const add = ro ? null : h('div', { class: 'row', style: { alignItems: 'center', gap: '4px' } },
      select([...GROUPS, 'any'].map((x) => [x, x]), pos, (v) => { pos = v; }, { label: 'Position' }),
      select(Object.entries(SPOT_LABELS), spot, (v) => { spot = v; }, { label: 'Spot' }),
      button('Add row', () => { p.preflop[pos] ||= {}; p.preflop[pos][spot] ||= {}; touch(); drawEditor(); }, { kind: 'sm' }));
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Preflop', h('span', { class: 'faint' }, 'percent of the decisions; a seat uses its position, then EP / BTN, then any')),
      h('div', { style: { overflow: 'auto' } }, h('table', { class: 'tbl md-tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Pos'), h('th', null, 'Spot'), PRE_ACTIONS.map((a) => h('th', null, a)), PRE_SIZES.map(([, l]) => h('th', null, l)), h('th'))),
        h('tbody', null, rows.length ? rows : h('tr', { class: 'zero' }, h('td', { colspan: 9 }, 'No preflop numbers: every decision at equilibrium.'))))),
      h('p', { class: 'small faint' }, 'Actions left empty share what is left in the equilibrium\'s proportions. Hands are chosen by least EV loss from theta\'s equilibrium.'),
      add);
  }

  function postTable(p, ro) {
    p.postflop ||= {};
    const stats = Object.keys(STAT_LABELS);
    const rows = Object.entries(p.postflop).map(([street, st]) => h('tr', null, h('td', null, h('b', null, street)),
      stats.map((k) => numCell(() => st[k], (v) => { if (v) st[k] = v; else delete st[k]; }, { pct: !k.endsWith('_pct'), readOnly: ro, label: `${street} ${k}` })),
      h('td', null, ro ? null : h('button', { type: 'button', class: 'btn ghost sm', 'aria-label': 'Remove row', onclick: () => { delete p.postflop[street]; touch(); drawEditor(); } }, '×'))));
    let street = 'any';
    const add = ro ? null : h('div', { class: 'row', style: { alignItems: 'center', gap: '4px' } },
      select(['flop', 'turn', 'river', 'any'].map((x) => [x, x]), street, (v) => { street = v; }, { label: 'Street' }),
      button('Add row', () => { p.postflop[street] ||= {}; touch(); drawEditor(); }, { kind: 'sm' }));
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Postflop tendencies', h('span', { class: 'faint' }, 'used by Play as model and reports against a model')),
      h('div', { style: { overflow: 'auto' } }, h('table', { class: 'tbl md-tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Street'), stats.map((k) => h('th', { title: k }, STAT_LABELS[k])), h('th'))),
        h('tbody', null, rows.length ? rows : h('tr', { class: 'zero' }, h('td', { colspan: stats.length + 2 }, 'No postflop numbers.'))))),
      h('p', { class: 'small faint' }, 'Lead: bets first into the last raiser. Stab: bets when checked to, or with no raiser. A bet goes to the size nearest the usual size.'),
      add);
  }

  async function save() {
    if (!current.name) { toast('Give the model a name', 'error'); return; }
    try {
      await run('model_save', { name: current.name, profile: current.profile, overwrite: !current.isNew });
      toast(`Saved ${current.name}`);
      current.dirty = false;
      current.isNew = false;
      await load(current.name);
    } catch (e) { toast(e, 'error'); }
  }

  async function askName(title, value) {
    const inp = text(value, { label: 'Name' });
    const ok = await dialog({ title, body: [field('Name', inp)], buttons: [['Cancel', null], ['OK', true, 'primary']] });
    return ok ? inp.value.trim() : null;
  }

  async function copy() {
    const to = await askName(`Copy ${current.name}`, `${current.name} copy`);
    if (!to) return;
    try { await run('model_copy', { from: current.name, to }); current.dirty = false; await load(to); } catch (e) { toast(e, 'error'); }
  }

  async function remove() {
    const ok = await dialog({ title: `Delete ${current.name}?`, body: [h('p', null, 'The saved profile is removed. Solves that used it keep their results.')], buttons: [['Cancel', null], ['Delete', true, 'danger']] });
    if (!ok) return;
    try { await run('model_delete', { name: current.name }); current = null; clear(editEl); await load(); } catch (e) { toast(e, 'error'); }
  }

  async function fromVault() {
    const f = { player: '', site: '', format: '', tour_type: '', min_players: null, max_players: null, min_bb: null, max_bb: null, since: '', min_n: 20, save: '', ...store.get('models.vault', {}) };
    const t = (k, label, hint) => field(label, text(f[k], { onInput: (v) => { f[k] = v; } }), hint);
    const n = (k, label) => field(label, num(f[k], { min: 0, onInput: (v) => { f[k] = v; } }));
    const pb = progressBar();
    pb.el.hidden = true;
    f.more ??= {};
    const adv = pageAdvanced({ id: 'vault', settings: VAULT_SETTINGS, more: f.more, form: () => ({ player: f.player }), save: () => {} });
    const ok = await dialog({
      title: 'A model from VAULT',
      width: 560,
      body: [
        h('p', { class: 'small muted' }, 'VAULT\'s database is opened read-only; nothing is written to it. Each number is the share of the decisions seen, with how often (n).'),
        t('player', 'Player', 'as the site writes the name; empty: every opponent (the population)'),
        h('div', { class: 'grid2' }, t('site', 'Site', 'acr, gg ... empty: all'), t('format', 'Format', 'mtt or cash')),
        h('div', { class: 'grid2' }, t('tour_type', 'Tournament type', 'NORMAL, SAT, PKO ...'), t('since', 'Since', 'YYYY-MM-DD')),
        h('div', { class: 'grid2' }, n('min_players', 'Players dealt, at least'), n('max_players', 'at most')),
        h('div', { class: 'grid2' }, n('min_bb', 'Stack (bb), at least'), n('max_bb', 'at most')),
        h('div', { class: 'grid2' }, n('min_n', 'Leave out under n'), t('save', 'Save as', 'a model name')),
        adv.el, pb.el],
      buttons: [['Cancel', null], ['Build', true, 'primary']],
    });
    if (!ok) return;
    store.set('models.vault', f);
    const args = {};
    for (const [k, v] of Object.entries(f)) if (k !== 'more' && v !== '' && v != null) args[k] = v;
    try { adv.send(args); } catch (e) { toast(e, 'error'); return; }
    if (!args.save) { toast('Give a name to save it as', 'error'); return; }
    args.overwrite = true;
    try {
      const job = runJob('model_from_vault', args);
      const r = await job.promise;
      toast(`${r.saved}: ${fmt.num(r.hands, 0)} hands, ${r.evidence.measured} numbers measured`);
      await load(r.saved);
    } catch (e) { toast(e, 'error'); }
  }

  load();
  return { el };
}

/** The link to the Models page beside a form's models; null while it is paused. */
const manageLink = () => {
  const href = linkTo('models');
  return href && h('a', { href, class: 'small' }, 'Manage');
};

/** What a spot with a player model on it says while player models are paused: who plays what, and the button that takes it off, or how else.
 *  @param {string} who "BTN plays as nit" @param {(() => unknown) | null} takeOff null: this spot has to be solved again first */
const modelOnNote = (who, takeOff) => h('div', { class: 'note md-on', role: 'status' }, h('span', null, `${who}. ${MODELS_PAUSED}${takeOff ? '' : ' Solve it again to take the model off.'}`),
  takeOff && button('Take it off and solve again', () => takeOff(), { kind: 'sm' }));

// ---------- preflop: models on seats ----------

/**
 * The preflop setup's Player models section. `state` = { seats: {seat: name}, hero, trust (null | 0..1) },
 * kept by the page; `seats` the seat labels; `onChange()` after an edit. Paused: null, and `state` stays as it was saved.
 */
export function seatModelsSection(state, seats, onChange) {
  if (isPaused('playerModels')) return null;
  const body = h('div', { class: 'md-seats' });
  const sec = h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Player models', manageLink()), body);
  listModels().then((models) => draw(models)).catch(() => draw([]));
  function draw(models) {
    const opts = [['', 'Solver (no model)'], ...models.map((m) => [m.name, `${m.name}${m.kind === 'vault' ? ' (VAULT)' : m.kind === 'preset' ? ' (preset)' : ''}`])];
    // Seats by position at the table (0 = first to act), as nash's models.seats takes them.
    for (const k of Object.keys(state.seats || {})) if (!(Number(k) < seats.length)) delete state.seats[k];
    if (state.hero != null && !(Number(state.hero) < seats.length)) state.hero = null;
    const rows = seats.map((s, i) => h('label', { class: 'md-seat' }, h('span', { class: 'seat-n' }, s),
      select(opts, state.seats?.[i] || '', (v) => { state.seats ||= {}; if (v) state.seats[i] = v; else delete state.seats[i]; if (String(state.hero) === String(i)) state.hero = null; onChange(); draw(models); }, { label: `${s} model` })));
    const any = Object.keys(state.seats || {}).length > 0;
    const heroSel = select([['', 'none'], ...seats.map((s, i) => [String(i), s]).filter(([i]) => !state.seats?.[i])], state.hero ?? '', (v) => { state.hero = v === '' ? null : v; onChange(); draw(models); }, { label: 'Hero' });
    const trustOn = state.trust != null;
    const out = h('output', { class: 'num small' }, trustOn ? fmt.pct(state.trust) : 'off');
    const slider = h('input', { type: 'range', min: 0, max: 100, step: 5, value: Math.round((state.trust ?? 1) * 100), 'aria-label': 'Trust the read %', disabled: !trustOn });
    slider.addEventListener('input', () => { state.trust = Number(slider.value) / 100; out.textContent = fmt.pct(state.trust); onChange(); });
    const chk = h('input', { type: 'checkbox', checked: trustOn, disabled: state.hero == null });
    chk.addEventListener('change', () => { state.trust = chk.checked ? Number(slider.value) / 100 : null; onChange(); draw(models); });
    clear(body, rows,
      any ? h('div', { class: 'md-seat' }, h('span', { class: 'fld-l' }, 'Hero'), heroSel) : null,
      any ? h('div', { class: 'row', style: { alignItems: 'center', gap: '6px' } }, h('label', { class: 'chk small' }, chk, ' Trust the read'), slider, out) : null,
      any ? h('p', { class: 'small faint' }, trustOn
        ? 'Each modelled seat plays its model this often and adapts otherwise; the hero solves against both (restricted Nash response).'
        : 'Modelled seats play their models (locked); everyone else adapts: the maximal exploit. A first solve without models picks the hands.') : null,
      any ? field('Iterations of the first solve', num(state.iterations ?? '', { int: true, min: 1, step: 50, label: 'Iterations of the first solve', placeholder: 'as the solve', onInput: (v) => { state.iterations = v ?? ''; onChange(); } }), 'the solve without models that picks each model\'s hands') : null);
  }
  return sec;
}

/** The models argument of nash for the section's state, or null (none chosen, or paused). */
export function modelsArg(state) {
  if (isPaused('playerModels')) return null;
  const seats = state?.seats || {};
  if (!Object.keys(seats).length) return null;
  const m = { seats: { ...seats } };
  if (state.hero != null) m.hero = String(state.hero);
  if (state.trust != null && state.hero != null) m.trust = state.trust;
  if (String(state.iterations ?? '').trim() !== '') {
    const x = Number(state.iterations);
    if (!Number.isInteger(x) || x < 1) throw Object.assign(new Error('Player models, iterations of the first solve: a whole number of at least 1, or blank.'), { arg: 'models.equilibrium_iterations' });
    m.equilibrium_iterations = x;
  }
  return m;
}

/** A seat of an answer in our names: an older answer may call the button BU and the first seats UTG. @param {{ seats?: string[] }} result @param {string} seat */
const seatName = ({ seats = [] }, seat) => seatLabels(seats.length)[seats.indexOf(seat)] ?? seat;

/** While player models are paused: the note of a preflop answer (`result` of nash, or of an opened file) solved with models, else null.
 *  `takeOff()` solves it again without them. */
export function seatModelsNote(result, takeOff) {
  const on = Object.entries(result?.models?.seats || {});
  if (!isPaused('playerModels') || !on.length) return null;
  return modelOnNote(on.map(([seat, x]) => `${seatName(result, seat)} plays as ${x.model}`).join(', '), takeOff);
}

/**
 * The side panel's models box on the preflop page: the decision's model numbers and evidence
 * (`result.models.nodes`), and with trust and a hero the readout, the slider and Sweep.
 * opts = { unit, points, sweep(level|'sweep'), takeOff(): solves again without the models, offered while those are paused }.
 */
export function preflopModelsPanel(result, nodePath, opts = {}) {
  const m = result?.models;
  if (!m) return null;
  const strip = (p) => String(p || '').replace(/^\[|\]$/g, '').replace(/\s+/g, '');
  const node = (m.nodes || []).find((n) => strip(n.path) === strip(nodePath));
  const seats = Object.entries(m.seats || {}).map(([s, x]) => `${seatName(result, s)}: ${x.model}`).join(', ');
  const parts = [h('div', { class: 'sec-t' }, h('span', null, 'Player models'), h('span', { class: 'faint' }, `${m.modelled} of ${m.decisions} decisions from a model`)),
    h('p', { class: 'small muted' }, seats)];
  if (node) {
    if (node.evidence === 'equilibrium') {
      parts.push(h('p', { class: 'small' }, `${seatName(result, node.seat)} here (${SPOT_LABELS[node.spot] || node.spot}): `, evidenceBadge(null), ' the model has no number; the seat plays the equilibrium.'));
    } else {
      parts.push(h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, `${seatName(result, node.seat)} ${SPOT_LABELS[node.spot] || node.spot}`), h('th', null, 'model'), h('th', null, 'plays'), h('th', null, 'equil.'))),
        h('tbody', null, Object.keys(node.frequencies || {}).map((g) => h('tr', null, h('td', null, g),
          h('td', null, fmt.pct1(node.targets?.[g]?.value), ' ', evidenceBadge(node.targets?.[g])),
          h('td', null, fmt.pct1(node.frequencies[g])), h('td', { class: 'faint' }, fmt.pct1(node.equilibrium?.[g])))))));
      parts.push(h('p', { class: 'small faint' }, `From the model's ${node.model_position}, ${SPOT_LABELS[node.model_spot] || node.model_spot}.`));
      const c = node.correction;
      if (c) {
        const s = c.situation || {};
        const ctx = `${s.raiser} raised to ${fmt.num(s.faced_bb, 1)}bb (${fmt.num(s.faced_pct, 0)}% of ${fmt.num(s.effective_bb, 1)}bb effective)`;
        const cell = c.cell ? [c.cell.raiser, c.cell.size, c.cell.stack].filter((x) => x && x !== '*').join(' ') : '';
        const before = Object.entries(c.before || {}).map(([a, v]) => `${a} ${fmt.pct1(v)}`).join(', ');
        parts.push(h('p', { class: 'small' + (c.applied ? '' : ' faint') }, c.applied ? h('b', null, c.note || 'Corrected for this raise') : c.note, ': ', ctx,
          cell ? `, cell ${cell} ` : ' ', c.cell ? evidenceBadge({ value: 1, evidence: c.evidence, n: c.n }) : null,
          c.hands?.groups?.length ? `, by hand (${c.hands.groups.length} groups)` : '',
          c.applied && before ? h('span', { class: 'faint' }, `, before: ${before}`) : null));
      }
    }
  }
  const r = m.trust_readout;
  if (isPaused('playerModels')) {
    parts.push(seatModelsNote(result, opts.takeOff));
  } else if (r && opts.sweep) {
    parts.push(trustPanel({ hero: r.hero, level: r.trust, points: opts.points?.length ? opts.points : [r], on: true, unit: opts.unit }, opts.sweep));
  } else if (m.hero && opts.sweep) {
    parts.push(h('p', { class: 'small faint' }, 'Turn on Trust the read in the setup to weigh the models against safety.'));
  }
  return h('div', { class: 'sec md-panel' }, parts);
}

// ---------- postflop: play as model ----------

/** Puts a model on a player of the open spot, or takes it off (`args.off`), and solves again. `opts` as for playAsModelSection. */
async function playAsModel(opts, args) {
  try {
    const r = await opts.runJobFn('postflop_play_as_model', args);
    const short = r?.model?.never_folds;
    if (short) toast(`${short.decisions} decision${short.decisions === 1 ? '' : 's'} fold${short.decisions === 1 ? 's' : ''} less than the model's number: ${short.why}`);
    if (r?.model?.over_100) toast(r.model.over_100);
    if (r) { toast(args.off ? 'Model off' : `${r.model.player} plays as ${r.model.model}: ${r.model.decisions} decisions locked`); opts.onDone?.(r); }
  } catch (e) { toast(e, 'error'); }
}

/** While player models are paused: the note of an open postflop spot with a model on it, else null. `opts` as for playAsModelSection. */
export function playedModelNote(opts) {
  const on = opts.model();
  if (!isPaused('playerModels') || !on) return null;
  const takeOff = () => { if (!opts.busy()) playAsModel(opts, { handle: opts.handle(), off: true }); };
  return modelOnNote(`${on.player} plays as ${on.model || 'a player model'}`, opts.toStudy() ? null : takeOff);
}

/**
 * The postflop page's Play as model box. opts = { handle(), model() the one that is on ({ player, model }), toStudy() whether
 * the file has the strategies only, so that nothing can be taken off, seats: {oop, ip} labels, busy(),
 * onDone(result), runJobFn }. Paused: null (playedModelNote says what is on).
 */
export function playAsModelSection(opts) {
  if (isPaused('playerModels')) return null;
  const pref = { model: '', player: 'ip', aggressor: 'ip', ...store.get('postflop.playAsModel', {}) };
  const body = h('div', { class: 'sec md-play' });
  pref.more ??= {};
  const adv = pageAdvanced({ id: 'asmodel', settings: AS_MODEL_SETTINGS, more: pref.more, save: () => store.set('postflop.playAsModel', pref) });
  listModels().then(draw).catch(() => draw([]));
  function draw(models) {
    const save = () => store.set('postflop.playAsModel', pref);
    const msel = select([['', 'Choose a model'], ...models.map((m) => [m.name, m.name])], pref.model, (v) => { pref.model = v; save(); }, { label: 'Model' });
    const who = select([['oop', `OOP${opts.seats?.oop ? ` (${opts.seats.oop})` : ''}`], ['ip', `IP${opts.seats?.ip ? ` (${opts.seats.ip})` : ''}`]], pref.player, (v) => { pref.player = v; save(); }, { label: 'Player' });
    const agg = select([['ip', 'IP raised preflop'], ['oop', 'OOP raised preflop'], ['none', 'No raiser']], pref.aggressor, (v) => { pref.aggressor = v; save(); }, { label: 'Preflop raiser' });
    clear(body,
      h('div', { class: 'sec-t' }, 'Play as model', manageLink()),
      h('p', { class: 'small muted' }, 'Lock a model\'s postflop tendencies onto every decision of one player, then solve again. It shows as the first lock chip; click it for trust the read.'),
      h('div', { class: 'grid2' }, field('Model', msel), field('Plays as', who)),
      field('Preflop raiser', agg, 'their first bet is a c-bet, the other\'s a lead'),
      adv.el,
      h('div', { class: 'row' },
        button('Lock and solve', () => apply(false), { kind: 'sm primary', disabled: !opts.handle() }),
        button('Off', () => apply(true), { kind: 'sm ghost' })));
  }
  async function apply(off) {
    const handle = opts.handle();
    if (!handle || opts.busy?.()) return;
    if (!off && !pref.model) { toast('Choose a model', 'error'); return; }
    let args = { handle, off: true };
    try { if (!off) args = adv.send({ handle, model: pref.model, player: pref.player, aggressor: pref.aggressor }); } catch (e) { toast(e, 'error'); return; }
    await playAsModel(opts, args);
  }
  return body;
}
