// The cash game page: chip EV with rake, live presets (Washington 1-3 and 3-5-10 with a
// straddle), and the bet caps of a capped game when the server has them.

import { run } from '../../js/api.js';
import { capSettings, seatLabels, setCap } from './spot.js';
import * as solver from './solve.js';
import { card, clear, field, fmt, h, learnButton, numberInput, select } from './ui.js';

export const CASH_PRESETS = {
  wa13: {
    title: '1-3 No Limit', text: 'Washington: $1/$3, $300 max bet, 3 raises a street.',
    form: { sb: 1, bb: 3, thirdBlind: false, straddle: false, increment: 1, minBet: 3, players: 9, stack: 300, maxBet: 300, maxRaises: 3, rake: 10, rakeCap: 5, openSize: 5, threeBet: 3 },
  },
  wa3510: {
    title: '3-5-10', text: 'Washington: $3/$5 with a $10 third blind, $5 steps, $300 max bet, 3 raises.',
    form: { sb: 3, bb: 5, thirdBlind: true, straddle: false, increment: 5, minBet: 10, players: 9, stack: 1000, maxBet: 300, maxRaises: 3, rake: 10, rakeCap: 5, openSize: 3, threeBet: 3 },
  },
};

export function defaultCashForm() {
  const f = CASH_PRESETS.wa13.form;
  return { preset: 'wa13', ...f, stacks: Array(f.players).fill(f.stack), rakeType: 'no_flop_no_drop', engine: 'preflop', iterations: 150, samples: 10_000_000, geo: 66, name: CASH_PRESETS.wa13.title };
}

function applyCashPreset(id) {
  const p = CASH_PRESETS[id];
  return { ...defaultCashForm(), ...p.form, preset: id, stacks: Array(p.form.players).fill(p.form.stack), name: p.title };
}

export async function argsOf(form, caps) {
  const n = form.players;
  if (!(form.bb > 0) || !(form.sb >= 0)) throw new Error('Enter the blinds.');
  form.stacks.forEach((s, i) => { if (!(s > 0)) throw new Error(`${seatLabels(n)[i]}: enter a stack.`); });
  if (form.thirdBlind && n < 4) throw new Error('A third blind needs at least 4 players.');
  const args = {
    stacks: form.stacks.map(Number), big_blind: Number(form.bb), small_blind: Number(form.sb),
    equity: { model: 'chip_ev' },
  };
  // A third blind of 2 BB is the server's single straddle; the optional straddle on top of it
  // (2 big blinds of the game: $20 in 3-5-10) its double straddle. Without a third blind the
  // optional straddle is a single straddle ($6 in 1-3).
  if (form.thirdBlind) args.straddle = form.straddle ? 'double' : 'single';
  else if (form.straddle) args.straddle = 'single';
  if (form.rake > 0) args.equity.rake = { fraction: form.rake / 100, cap: Number(form.rakeCap) || 0, type: form.rakeType };
  const open = Number(form.openSize) || 3;
  const three = Number(form.threeBet) || 3;
  args.tree = {
    type: 'general',
    sizes_open_others: `${open}bb + 1.0bb`, sizes_open_bu: `${open}bb + 1.0bb`, sizes_open_sb: `${open + 0.5}bb + 1.0bb`, sizes_open_bb: `${open + 0.5}bb + 1.0bb`,
    sizes_3bet_ip: `${three}x`, sizes_3bet_bb_vs_other: `${three + 0.5}x`, sizes_3bet_sb_vs_other: `${three + 0.5}x`,
  };
  if (form.engine === 'full') args.postflop = { type: 'basic', postflop_geo: [[Number(form.geo) || 66], [Number(form.geo) || 66]] };
  applyAdvanced(args, form);
  if (caps.max_bet) setCap(args, caps.max_bet, Number(form.maxBet));
  if (caps.max_raises) setCap(args, caps.max_raises, Math.round(Number(form.maxRaises)));
  if (caps.bet_increment) setCap(args, caps.bet_increment, Number(form.increment));
  if (caps.min_bet) setCap(args, caps.min_bet, Number(form.minBet));
  return args;
}

// ---------- the advanced tree ----------

