// theta app: the Auto sizes screen (Sims > Postflop > Auto sizes), the front end of `postflop_auto_sizing`. The spot is the
// Postflop page's saved form. A settings bar (preset, streets, progress, Run), a left column (size menu, max sizes,
// dropped sizes) and on the right the stat strip, the chosen sizes table, the first decisions (how the range splits with
// the full menu and with the chosen sizes) and EV, EQ and EQR by player. Numbers and short labels only; definitions are
// tooltips. The model (request, table building) is autosizingmodel.js.

import { pageAdvanced } from './pageadvanced.js';
import { AUTO_SIZE_SETTINGS } from './pagesettings.js';
import { h, clear, num, store, kv, runJob, progressBar, toast, showProblem } from './ui.js';
import { argumentsOf } from './refusals.js';
import { setCrumbs, setStatus } from './main.js';
import { blindOf, keptAnte } from './amounts.js';
import { asksAnte } from './payouts.js';
import { limitArgs, foldArgs, bunchingLabel } from './postflopform.js';
import { askFolds } from './bunchingform.js';
import { pct } from './simsmodel.js';
import {
  PRESETS, BET_MENU, RAISE_MENU, menuOf, chipsOf, STREETS, streetLabel, boardStreet, cleanState, requestOf, unusedSettings, buildResult, progressOf, spotFacts,
} from './autosizingmodel.js';

const STATE_KEY = 'autosizing.state';

