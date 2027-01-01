// theta app: Play vs theta (operations play_structures, play_new, play_act, play_state, play_review, play_end).
// A heads-up no-limit hold'em table against theta: the new-match form (a cash-style session, or a match with
// rising blinds: presets, your own levels, up by time / by hands / fixed), the table (seat map, bets toward the
// centre, the pot above the board, the level strip, theta's tank ring), the action panel (size chips, slider,
// field, bet button, check / call / fold, bb or chips) and the side panel: Review (theta's strategy and EVs at
// each of your decisions, on the range grid; an unsettled solve is shown, not graded), History and Session.
// Study and sparring only. Keys on your move: F fold, C check / call, A all-in size, 1-5 a size chip, B the size
// field, Enter bet; N or Space the next hand; P pause a match. The model (no DOM) is playmodel.js.

import { qualityNote } from './qualitynote.js';
import { TOO_CLOSE } from './qualitymodel.js';
import { pageAdvanced } from './pageadvanced.js';
import { PLAY_SETTINGS } from './pagesettings.js';
import { h, clear, button, toast, store, segmented, copyText, dialog, kv as kvRow, problemEl } from './ui.js';
import { decorate } from './actions.js';
import { run } from './api.js';
import * as M from './playmodel.js';
import { bird } from './brand.js';

const SUIT = { s: ['♠', '#1F1F1F'], h: ['♥', '#C8102E'], d: ['♦', '#0057B8'], c: ['♣', '#00843D'] };
const RANKS = 'AKQJT98765432';
const CLASSES = [];
for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) CLASSES.push(i === j ? RANKS[i] + RANKS[i] : i < j ? `${RANKS[i]}${RANKS[j]}s` : `${RANKS[j]}${RANKS[i]}o`);
const SVG = 'http://www.w3.org/2000/svg';
const TIMES = [[1000, '1s'], [3000, '3s'], [6000, '6s'], [10000, '10s']];
const ANTES = [['none', 'No ante'], ['online', 'Online'], ['live', 'Live (BB ante)'], ['custom', 'Custom']];
const STRUCTS = [['turbo', 'HU turbo'], ['hyper', 'HU hyper'], ['live', 'Live (BB ante)'], ['custom', 'Custom']];
const CUSTOM_DEFAULT = {
  stack: 10000, pace: 'time', every: 10,
  levels: [[50, 100], [75, 150], [100, 200], [150, 300], [200, 400], [250, 500], [300, 600], [400, 800], [500, 1000], [600, 1200]].map(([sb, bb]) => ({ sb, bb, ante: bb, ante_type: 'bb' })),
};

/** A face-up card: rank over suit on the suit's colour (four-colour deck). */
function card(c, size = 'm') {
  const [glyph, col] = SUIT[c[1]] || ['?', '#555'];
  return h('span', { class: `pl-card pl-card-${size}`, 'aria-label': c, style: { background: col } }, h('span', null, c[0] === 'T' ? '10' : c[0]), h('span', { class: 'pl-suit' }, glyph));
}
const cardBack = (size = 's') => h('span', { class: `pl-card pl-back pl-card-${size}`, 'aria-label': 'hidden card' });