/** The advanced fields: blank keeps the simple settings above them. */
export const ADVANCED_FIELDS = {
  preflop: [
    ['open', 'Opens (BB)', '3, 5', 'Raise sizes for a first raise, in big blinds; each also adds 1 BB per limper.'],
    ['sbOpen', 'SB opens (BB)', '3.5', 'The small blind\u2019s raise sizes when it opens or raises limpers.'],
    ['threeIp', '3-bets in position (x)', '3', 'Times the open.'],
    ['threeOop', '3-bets out of position (x)', '3.5, 4.5', 'Times the open, from the blinds and other players out of position.'],
    ['four', '4-bets (x)', '2.3', 'Times the 3-bet. Blank: the solver\u2019s default (90% of the pot, or all-in).'],
    ['five', '5-bets (x)', '', 'Times the 4-bet. Blank: the solver\u2019s default.'],
    ['flatsOpen', 'Calls of an open', '', 'How many players may just call an open (0 to 9). Blank: 1.'],
    ['flats3', 'Calls of a 3-bet', '', 'How many may call a 3-bet. Blank: 1.'],
    ['flats4', 'Calls of a 4-bet', '', 'How many may call a 4-bet. Blank: 1.'],
    ['callers', 'Re-raises add the callers\u2019 money', '1', 'A 3-bet or 4-bet adds this share of what the callers of the raise put in: 3x an open of 3 is 9, over two callers 15 with 1 here. Blank: 0 (no).'],
    ['seatOpen', 'Opens by seat (BB)', 'UTG 2.5, BU 2.2', 'A seat\u2019s own open sizes (each adds 1 BB per limper); they win over Opens.'],
    ['seat3', '3-bets by seat (x)', 'SB 4, BB 4.5', 'A seat\u2019s own 3-bet sizes, in and out of position.'],
    ['seat4', '4-bets by seat (x)', 'BU 2.2', 'A seat\u2019s own 4-bet (and 5-bet) sizes.'],
  ],
  postflop: [
    ['flopBet', 'Flop bets (% pot)', '33, 75', ''],
    ['flopRaise', 'Flop raises (% pot)', '100', 'Blank: the flop bet sizes.'],
    ['turnBet', 'Turn bets (% pot)', '66, 125', 'Blank: the flop bet sizes.'],
    ['turnRaise', 'Turn raises (% pot)', '', 'Blank: the flop raise sizes.'],
    ['riverBet', 'River bets (% pot)', '75, 150', 'Blank: the turn bet sizes.'],
    ['riverRaise', 'River raises (% pot)', '', 'Blank: the turn raise sizes.'],
    ['allinSpr', 'Add all-in below this stack-to-pot ratio', '1.5', 'Blank: the solver\u2019s default.'],
  ],
};

/** "3, 5" -> "3bb + 1.0bb, 5bb + 1.0bb"; tokens with their own unit ("75%", "2.5bb", "3x", "all-in") are kept. */
function sizeList(text, unit, name, { limper = false } = {}) {
  const tokens = String(text || '').split(/[,\s]+/).map((t) => t.trim().toLowerCase()).filter(Boolean);
  if (!tokens.length) return null;
  return tokens.map((t) => {
    if (t === 'allin' || t === 'all-in' || t === 'ai') return 'all-in';
    if (/^\d+(\.\d+)?$/.test(t)) {
      const n = Number(t);
      if (!(n > 0)) throw new Error(`${name}: ${t} is not a size.`);
      return `${n}${unit}${limper ? ' + 1.0bb' : ''}`;
    }
    if (/^\d+(\.\d+)?(bb|x|%|g|e)$/.test(t)) return t;
    throw new Error(`${name}: "${t}" is not a size. Write numbers like 3, 5 (or 2.5bb, 3x, 75%, all-in).`);
  }).join(', ');
}