export function autoSizingPage() {
  const form = keptAnte(store.get('postflop.form', null) || {});
  let state = cleanState(store.get(STATE_KEY, null), form.board);
  let job = null;
  let gone = false; // the page was left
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

  state.more ??= {};
  const adv = pageAdvanced({ id: 'autosizes', settings: AUTO_SIZE_SETTINGS, more: state.more, save: () => save() });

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
  const extra = { bets: [], raises: [] }; // sizes without a fixed chip seen on this page: switched off, they stay on offer
  function drawMenu() {
    const dim = !state.custom;
    const now = menuOf(state, result);
    const tip = !dim ? null : now ? 'The preset\'s menu. Click to edit as a custom menu.' : 'The preset\'s sizes show after a run. Click to start a custom menu.';
    const row = (title, key, menu, letter) => [
      h('div', { class: 'small muted' }, title),
      h('div', { class: 'as-chips' }, (extra[key] = chipsOf(extra[key], now?.[key]), chipsOf(menu, extra[key])).map((v) => chip(`${letter}${v}`, !!now?.[key].includes(v), tip, () => {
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
      const inp = num(single ? 1 : state[key], { needs: true, int: true, min: 1, max: 3, step: 1, disabled: i < first || !state.streets.includes(street) || single, label: `${streetLabel(street)} ${key === 'maxBets' ? 'bets' : 'raises'}` });
      inp.addEventListener('change', () => { state[key] = Number(inp.value); save(); drawMax(); });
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
  const left = h('div', { class: 'as-col' }, menuPanel, maxPanel, adv.el, dropPanel);

  // ---------- right column ----------
  const strip = h('div', { class: 'as-strip' });
  const chosenHead = h('span', { class: 'kv-row small' });
  const chosenBody = h('div', { class: 'as-body flush' });
  const playersBody = h('div', { class: 'as-body flush' });
  const decisionsBody = h('div', { class: 'as-body flush' });
  const chosenPanel = panel('Chosen sizes', null, chosenBody, chosenHead);
  const decisionsPanel = panel('First decisions', { text: '% of the time', tip: 'How often each action is taken by the range of the player to act' }, decisionsBody);
  const playersPanel = panel('EV, EQ, EQR', null, playersBody);
  const right = h('div', { class: 'as-col as-right' }, strip, chosenPanel, decisionsPanel, playersPanel);
  right.hidden = true;
  // Before a run: the spot it would solve, or the way to one.
  const empty = h('section', { class: 'panel-box as-spot' }, form.board
    ? kv([['Players', `${pos.oop} vs ${pos.ip}`], ...spotFacts({ board: form.board, pot: form.pot / blindOf(form), stack: form.stack / blindOf(form) })])
    : [h('span', { class: 'muted' }, 'No spot'), h('a', { class: 'btn', href: '#/postflop' }, 'Set up a spot')]);
  const unused = form.board ? unusedSettings(form) : [];
  if (unused.length) empty.append(h('p', { class: 'small muted' }, `Not used here, from the Postflop form's Advanced settings: ${unused.join(', ')}.`));
  runBtn.disabled = !form.board;

  function drawResult() {
    const r = result.built;
    clear(strip, r.strip.map((s) => h('div', { class: 'as-stat', title: s.tip }, h('b', null, s.value), h('span', null, s.label))),
      r.handle ? h('button', { type: 'button', class: 'btn as-open', title: 'The simplified solve on the Sims screen', onclick: () => openSolve(r.handle) }, 'Open solve') : null);
    const bunch = bunchingLabel({ run: { bunching: result.raw.bunching } });
    clear(chosenHead, kv(r.facts), bunch ? h('span', { class: 'pill', title: bunch.tip }, bunch.label) : null);
    const th = (t, tip, cls, span) => h('th', { class: cls || null, title: tip || null, colspan: span || null }, t);
    // A number cell; `l` names it on a phone, where a row is a small card.
    const td = (l, text, cls = 'num') => h('td', { class: text ? cls : `${cls} none`, 'data-l': l }, text || '');
    const chipOf = (s, text) => h('span', { class: 'as-sz', style: { background: s.color, color: s.ink }, title: s.useText }, s.text, text ? [' ', h('em', null, text)] : null);
    const barOf = (parts) => h('div', { class: 'as-rb' }, parts.filter((b) => b.width > 0).map((b) => h('i', { style: { width: `${b.width}%`, background: b.color }, title: `${b.label} ${b.useText}` })));
    clear(chosenBody, h('table', { class: 'as-table' },
      h('thead', null, h('tr', null, th('Street'), th('Decision'), th('Actions', 'Each action and how often it is taken'), th('Range', 'How the range splits, most aggressive first'),
        th('EV lost', 'EV the player loses when the dropped sizes are removed (nodelocked, opponent best-responds)', 'num'), th('% of pot', null, 'num'))),
      h('tbody', null, r.rows.map((row) => h('tr', { class: row.first ? 'as-first' : null },
        row.first ? h('td', { rowspan: String(r.rows.filter((x) => x.street === row.street).length), class: 'as-street' }, row.streetText) : null,
        h('td', { class: 'as-what' }, row.decision),
        h('td', { class: 'as-wide' }, h('div', { class: 'as-szs' }, [...row.sizes, ...row.passive].map((s) => chipOf(s, s.useText)))),
        h('td', { class: 'as-wide' }, row.bar.length ? barOf(row.bar) : null),
        td('EV lost', row.evLost), td('% of pot', row.evLostPot))))));
    clear(decisionsBody, h('table', { class: 'as-table' },
      h('thead', null, h('tr', null, th('Decision'), th('Menu'), th('Actions'))),
      h('tbody', null, r.decisions.map((d) => d.menus.map((m, i) => h('tr', { class: i ? null : 'as-first' },
        i ? null : h('td', { rowspan: '2', class: 'as-what' }, d.title),
        h('td', { class: 'as-menu' }, m.name),
        h('td', { class: 'as-wide' }, m.actions.length
          ? [barOf(m.actions.map((a) => ({ ...a, label: a.text }))), h('div', { class: 'as-szs' }, m.actions.map((a) => chipOf(a, pct(a.use))))]
          : h('span', { class: 'muted', title: 'No hands get here' }, 'No hands'))))))));
    const line = (first, p, span) => h('tr', { class: first ? 'as-first' : null },
      first ? h('td', { rowspan: String(span), class: 'as-what' }, first) : null, h('td', { class: 'as-menu' }, p.player),
      td('EV, full menu', p.full || p.evFull), td('EV, chosen', p.chosen || p.ev), td('EQ, full menu', p.eqFull), td('EQ, chosen', p.eq),
      td('EQR, full menu', p.eqrFull), td('EQR, chosen', p.eqr), td('EV lost', p.lost), td('% of pot', p.lostPot));
    const [full, chosen] = [() => th('Full', 'With the full menu', 'num'), () => th('Chosen', 'With the chosen sizes', 'num')];
    clear(playersBody, h('table', { class: 'as-table as-values' },
      h('thead', null,
        h('tr', null, th(''), th(''), th('EV', 'Share of the pot the range wins, in bb', 'grp', 2), th('EQ', 'Equity against the opponent\'s range', 'grp', 2),
          th('EQR', 'Equity realisation: EV over EQ x pot', 'grp', 2), th('EV lost', 'EV with the full menu minus EV with the chosen sizes', 'grp', 2)),
        h('tr', null, th('Decision'), th('Player'), full(), chosen(), full(), chosen(), full(), chosen(), th('bb', null, 'num'), th('% of pot', null, 'num'))),
      h('tbody', null, r.players.map((p, i) => line(i ? null : r.decisions[0]?.title || 'First decision', p, 2)),
        r.after.map((a) => a.players.map((p, i) => line(i ? null : a.title, p, 2))))));
    dropPanel.hidden = !r.dropped.length;
    drawDropped();
    drawMenu();
  }

  /** The simplified solve in the Postflop page's Sims screen. */
  function openSolve(handle) {
    store.set('postflop.handle', handle);
    store.set('postflop.solvedArgs', null);
    store.set('postflop.solvedSpot', { oop: pos.oop, ip: pos.ip, big_blind: ran?.big_blind, model: 'chip', pot: Number(ran?.pot), stack: Number(ran?.stack), board: ran?.board });
    store.set('postflop.simView', true);
    store.set('postflop.simPath', 'r:0');
    location.hash = '#/postflop';
  }

  // ---------- run ----------
  function stop() { job?.cancel(); }
  async function run() {
    err.hidden = true;
    // Who folded, asked where the form's positions cannot say it.
    const before = JSON.stringify([form.oopPos, form.ipPos, form.bunching]);
    if (form.board && !await askFolds(form)) return;
    if (JSON.stringify([form.oopPos, form.ipPos, form.bunching]) !== before) store.set('postflop.form', form);
    let req;
    try {
      try { asksAnte(form); } catch (e) { e.fix = 'Choose it on the Postflop page, None for none.'; throw e; } // (the form is there)
      req = argumentsOf(err, () => adv.send(requestOf(form, state, { ...limitArgs(form), ...foldArgs(form) })));
    } catch (e) { showProblem(err, e); return; }
    const started = Date.now();
    const askedPreset = req.preset ? state.preset : null; // the settings can change while it runs
    runBtn.textContent = 'Stop';
    pb.el.hidden = false;
    pb.set(null, 'Starting');
    setStatus('Auto sizes running');
    let last = null;
    const show = () => { const p = progressOf(last, (Date.now() - started) / 1000); pb.set(p.fraction, p.label); pb.el.title = last?.status || ''; };
    const tick = setInterval(show, 1000);
    job = runJob('postflop_auto_sizing', req, (p) => { last = p; show(); });
    try {
      const r = await job.promise;
      ran = req.spot;
      // (The figures are in big blinds, as the answer's.)
      const big = ran.big_blind;
      result = { raw: r, built: buildResult(r, { pos, maxBet: ran.caps?.max_bet / big, board: ran.board, pot: ran.pot / big, stack: ran.stack / big }), preset: askedPreset };
      result.menu = result.built.menu;
      empty.hidden = true;
      right.hidden = false;
      drawResult();
    } catch (e) {
      if (!job.cancelled) { showProblem(err, e); } else if (!gone) toast('Stopped');
    } finally {
      clearInterval(tick);
      pb.el.hidden = true;
      runBtn.textContent = 'Run';
      if (!gone) setStatus(); // the status line belongs to the next page once this one is left
      job = null;
    }
  }
  runBtn.addEventListener('click', () => (job ? stop() : run()));

  drawMenu();
  drawMax();
  const el = h('div', { class: 'as-page' }, bar, err, h('div', { class: 'as-wrap' }, left, h('div', { class: 'as-col as-main' }, right, empty)));
  return { el, dispose: () => { gone = true; job?.cancel(); setStatus(); } };
}