export function playPage() {
  let state = null; // the last view from the server
  let busy = false;
  let thinkingSince = 0; // performance.now() when theta started to think (0: not thinking)
  let pending = null; // your move while theta answers: { to_bb } for a bet, {} otherwise
  let unit = store.get('play.unit', 'bb');
  let tab = store.get('play.tab', 'review');
  let reviewHand = null;
  let selDecision = null;
  let sheet = false; // phone: the side panel open over the table
  let levelSync = null; // { ms, at }: the level clock at the last answer
  let presets = null; // play_structures
  const reviews = new Map(); // hand -> play_review
  let disposed = false;

  const barEl = h('div', { class: 'pl-bar' });
  const leftEl = h('div', { class: 'pl-left' });
  const sideEl = h('aside', { class: 'pl-side', 'aria-label': 'Review, history and session' });
  const mainEl = h('div', { class: 'pl-main' }, leftEl, sideEl);
  const wrap = h('div', { class: 'pl-wrap' }, barEl, mainEl);
  const el = h('div', { class: 'page pl-page' }, wrap);
  const big = () => state?.hand?.big_blind || 200;
  // Amounts of the hand on the table: its own big blind.
  const amt = (x, d = 2) => M.amount(x, unit, big(), d);
  /** The big blind of a reviewed hand: a tournament's changes, so never the current hand's (`r`: play_review's hand). */
  const bigOf = (r) => r.big_blind || big();

  // ---------- server ----------
  async function act(op, args, { theta = true } = {}) {
    if (busy) return null;
    busy = true;
    thinkingSince = theta ? performance.now() : 0;
    if (state?.hand) drawTable();
    drawActions();
    try {
      const v = await run(op, args);
      if (disposed) return v;
      if (v.session !== state?.session) reviews.clear();
      state = v;
      store.set('play.session', v.session);
      levelSync = v.tournament ? { ms: v.tournament.ms_to_next_level, at: performance.now() } : null;
      if (v.hand?.finished) { reviewHand = v.hand.number; selDecision = null; reviews.delete(v.hand.number); }
      return v;
    } catch (e) {
      toast(e, 'error');
      // The match is gone: the table would refuse every click.
      if (e.code === 'gone') { store.set('play.session', null); state = null; setTimeout(setup, 0); }
      return null;
    } finally {
      busy = false;
      thinkingSince = 0;
      pending = null;
      if (!disposed) draw();
    }
  }
  const move = (action, extra = {}) => {
    if (!state || busy) return;
    pending = { action, ...extra };
    act('play_act', { session: state.session, action, ...extra });
  };

  // ---------- the new-match form ----------
  const formDefaults = { mode: 'session', stackBb: 40, ante: 'live', anteBb: '', anteType: '', anteMode: 'from_stack', struct: 'turbo', stack: 1500, pace: 'time', every: 5, countThinking: true, levels: null, timeMs: 10000, showAll: false };
  // (A custom ante of a form kept from before 2026-12-27 is the user's only where it was the one chosen: it started at 0.125 from everyone.)
  const keptForm = store.get('play.form', {});
  const form = { ...formDefaults, ...keptForm, ...(keptForm.anteAsked || keptForm.ante === 'custom' ? {} : { anteBb: '', anteType: '' }), anteAsked: true };
  const saveForm = () => store.set('play.form', { ...form, showAll: false });
  const raw = new Map(); // custom level index -> text the user typed that does not read as blinds yet

  function presetOf(id) { return presets?.find((p) => p.id === id); }
  function loadStructure(id) {
    form.struct = id;
    raw.clear();
    if (id === 'custom') {
      const mine = store.get('play.myStructure', null) || CUSTOM_DEFAULT;
      form.levels = mine.levels.map((l) => ({ ...l }));
      form.stack = mine.stack; form.pace = mine.pace || 'time'; form.every = mine.every;
      return;
    }
    const p = presetOf(id);
    if (!p) return;
    form.levels = p.levels.map(({ sb, bb, ante, ante_type: t }) => ({ sb, bb, ante, ante_type: t }));
    form.stack = p.starting_stack;
    form.pace = p.level_hands ? 'hands' : 'time';
    form.every = p.level_hands || p.level_minutes;
  }

  async function setup() {
    state = null;
    reviews.clear();
    clear(barEl);
    barEl.hidden = true;
    clear(sideEl, h('div', { class: 'pl-empty' }, 'Results and reviews appear here once you play.'));
    sideEl.classList.add('pl-side-empty');
    if (!presets) {
      try { presets = (await run('play_structures', {})).presets; } catch (e) { presets = []; toast(e, 'error'); }
      if (disposed) return;
    }
    if (!form.levels) loadStructure(form.struct);
    drawSetup();
  }

  function seg(label, options, value, onChange, cls = '') {
    const s = segmented(options, value, onChange, { label });
    s.classList.add('pl-seg');
    return h('div', { class: `pl-fld ${cls}`.trim() }, h('span', { class: 'pl-fld-l' }, label), s);
  }

  function drawSetup() {
    form.more ??= {};
    const adv = pageAdvanced({ id: 'play', settings: PLAY_SETTINGS, more: form.more, save: () => saveForm() });
    const problem = h('div', { class: 'pl-problem', role: 'alert' });
    const deal = h('button', { type: 'button', class: 'pl-btn pl-primary pl-deal' }, 'Deal');
    const check = () => {
      const p = form.mode === 'match' ? M.matchProblem(form) : M.sessionProblem(form);
      problem.textContent = p || '';
      deal.disabled = !!p;
      return p;
    };
    deal.addEventListener('click', async () => {
      if (check()) return;
      saveForm();
      deal.disabled = true;
      deal.textContent = 'Dealing…';
      let args;
      try { args = adv.send(form.mode === 'match' ? M.matchArgs(form) : M.sessionArgs(form)); } catch (e) { drawSetup(); toast(e, 'error'); return; }
      const v = await act('play_new', args);
      if (!v) drawSetup();
    });
    const resumeId = store.get('play.session', null);
    const body = h('div', { class: 'pl-form' });
    const redraw = () => { saveForm(); drawSetup(); };

    // Session: a stack in bb and an ante preset (blinds 100/200, every hand from the same stacks).
    const sessionEl = () => {
      const stack = h('input', { type: 'text', inputmode: 'decimal', class: 'pl-input pl-w80', value: String(form.stackBb), 'aria-label': 'Stack in bb' });
      stack.addEventListener('input', () => { form.stackBb = Number(stack.value); stack.classList.toggle('bad', !!M.sessionProblem({ ...form, ante: 'none' })); check(); saveForm(); });
      const blinds = h('b', { class: 'pl-blinds' }, M.sessionBlinds(form.ante, form));
      const customEl = h('div', { class: 'pl-row pl-wrap-row', hidden: form.ante !== 'custom' });
      const anteBb = h('input', { type: 'text', inputmode: 'decimal', class: 'pl-input pl-w80', value: String(form.anteBb), 'aria-label': 'Ante in bb' });
      anteBb.addEventListener('input', () => { form.anteBb = anteBb.value.trim() === '' ? '' : Number(anteBb.value); anteBb.classList.toggle('bad', !(form.anteBb >= 0 && form.anteBb <= 1)); blinds.textContent = M.sessionBlinds(form.ante, form); check(); saveForm(); });
      customEl.append(
        h('label', { class: 'pl-fld' }, h('span', { class: 'pl-fld-l' }, 'Ante'), h('span', { class: 'pl-row' }, anteBb, h('span', null, 'bb'))),
        seg('Who posts', [['regular', 'Everyone'], ['bb', 'BB ante'], ['bb_ante_first', 'BB ante, ante first']], form.anteType, (v) => { form.anteType = v; blinds.textContent = M.sessionBlinds(form.ante, form); saveForm(); }),
        seg('Ante comes', [['from_stack', 'From the stack'], ['on_top', 'On top']], form.anteMode, (v) => { form.anteMode = v; saveForm(); }));
      return [
        h('div', { class: 'pl-row pl-wrap-row pl-end' },
          h('label', { class: 'pl-fld' }, h('span', { class: 'pl-fld-l' }, 'Stack'), h('span', { class: 'pl-row' }, stack, h('span', null, 'bb'))),
          seg('Ante', ANTES, form.ante, (v) => { form.ante = v; customEl.hidden = v !== 'custom'; blinds.textContent = M.sessionBlinds(v, form); check(); saveForm(); }),
          blinds),
        customEl,
      ];
    };

    // Match: a structure (preset or yours), the starting stack, how the blinds go up, the levels.
    const matchEl = () => {
      const p = presetOf(form.struct);
      const note = h('span', { class: 'pl-note' });
      const stackBbEl = h('b', { class: 'pl-blinds' });
      const levelsBody = h('tbody');
      const refresh = () => {
        const n = M.playedLevels(form).length;
        note.textContent = form.struct === 'custom' ? 'Your levels; edit any blinds' : `${p?.name || ''}: ${M.num(form.stack, 0)} chips, ${form.levels.length} levels, ${p?.level_hands ? `${p.level_hands}-hand` : `${M.num(p?.level_minutes, 1)}-minute`} levels`;
        const l1 = form.levels[0];
        stackBbEl.textContent = l1 && form.stack > 0 ? `= ${M.num(form.stack / l1.bb, 1)}bb at level 1` : '';
        for (const r of M.levelRows(form, { all: true })) {
          const tr = levelsBody.querySelector(`tr[data-n="${r.n}"]`);
          if (!tr) continue;
          tr.querySelector('.pl-at').textContent = r.at;
          tr.querySelector('.pl-depth').textContent = r.depth;
        }
        more.hidden = n <= 8;
        more.textContent = form.showAll ? 'Show the first 8 levels' : `Show all ${n} levels`;
        check();
      };
      const stack = h('input', { type: 'text', inputmode: 'numeric', class: 'pl-input pl-w96', value: M.num(form.stack, 0), 'aria-label': 'Starting stack in chips' });
      stack.addEventListener('input', () => {
        form.stack = Number(stack.value.replace(/,/g, ''));
        stack.classList.toggle('bad', !(form.stack > 0 && form.stack <= 32767 && Number.isInteger(form.stack)));
        saveForm(); refresh();
      });
      const every = h('input', { type: 'text', inputmode: 'decimal', class: 'pl-input pl-w56', value: String(form.every), 'aria-label': form.pace === 'hands' ? 'Hands per level' : 'Minutes per level' });
      every.addEventListener('input', () => { form.every = Number(every.value); every.classList.toggle('bad', !(form.every > 0)); saveForm(); refresh(); });
      const thinking = h('input', { type: 'checkbox', checked: form.countThinking });
      thinking.addEventListener('change', () => { form.countThinking = thinking.checked; saveForm(); });
      const custom = form.struct === 'custom';
      const rows = M.levelRows(form, { all: form.showAll });
      for (const r of rows) {
        const i = r.n - 1;
        let blindsCell;
        if (custom) {
          const inp = h('input', { type: 'text', class: 'pl-input pl-w160', value: raw.get(i) ?? r.blinds, 'aria-label': `Level ${r.n} blinds`, title: '100/200(200): BB ante\n100(25)/200(25): ante from everyone\n100/200: no ante' });
          if (raw.has(i)) inp.classList.add('bad');
          inp.addEventListener('input', () => {
            const l = M.parseBlinds(inp.value);
            inp.classList.toggle('bad', !l);
            if (l) { form.levels[i] = l; raw.delete(i); } else { raw.set(i, inp.value); }
            saveForm(); refresh();
            if (!l) { problem.textContent = `Level ${r.n}: blinds like 100/200(200)`; deal.disabled = true; }
          });
          blindsCell = h('td', null, inp);
        } else {
          blindsCell = h('td', { class: 'pl-strong' }, r.blinds);
        }
        levelsBody.append(h('tr', { 'data-n': r.n },
          h('td', { class: 'pl-muted' }, String(r.n)), blindsCell,
          h('td', { class: 'num pl-muted pl-at' }, r.at), h('td', { class: 'num pl-strong pl-depth' }, r.depth),
          custom ? h('td', { class: 'pl-x' }, form.levels.length > 1 ? h('button', { type: 'button', class: 'pl-icon-btn', 'aria-label': `Remove level ${r.n}`, title: 'Remove this level', onclick: () => { form.levels.splice(i, 1); raw.clear(); redraw(); } }, '×') : null) : null));
      }
      const more = h('button', { type: 'button', class: 'pl-btn', onclick: () => { form.showAll = !form.showAll; drawSetup(); } });
      const addLevel = () => {
        const l = form.levels[form.levels.length - 1] || { sb: 50, bb: 100, ante: 100, ante_type: 'bb' };
        const k = 1.5;
        form.levels.push({ sb: Math.round(l.sb * k), bb: Math.round(l.bb * k), ante: Math.round((l.ante || 0) * k), ante_type: l.ante_type });
        form.showAll = true;
        redraw();
      };
      const importLevels = async () => {
        const ta = h('textarea', { rows: 10, class: 'mono pl-ta', placeholder: 'sb,bb,ante,ante_type\n50,100,100,bb\n75,150,150,bb\n… or 100/200(200) per line, or JSON' });
        const ok = await dialog({ title: 'Import levels', body: ta, buttons: [['Cancel', null], ['Use these levels', true, 'primary']] });
        if (!ok) return;
        try {
          const r = M.parseLevels(ta.value);
          form.struct = 'custom';
          form.levels = r.levels;
          raw.clear();
          if (r.starting_stack) form.stack = r.starting_stack;
          if (r.level_hands) { form.pace = 'hands'; form.every = r.level_hands; } else if (r.level_minutes) { form.pace = 'time'; form.every = r.level_minutes; }
          redraw();
          toast(`${r.levels.length} levels imported`);
        } catch (e) { toast(e, 'error'); }
      };
      const saveMine = () => {
        if (M.matchProblem(form)) { toast(M.matchProblem(form), 'error'); return; }
        store.set('play.myStructure', { stack: form.stack, pace: form.pace, every: form.every, levels: form.levels });
        if (form.struct !== 'custom') { form.struct = 'custom'; redraw(); }
        toast('Saved as your structure (Custom)');
      };
      const view = [
        h('div', { class: 'pl-row pl-wrap-row pl-end' },
          seg('Structure', STRUCTS, form.struct, (v) => { loadStructure(v); redraw(); }),
          note),
        h('div', { class: 'pl-row pl-wrap-row pl-end' },
          h('label', { class: 'pl-fld' }, h('span', { class: 'pl-fld-l' }, 'Starting stack'), h('span', { class: 'pl-row' }, stack, h('span', null, 'chips'), stackBbEl)),
          seg('Blinds', M.PACES, form.pace, (v) => { form.pace = v; if (v === 'hands' && !Number.isInteger(form.every)) form.every = 10; redraw(); }),
          form.pace !== 'same' ? h('label', { class: 'pl-row pl-every' }, 'every', every, form.pace === 'hands' ? 'hands' : 'minutes') : null),
        form.pace === 'time' ? h('label', { class: 'pl-check' }, thinking, h('span', null, 'theta\'s thinking time counts toward the level clock')) : null,
        h('div', { class: 'pl-levels' }, h('table', null,
          h('thead', null, h('tr', null, h('th', null, 'Level'), h('th', null, 'Blinds'), h('th', { class: 'num' }, form.pace === 'same' ? 'Blinds' : 'Starts at'), h('th', { class: 'num' }, 'Stack'), custom ? h('th') : null)),
          levelsBody)),
        h('div', { class: 'pl-row pl-wrap-row' },
          more,
          custom ? h('button', { type: 'button', class: 'pl-btn', onclick: addLevel }, '+ Add level') : null,
          h('button', { type: 'button', class: 'pl-btn', onclick: importLevels }, 'Import CSV or JSON'),
          h('button', { type: 'button', class: 'pl-btn', onclick: saveMine }, 'Save as my structure'),
          h('span', { class: 'pl-note pl-faint' }, form.pace === 'same' ? 'Blinds stay at level 1 for the whole match' : 'After the last level the blinds stay there')),
      ];
      setTimeout(refresh, 0);
      return view;
    };

    clear(body, 
      h('div', { class: 'pl-title' }, bird('pl-bird'), h('div', null, h('h1', null, 'Play vs theta'), h('div', { class: 'pl-sub' }, 'Heads-up against theta. Every decision is reviewed after the hand.'))),
      seg('Mode', [['session', 'Session'], ['match', 'Match']], form.mode, (v) => { form.mode = v; redraw(); }),
      form.mode === 'match' ? matchEl() : sessionEl(),
      seg('theta thinks', TIMES, form.timeMs, (v) => { form.timeMs = Number(v); saveForm(); }, 'pl-times'),
      h('div', { class: 'pl-note' }, 'Per decision after the flop. theta tanks up to this long; longer is stronger.'),
      adv.el, problem,
      h('div', { class: 'pl-row' }, deal,
        resumeId ? h('button', { type: 'button', class: 'pl-btn pl-btn-l', onclick: () => act('play_state', { session: resumeId }, { theta: false }) }, 'Resume last session') : null));
    clear(leftEl, h('section', { class: 'pl-setup', 'aria-label': 'New match' }, body));
    check();
  }

  // ---------- the header bar ----------
  function drawBar() {
    barEl.hidden = false;
    const t = state.tournament;
    const s = state.stats;
    const settings = state.settings || {};
    const pills = t ? ['Match', `${M.num(t.starting_stack, 0)} chips`] : ['Session', `${M.num(settings.stack_bb, 1)}bb`];
    pills.push('chip EV', `theta tanks up to ${Math.round((settings.time_ms || 10000) / 1000)}s`);
    const units = segmented([['bb', 'bb'], ['chips', 'Chips']], unit, (v) => { unit = v; store.set('play.unit', v); draw(); }, { label: 'Amounts in' });
    units.classList.add('pl-seg', 'pl-units');
    clear(barEl,
      h('b', { class: 'pl-name' }, 'Play vs theta'),
      pills.map((x) => h('span', { class: 'pl-pill' }, x)),
      h('span', { class: 'pl-grow' }),
      h('span', { class: 'pl-stat num' }, kvRow(`${s.hands} ${s.hands === 1 ? 'hand' : 'hands'}`, M.sessionAmount(s.net_bb, s.net_chips, unit, 1))),
      units,
      h('button', { type: 'button', class: 'pl-btn pl-new', onclick: newMatch }, t ? 'New match' : 'New session'));
  }

  async function newMatch() {
    if (busy) return;
    if (state && !state.tournament?.over && state.stats.hands > 0) {
      const ok = await dialog({ title: state.tournament ? 'End this match?' : 'End this session?', body: h('p', null, 'Its hands and reviews stay in the session file.'), buttons: [['Cancel', null], ['End it', true, 'primary']] });
      if (!ok) return;
    }
    if (state) await run('play_end', { session: state.session }).catch(() => {});
    store.set('play.session', null);
    reviewHand = null; sheet = false;
    wrap.classList.remove('pl-sheet-open');
    setup();
  }

  // ---------- the table ----------
  function levelStrip() {
    const t = state.tournament;
    const hd = state.hand;
    const reviewBtn = h('button', { type: 'button', class: 'pl-btn pl-review-btn', onclick: () => openSheet('review') }, 'Review');
    if (!t) {
      return h('div', { class: 'pl-level' },
        h('span', { class: 'pl-muted' }, `Hand ${hd.number}`),
        h('span', null, h('span', { class: 'pl-muted' }, 'Blinds '), h('b', null, hd.blinds || '')),
        h('span', { class: 'pl-grow' }), reviewBtn);
    }
    const timed = t.level_length_ms != null && t.ms_to_next_level != null;
    const clockEl = h('b', { class: 'pl-clock num' });
    const barIn = h('span', { class: 'pl-prog-in' });
    const left = () => (levelSync && !t.paused ? Math.max(0, levelSync.ms - (performance.now() - levelSync.at)) : t.ms_to_next_level);
    const tick = () => {
      if (!timed) return;
      const ms = left();
      clockEl.textContent = M.clock(ms);
      barIn.style.width = `${Math.round(100 * (1 - ms / t.level_length_ms))}%`;
    };
    tick();
    clockTick = tick;
    return h('div', { class: 'pl-level' },
      h('span', { class: 'pl-muted' }, `Hand ${hd.number}`),
      h('span', null, h('span', { class: 'pl-muted' }, `Level ${t.level} `), h('b', null, t.blinds)),
      t.next_blinds ? h('span', { class: 'pl-next' }, h('span', { class: 'pl-muted' }, 'Next '), h('b', null, t.next_blinds)) : null,
      h('span', { class: 'pl-grow' }),
      timed ? h('span', { class: 'pl-timer', title: t.paused ? 'Paused' : 'Time left in this level' }, h('span', { class: 'pl-prog', 'aria-hidden': 'true' }, barIn), clockEl) : null,
      !timed && t.hands_to_next_level != null && t.next_blinds ? h('b', { class: 'pl-clock num', title: 'Hands left in this level' }, `${t.hands_to_next_level} ${t.hands_to_next_level === 1 ? 'hand' : 'hands'}`) : null,
      !t.over && timed ? h('button', { type: 'button', class: 'pl-btn pl-pause', title: 'P', onclick: () => move(t.paused ? 'resume' : 'pause') }, t.paused ? 'Resume' : 'Pause') : null,
      reviewBtn);
  }
  let clockTick = null;
  let areaObserver = null;

  function at(desk, phone, node, cls = '') {
    return h('div', { class: `pl-abs ${cls}`.trim(), style: { '--x': `${desk[0].toFixed(2)}%`, '--y': `${desk[1].toFixed(2)}%`, '--px': `${phone[0].toFixed(2)}%`, '--py': `${phone[1].toFixed(2)}%` } }, node);
  }
  function chip(text, small = false) {
    return h('span', { class: `pl-chip${small ? ' sm' : ''}` }, h('span', { class: 'pl-chip-dot', 'aria-hidden': 'true' }), text);
  }
  function ring(share) {
    // theta's tank: a ring around its seat that fills toward its thinking budget.
    const s = document.createElementNS(SVG, 'svg');
    s.setAttribute('viewBox', '0 0 100 100');
    s.setAttribute('class', 'pl-ring');
    s.setAttribute('aria-hidden', 'true');
    const c = (cls, dash) => {
      const x = document.createElementNS(SVG, 'circle');
      x.setAttribute('cx', 50); x.setAttribute('cy', 50); x.setAttribute('r', 47);
      x.setAttribute('class', cls);
      if (dash != null) { x.setAttribute('pathLength', 100); x.setAttribute('stroke-dasharray', `${dash} 100`); }
      return x;
    };
    s.append(c('pl-ring-bg'), c('pl-ring-fg', Math.round(share * 100)));
    return s;
  }

  function seatEl(who, hd) {
    const me = who === 'you';
    const thinking = !me && busy && thinkingSince > 0;
    const showCards = me ? hd.your_cards : hd.theta_cards;
    const cards = showCards ? showCards.map((c) => card(c, me ? 'l' : 'm')) : [cardBack('s'), cardBack('s')];
    let tag = M.seatTag(hd.log, who, hd.street, unit, big());
    if (me && pending) tag = pendingTag();
    const elapsed = thinking ? (performance.now() - thinkingSince) : 0;
    if (thinking) tag = `Thinking ${(elapsed / 1000).toFixed(1)}s`;
    const folded = hd.finished && hd.log.some((a) => a.who === who && a.kind === 'fold');
    return h('div', { class: `pl-seatb${me ? ' pl-heroseat' : ''}${folded ? ' pl-folded' : ''}${thinking ? ' pl-thinking' : ''}`, 'data-who': who },
      h('div', { class: 'pl-scards' }, cards),
      h('div', { class: 'pl-circle' },
        thinking ? ring(M.tankShare(elapsed, state.settings?.time_ms)) : null,
        h('div', { class: 'pl-circle-in' },
          h('span', { class: 'pl-pos' }, me ? 'You' : 'theta'),
          (() => { const x = amt(hd.stacks_bb[who]); return h('b', { class: `pl-stk num${x.length > 7 ? ' long' : ''}` }, x); })()),
        tag ? h('span', { class: 'pl-tag' }, tag) : null));
  }
  function pendingTag() {
    const p = pending;
    if (!p) return '';
    if (p.action === 'fold') return 'Folds';
    if (p.action === 'check') return 'Checks';
    if (p.action === 'call') return `Calls ${amt(state.hand.legal?.call_bb || 0)}`;
    if (p.to != null) {
      const r = state.hand.legal?.raise;
      if (r && p.to >= r.max) return `All-in ${amt(p.to / big())}`;
      return `${r?.is_bet ? 'Bets' : 'Raises'} ${amt(p.to / big())}`;
    }
    return '';
  }

  function drawTable() {
    const hd = state.hand;
    const map = M.seatMap(2); // you at 0 (bottom), theta at 1
    const ctr = [M.TABLE.cx, M.TABLE.cy];
    const pctr = [M.TABLE.pcx, M.TABLE.pcy];
    const area = h('div', { class: 'pl-area' }, h('div', { class: 'pl-felt' }));
    area.append(at([ctr[0], ctr[1] - 10.5], [pctr[0], pctr[1] - 10.5], chip(`Pot ${amt(hd.pot_bb)}`), 'pl-pot'));
    if (hd.board.length) area.append(at(ctr, pctr, h('div', { class: 'pl-board' }, hd.board.map((c) => card(c, 'b')))));
    const seats = [['you', 0, 0.58, 0.62], ['theta', 1, 0.46, 0.44]];
    for (const [who, i, t, pt] of seats) {
      area.append(at(map[i].desk, map[i].phone, seatEl(who, hd), `pl-seatpos pl-seat-${who}`));
      let bet = hd.bets_bb[who];
      if (who === 'you' && pending?.to != null) bet = pending.to / big();
      if (who === 'you' && pending?.action === 'call') bet = hd.bets_bb.you + (hd.legal?.call_bb || 0);
      if (bet > 0 && !hd.finished) area.append(at(M.toward(map[i].desk, ctr, t), M.toward(map[i].phone, pctr, pt), chip(amt(bet)), `pl-bet-${who}`));
      // The dealer button lies on the felt in front of the dealer's seat, beside the line its bets use.
      if (hd.button === who) {
        const side = (p, dx) => [p[0] + dx, p[1]];
        area.append(at(side(M.toward(map[i].desk, ctr, 0.45), 8), side(M.toward(map[i].phone, pctr, 0.42), 15),
          h('span', { class: 'pl-dbtn', title: 'Dealer button (small blind)' }, 'D'), `pl-dbtnpos pl-dbtn-${who}`));
      }
    }
    // Seats, cards and chips scale with the felt (a short window or a phone), so nothing leaves the table.
    const fit = () => { const ht = area.clientHeight; if (ht > 0) area.style.setProperty('--s', String(Math.max(0.72, Math.min(1, ht / 460)).toFixed(3))); };
    areaObserver?.disconnect();
    if (typeof ResizeObserver === 'function') { areaObserver = new ResizeObserver(fit); areaObserver.observe(area); }
    const sec = h('section', { class: 'pl-table', 'aria-label': 'Table' }, levelStrip(), area);
    const old = leftEl.querySelector('.pl-table');
    if (old) old.replaceWith(sec); else leftEl.prepend(sec);
  }

  // ---------- the action panel ----------
  let sizeCtl = null; // the bet panel's controls while it is your move
  function drawActions() {
    const old = leftEl.querySelector('.pl-actbar');
    const sec = h('section', { class: 'pl-actbar', 'aria-label': 'Your move' });
    sizeCtl = null;
    if (old) old.replaceWith(sec); else leftEl.append(sec);
    const hd = state?.hand;
    if (!hd) return;
    const t = state.tournament;
    if (busy) {
      sec.append(h('div', { class: 'pl-wait' }, h('b', null, thinkingSince ? 'theta to act' : 'Loading…')));
      return;
    }
    if (t?.over) {
      sec.append(h('div', { class: 'pl-wait' }, h('b', { class: t.winner === 'you' ? 'pl-good' : 'pl-bad' }, t.winner === 'you' ? 'You won the match' : 'theta won the match'),
        h('span', { class: 'pl-grow' }),
        h('button', { type: 'button', class: 'pl-btn pl-btn-l', onclick: () => openSheet('session') }, 'Session'),
        h('button', { type: 'button', class: 'pl-btn pl-primary', onclick: newMatch }, 'New match')));
      return;
    }
    if (t?.paused) {
      sec.append(h('div', { class: 'pl-wait' }, h('b', null, 'Paused'), h('span', { class: 'pl-grow' }),
        h('button', { type: 'button', class: 'pl-btn pl-primary', title: 'P', onclick: () => move('resume') }, 'Resume')));
      return;
    }
    if (hd.finished) {
      const r = hd.result;
      const won = r.net_bb > 1e-9; const lost = r.net_bb < -1e-9;
      sec.append(h('div', { class: 'pl-wait' },
        h('div', { class: 'pl-result' },
          h('b', { class: won ? 'pl-good' : lost ? 'pl-bad' : '' }, won ? `You won ${amt(r.net_bb)}` : lost ? `You lost ${amt(-r.net_bb)}` : 'Split pot'),
          r.allin_equity != null ? h('span', { class: 'pl-muted', title: 'Your equity when the chips went in, and its EV' }, `All-in at ${(r.allin_equity * 100).toFixed(1)}%, EV ${M.signedAmount(r.allin_ev_bb, unit, big(), 2)}`) : null),
        h('span', { class: 'pl-grow' }),
        h('button', { type: 'button', class: 'pl-btn pl-btn-l', onclick: () => { reviewHand = hd.number; selDecision = null; openSheet('review'); } }, 'Review'),
        h('button', { type: 'button', class: 'pl-btn pl-primary pl-next-hand', title: 'N', onclick: () => move('deal') }, 'Next hand')));
      return;
    }
    const l = hd.legal;
    if (!l) { sec.append(h('div', { class: 'pl-wait' }, h('b', null, 'theta to act'))); return; }
    const facing = l.call != null;
    sec.append(h('b', { class: 'pl-move-t' }, facing ? `Your move, ${amt(l.call_bb)} to call` : 'Your move'));
    const passive = [];
    if (l.check) passive.push(['Check', '', 'pl-a-call', () => move('check'), 'C']);
    if (facing) passive.push(['Call', amt(l.call_bb), 'pl-a-call', () => move('call'), 'C']);
    if (l.fold && facing) passive.push(['Fold', '', 'pl-a-fold', () => move('fold'), 'F']);
    const passiveEl = h('div', { class: 'pl-passive' }, passive.map(([t1, sub, cls, fn, key]) => h('button', { type: 'button', class: `pl-pass ${cls}`, title: key, onclick: fn }, h('span', { class: 'pl-pass-t' }, t1), sub ? h('span', { class: 'pl-pass-s' }, sub) : null)));
    const moveEl = h('div', { class: `pl-move${l.raise ? '' : ' pl-move-nobet'}` });
    if (l.raise) moveEl.append(betPanel(hd));
    moveEl.append(passiveEl);
    sec.append(moveEl);
  }

  function betPanel(hd) {
    const r = hd.legal.raise;
    const b = big();
    const chips = M.betChips(hd);
    const deco = decorate(chips.map((c) => ({ kind: c.kind === 'allin' ? 'allin' : 'raise', size: c.to })));
    chips.forEach((c, i) => { const d = deco.find((x) => x.index === i); c.color = d.color; c.ink = d.ink; });
    let to = chips.length > 1 ? chips[chips.length - 1].to : r.min; // the smallest of theta's sizes
    let typing = false;
    const chipBtns = chips.map((c, i) => {
      const btn = h('button', { type: 'button', class: 'pl-sz', title: String(i + 1), 'aria-pressed': 'false', onclick: () => set(c.to) },
        h('b', null, c.name || amt(c.to_bb)), c.name ? h('span', null, amt(c.to_bb)) : null);
      btn.dataset.to = c.to;
      return btn;
    });
    const slider = h('input', { type: 'range', min: r.min, max: r.max, step: 1, value: to, 'aria-label': 'Size' });
    const field = h('input', { type: 'text', inputmode: 'decimal', class: 'pl-size', 'aria-label': `Size in ${unit === 'bb' ? 'bb' : 'chips'}`, autocomplete: 'off' });
    const unitEl = h('span', { class: 'pl-unit' }, unit === 'bb' ? 'bb' : 'chips');
    const fieldBox = h('div', { class: 'pl-field' },
      h('button', { type: 'button', class: 'pl-step', 'aria-label': 'Smaller', onclick: () => set((Number.isFinite(to) ? to : r.min) - M.stepChips(b)) }, '−'),
      field, unitEl,
      h('button', { type: 'button', class: 'pl-step', 'aria-label': 'Bigger', onclick: () => set((Number.isFinite(to) ? to : r.min) + M.stepChips(b)) }, '+'));
    const submit = h('button', { type: 'button', class: 'pl-submit', title: 'Enter' });
    const minEl = h('span', { class: 'pl-edge' }, amt(r.min_bb));
    const maxEl = h('span', { class: 'pl-edge' }, amt(r.max_bb));
    function update() {
      const st = M.sizeState(hd, to);
      const sel = chips.find((c) => c.to === to);
      chipBtns.forEach((x) => {
        const on = sel && Number(x.dataset.to) === sel.to;
        x.setAttribute('aria-pressed', on ? 'true' : 'false');
        const c = chips.find((y) => y.to === Number(x.dataset.to));
        x.style.background = on ? c.color : '';
        x.style.borderColor = on ? c.color : '';
        x.style.color = on ? c.ink : '';
      });
      if (Number.isFinite(to)) slider.value = Math.min(r.max, Math.max(r.min, to));
      if (!typing) field.value = Number.isFinite(to) ? (unit === 'chips' ? String(to) : M.num(to / b, 2).replace(/,/g, '')) : field.value;
      fieldBox.classList.toggle('bad', !st.ok);
      minEl.classList.toggle('bad', !st.ok); maxEl.classList.toggle('bad', !st.ok);
      submit.textContent = M.submitLabel(st, unit, b);
      submit.disabled = !st.ok;
      const col = sel ? sel.color : st.allin ? chips[0]?.color : '#006FCF';
      const ink = sel ? sel.ink : st.allin ? chips[0]?.ink : '#FFFFFF';
      submit.style.background = st.ok ? col : '';
      submit.style.color = st.ok ? ink : '';
    }
    function set(v) { typing = false; to = Math.max(r.min, Math.min(r.max, Math.round(v))); update(); }
    slider.addEventListener('input', () => set(Number(slider.value)));
    field.addEventListener('input', () => { typing = true; to = M.parseSize(field.value, unit, b); update(); });
    field.addEventListener('blur', () => { typing = false; update(); });
    field.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); go(); } if (e.key === 'Escape') field.blur(); });
    function go() {
      const st = M.sizeState(hd, to);
      if (!st.ok) { toast(`Sizes from ${amt(r.min_bb)} to ${amt(r.max_bb)}`, 'error'); return; }
      if (st.allin) move('allin', { to: r.max });
      else move('raise', { to: st.to });
    }
    submit.addEventListener('click', go);
    update();
    sizeCtl = { chips, set, go, field, allin: () => set(r.max) };
    return h('div', { class: 'pl-bet', role: 'group', 'aria-label': 'Bet or raise' },
      h('div', { class: 'pl-chips' }, chipBtns),
      h('div', { class: 'pl-custom' }, minEl, slider, maxEl, fieldBox, submit));
  }

  // ---------- the side panel: review, history, session ----------
  function openSheet(which) {
    tab = which; store.set('play.tab', which);
    sheet = true;
    wrap.classList.add('pl-sheet-open');
    drawSide();
  }
  function closeSheet() { sheet = false; wrap.classList.remove('pl-sheet-open'); }

  async function reviewOf(n) {
    if (reviews.has(n)) return reviews.get(n);
    const r = await run('play_review', { session: state.session, hand: n });
    if (r.finished) reviews.set(n, r);
    return r;
  }

  async function drawSide() {
    if (!state) return;
    sideEl.classList.remove('pl-side-empty');
    const tabs = h('div', { class: 'pl-tabs', role: 'tablist', 'aria-label': 'Side panel' },
      [['review', 'Review'], ['history', 'History'], ['session', 'Session']].map(([id, t]) => h('button', {
        type: 'button', role: 'tab', 'aria-selected': id === tab ? 'true' : 'false', class: id === tab ? 'on' : '',
        onclick: () => { tab = id; store.set('play.tab', id); drawSide(); },
      }, t)));
    const close = h('button', { type: 'button', class: 'pl-btn pl-close', 'aria-label': 'Back to the table', onclick: closeSheet }, 'Table');
    const body = h('div', { class: 'pl-side-body' });
    clear(sideEl, h('div', { class: 'pl-side-head' }, close, tabs), body);
    if (tab === 'session') { drawSession(body); return; }
    const last = state.hand ? (state.hand.finished ? state.hand.number : state.hand.number - 1) : 0;
    const n = Math.min(reviewHand ?? last, last);
    if (!n) { body.append(h('p', { class: 'pl-muted' }, 'Finish a hand to review it.')); return; }
    let r;
    try { r = await reviewOf(n); } catch (e) { body.append(problemEl(e, { small: true })); return; }
    if (disposed || tab === 'session') return;
    const head = h('div', { class: 'pl-rhead' },
      h('button', { type: 'button', class: 'pl-nav', 'aria-label': 'Previous hand', disabled: n <= 1, onclick: () => { reviewHand = n - 1; selDecision = null; drawSide(); } }, '‹'),
      h('b', { class: 'pl-hand' }, `Hand ${n}`),
      h('button', { type: 'button', class: 'pl-nav', 'aria-label': 'Next hand', disabled: n >= last, onclick: () => { reviewHand = n + 1; selDecision = null; drawSide(); } }, '›'),
      h('span', { class: 'pl-hcards' }, r.your_cards.map((c) => card(c, 'xs'))),
      r.theta_cards ? [h('span', { class: 'pl-muted' }, 'vs'), h('span', { class: 'pl-hcards' }, r.theta_cards.map((c) => card(c, 'xs')))] : null,
      h('span', { class: 'pl-grow' }),
      r.result ? h('b', { class: `num ${r.result.net_bb >= 0 ? 'pl-good' : 'pl-bad'}` }, M.signedAmount(r.result.net_bb, unit, bigOf(r))) : null);
    if (tab === 'history') {
      body.append(head, h('pre', { class: 'pl-hh' }, (r.history || '').trim()),
        h('button', { type: 'button', class: 'pl-btn', onclick: () => copyText(r.history || '', 'Hand history copied') }, 'Copy'));
      return;
    }
    body.append(head);
    if (!r.decisions.length) { body.append(h('p', { class: 'pl-muted' }, 'You made no decision this hand.')); return; }
    const sel = Math.min(selDecision ?? r.decisions.length - 1, r.decisions.length - 1);
    body.append(h('div', { class: 'pl-decs', role: 'list' }, r.decisions.map((d, i) => {
      const v = M.verdictOf(d);
      return h('button', { type: 'button', role: 'listitem', class: `pl-dec${i === sel ? ' on' : ''}`, title: M.reviewLabel(d.chosen_label, d, unit, bigOf(r), M.chosenMove(d)), onclick: () => { selDecision = i; drawSide(); } },
        h('span', { class: 'pl-muted' }, M.STREET_NAMES[d.street]),
        h('span', { class: 'pl-strong' }, M.reviewLabel(d.chosen_label, d, unit, bigOf(r), M.chosenMove(d))),
        h('span', { class: `pl-verdict v-${v.cls}`, style: { color: v.color }, title: M.isUnsettled(d) ? unsettledTip(d) : null }, v.text),
        h('span', { class: 'num' }, d.counted_loss_bb > 0 && !M.isUnsettled(d) ? `−${unit === 'chips' ? M.num(Math.round(d.counted_loss_bb * bigOf(r)), 0) : d.counted_loss_bb.toFixed(2)}` : ''));
    })));
    body.append(decisionDetail(r, r.decisions[sel]));
  }
  const unsettledTip = (d) => `theta's solve here had not settled${d.movement_pp != null ? ` (its first decisions still moved ${d.movement_pp.toFixed(1)} points)` : ''}, so this decision is not graded.`;

  function decisionDetail(r, d) {
    const acts = d.actions.map((a) => M.kindOf(a.action));
    const deco = decorate(acts);
    const v = M.verdictOf(d);
    const unsettled = M.isUnsettled(d);
    const amt = (x, k = 2) => M.amount(x, unit, bigOf(r), k);
    const label = (i) => M.reviewLabel(d.actions[i].action, d, unit, bigOf(r), d.moves?.[i]);
    const legend = h('div', { class: 'pl-legend' }, deco.map((a) => h('span', null, h('i', { style: { background: a.color } }), label(a.index))));
    const cells = new Map(d.grid.map((c) => [c.class, c]));
    const grid = h('div', { class: 'pl-grid', role: 'img', 'aria-label': 'theta\'s strategy for your range here' }, CLASSES.map((name) => {
      const c = cells.get(name);
      const on = c && c.weight > 0;
      const segs = on ? deco.filter((a) => c.strategy[a.index] > 0.0005).map((a) => h('span', { style: { flex: `0 0 ${(c.strategy[a.index] * 100).toFixed(1)}%`, background: a.color } })) : [];
      return h('span', { class: `pl-cell${name === d.class ? ' sel' : ''}${on && c.weight > 0.5 ? ' full' : ''}`, title: on ? `${name}: ${deco.filter((a) => c.strategy[a.index] > 0.0005).map((a) => `${label(a.index)} ${(c.strategy[a.index] * 100).toFixed(1)}%`).join(', ')}` : name },
        on ? h('span', { class: 'pl-cell-bar', style: { height: `${Math.round(Math.max(0.15, Math.min(1, c.weight)) * 100)}%` } }, segs) : null,
        h('span', { class: 'pl-cell-n' }, name));
    }));
    const rows = deco.map((a) => {
      const x = d.actions[a.index];
      const you = a.index === d.chosen; const best = a.index === d.best;
      return h('tr', { class: you ? 'you' : '' },
        h('td', null, h('i', { style: { background: a.color } }), label(a.index), h('span', { class: 'pl-muted' }, `${you || (best && !unsettled) ? ` (${[you ? 'you' : '', best && !unsettled ? 'best' : ''].filter(Boolean).join(', ')})` : ''}`)),
        h('td', { class: 'num' }, `${(x.frequency * 100).toFixed(1)}%`),
        h('td', { class: `num${best && !unsettled ? ' pl-strong' : ''}` }, M.signedAmount(x.ev_bb, unit, bigOf(r), 2)));
    });
    const board = M.boardAt(r.board, d.street);
    const lossLine = unsettled ? h('div', { class: 'pl-unsettled', title: unsettledTip(d) }, `Unsettled, not graded${d.movement_pp != null ? `, moved ${d.movement_pp.toFixed(1)}pp` : ''}`)
      : h('div', { class: 'pl-loss' }, d.ev_loss_bb > 0.0005 ? `EV loss ${amt(d.ev_loss_bb)} against the best action${d.counted_loss_bb === 0 ? ' (counted 0: theta mixes this action with your hand)' : ''}` : 'Your action was theta\'s best.');
    const src = d.source === 'blueprint' ? 'preflop blueprint' : d.source;
    return h('div', { class: 'pl-detail' },
      h('div', { class: 'pl-line' }, M.lineText(d.line, unit, bigOf(r)), board.length ? [', ', h('span', { class: 'pl-hcards' }, board.map((c) => card(c, 'xs')))] : null,
        `, pot ${amt(d.pot_bb)}`, d.to_call_bb > 0 ? `, ${amt(d.to_call_bb)} to call` : ''),
      h('div', { class: 'pl-combo' }, h('span', null, h('b', null, `${d.combo.slice(0, 2)} ${d.combo.slice(2)}`), h('span', { class: 'pl-muted' }, ` (${d.class})`)),
        h('b', { class: `pl-verdict v-${v.cls}`, style: { color: v.color }, title: unsettled ? unsettledTip(d) : null }, v.text)),
      legend, grid,
      h('table', { class: 'pl-acts' }, h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', { class: 'num' }, 'Frequency'), h('th', { class: 'num' }, 'EV'))), h('tbody', null, rows)),
      lossLine, d.too_close ? h('p', { class: 'small muted' }, TOO_CLOSE) : null, qualityNote(d.quality),
      h('div', { class: 'pl-src' }, `theta's ${src}${d.mapped ? ', your size mapped to theta\'s nearest' : ''}, ${d.combo} as dealt`));
  }

  function drawSession(body) {
    const s = state.stats;
    const t = state.tournament;
    const kv = (k, v, title) => [h('span', { class: 'pl-muted', title: title || null }, k), h('span', { class: 'num pl-strong' }, v)];
    const ci = (m, c) => (Number.isFinite(c) && c > 0 ? `${M.signedAmount(m, 'bb', 200, 1).replace('bb', '')} ± ${c.toFixed(1)}` : M.signedAmount(m, 'bb', 200, 1).replace('bb', ''));
    const blinds = t ? t.blinds : state.hand?.blinds;
    const resultTable = (rows, name) => h('table', { class: 'pl-acts' },
      h('thead', null, h('tr', null, ['', 'Hands', 'bb', 'All-in EV', 'EV loss'].map((x, i) => h('th', { class: i ? 'num' : '' }, x)))),
      h('tbody', null, rows.map((r) => h('tr', null, h('td', null, name(r)), h('td', { class: 'num' }, String(r.hands)),
        h('td', { class: 'num' }, M.signedAmount(r.net_bb, 'bb', 200, 1)), h('td', { class: 'num' }, M.signedAmount(r.allin_ev_bb, 'bb', 200, 1)), h('td', { class: 'num' }, `${r.ev_loss_bb.toFixed(2)}bb`)))));
    clear(body, 
      blinds ? h('div', { class: 'pl-line' }, 'Blinds ', h('b', null, blinds)) : null,
      h('div', { class: 'pl-kv' },
        kv('Hands', String(s.hands)),
        kv('You, bb/100', ci(s.bb_per_100, s.bb_per_100_ci95), '± is a 95% interval'),
        kv('All-in EV, bb/100', ci(s.allin_ev_bb_per_100, s.allin_ev_bb_per_100_ci95), 'After an all-in, your equity at that moment replaces the cards that came'),
        kv('Net', M.sessionAmount(s.net_bb, s.net_chips, unit, 1)),
        kv('Your EV loss', `${M.sessionAmount(s.ev_loss_bb, s.ev_loss_chips, unit, 2, false)} (${M.num(s.ev_loss_bb_per_100, 1)}bb/100)`),
        kv('Decisions reviewed', String(s.decisions))),
      h('div', { class: 'pl-src' }, '± is a 95% interval.'),
      h('h3', null, 'Biggest mistakes'),
      s.biggest_mistakes.length ? h('div', { class: 'pl-decs' }, s.biggest_mistakes.map((m) => h('button', {
        type: 'button', class: 'pl-mist', onclick: () => { reviewHand = m.hand; selDecision = null; tab = 'review'; drawSide(); },
      }, h('span', { class: 'pl-muted' }, `#${m.hand} ${M.STREET_NAMES[m.street]}`), h('span', null, h('b', null, m.combo), ` ${m.chosen}`, h('span', { class: 'pl-muted' }, `, best ${m.best}`)), h('b', { class: 'num pl-bad' }, `−${m.loss_bb.toFixed(2)}`)))) : h('p', { class: 'pl-muted' }, 'None so far.'),
      t && s.tournament ? [h('h3', null, 'By level'), resultTable(s.tournament.by_level, (r) => `${r.level} (${r.level_blinds || ''})`), h('h3', null, 'By stack'), resultTable(s.tournament.by_depth, (r) => r.depth)] : null,
      h('h3', null, 'theta\'s thinking time'),
      h('div', { class: 'pl-kv' }, ['preflop', 'flop', 'turn', 'river'].flatMap((st, i) => {
        const x = s.theta_thinking?.[st];
        return kv(M.STREET_NAMES[i], x?.answers ? `median ${(x.answer_median_ms / 1000).toFixed(1)}s, 95% ${(x.answer_p95_ms / 1000).toFixed(1)}s` : '–');
      })),
      h('div', { class: 'pl-row pl-wrap-row' },
        h('button', { type: 'button', class: 'pl-btn', onclick: async () => { const r = await run('play_review', { session: state.session }); copyText(r.history || '', 'Hand histories copied'); } }, 'Copy all hand histories'),
        h('button', { type: 'button', class: 'pl-btn', onclick: newMatch }, t ? 'New match' : 'New session')));
  }

  // ---------- drawing ----------
  function draw() {
    if (!state?.hand) { if (!state) setup(); return; }
    if (!leftEl.querySelector('.pl-table')) clear(leftEl);
    drawBar();
    drawTable();
    drawActions();
    drawSide();
  }

  const timer = setInterval(() => {
    if (disposed) return;
    if (busy && thinkingSince && state?.hand) {
      const seat = leftEl.querySelector('.pl-seat-theta');
      if (seat) {
        const ms = performance.now() - thinkingSince;
        const tag = seat.querySelector('.pl-tag');
        if (tag) tag.textContent = `Thinking ${(ms / 1000).toFixed(1)}s`;
        const fg = seat.querySelector('.pl-ring-fg');
        if (fg) fg.setAttribute('stroke-dasharray', `${Math.round(M.tankShare(ms, state.settings?.time_ms) * 100)} 100`);
      }
    }
    if (state?.tournament && !state.tournament.paused) clockTick?.();
  }, 200);

  // ---------- keys ----------
  function onKey(e) {
    if (e.metaKey || e.ctrlKey || e.altKey || !state?.hand || busy) return false;
    const tgt = e.target;
    if (tgt && (tgt.tagName === 'INPUT' || tgt.tagName === 'TEXTAREA' || tgt.tagName === 'SELECT') && tgt.type !== 'range') return false;
    const hd = state.hand;
    const k = e.key.toLowerCase();
    const t = state.tournament;
    if (t && !t.over && k === 'p' && t.level_length_ms != null) { move(t.paused ? 'resume' : 'pause'); return true; }
    if (t?.paused || t?.over) return false;
    if (hd.finished) {
      if (k === 'n' || k === ' ') { move('deal'); return true; }
      return false;
    }
    const l = hd.legal;
    if (!l) return false;
    if (k === 'f' && l.fold && l.call != null) { move('fold'); return true; }
    if (k === 'c') { move(l.check ? 'check' : 'call'); return true; }
    if (!sizeCtl) return false;
    if (k === 'a') { sizeCtl.allin(); return true; }
    if (k === 'b') { sizeCtl.field.focus(); sizeCtl.field.select(); return true; }
    if (k === 'enter') { sizeCtl.go(); return true; }
    if (/^[1-5]$/.test(k) && sizeCtl.chips[Number(k) - 1]) { sizeCtl.set(sizeCtl.chips[Number(k) - 1].to); return true; }
    return false;
  }

  // Resume where we were.
  const id = store.get('play.session', null);
  if (id) {
    busy = false;
    run('play_state', { session: id }).then((v) => {
      if (disposed) return;
      state = v;
      levelSync = v.tournament ? { ms: v.tournament.ms_to_next_level, at: performance.now() } : null;
      if (v.ended || !v.hand) { state = null; setup(); return; }
      draw();
    }).catch((e) => { if (e.code === 'gone') store.set('play.session', null); else toast(e, 'error'); setup(); });
  } else setup();
  return { el, onKey, dispose() { disposed = true; clearInterval(timer); areaObserver?.disconnect(); } };
}