function applyAdvanced(args, form) {
  const a = form.adv || {};
  const t = args.tree;
  const pre = (key, name) => (a[key] || '').trim() ? { text: a[key], name } : null;
  let v;
  if ((v = pre('open', 'Opens'))) t.sizes_open_others = t.sizes_open_bu = sizeList(v.text, 'bb', v.name, { limper: true });
  if ((v = pre('sbOpen', 'SB opens'))) t.sizes_open_sb = t.sizes_open_bb = sizeList(v.text, 'bb', v.name, { limper: true });
  if ((v = pre('threeIp', '3-bets in position'))) t.sizes_3bet_ip = sizeList(v.text, 'x', v.name);
  if ((v = pre('threeOop', '3-bets out of position'))) {
    t.sizes_3bet_oop = t.sizes_3bet_bb_vs_other = t.sizes_3bet_sb_vs_other = t.sizes_3bet_bb_vs_sb = t.sizes_3bet_sb_vs_bb = sizeList(v.text, 'x', v.name);
  }
  if ((v = pre('four', '4-bets'))) t.sizes_4bet_ip = t.sizes_4bet_oop = sizeList(v.text, 'x', v.name);
  if ((v = pre('five', '5-bets'))) t.sizes_5bet_ip = t.sizes_5bet_oop = sizeList(v.text, 'x', v.name);
  const callers = String(a.callers ?? '').trim();
  if (callers !== '') {
    const c = Number(callers);
    if (!(c >= 0)) throw new Error('Re-raises add the callers\u2019 money: a share, 0 or more (1: all of it).');
    t.caller_extra = c;
  }
  // Sizes by seat: "UTG 2.5, BU 2.2" (several sizes of one seat: "UTG 2.5 3").
  const labels = seatLabels(form.players);
  const bySeat = (key, field, unit, name, opts) => {
    const text = String(a[key] || '').trim();
    if (!text) return;
    for (const part of text.split(',').map((x) => x.trim()).filter(Boolean)) {
      const [who, ...sizes] = part.split(/\s+/);
      const seat = labels.findIndex((l) => l.toLowerCase() === who.toLowerCase());
      if (seat < 0) throw new Error(`${name}: "${who}" is not a seat (${labels.join(', ')}).`);
      if (!sizes.length) throw new Error(`${name}: give ${who} a size.`);
      t.seat_sizes ??= [];
      let row = t.seat_sizes.find((x) => x.seat === seat);
      if (!row) { row = { seat }; t.seat_sizes.push(row); }
      row[field] = sizeList(sizes.join(', '), unit, name, opts);
    }
  };
  bySeat('seatOpen', 'open', 'bb', 'Opens by seat', { limper: true });
  bySeat('seat3', 'threebet', 'x', '3-bets by seat');
  bySeat('seat4', 'fourbet', 'x', '4-bets by seat');
  const flats = ['flatsOpen', 'flats3', 'flats4'].map((k) => String(a[k] ?? '').trim());
  if (flats.some((x) => x !== '')) {
    const n = (x, name) => {
      if (x === '') return null;
      const k = Number(x);
      if (!Number.isInteger(k) || k < 0 || k > 9) throw new Error(`${name}: a whole number from 0 to 9.`);
      return k;
    };
    const opens = n(flats[0], 'Calls of an open');
    const threes = n(flats[1], 'Calls of a 3-bet');
    const fours = n(flats[2], 'Calls of a 4-bet');
    // [limps, opens, 3-bets, 4-bets, 5-bets]; the blanks keep the solver's own values.
    t.allowed_flats_per_raise = [0, opens ?? 1, threes ?? 1, fours ?? 1, 0];
  }
  if (!args.postflop) return;
  const post = ['flopBet', 'flopRaise', 'turnBet', 'turnRaise', 'riverBet', 'riverRaise'].some((k) => (a[k] || '').trim());
  const spr = String(a.allinSpr ?? '').trim();
  if (!post && !spr && !a.donk) return;
  const pair = (x) => [x, x];
  const geo = `${Number(form.geo) || 66}%`;
  const list = (key, name) => ((a[key] || '').trim() ? sizeList(a[key], '%', name) : null);
  const p = { type: 'general', postflop_flop_bet: pair(list('flopBet', 'Flop bets') || geo) };
  const add = (key, field, name) => { const x = list(key, name); if (x) p[field] = pair(x); };
  add('flopRaise', 'postflop_flop_raise', 'Flop raises');
  add('turnBet', 'postflop_turn_bet', 'Turn bets');
  add('turnRaise', 'postflop_turn_raise', 'Turn raises');
  add('riverBet', 'postflop_river_bet', 'River bets');
  add('riverRaise', 'postflop_river_raise', 'River raises');
  if (spr !== '') {
    const k = Number(spr);
    if (!(k >= 0)) throw new Error('All-in threshold: a stack-to-pot ratio such as 1.5.');
    p.postflop_add_allin_spr = pair(k);
  }
  if (a.donk) p.postflop_allow_donk = pair(true);
  args.postflop = p;
}

