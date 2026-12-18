// theta app: Play vs theta. A heads-up no-limit hold'em table against theta (operations
// play_new, play_act, play_state, play_review, play_end), a review of each hand (theta's
// strategy and EVs at every decision you made, on the range grid) and the session's results.
// Study and sparring only. Keys while it is your turn: F fold, C check/call, B bet/raise box,
// A all-in, 1-6 size presets; N or Space the next hand.

import { h, clear, fmt, button, toast, store, field, num, segmented, copyText, dialog } from './ui.js';
import { decorate } from './actions.js';
import { CLASS_INDEX } from './range.js';
import { createRangeViewer } from './rangeviewer.js';
import { run } from './api.js';

const SUIT_GLYPH = { s: '♠', h: '♥', d: '♦', c: '♣' };
const STREETS = ['preflop', 'flop', 'turn', 'river'];

function cardEl(c, { big = false } = {}) {
  if (!c) return h('span', { class: `card blank${big ? ' play-card' : ''}` }, '');
  const s = c[1];
  return h('span', { class: `card c-${s}${big ? ' play-card' : ''}`, 'aria-label': c }, c[0].toUpperCase(), h('small', null, SUIT_GLYPH[s]));
}
const back = () => h('span', { class: 'card play-card play-back', 'aria-label': 'hidden card' });
const bb = (x) => `${fmt.num(x, Number.isInteger(x) ? 0 : 1)} bb`;

/** Action kind and size from a review label ("Raise to 7.5bb", "All-in 100bb", "Call 2bb"). */
function kindOf(label) {
  const n = parseFloat((label.match(/[\d.]+/) || ['0'])[0]);
  if (label.startsWith('All-in')) return { kind: 'allin', size: n, label };
  if (label.startsWith('Bet')) return { kind: 'bet', size: n, label };
  if (label.startsWith('Raise')) return { kind: 'raise', size: n, label };
  if (label.startsWith('Call')) return { kind: 'call', label };
  if (label.startsWith('Check')) return { kind: 'check', label };
  return { kind: 'fold', label };
}

