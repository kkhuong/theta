// theta app: the Auto sizes screen (Sims > Postflop > Auto sizes), the front end of `postflop_auto_sizing`. The spot is the
// Postflop page's saved form. A settings bar (preset, streets, progress, Run), a left column (size menu, max sizes,
// dropped sizes) and on the right the stat strip, the chosen sizes table and EV by player. Numbers and short labels only;
// definitions are tooltips. The model (request, table building) is autosizingmodel.js.

import { h, clear, store, kv, runJob, progressBar, toast } from './ui.js';
import { setCrumbs, setStatus } from './main.js';
import { limitArgs } from './postflopform.js';
import {
  PRESETS, BET_MENU, RAISE_MENU, THETA_BETS, THETA_RAISES, STREETS, streetLabel, boardStreet, defaultState, cleanState, requestOf, buildResult,
} from './autosizingmodel.js';

const STATE_KEY = 'autosizing.state';

export function autoSizingPage() {
  const form = store.get('postflop.form', null) || {};
  let state = cleanState(store.get(STATE_KEY, null), form.board);
  let job = null;
  let result = null;
  let ran = null; // the form facts at the time of the run
  const first = STREETS.indexOf(boardStreet(form.board));
  const pos = { oop: form.oopPos || 'OOP', ip: form.ipPos || 'IP' };
  const save = () => store.set(STATE_KEY, state);

  setCrumbs(['Postflop', '#/postflop'], ['Auto sizes']);

  // ---------- settings bar ----------
  const preset = h('select', { 'aria-label': 'Preset' }, PRESETS.map((p) => h('option', { value: p.id }, p.label)));
  preset.value = state.preset;
  preset.addEventListener('change', () => {
    state.preset = preset.value;
    state.custom = preset.value === 'custom';
    save();
    drawMenu();
  });
  const streetBoxes = STREETS.map((s, i) => {
    const cb = h('input', { type: 'checkbox', checked: state.streets.includes(s), disabled: i < first });
    cb.addEventListener('change', () => {
      state.streets = STREETS.filter((x, j) => (j === i ? cb.checked : state.streets.includes(x)));
      if (!state.streets.length) { state.streets = [s]; cb.checked = true; }
      save();
    });
    return h('label', { class: 'as-check' }, cb, streetLabel(s));
  });
  const pb = progressBar();
  pb.el.hidden = true;
  const runBtn = h('button', { type: 'button', class: 'btn primary' }, 'Run');
  const err = h('p', { class: 'err small', hidden: true });
  const bar = h('div', { class: 'as-bar panel-box' },
    preset, h('span', { class: 'small muted' }, 'Streets'), ...streetBoxes, h('span', { class: 'as-grow' }), pb.el, runBtn);

  // ---------- left column ----------
  const menuBody = h('div', { class: 'as-body' });
  const maxBody = h('div', { class: 'as-body' });
  const dropBody = h('div', { class: 'as-body as-drop' });

  const chip = (label, on, tip, onclick) => {
    const b = h('button', { type: 'button', class: `as-chip${on ? ' on' : ''}${tip ? ' dim' : ''}`, 'aria-pressed': String(on), title: tip }, label);
    b.addEventListener('click', onclick);
    return b;
  };
  function toCustom() {
    if (state.custom) return;
    state.custom = true;
    state.preset = 'custom';
    preset.value = 'custom';
  }
  /** The sizes the chips show: the custom menu, a preset's own last run, Theta's own list; another preset's is known only after its run. */
  function menuNow() {
    if (state.custom) return { bets: state.bets, raises: state.raises };
    if (result?.preset === state.preset) return { bets: BET_MENU.filter((x) => result.menu.bets.includes(`b${x}`)), raises: RAISE_MENU.filter((x) => result.menu.raises.includes(`r${x}`)) };
    return state.preset === 'theta' ? { bets: THETA_BETS, raises: THETA_RAISES } : null;
  }
  function drawMenu() {
    const dim = !state.custom;
    const now = menuNow();
    const tip = !dim ? null : now ? 'The preset\'s menu. Click to edit as a custom menu.' : 'The preset\'s sizes show after a run. Click to start a custom menu.';
    const row = (title, key, menu, letter) => [
      h('div', { class: 'small muted' }, title),
      h('div', { class: 'as-chips' }, menu.map((v) => chip(`${letter}${v}`, !!now?.[key].includes(v), tip, () => {
        if (dim) { state.bets = [...(now?.bets || [])]; state.raises = [...(now?.raises || [])]; toCustom(); }
        const i = state[key].indexOf(v);
        if (i >= 0) state[key].splice(i, 1); else { state[key].push(v); state[key].sort((a, b) => a - b); }
        save();
        drawMenu();
      }))),
    ];
    clear(menuBody, row('Bets', 'bets', BET_MENU, 'b'), row('Raises', 'raises', RAISE_MENU, 'r'));
  }
  function drawMax() {
    const cell = (street, key) => {
      const i = STREETS.indexOf(street);
      const single = state.single.includes(street);
      const inp = h('input', { type: 'number', min: 1, max: 3, step: 1, value: single ? 1 : state[key], disabled: i < first || !state.streets.includes(street) || single, 'aria-label': `${streetLabel(street)} ${key === 'maxBets' ? 'bets' : 'raises'}` });
      inp.addEventListener('change', () => { state[key] = Math.min(3, Math.max(1, Math.round(Number(inp.value)) || 1)); save(); drawMax(); });
      return inp;
    };
    const tip = 'Single size: Theta keeps exactly one size for each decision on this street (plus all-in) and picks which one.\nSimpler to play, costs a little EV.';
    const head = [h('span'), h('span', { class: 'as-h', title: 'Most bet sizes kept at one decision, all-in not counted. One value for every street.' }, 'Bet'),
      h('span', { class: 'as-h', title: 'Most first-raise sizes kept at one decision, all-in not counted. One value for every street. Re-raises are all-in only.' }, 'Raise'),
      h('span', { class: 'as-h as-tip', title: tip }, 'Single')];
    const rows = STREETS.flatMap((s) => {
      const sw = h('button', { type: 'button', class: `as-sw${state.single.includes(s) ? ' on' : ''}`, role: 'switch', 'aria-checked': String(state.single.includes(s)), 'aria-label': `${streetLabel(s)} single size`, title: tip });
      sw.addEventListener('click', () => { state.single = state.single.includes(s) ? state.single.filter((x) => x !== s) : [...state.single, s]; save(); drawMax(); });
      return [h('span', null, streetLabel(s)), cell(s, 'maxBets'), cell(s, 'maxRaises'), sw];
    });
    clear(maxBody, h('div', { class: 'as-mx' }, head, rows));
  }
  function drawDropped() {
    const d = result?.built.dropped || [];
    clear(dropBody, d.length ? d.map((g) => h('details', null,
      h('summary', null, g.title, ' ', h('span', { class: 'tag' }, String(g.sizes.length))),
      h('table', null, h('tbody', null, g.sizes.map((s) => h('tr', { title: s.why || null }, h('td', { class: 'mono' }, s.text), h('td', { class: 'num' }, s.evLost))))))) : null);
  }

  const panel = (title, tip, body, extra) => h('section', { class: 'panel-box' },
    h('header', null, h('h3', null, title), h('span', { class: 'as-grow' }), tip ? h('span', { class: 'small faint', title: tip.tip }, tip.text) : null, extra || null), body);
  const menuPanel = panel('Menu', { text: '+ All-in', tip: 'All-in is always kept beside the chosen sizes' }, menuBody);
  const maxPanel = panel('Max sizes', { text: 'per decision', tip: 'Most sizes Theta may keep at one decision, all-in not counted' }, maxBody);
  const dropPanel = panel('Dropped sizes', { text: 'EV lost', tip: 'EV the player loses when the size is removed (nodelocked, opponent best-responds)' }, dropBody);
  dropPanel.hidden = true;
  const left = h('div', { class: 'as-col' }, menuPanel, maxPanel, dropPanel);

  // ---------- right column ----------
  const strip = h('div', { class: 'as-strip' });
  const chosenHead = h('span', { class: 'kv-row small' });
  const chosenBody = h('div', { class: 'as-body flush' });
  const playersBody = h('div', { class: 'as-body flush' });
  const chosenPanel = panel('Chosen sizes', null, chosenBody, chosenHead);
  const playersPanel = panel('EV by player', null, playersBody);
  const right = h('div', { class: 'as-col as-right' }, strip, chosenPanel, playersPanel); // cells the answer cannot fill are left out; docs/USAGE.md lists them
  right.hidden = true;
  const empty = h('p', { class: 'muted as-empty' }, 'Run to choose sizes for this spot.');

  function drawResult() {
    const r = result.built;
    clear(strip, r.strip.map((s) => h('div', { class: 'as-stat', title: s.tip }, h('b', null, s.value), h('span', null, s.label))),
      r.handle ? h('button', { type: 'button', class: 'btn as-open', title: 'The simplified solve on the Sims screen', onclick: () => openSolve(r.handle) }, 'Open solve') : null);
    clear(chosenHead, kv(r.facts));
    const th = (t, tip, cls) => h('th', { class: cls || null, title: tip || null }, t);
    clear(chosenBody, h('table', { class: 'as-table' },
      h('thead', null, h('tr', null, th('Street'), th('Decision'), th('Sizes', 'Size and how often it is used'), th('Range', 'How the range splits: sizes most aggressive first'),
        th('EV lost', 'EV the player loses when the dropped sizes are removed (nodelocked, opponent best-responds)', 'num'), th('% of pot', null, 'num'))),
      h('tbody', null, r.rows.map((row) => {
        const rowEl = h('tr', { class: row.first ? 'as-first' : null },
          row.first ? h('td', { rowspan: String(r.rows.filter((x) => x.street === row.street).length) }, row.streetText) : null,
          h('td', null, row.decision),
          h('td', null, row.sizes.map((s) => h('span', { class: 'as-sz', style: { background: s.color, color: s.ink }, title: 'Share of the range taking this size' }, s.text, s.useText ? [' ', h('em', null, s.useText)] : null))),
          h('td', null, row.sizes.every((s) => s.use == null) ? null : h('div', { class: 'as-rb', title: row.restText || null },
            row.bar.map((b) => h('i', { style: { width: `${b.width}%`, background: b.color }, title: b.label })))),
          h('td', { class: 'num' }, row.evLost || ''), h('td', { class: 'num' }, row.evLostPot || ''));
        return rowEl;
      }))));
    clear(playersBody, h('table', { class: 'as-table' },
      h('thead', null, h('tr', null, th('Player'), th('EV, full menu', null, 'num'), th('EV, chosen', null, 'num'), th('EV lost', null, 'num'), th('% of pot', null, 'num'))),
      h('tbody', null, r.players.map((p) => h('tr', null, h('td', null, p.player), h('td', { class: 'num' }, p.full || ''), h('td', { class: 'num' }, p.chosen || ''), h('td', { class: 'num' }, p.lost || ''), h('td', { class: 'num' }, p.lostPot || ''))))));
    dropPanel.hidden = !r.dropped.length;
    drawDropped();
    drawMenu();
  }

  /** The simplified solve in the Postflop page's Sims screen. */
  function openSolve(handle) {
    store.set('postflop.handle', handle);
    store.set('postflop.solvedArgs', null);
    store.set('postflop.solvedSpot', { oop: pos.oop, ip: pos.ip, model: 'chip', pot: Number(ran?.pot), stack: Number(ran?.stack), board: ran?.board });
    store.set('postflop.simView', true);
    store.set('postflop.simPath', 'r:0');
    location.hash = '#/postflop';
  }

  // ---------- run ----------
  function stop() { job?.cancel(); }
  async function run() {
    err.hidden = true;
    let req;
    try { req = requestOf(form, state, limitArgs(form)); } catch (e) { err.textContent = e.message; err.hidden = false; return; }
    const started = Date.now();
    const askedPreset = req.preset ? state.preset : null; // the settings can change while it runs
    runBtn.textContent = 'Stop';
    pb.el.hidden = false;
    pb.set(null, '0 s');
    setStatus('Auto sizes running');
    const tick = setInterval(() => pb.set(null, `${Math.round((Date.now() - started) / 1000)} s`), 1000);
    job = runJob('postflop_auto_sizing', req, null);
    try {
      const r = await job.promise;
      ran = { board: req.spot.board, pot: req.spot.pot, stack: req.spot.stack };
      result = { raw: r, built: buildResult(r, { pos, board: req.spot.board, pot: req.spot.pot, stack: req.spot.stack }), preset: askedPreset };
      result.menu = result.built.menu;
      empty.hidden = true;
      right.hidden = false;
      drawResult();
    } catch (e) {
      if (!job.cancelled) { err.textContent = e.message; err.hidden = false; } else toast('Stopped');
    } finally {
      clearInterval(tick);
      pb.el.hidden = true;
      runBtn.textContent = 'Run';
      setStatus();
      job = null;
    }
  }
  runBtn.addEventListener('click', () => (job ? stop() : run()));

  drawMenu();
  drawMax();
  const note = form.board ? null : h('p', { class: 'muted as-empty' }, 'Set up a spot on the Postflop page first.');
  const el = h('div', { class: 'as-page' }, bar, err, h('div', { class: 'as-wrap' }, left, h('div', { class: 'as-col' }, right, empty, note)));
  return { el, dispose: () => { job?.cancel(); setStatus(); } };
}