export function cashPage({ state, startSolve }) {
  let form = state.cashForm ? { ...defaultCashForm(), ...state.cashForm } : defaultCashForm();
  let caps = null;
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'Cash game'), h('p', null, 'Chip EV with your room’s rake and caps. Amounts in dollars.'))));
  const body = h('div', { class: 'stack' });
  el.append(body);

  function draw() {
    clear(body).append(presetCard(), tableCard(), rulesCard(), engineCard(), runCard());
  }

  function presetCard() {
    return card('Game', { sub: 'Presets for the games you play; change anything below.' },
      h('div', { class: 'tiles' }, Object.entries(CASH_PRESETS).map(([id, p]) => {
        const b = h('button', { type: 'button', class: 'tile', 'aria-pressed': String(form.preset === id) }, h('strong', null, p.title), h('span', null, p.text));
        b.addEventListener('click', () => { form = applyCashPreset(id); draw(); });
        return b;
      })));
  }

  function tableCard() {
    const players = select([2, 3, 4, 5, 6, 7, 8, 9].map((n) => [n, `${n} players`]), form.players);
    players.addEventListener('change', () => {
      const n = Number(players.value);
      const s = form.stacks.slice(-n);
      while (s.length < n) s.unshift(form.stack || 300);
      form.players = n;
      form.stacks = s;
      draw();
    });
    const labels = seatLabels(form.players);
    const rows = labels.map((label, i) => {
      const input = numberInput(form.stacks[i], { min: 1, step: 1 });
      input.setAttribute('aria-label', `${label} stack in dollars`);
      const bbs = h('td', { class: 'num muted' });
      const upd = () => { bbs.textContent = fmt.bb(form.stacks[i] / form.bb, 0); };
      input.addEventListener('input', () => { form.stacks[i] = Number(input.value); upd(); });
      upd();
      return h('tr', null, h('td', { class: 'seat' }, label + (i === 0 && form.thirdBlind ? ' (third blind)' : i === 0 && form.straddle ? ' (straddle)' : i === 1 && form.thirdBlind && form.straddle ? ' (straddle)' : '')), h('td', { class: 'num' }, input), bbs);
    });
    const sb = numberInput(form.sb, { min: 0, step: 1 });
    sb.addEventListener('input', () => { form.sb = Number(sb.value); });
    const bb = numberInput(form.bb, { min: 1, step: 1 });
    bb.addEventListener('input', () => { form.bb = Number(bb.value); });
    const third = h('input', { type: 'checkbox', checked: !!form.thirdBlind });
    third.addEventListener('change', () => { form.thirdBlind = third.checked; draw(); });
    const straddle = h('input', { type: 'checkbox', checked: !!form.straddle });
    straddle.addEventListener('change', () => { form.straddle = straddle.checked; draw(); });
    const blindTop = form.thirdBlind ? 2 * form.bb : form.bb;
    const all = numberInput(form.stack, { min: 1, step: 1 });
    const setAll = h('button', { type: 'button', class: 'btn secondary small' }, 'Give everyone this stack');
    setAll.addEventListener('click', () => { form.stack = Number(all.value); form.stacks = Array(form.players).fill(form.stack); draw(); });
    return card('Table', { sub: 'Seats from first to act to the big blind.' },
      h('div', { class: 'split' },
        h('div', { class: 'table-wrap' }, h('table', { class: 'tbl' },
          h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', { class: 'num' }, 'Stack ($)'), h('th', { class: 'num' }, 'In BB'))),
          h('tbody', null, rows))),
        h('div', { class: 'stack' },
          field('Players', players),
          h('div', { class: 'form-row' }, field('Small blind ($)', sb), field('Big blind ($)', bb)),
          h('label', { class: 'check' }, third, `Third blind of 2 BB ($${fmt.num(2 * form.bb, 0)}), posted by ${labels[0]}`),
          h('label', { class: 'check' }, straddle, `Straddle of 2 big blinds ($${fmt.num(2 * blindTop, 0)})${form.thirdBlind ? `, posted by ${labels[1]}` : `, posted by ${labels[0]}`}`),
          h('div', { class: 'form-row' }, field('Stack for every seat ($)', all), h('div', { class: 'field' }, setAll)))));
  }

  function rulesCard() {
    const rake = numberInput(form.rake, { min: 0, max: 20, step: 0.5 });
    rake.addEventListener('input', () => { form.rake = Number(rake.value); });
    const cap = numberInput(form.rakeCap, { min: 0, step: 1 });
    cap.addEventListener('input', () => { form.rakeCap = Number(cap.value); });
    const type = select([['no_flop_no_drop', 'No flop, no drop'], ['full', 'Every pot'], ['gg_network', 'GG network rule']], form.rakeType);
    type.addEventListener('change', () => { form.rakeType = type.value; });
    const capsBox = h('div', { class: 'stack' });
    const drawCaps = () => {
      clear(capsBox);
      const maxBet = numberInput(form.maxBet, { min: 1, step: 1 });
      maxBet.addEventListener('input', () => { form.maxBet = Number(maxBet.value); });
      const maxRaises = numberInput(form.maxRaises, { min: 1, max: 10, step: 1 });
      maxRaises.addEventListener('input', () => { form.maxRaises = Number(maxRaises.value); });
      const inc = numberInput(form.increment, { min: 0.01, step: 1 });
      inc.addEventListener('input', () => { form.increment = Number(inc.value); });
      const minBet = numberInput(form.minBet, { min: 0, step: 1 });
      minBet.addEventListener('input', () => { form.minBet = Number(minBet.value); });
      const have = caps && (caps.max_bet || caps.max_raises || caps.bet_increment || caps.min_bet);
      maxBet.disabled = !caps?.max_bet;
      maxRaises.disabled = !caps?.max_raises;
      inc.disabled = !caps?.bet_increment;
      minBet.disabled = !caps?.min_bet;
      capsBox.append(
        h('div', { class: 'form-grid' }, field('Largest bet ($)', maxBet), field('Raises per street', maxRaises), field('Bet steps ($)', inc, 'Amounts on the results are rounded to this.'), field('Smallest bet ($)', minBet)),
        caps == null ? h('p', { class: 'small muted' }, 'Checking what this server supports...')
          : have ? h('p', { class: 'small muted' }, 'The solver keeps every bet at or below the cap and stops raising after the last raise allowed.')
            : h('p', { class: 'callout warn' }, 'Bet caps are coming: this version of the solver does not have them yet, so the spot is solved without a cap. The fields fill in once it does.'));
    };
    drawCaps();
    if (!caps) capSettings().then((c) => { caps = c; drawCaps(); }, () => { caps = {}; drawCaps(); });
    return card('Rake and caps', { learn: 'rake' },
      h('div', { class: 'stack' },
        h('div', { class: 'form-grid' }, field('Rake (%)', rake), field('Rake cap ($)', cap), field('Which pots', type)),
        h('div', { class: 'row' }, h('h3', null, 'Bet caps'), learnButton('caps', 'Explain')),
        capsBox));
  }

  function engineCard() {
    const name = `ce-${Math.random().toString(36).slice(2)}`;
    const choice = (value, title, text) => {
      const input = h('input', { type: 'radio', name, value, checked: form.engine === value });
      input.addEventListener('change', () => { form.engine = value; draw(); });
      return h('label', { class: 'choice' }, input, h('div', null, h('strong', null, title), h('span', null, text)));
    };
    const open = numberInput(form.openSize, { min: 2, step: 0.5 });
    open.addEventListener('input', () => { form.openSize = Number(open.value); });
    const three = numberInput(form.threeBet, { min: 2, step: 0.1 });
    three.addEventListener('input', () => { form.threeBet = Number(three.value); });
    const extra = [];
    if (form.engine === 'preflop') {
      const it = select([[100, '100'], [150, '150'], [300, '300']], form.iterations);
      it.addEventListener('change', () => { form.iterations = Number(it.value); });
      extra.push(field('Iterations', it, 'More is more exact. 9 players take about a minute per 100.'));
    } else {
      const samples = select([[2_000_000, '2 million'], [10_000_000, '10 million'], [50_000_000, '50 million']], form.samples);
      samples.addEventListener('change', () => { form.samples = Number(samples.value); });
      const geo = numberInput(form.geo, { min: 10, max: 200, step: 1 });
      geo.addEventListener('input', () => { form.geo = Number(geo.value); });
      extra.push(field('Samples', samples), field('Postflop bet size (% of pot)', geo));
    }
    return card('Engine', { learn: 'engines' },
      h('div', { class: 'stack' },
        h('div', { class: 'choice-cards', role: 'radiogroup', 'aria-label': 'Engine' },
          choice('preflop', 'Preflop, exact', 'Opens, 3-bets and calls solved exactly; hands that see a flop are checked down. At most 3 players in a pot.'),
          choice('full', 'Full hand, Monte Carlo', 'Postflop betting too. Large for 9 players: the memory needed is checked first.')),
        h('div', { class: 'form-grid' }, field('Open size (BB, plus 1 BB per limper)', open), field('3-bet size (x)', three), ...extra),
        advancedBox()));
  }

  /** Several sizes per decision, calls allowed, and the sizes after the flop: hidden until opened. */
  function advancedBox() {
    form.adv ||= {};
    const filled = Object.values(form.adv).some((x) => x === true || String(x ?? '').trim() !== '');
    const box = h('details', { class: 'advanced', open: filled || form.advOpen });
    box.addEventListener('toggle', () => { form.advOpen = box.open; });
    const input = ([key, label, placeholder, hint]) => {
      const el = h('input', { type: 'text', value: form.adv[key] ?? '', placeholder: placeholder ? `e.g. ${placeholder}` : '', spellcheck: false, autocomplete: 'off' });
      el.addEventListener('input', () => { form.adv[key] = el.value; });
      return field(label, el, hint || null);
    };
    const donk = h('input', { type: 'checkbox', checked: !!form.adv.donk });
    donk.addEventListener('change', () => { form.adv.donk = donk.checked; });
    const reset = h('button', { type: 'button', class: 'btn ghost small' }, 'Clear the advanced settings');
    reset.addEventListener('click', () => { form.adv = {}; form.advOpen = true; draw(); });
    const full = form.engine === 'full';
    box.append(
      h('summary', null, h('strong', null, 'Advanced tree'), h('span', { class: 'muted small' }, ' Several sizes per decision, calls allowed, and the sizes after the flop. Blank fields keep the settings above.')),
      h('div', { class: 'stack' },
        h('h3', null, 'Before the flop'),
        h('div', { class: 'form-grid' }, ADVANCED_FIELDS.preflop.map(input)),
        h('h3', null, 'After the flop'),
        full
          ? h('div', { class: 'stack' },
            h('div', { class: 'form-grid' }, ADVANCED_FIELDS.postflop.map(input)),
            h('label', { class: 'check' }, donk, 'Allow donk bets (a bet into the player who raised on the street before)'))
          : h('p', { class: 'small muted' }, 'Choose "Full hand, Monte Carlo" to bet after the flop.'),
        h('p', { class: 'small muted' }, 'Sizes are lists: "33, 75" offers both. Numbers take the unit of the field; you can also write 2.5bb, 3x, 75%, all-in. Every extra size makes the tree, the memory and the solve bigger.'),
        h('div', null, reset)));
    return box;
  }

  function runCard() {
    const go = h('button', { type: 'button', class: 'btn large' }, 'Solve');
    const err = h('div', { class: 'error-box', role: 'alert', hidden: true });
    const note = h('p', { class: 'small muted' });
    go.addEventListener('click', async () => {
      err.hidden = true;
      go.disabled = true;
      try {
        caps ||= await capSettings().catch(() => ({}));
        const args = await argsOf(form, caps);
        const mc = form.engine === 'full';
        if (mc) {
          note.textContent = 'Checking the memory this needs...';
          const m = await solver.memoryOf(args);
          note.textContent = `The tree needs ${(m.bytes / 1e9).toFixed(1)} GB of memory.`;
          if (!(await solver.memoryOk(args, m))) { note.textContent = 'Not solved: the tree needs more memory than this machine has.'; return; }
        }
        state.cashForm = form;
        startSolve({
          memoryChecked: mc,
          kind: 'cash', name: form.name || 'Cash game', form: structuredClone(form), args,
          engine: mc ? 'monte_carlo' : 'enumerated', iterations: mc ? form.samples : form.iterations,
          seats: seatLabels(form.players), bb: form.bb, increment: Number(form.increment) || 1, model: 'chip', prizePool: null,
        });
      } catch (e) {
        err.textContent = e.message;
        err.hidden = false;
      } finally {
        go.disabled = false;
      }
    });
    return card(null, { label: 'Solve' }, h('div', { class: 'row' }, go, note), err,
      solver.busy() ? h('p', { class: 'small muted' }, 'A calculation is running; solving this spot stops it.') : null);
  }

  draw();
  return { el, dispose: () => { state.cashForm = form; } };
}