export function playPage() {
  let state = null; // the last view from the server
  let busy = false;
  let reviewHand = null;
  let selDecision = 0;
  let sideTab = store.get('play.tab', 'review');

  const tableEl = h('section', { class: 'play-table', 'aria-label': 'Table' });
  const actionsEl = h('div', { class: 'play-actions', role: 'group', 'aria-label': 'Your move' });
  const statusEl = h('div', { class: 'play-status', 'aria-live': 'polite' });
  const sideEl = h('section', { class: 'play-side' });
  const left = h('div', { class: 'play-left' }, tableEl, statusEl, actionsEl);
  const el = h('div', { class: 'page play-page' }, h('div', { class: 'play-wrap' }, left, sideEl));

  // ---------- setup ----------
  function setup() {
    const s = { stack_bb: 100, ante: 'none', ante_bb: 0.125, ante_type: 'regular', ante_mode: 'from_stack', time_ms: 10000, ...store.get('play.settings', {}) };
    const stack = num(s.stack_bb, { min: 10, max: 200, step: 5, width: 80, label: 'Stack' });
    let anteSel = s.ante;
    const anteBb = num(s.ante_bb, { min: 0, max: 1, step: 0.125, width: 80, label: 'Ante (bb)' });
    let anteType = s.ante_type;
    let anteMode = s.ante_mode;
    let time = s.time_ms;
    const custom = h('div', { class: 'play-form', hidden: anteSel !== 'custom' },
      field('Ante (bb)', anteBb),
      field('Who posts it', segmented([['regular', 'Both'], ['bb', 'BB ante'], ['bb_ante_first', 'BB ante, ante first']], anteType, (v) => { anteType = v; }, { label: 'Ante type', small: true })),
      field('Ante', segmented([['from_stack', 'From the stack'], ['on_top', 'On top']], anteMode, (v) => { anteMode = v; }, { label: 'Ante mode', small: true })));
    const anteHint = h('small', { class: 'fld-h' });
    const HINTS = { none: 'Blinds 0.5 / 1 bb; pot 1.5 bb', online: '0.125 bb from each player; pot 1.75 bb', live: '1 bb big-blind ante, posted after the blind; pot 2.5 bb', custom: 'Your own ante' };
    const setAnte = (v) => { anteSel = v; custom.hidden = v !== 'custom'; anteHint.textContent = HINTS[v]; };
    const antePick = segmented([['none', 'No ante'], ['online', 'Online'], ['live', 'Live (BB ante)'], ['custom', 'Custom']], anteSel, setAnte, { label: 'Ante', small: true });
    setAnte(anteSel);
    const seed = num('', { min: 0, step: 1, width: 120, label: 'Seed' });
    seed.placeholder = 'random';
    // Tournament mode: a heads-up freezeout with rising blinds.
    const T = { mode: 'session', preset: 'turbo', starting_stack: 1500, length: 'minutes', level_minutes: 5, level_hands: 10, count_thinking: true, levels: null, ...store.get('play.tournament', {}) };
    const PRESETS = {
      turbo: { starting_stack: 1500, level_minutes: 5, note: 'HU SNG turbo: 1,500 chips, blinds from 10/20, 5-minute levels' },
      hyper: { starting_stack: 500, level_minutes: 3, note: 'HU SNG hyper: 500 chips, blinds from 10/20, 3-minute levels' },
      live: { starting_stack: 20000, level_minutes: 20, note: 'Live: 20,000 chips, blinds from 100/200 with a big-blind ante, 20-minute levels' },
      custom: { note: 'Your levels: edit the table, or paste JSON or CSV (sb,bb,ante,ante_type per line)' },
    };
    const SNG = [[10, 20], [15, 30], [20, 40], [30, 60], [40, 80], [50, 100], [60, 120], [80, 160], [100, 200], [120, 240], [150, 300], [200, 400], [250, 500], [300, 600], [400, 800], [500, 1000], [600, 1200], [800, 1600], [1000, 2000]];
    const LIVE = [[100, 200], [100, 300], [200, 400], [300, 600], [400, 800], [500, 1000], [600, 1200], [800, 1600], [1000, 2000], [1500, 3000], [2000, 4000], [3000, 6000], [4000, 8000], [5000, 10000]];
    const presetLevels = (p) => (p === 'live' ? LIVE.map(([sb, bb]) => ({ sb, bb, ante: bb, ante_type: 'bb' })) : SNG.map(([sb, bb]) => ({ sb, bb, ante: 0, ante_type: 'none' })));
    let levels = T.levels || presetLevels(T.preset === 'custom' ? 'turbo' : T.preset);
    const startStack = num(T.starting_stack, { min: 1, step: 100, width: 100, label: 'Starting stack' });
    const minutes = num(T.level_minutes, { min: 0.5, step: 0.5, width: 70, label: 'Minutes per level' });
    const hands = num(T.level_hands, { min: 1, step: 1, width: 70, label: 'Hands per level' });
    let length = T.length;
    const thinking = h('input', { type: 'checkbox', checked: T.count_thinking });
    const presetNote = h('small', { class: 'fld-h' });
    const levelsEl = h('div', { class: 'play-levels' });
    const drawLevels = () => {
      const cell = (i, k, w = 70) => {
        const x = num(levels[i][k], { min: 0, step: 1, width: w, label: `Level ${i + 1} ${k}` });
        x.addEventListener('change', () => { levels[i][k] = Number(x.value) || 0; tPreset = 'custom'; presetPick.querySelector('[data-value="custom"]')?.click(); });
        return x;
      };
      clear(levelsEl, h('table', { class: 'play-lv' },
        h('thead', null, h('tr', null, ['Level', 'SB', 'BB', 'Ante', 'Who posts', ''].map((x) => h('th', null, x)))),
        h('tbody', null, levels.map((l, i) => h('tr', null,
          h('td', { class: 'num' }, String(i + 1)), h('td', null, cell(i, 'sb')), h('td', null, cell(i, 'bb')), h('td', null, cell(i, 'ante')),
          h('td', null, (() => {
            const sel = h('select', { 'aria-label': `Level ${i + 1} ante type` }, ['none', 'regular', 'bb', 'bb_ante_first'].map((v) => h('option', { value: v, selected: l.ante_type === v || (v === 'bb' && l.ante_type === 'bb_blind_first') }, { none: 'none', bb: 'BB ante', bb_ante_first: 'BB ante, ante first' }[v] || 'each player')));
            sel.addEventListener('change', () => { levels[i].ante_type = sel.value; });
            return sel;
          })()),
          h('td', null, button('×', () => { levels.splice(i, 1); drawLevels(); }, { kind: 'ghost sm', title: 'Remove this level' })))))),
      h('div', { class: 'play-row' },
        button('Add level', () => { const l = levels[levels.length - 1] || { sb: 10, bb: 20, ante: 0, ante_type: 'none' }; levels.push({ sb: Math.round(l.sb * 1.5), bb: Math.round(l.bb * 1.5), ante: Math.round(l.ante * 1.5), ante_type: l.ante_type }); drawLevels(); }, { kind: 'sm' }),
        button('Paste JSON or CSV…', () => pasteLevels(), { kind: 'sm' })));
    };
    const pasteLevels = async () => {
      const ta = h('textarea', { rows: 10, class: 'mono', style: { width: '100%' }, placeholder: 'sb,bb,ante,ante_type\n10,20,0,none\n15,30,0,none\n… or JSON: [{"sb":10,"bb":20}] or {"starting_stack":1500,"levels":[…]}' });
      const ok = await dialog({ title: 'Levels from JSON or CSV', body: ta, buttons: [['Cancel', null], ['Use these levels', true, 'primary']] });
      if (!ok) return;
      const text = ta.value.trim();
      try {
        if (text.startsWith('[') || text.startsWith('{')) {
          const v = JSON.parse(text);
          const list = Array.isArray(v) ? v : v.levels;
          if (!Array.isArray(list) || !list.length) throw new Error('no levels in the JSON');
          levels = list.map((l) => ({ sb: Number(l.sb), bb: Number(l.bb), ante: Number(l.ante || 0), ante_type: l.ante_type || (l.ante ? 'regular' : 'none') }));
          if (!Array.isArray(v) && v.starting_stack) startStack.value = v.starting_stack;
          if (!Array.isArray(v) && v.level_minutes) { minutes.value = v.level_minutes; }
          if (!Array.isArray(v) && v.level_hands) { hands.value = v.level_hands; }
        } else {
          levels = text.split(/\r?\n/).map((x) => x.split(/[,;\t]/).map((y) => y.trim())).filter((f) => f.length >= 2 && Number.isFinite(Number(f[0])) && f[0] !== '')
            .map((f) => ({ sb: Number(f[0]), bb: Number(f[1]), ante: Number(f[2] || 0), ante_type: f[3] ? (/^bb[-_]ante[-_]first$/i.test(f[3]) ? 'bb_ante_first' : f[3].toLowerCase().startsWith('bb') ? 'bb' : f[3].toLowerCase() === 'none' ? 'none' : 'regular') : (Number(f[2] || 0) > 0 ? 'regular' : 'none') }));
          if (!levels.length) throw new Error('no level lines (sb,bb[,ante[,ante_type]])');
        }
        presetPick.querySelector('[data-value="custom"]')?.click();
        drawLevels();
      } catch (e) { toast(e.message, 'error'); }
    };
    let tPreset = T.preset;
    const setPreset = (v) => {
      tPreset = v;
      presetNote.textContent = PRESETS[v].note;
      if (v !== 'custom') { levels = presetLevels(v); startStack.value = PRESETS[v].starting_stack; minutes.value = PRESETS[v].level_minutes; length = 'minutes'; lengthPick.querySelector('[data-value="minutes"]')?.click(); }
      drawLevels();
    };
    const lengthPick = segmented([['minutes', 'Minutes'], ['hands', 'Hands']], length, (v) => { length = v; minutes.hidden = v !== 'minutes'; hands.hidden = v !== 'hands'; }, { label: 'Level length', small: true });
    minutes.hidden = length !== 'minutes';
    hands.hidden = length !== 'hands';
    const presetPick = segmented([['turbo', 'HU turbo'], ['hyper', 'HU hyper'], ['live', 'Live (BB ante)'], ['custom', 'Custom']], tPreset, setPreset, { label: 'Structure', small: true });
    presetNote.textContent = PRESETS[tPreset].note;
    drawLevels();
    const tourneyEl = h('div', { class: 'play-tourney', hidden: T.mode !== 'tournament' },
      h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Structure'), presetPick, presetNote),
      h('div', { class: 'play-form' },
        field('Starting stack (chips)', startStack),
        h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Level length'), h('div', { class: 'play-row' }, lengthPick, minutes, hands)),
        h('label', { class: 'fld play-check' }, thinking, h('span', null, 'theta\'s thinking time counts toward the level clock'))),
      levelsEl);
    let mode = T.mode;
    const sessionEls = [];
    const modePick = segmented([['session', 'Cash-style session'], ['tournament', 'Tournament']], mode, (v) => {
      mode = v;
      tourneyEl.hidden = v !== 'tournament';
      for (const x of sessionEls) x.hidden = v === 'tournament';
    }, { label: 'Mode', small: true });
    const start = button('Start', async () => {
      const settings = { stack_bb: Number(stack.value) || 100, ante: anteSel, ante_bb: Number(anteBb.value) || 0, ante_type: anteType, ante_mode: anteMode, time_ms: time };
      store.set('play.settings', settings);
      let args = anteSel === 'custom' ? { ...settings } : { stack_bb: settings.stack_bb, ante: anteSel, time_ms: time };
      const tour = { mode, preset: tPreset, starting_stack: Number(startStack.value), length, level_minutes: Number(minutes.value), level_hands: Number(hands.value), count_thinking: thinking.checked, levels: tPreset === 'custom' ? levels : null };
      store.set('play.tournament', tour);
      if (mode === 'tournament') {
        const t = { starting_stack: tour.starting_stack, count_thinking: tour.count_thinking, levels };
        if (length === 'hands') t.level_hands = tour.level_hands; else t.level_minutes = tour.level_minutes;
        args = { time_ms: time, tournament: t };
      }
      if (seed.value !== '') args.seed = Number(seed.value);
      await act('play_new', args, 'theta is preparing its preflop strategy…');
    }, { kind: 'primary' });
    const resumeId = store.get('play.session', null);
    clear(tableEl, h('div', { class: 'play-setup' },
      h('h1', null, 'Play vs theta'),
      h('p', { class: 'muted' }, 'Heads-up no-limit hold\'em against theta. Before the flop theta plays its solved strategy; after it, theta solves every street as it comes, with both ranges updated along the hand. After each hand, see what theta would do with your cards and what each choice was worth.'),
      h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Mode'), modePick),
      (() => { const x = h('div', { class: 'play-form', hidden: mode === 'tournament' },
        field('Effective stack (bb)', stack, '10 to 200 big blinds; every hand starts with it'),
        h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Ante'), antePick, anteHint)); sessionEls.push(x); return x; })(),
      tourneyEl,
      h('div', { class: 'play-form' },
        field('theta thinks', segmented([[1000, '1 s'], [3000, '3 s'], [6000, '6 s'], [10000, '10 s']], time, (v) => { time = Number(v); }, { label: 'Thinking time', small: true }), 'per decision after the flop; longer is stronger'),
        field('Seed', seed, 'the same seed deals the same cards')),
      (() => { sessionEls.push(custom); if (mode === 'tournament') custom.hidden = true; return custom; })(),
      h('div', { class: 'play-row' }, start,
        resumeId ? button('Continue the last session', () => act('play_state', { session: resumeId })) : null),
      h('p', { class: 'faint small' }, 'For study and sparring. theta plays only here: it has no connection to any poker site.')));
    clear(actionsEl);
    clear(statusEl);
    drawSide();
  }

  // ---------- server ----------
  async function act(op, args, thinking = 'theta is thinking…') {
    if (busy) return;
    busy = true;
    const t0 = performance.now();
    const tick = setInterval(() => { statusEl.firstChild && (statusEl.querySelector('.play-elapsed').textContent = `${((performance.now() - t0) / 1000).toFixed(1)} s`); }, 100);
    clear(statusEl, h('span', { class: 'play-thinking' }, h('span', { class: 'play-dot' }), thinking, ' ', h('span', { class: 'play-elapsed faint' }, '')));
    actionsEl.querySelectorAll('button, input').forEach((b) => { b.disabled = true; });
    try {
      const v = await run(op, args);
      state = v;
      store.set('play.session', v.session);
      const hd = v.hand;
      if (hd?.finished) { reviewHand = hd.number; selDecision = 0; }
      draw();
    } catch (e) {
      toast(e.message, 'error');
      if (!state) setup(); else draw();
    } finally {
      clearInterval(tick);
      busy = false;
    }
  }
  const move = (action, extra = {}) => act('play_act', { session: state.session, action, ...extra });

  // ---------- the table ----------
  function seat(who, hd) {
    const me = who === 'you';
    const cards = me ? hd.your_cards : hd.theta_cards;
    const btn = hd.button === who ? h('span', { class: 'play-btn', title: 'Button (small blind)' }, 'D') : null;
    const bet = hd.bets_bb[who];
    const acting = hd.to_act === who && !hd.finished;
    return h('div', { class: `play-seat${acting ? ' acting' : ''}${me ? ' me' : ''}` },
      h('div', { class: 'play-cards' }, cards ? cards.map((c) => cardEl(c, { big: true })) : [back(), back()]),
      h('div', { class: 'play-name' }, h('b', null, me ? 'You' : 'theta'), btn, h('span', { class: 'num muted' }, bb(hd.stacks_bb[who]))),
      bet > 0 ? h('div', { class: 'play-bet num' }, bb(bet)) : h('div', { class: 'play-bet empty' }));
  }

  function tourneyBar() {
    const t = state.tournament;
    if (!t) return null;
    const left = t.hands_to_next_level != null ? `${t.hands_to_next_level} ${t.hands_to_next_level === 1 ? "hand" : "hands"} to level ${t.level + 1}`
      : t.ms_to_next_level != null ? `${Math.floor(t.ms_to_next_level / 60000)}:${String(Math.floor(t.ms_to_next_level / 1000) % 60).padStart(2, '0')} to level ${t.level + 1}` : 'last level';
    const chips = (who) => `${t.stacks[who].toLocaleString('en-US')} (${fmt.num(t.stacks_bb[who], 1)} bb)`;
    return h('div', { class: 'play-tbar' },
      h('b', null, `Level ${t.level}/${t.levels}`), h('span', null, t.level_text),
      h('span', { class: 'faint' }, t.paused ? 'paused' : left),
      h('span', { class: 'muted' }, `You ${chips('you')} · theta ${chips('theta')}`),
      t.over ? null : button(t.paused ? 'Resume' : 'Pause', () => move(t.paused ? 'resume' : 'pause'), { kind: 'sm', keys: 'P' }));
  }

  function draw() {
    if (!state?.hand) { setup(); return; }
    const hd = state.hand;
    const board = hd.board.concat(Array(5 - hd.board.length).fill(null));
    clear(tableEl,
      tourneyBar(),
      seat('theta', hd),
      h('div', { class: 'play-middle' },
        h('div', { class: 'play-board' }, board.map((c) => cardEl(c, { big: true }))),
        h('div', { class: 'play-pot' }, 'Pot ', h('b', { class: 'num' }, bb(hd.pot_bb)), h('span', { class: 'faint' }, ` · hand ${hd.number} · ${hd.street}`)),
        h('div', { class: 'faint small' }, `Started at ${bb(hd.start_pot_bb)} · ${hd.ante}`)),
      seat('you', hd));
    drawStatus(hd);
    drawActions(hd);
    drawSide();
  }

  function lastThetaText(hd) {
    const t = hd.theta_decisions;
    if (!t?.length) return null;
    const d = t[t.length - 1];
    return `theta: ${d.action} (${(d.ms / 1000).toFixed(1)} s)`;
  }

  function drawStatus(hd) {
    if (hd.finished) {
      const r = hd.result;
      clear(statusEl, h('span', { class: `play-result ${r.net_bb > 0 ? 'won' : r.net_bb < 0 ? 'lost' : ''}` },
        r.net_bb > 0 ? `You won ${bb(r.net_bb)}` : r.net_bb < 0 ? `You lost ${bb(-r.net_bb)}` : 'Split pot'),
      r.allin_equity != null ? h('span', { class: 'muted' }, ` · all-in with ${fmt.pct(r.allin_equity)} equity, EV ${fmt.signed(r.allin_ev_bb, 2)} bb`) : null);
      return;
    }
    const t = lastThetaText(hd);
    clear(statusEl, hd.to_act === 'you' ? h('span', null, h('b', null, 'Your move'), t ? h('span', { class: 'muted' }, ` · ${t}`) : null) : t);
  }

  let sizeInput = null;
  function drawActions(hd) {
    clear(actionsEl);
    sizeInput = null;
    if (state.tournament?.over) {
      actionsEl.append(h('div', { class: 'play-over' }, h('b', null, state.tournament.winner === 'you' ? 'You won the match.' : 'theta won the match.'), ' See Session for the results by level and stack depth.'),
        button('New match', async () => { await run('play_end', { session: state.session }).catch(() => {}); store.set('play.session', null); state = null; reviewHand = null; setup(); }, { kind: 'primary' }));
      return;
    }
    if (state.tournament?.paused) {
      actionsEl.append(h('p', { class: 'muted' }, 'The match is paused: the level clock is stopped.'), button('Resume', () => move('resume'), { kind: 'primary', keys: 'P' }));
      return;
    }
    if (hd.finished) {
      actionsEl.append(button('Next hand', () => move('deal'), { kind: 'primary', keys: 'N' }),
        button('Review this hand', () => { sideTab = 'review'; drawSide(); }));
      return;
    }
    const l = hd.legal;
    if (!l) return;
    const row1 = h('div', { class: 'play-row' });
    if (l.fold) row1.append(button('Fold', () => move('fold'), { keys: 'F' }));
    if (l.check) row1.append(button('Check', () => move('check'), { keys: 'C' }));
    if (l.call != null) row1.append(button(`Call ${bb(l.call_bb)}`, () => move('call'), { keys: 'C' }));
    actionsEl.append(row1);
    if (l.raise) {
      const r = l.raise;
      const word = r.is_bet ? 'Bet' : 'Raise to';
      sizeInput = num(r.min_bb, { min: r.min_bb, max: r.max_bb, step: 0.5, width: 80, label: `${word} (bb)` });
      const go = button(word, () => {
        const v = Number(sizeInput.value);
        if (!(v >= r.min_bb && v <= r.max_bb)) { toast(`${word} ${bb(r.min_bb)} to ${bb(r.max_bb)}`, 'error'); return; }
        move('raise', { to_bb: v });
      }, { kind: 'primary', keys: 'B' });
      sizeInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') { go.click(); e.preventDefault(); } });
      const presets = h('div', { class: 'play-presets' }, l.presets.map((p, i) => h('button', {
        type: 'button', class: 'btn sm', title: `${p.label}: ${bb(p.to_bb)} (${i + 1})`,
        onclick: () => (p.label === 'All-in' ? move('allin') : move('raise', { to: p.to })),
      }, h('span', null, p.label), h('span', { class: 'faint num' }, ` ${fmt.num(p.to_bb, 1)}`))));
      actionsEl.append(h('div', { class: 'play-row' }, presets), h('div', { class: 'play-row' }, sizeInput, h('span', { class: 'faint small' }, `${bb(r.min_bb)} – ${bb(r.max_bb)}`), go));
    }
  }

  // ---------- the side: review, history, session ----------
  async function drawSide() {
    const tabs = segmented([['review', 'Review'], ['history', 'History'], ['session', 'Session']], sideTab, (v) => { sideTab = v; store.set('play.tab', v); drawSide(); }, { label: 'Side panel', small: true });
    const body = h('div', { class: 'play-side-body' });
    clear(sideEl, h('div', { class: 'play-side-head' }, tabs), body);
    if (!state) { body.append(h('p', { class: 'muted' }, 'Results and reviews appear here once you play.')); return; }
    if (sideTab === 'session') { drawSession(body); return; }
    const n = reviewHand ?? (state.hand?.finished ? state.hand.number : (state.hand?.number ?? 1) - 1);
    if (!n) { body.append(h('p', { class: 'muted' }, 'Finish a hand to review it.')); return; }
    let r;
    try { r = await run('play_review', { session: state.session, hand: n }); } catch (e) { body.append(h('p', { class: 'err' }, e.message)); return; }
    const nav = h('div', { class: 'play-row' },
      button('‹', () => { if (n > 1) { reviewHand = n - 1; selDecision = 0; drawSide(); } }, { kind: 'ghost sm', title: 'Previous hand', disabled: n <= 1 }),
      h('b', null, `Hand ${n}`),
      button('›', () => { reviewHand = n + 1; selDecision = 0; drawSide(); }, { kind: 'ghost sm', title: 'Next hand', disabled: !(state.hand && n < state.hand.number - (state.hand.finished ? 0 : 1)) }),
      h('span', { class: 'muted small' }, r.your_cards.join(' '), r.theta_cards ? ` vs ${r.theta_cards.join(' ')}` : ''),
      r.result ? h('span', { class: `num ${r.result.net_bb >= 0 ? 'ok' : 'err'}` }, fmt.signed(r.result.net_bb, 2), ' bb') : null);
    if (sideTab === 'history') {
      body.append(nav, h('pre', { class: 'play-hh mono' }, r.history || ''), button('Copy', () => copyText(r.history || '', 'Hand history copied'), { kind: 'sm' }));
      return;
    }
    body.append(nav);
    if (!r.decisions.length) { body.append(h('p', { class: 'muted' }, 'You made no decision this hand.')); return; }
    const list = h('div', { class: 'play-decisions', role: 'list' }, r.decisions.map((d, i) => h('button', {
      type: 'button', role: 'listitem', class: `play-dec${i === selDecision ? ' on' : ''}`, onclick: () => { selDecision = i; drawSide(); },
    }, h('span', { class: 'faint' }, STREETS[d.street]), h('span', null, d.chosen_label),
    d.settled === false ? unsettledPill(d) : h('span', { class: `play-verdict v-${d.verdict.replace(' ', '-')}` }, d.verdict), h('span', { class: 'num' }, d.counted_loss_bb > 0 ? `−${fmt.num(d.counted_loss_bb, 2)}` : ''))));
    const d = r.decisions[Math.min(selDecision, r.decisions.length - 1)];
    const acts = d.actions.map((a) => kindOf(a.action));
    const deco = decorate(acts);
    const rows = deco.map((a) => {
      const x = d.actions[a.index];
      const chosen = a.index === d.chosen;
      return h('div', { class: `play-act${chosen ? ' chosen' : ''}` },
        h('span', { class: 'sw', style: { background: a.color } }),
        h('span', null, x.action, chosen ? h('span', { class: 'faint' }, ' · you') : null, a.index === d.best ? h('span', { class: 'faint' }, ' · best') : null),
        h('span', { class: 'play-bar', style: { '--w': `${Math.round(x.frequency * 100)}%`, '--c': a.color } }),
        h('span', { class: 'num' }, fmt.pct(x.frequency)),
        h('span', { class: 'num' }, `${fmt.signed(x.ev_bb, 2)} bb`));
    });
    const rv = createRangeViewer({ title: `theta's strategy for you here (${d.source})`, compact: true, showDetail: false });
    const cells = new Array(169).fill(null);
    for (const c of d.grid) {
      const k = CLASS_INDEX.get(c.class);
      if (k != null && c.weight > 0) cells[k] = { w: Math.min(1, c.weight), s: c.strategy };
    }
    rv.set({ actions: deco, cells, unit: 'bb' });
    rv.select?.(CLASS_INDEX.get(d.class));
    // The decision's spot, then theta's grid for it, then the actions in detail: the grid shows whole without a scroll.
    body.append(list,
      h('div', { class: 'play-node' },
        h('div', { class: 'muted small' }, d.line, ` · pot ${bb(d.pot_bb)}`, d.to_call_bb > 0 ? `, ${bb(d.to_call_bb)} to call` : ''),
        h('div', null, h('b', null, d.combo), h('span', { class: 'muted' }, ` (${d.class})`), d.mapped ? h('span', { class: 'faint small' }, ' · your size was mapped to theta\'s nearest') : null)),
      rv.el,
      h('div', { class: 'play-node' },
        h('div', { class: 'play-acts' }, h('div', { class: 'play-act head faint small' }, h('span'), h('span', null, 'Action'), h('span'), h('span', null, 'theta'), h('span', null, 'EV')), rows),
        h('div', { class: 'small' }, d.settled === false ? unsettledPill(d)
          : d.ev_loss_bb > 0
            ? [`EV loss ${fmt.num(d.ev_loss_bb, 2)} bb against the best action`, d.counted_loss_bb === 0 ? ' (counted 0: theta mixes this action with your hand)' : '']
            : 'Your action was theta\'s best.')));
  }

  /** "Unsettled" on a decision reviewed against a solve whose first decisions were still moving (the settled-root
   *  check): not graded; the numbers in the tooltip. */
  function unsettledPill(d) {
    const moved = d.movement_pp == null ? '–' : fmt.num(d.movement_pp, 1);
    return h('span', { class: 'pill warn', title: `Moved ${moved} pts · Not graded` }, 'Unsettled');
  }

  function resultTable(rows, name) {
    return h('table', { class: 'play-lv' },
      h('thead', null, h('tr', null, ['', 'Hands', 'Chips', 'bb', 'All-in EV bb', 'EV loss bb'].map((x) => h('th', null, x)))),
      h('tbody', null, rows.map((r) => h('tr', null, h('td', null, name(r)), h('td', { class: 'num' }, String(r.hands)),
        h('td', { class: 'num' }, fmt.signed(r.net_chips, 0)), h('td', { class: 'num' }, fmt.signed(r.net_bb, 1)),
        h('td', { class: 'num' }, fmt.signed(r.allin_ev_bb, 1)), h('td', { class: 'num' }, fmt.num(r.ev_loss_bb, 2))))));
  }

  async function drawSession(body) {
    const s = state.stats;
    const row = (k, v) => [h('span', { class: 'muted' }, k), h('span', { class: 'num' }, v)];
    const ci = (m, c) => (Number.isFinite(c) && c > 0 ? `${fmt.signed(m, 1)} ± ${fmt.num(c, 1)}` : fmt.signed(m, 1));
    body.append(
      h('p', { class: 'muted small' }, state.hand?.ante || ''),
      h('div', { class: 'kv' },
        row('Hands', String(s.hands)),
        row('You, bb/100', ci(s.bb_per_100, s.bb_per_100_ci95)),
        row('All-in EV, bb/100', ci(s.allin_ev_bb_per_100, s.allin_ev_bb_per_100_ci95)),
        row('Net', `${fmt.signed(s.net_bb, 1)} bb`),
        row('Your EV loss', `${fmt.num(s.ev_loss_bb, 2)} bb (${fmt.num(s.ev_loss_bb_per_100, 1)} bb/100)`),
        row('Decisions reviewed', String(s.decisions)),
        s.unsettled_decisions ? row('Unsettled', h('span', { title: 'Not graded' }, String(s.unsettled_decisions))) : null),
      h('p', { class: 'faint small' }, '± is a 95% interval. All-in EV replaces the cards that came after an all-in with your equity at that moment.'),
      s.tournament ? [
        h('h3', { class: 'sec-t' }, 'By level'),
        resultTable(s.tournament.by_level, (r) => `${r.level}: ${r.blinds}`),
        h('h3', { class: 'sec-t' }, 'By effective stack'),
        resultTable(s.tournament.by_depth, (r) => r.depth),
      ] : null,
      h('h3', { class: 'sec-t' }, 'Biggest mistakes'),
      s.biggest_mistakes.length ? h('div', { class: 'play-decisions' }, s.biggest_mistakes.map((m) => h('button', {
        type: 'button', class: 'play-dec', onclick: () => { reviewHand = m.hand; selDecision = 0; sideTab = 'review'; drawSide(); },
      }, h('span', { class: 'faint' }, `#${m.hand} ${STREETS[m.street]}`), h('span', null, `${m.combo}: ${m.chosen}`), h('span', { class: 'muted small' }, `best ${m.best}`), h('span', { class: 'num' }, `−${fmt.num(m.loss_bb, 2)}`)))) : h('p', { class: 'muted small' }, 'None so far.'),
      h('h3', { class: 'sec-t' }, 'theta\'s thinking time'),
      h('div', { class: 'kv' }, STREETS.flatMap((st) => {
        const x = s.theta_thinking[st];
        return row(st, x.answers ? `median ${fmt.num(x.answer_median_ms / 1000, 1)} s, 95% ${fmt.num(x.answer_p95_ms / 1000, 1)} s (${x.answers} answers, ${x.solves} solves)` : '–');
      })),
      h('div', { class: 'play-row' },
        button('New session', async () => { await run('play_end', { session: state.session }).catch(() => {}); store.set('play.session', null); state = null; reviewHand = null; setup(); }),
        button('Copy all hand histories', async () => {
          const r = await run('play_review', { session: state.session });
          copyText(r.history || '', 'Hand histories copied');
        })));
  }

  // ---------- keys ----------
  function onKey(e) {
    if (e.metaKey || e.ctrlKey || e.altKey || !state?.hand || busy) return false;
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT')) return false;
    const hd = state.hand;
    const k = e.key.toLowerCase();
    if (state.tournament && !state.tournament.over && k === 'p') { move(state.tournament.paused ? 'resume' : 'pause'); return true; }
    if (state.tournament?.paused) return false;
    if (hd.finished) {
      if (k === 'n' || k === ' ') { move('deal'); return true; }
      return false;
    }
    const l = hd.legal;
    if (!l) return false;
    if (k === 'f' && l.fold) { move('fold'); return true; }
    if (k === 'c') { move(l.check ? 'check' : 'call'); return true; }
    if (k === 'a' && l.raise) { move('allin'); return true; }
    if (k === 'b' && sizeInput) { sizeInput.focus(); sizeInput.select(); return true; }
    if (/^[1-6]$/.test(k) && l.raise && l.presets[Number(k) - 1]) {
      const p = l.presets[Number(k) - 1];
      if (p.label === 'All-in') move('allin'); else move('raise', { to: p.to });
      return true;
    }
    return false;
  }

  // Resume where we were.
  const id = store.get('play.session', null);
  if (id) act('play_state', { session: id }).catch(() => setup()); else setup();
  return { el, onKey };
}
