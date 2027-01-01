// theta app: the payout model in the Postflop form: Chip EV, ICM (this table, or with the rest of the field), Satellite,
// FGS and the continuation model; bounties; everyone's stacks, as a list or by seat. The data and what is sent:
// payouts.js. Every field has the API's name as data-arg.
//
//   payoutSection({ f, save, redraw })   the section's nodes; f is edited in place
import { run } from './api.js';
import { blindOf, inChips, kept, keptList, noAnte, shown, shownList, unitText } from './amounts.js';
import { h, field, listField, num, text, select, segmented, button, toast, fmt } from './ui.js';
import { argumentsOf } from './refusals.js';
import { ANTE_CHOICES, BOUNTIES, MODELS, bountySeats, bySeat, chooseAnte, dealtIn, inBb, isTournament, livePositions, playsOn, listTheSeats, resizeTable, standing, tableSize, unusedText } from './payouts.js';
import { POSITIONS, positionOf, seatOf } from './positions.js';
import { exact, listText, numbersIn } from './typed.js';

export function payoutSection({ f, save, redraw, models = MODELS.map((m) => m[0]), target = true }) {
  const where = h('span', { class: 'small muted', role: 'status' });
  const note = () => { where.textContent = standing(f); };
  const set = (k) => (v) => { f[k] = v ?? ''; save(); note(); };
  const arg = (name, el, wide = false) => { el.dataset.arg = name; if (wide) el.classList.add('wide'); return el; };
  const nf = (label, k, name, { hint, ...o } = {}) => arg(name, field(label, num(f[k], { label, ...o, onInput: set(k) }), hint));
  // Amounts in the form's unit: a number, a list of stacks.
  const unit = unitText(f);
  const af = (label, k, name, { hint, ...o } = {}) => arg(name, field(`${label} (${unit})`, num(shown(f, f[k]), { label, ...o, ...(blindOf(f) !== 1 ? { step: 'any', max: null } : {}), onInput: (v) => set(k)(kept(f, v)) }), hint));
  const lf = (label, k, name, { hint, ...o } = {}) => arg(name, field(label, listField(text(shownList(f, f[k]), { mono: true, label, ...o, onInput: (v) => set(k)(keptList(f, v)) })), hint));
  const tf = (label, k, name, { hint, ...o } = {}) => arg(name, field(label, text(f[k], { mono: true, label, ...o, onInput: set(k) }), hint));
  /** The same for a list of prizes. */
  const pf = (label, k, name, { hint, ...o } = {}) => arg(name, field(label, listField(text(f[k], { mono: true, label, ...o, onInput: set(k) })), hint));
  const check = (label, k, name, title) => arg(name, h('label', { class: 'check', title }, h('input', { type: 'checkbox', checked: !!f[k], onchange: (e) => { f[k] = e.target.checked; save(); redraw(); } }), label));

  const model = arg('equity.model', select(MODELS.filter((m) => models.includes(m[0])).map(([v, l]) => [v, l]), f.model, (v) => {
    // The next hands are played from the seats: a table of the stacks known so far, to correct. It stays by seat after.
    if (playsOn(f)) f.seated = true;
    // The 3-way form: a table from an earlier spot is not this one's. Chip EV has the players' own stacks.
    const own = f.live && !isTournament(f) && isTournament({ model: v }) && f.players.some((p) => numbersIn(f.table)[seatOf(p.pos, numbersIn(f.table).length, f.deadSb)] !== Number(p.stack));
    f.model = v;
    if (own || (bySeat(f) && (!f.seated || !numbersIn(f.table).length))) { seatTheStacks(f); f.seated = true; }
    save(); redraw();
  }, { label: 'Payout model' }));
  const tip = MODELS.find((m) => m[0] === f.model)?.[2];
  const head = field('Payout model', model, tip);
  if (!isTournament(f)) return [head];
  note();
  const out = [head, where];
  if (unusedText(f)) out.push(h('p', { class: 'small warn-text', role: 'status' }, unusedText(f)));
  const milestone = f.model === 'satellite' && String(f.satTarget ?? '').trim() !== '';

  if (f.model === 'satellite') {
    out.push(h('div', { class: 'grid3' }, nf('Seats', 'satSeats', 'equity.seats', { min: 1, step: 1 }), nf('A seat is worth', 'satValue', 'equity.seat_value', { min: 0, hint: 'EVs are in this' }),
      target ? arg('equity.milestone.target', field(`Target stack (${unit})`, num(shown(f, f.satTarget), { above: 0, label: 'Target stack', onInput: (v) => { const had = String(f.satTarget ?? '') !== ''; set('satTarget')(kept(f, v)); if (had !== (v != null)) redraw(); } }), 'blank: none; reaching it wins a seat')) : h('span')),
    pf('Prizes after the seats', 'satExtra', 'equity.extra', { placeholder: 'none', hint: 'bubble cash, best first' }));
  } else out.push(pf('Payouts, 1st first', 'payouts', 'equity.payouts', { placeholder: '50, 30, 20', hint: 'all of them, or the ones still open' }));

  // ---------- the stacks ----------
  const seated = bySeat(f);
  if (f.live) out.push(h('span', { class: 'fld-l' }, `Everyone's stacks behind (${unit})`));
  else out.push(h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, `Stacks behind (${unit})`),
    segmented([['list', 'As a list'], ['seat', 'By seat']], seated ? 'seat' : 'list', (v) => {
      if (playsOn(f) && v === 'list') { toast('The next hands are played from the seats.'); redraw(); return; }
      // The stacks (and bounties) go along: each stays with its player.
      if (v === 'list' && !listTheSeats(f)) { toast(`There is no ${f.oopPos} and ${f.ipPos} at a table of ${tableSize(f)}.`, 'error'); redraw(); return; }
      if (v === 'seat') seatTheStacks(f);
      f.seated = v === 'seat';
      save(); redraw();
    }, { label: 'Stacks', small: true })));
  if (seated) out.push(seatTable({ f, save, redraw, note, arg }));
  else out.push(h('div', { class: 'grid2' }, lf('Both players', 'behind', 'table.stacks', { placeholder: 'the effective stack each', hint: `${f.oopPos}, ${f.ipPos}: out of position first` }), lf('Others at the table', 'others', 'table.other_stacks', { placeholder: 'players not in the hand' })));

  // ---------- the other tables ----------
  if (!playsOn(f) && !milestone) out.push(fieldPart({ f, save, redraw, note, arg, nf }));

  // ---------- bounties ----------
  if (f.model !== 'continuation' && !milestone) {
    out.push(arg('equity.bounty', field('Bounties', select(BOUNTIES, f.bountyMode || 'none', (v) => { f.bountyMode = v; save(); redraw(); }, { label: 'Bounties' }), f.bountyMode && f.bountyMode !== 'none' ? 'in the prizes\' unit' : null)));
    if (f.bountyMode === 'ko') out.push(nf('Bounty on every player', 'koAmount', 'equity.bounty.amount', { min: 0 }));
    if (f.bountyMode === 'mystery') {
      out.push(h('div', { class: 'grid2' }, nf('Left in the envelopes', 'mysteryPool', 'equity.bounty.amount', { min: 0, hint: 'every player is worth the average' }), nf('Envelopes left', 'mysteryEnvelopes', 'equity.bounty.amount', { min: 1, step: 1 })));
    }
    if (f.bountyMode === 'pko') {
      if (!seated) out.push(pf('Bounties', 'bounties', 'equity.bounty.bounties', { hint: `in this order: ${bountySeats(f).join(', ')}` }));
      out.push(h('div', { class: 'grid2' }, nf('Share of the bounty won in cash (%)', 'pkoFactor', 'equity.bounty.factor', { min: 1, max: 100, hint: 'the rest goes on the winner\'s head' }),
        numbersIn(f.fieldStacks).length && !playsOn(f) ? nf('Average bounty at the other tables', 'otherBounty', 'equity.other_bounty', { min: 0 }) : h('span')));
    }
  }

  // ---------- the next hands ----------
  if (playsOn(f)) {
    out.push(check('Moving button', 'movingButton', 'table.moving_button', 'After a bust-out the button moves to a player still in; off: the dead button rule'));
  }
  if (f.model === 'fgs') {
    out.push(h('div', { class: 'grid2' }, tf('Future hands counted', 'fgsDepth', 'equity.depth', { placeholder: 'automatic', hint: 'each one takes several times longer' }), nf('In 3-way pots', 'fgsDepth3', 'equity.depth_3way', { min: 0, step: 1, placeholder: '1' })),
      h('details', { class: 'sec-more', open: String(f.nextAt ?? '') !== '' || null, 'data-arg': 'equity.next_level' }, h('summary', null, 'Blinds go up'),
        h('div', { class: 'sec-more-b' }, h('div', { class: 'grid4' }, nf('Blinds go up in (hands)', 'nextAt', 'equity.next_level.at_depth', { min: 1, step: 1 }), af('SB', 'nextSb', 'equity.next_level.small_blind', { min: 0 }), af('BB', 'nextBb', 'equity.next_level.big_blind', { min: 0 }), af('Ante', 'nextAnte', 'equity.next_level.ante', { min: 0, label: 'Raised ante', placeholder: '0 for none' })),
          // (With an ante now, the same players pay the raised one.)
          noAnte(f) ? arg('equity.next_level.ante', field('Its ante from', select([['', 'Choose'], ...ANTE_CHOICES.slice(2)], f.nextAnteType || '', (v) => { chooseAnte(f, v, { raised: true }); save(); redraw(); }, { label: 'Raised ante from' }))) : null,
          blindOf(f) !== 1 ? null : h('small', { class: 'fld-h' }, 'in today\'s big blinds'))));
  }
  if (f.model === 'continuation') {
    out.push(h('div', { class: 'grid3' }, nf('Solve exactly from (players left)', 'contPlayers', 'equity.players', { min: 2, max: 4, step: 1, placeholder: '3', hint: 'more left: ICM; 4 takes far longer' }), nf('Stack grid (steps)', 'contSteps', 'equity.steps', { min: 6, step: 1, placeholder: '60', hint: 'finer: longer' }), nf('Players in a pot', 'contPot', 'equity.max_active', { min: 2, max: 3, step: 1, placeholder: '2', hint: '3: about 10 times longer' })));
  }
  return out;
}

/** A first table from the list of stacks: the players of the pot in their seats, the others in the rest as they are listed. */
export function seatTheStacks(f) {
  const others = numbersIn(f.others).filter((x) => x > 0);
  const behind = numbersIn(f.behind);
  const live = livePositions(f);
  const own = f.players ? f.players.map((p) => Number(p.stack) || 0) : behind.length === 2 ? behind : live.map(() => Number(f.stack) || 0);
  const back = (p) => POSITIONS.indexOf(p);
  // The others given, else everyone dealt in (who folded says it), else as many seats as the two positions need.
  let n = Math.min(9, others.length ? live.length + others.length : dealtIn(f));
  while (n < 9 && live.some((p) => seatOf(p, n, f.deadSb) < 0)) n++;
  const xs = Array(n).fill(null);
  live.forEach((p, i) => { const s = seatOf(p, n, f.deadSb); if (s >= 0 && back(p) >= 0) xs[s] = own[i]; });
  // Bounties in the list's order (OOP, IP, the others) go to the seats of their players.
  const heads = numbersIn(f.bounties);
  const two = live.map((p) => seatOf(p, n, f.deadSb));
  if (!f.live && heads.length === n && others.length === n - 2) {
    const rest = heads.slice(2);
    f.bounties = listText(xs.map((_, i) => (two.includes(i) ? heads[two.indexOf(i)] : rest.shift())));
  }
  for (let i = 0; i < n; i++) if (xs[i] == null) xs[i] = others.shift() ?? (Number(f.stack) || Math.max(...own));
  f.table = listText(xs);
}

/** Every seat with its stack (and bounty), the two players marked; how many are at the table; a dead small blind. */
function seatTable({ f, save, redraw, note, arg }) {
  const n = Math.max(2, tableSize(f));
  const stacks = numbersIn(f.table);
  const pko = f.bountyMode === 'pko' && f.model !== 'continuation';
  const bounties = numbersIn(f.bounties);
  const put = (list, k, i) => (v) => { list[i] = v ?? 0; for (let j = 0; j < n; j++) list[j] ??= 0; f[k] = listText(list.slice(0, n)); save(); note(); };
  const rows = Array.from({ length: n }, (_, i) => {
    const pos = positionOf(i, n, f.deadSb) || `Seat ${i + 1}`;
    const role = f.live ? (f.live.includes(pos) ? 'in' : '') : pos === f.oopPos || (n === 2 && i === 1) ? 'OOP' : pos === f.ipPos || (n === 2 && i === 0) ? 'IP' : '';
    return h('tr', { class: role ? 'in' : null }, h('th', { scope: 'row' }, pos), h('td', { class: 'small muted' }, role),
      h('td', null, num(shown(f, stacks[i]), { needs: true, min: 0, label: `Stack of the ${pos}`, onInput: (v) => put(stacks, 'table', i)(kept(f, v)) })),
      pko ? h('td', null, num(bounties[i] ?? '', { min: 0, label: `Bounty of the ${pos}`, onInput: put(bounties, 'bounties', i) })) : null);
  });
  const size = select(Array.from({ length: 8 }, (_, i) => [i + 2, String(i + 2)]), n, (v) => {
    f.table = resizeTable(f.table, Number(v), Number(f.stack) || 0);
    if (pko) f.bounties = resizeTable(f.bounties, Number(v), bounties[0] || 0);
    save(); redraw();
  }, { label: 'Players at the table' });
  return arg('table.table_stacks table.seats equity.bounty.bounties', h('div', { class: 'po-seats' },
    h('div', { class: 'row', style: { alignItems: 'center' } }, field('Players', size),
      h('label', { class: 'check', title: 'Nobody posted the small blind this hand' }, h('input', { type: 'checkbox', checked: !!f.deadSb, onchange: (e) => { f.deadSb = e.target.checked; save(); redraw(); } }), 'Dead small blind')),
    h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th'), h('th', null, `Behind (${unitText(f)})`), pko ? h('th', null, 'Bounty') : null)), h('tbody', null, rows))));
}

/** The other tables: none, or their stacks: typed, pasted or generated from players left and the average. */
function fieldPart({ f, save, redraw, note, arg, nf }) {
  const xs = numbersIn(f.fieldStacks).filter((x) => x !== 0);
  const sum = xs.length ? `${fmt.num(xs.length, 0)} players, average ${fmt.num(shown(f, xs.reduce((a, b) => a + b, 0) / xs.length), 1)}${inChips(f) ? ' chips' : 'bb'}` : 'none: everyone left is at this table';
  const area = h('textarea', { class: 'mono', rows: 3, spellcheck: 'false', 'aria-label': `Stacks at the other tables (${unitText(f)})`, value: shownList(f, f.fieldStacks || ''), placeholder: '28.4, 12, 51' });
  listField(area);
  area.addEventListener('input', () => { f.fieldStacks = keptList(f, area.value); save(); note(); });
  area.addEventListener('change', () => redraw());
  /** What the generator is asked, in chips at 100 a big blind: it makes whole chips. `blind`: the form's own. */
  function asked() {
    const left = Math.round(Number(f.fieldLeft)); const at = tableSize(f);
    if (!(left > at)) throw new Error(`Players left: more than the ${at} at this table.`);
    if (!(Number(f.fieldAvg) > 0)) throw new Error('Enter the average stack.');
    const here = bySeat(f) ? numbersIn(f.table) : [...(numbersIn(f.behind).length === 2 ? numbersIn(f.behind) : [Number(f.stack), Number(f.stack)]), ...numbersIn(f.others)];
    const blind = blindOf(f);
    return { blind, stacks: here.map((x) => Math.round((x / blind) * 100)), big_blind: 100, players: left, average: (Number(f.fieldAvg) / blind) * 100 };
  }
  const make = button('Generate', async () => {
    make.disabled = true;
    try {
      const { blind, ...args } = argumentsOf(make, asked);
      const r = await run('mtt_stacks', args);
      f.fieldStacks = listText(r.other_stacks.map((x) => exact(inBb(x, 100) * blind)));
      save(); redraw();
    } catch (e) { toast(e, 'error'); make.disabled = false; }
  }, { kind: 'sm', title: 'Stacks for the other tables: log-normal around the average, as HRC makes them' });
  return h('details', { class: 'sec-more', open: xs.length ? true : null, 'data-arg': 'equity.other_stacks' }, h('summary', null, 'Other tables ', h('span', { class: 'small muted' }, sum)),
    h('div', { class: 'sec-more-b' }, h('div', { class: 'row' }, nf('Players left', 'fieldLeft', 'equity.other_stacks', { min: 3, step: 1 }), arg('equity.other_stacks', field(`Average (${unitText(f)})`, num(shown(f, f.fieldAvg), { min: 0, label: 'Average', onInput: (v) => { f.fieldAvg = kept(f, v) ?? ''; save(); note(); } }))), make),
      field(`Their stacks (${unitText(f)})`, area, 'the pot of this hand counts for the two players'),
      f.model === 'icm' && xs.length ? arg('equity.method', field('ICM method', select([['auto', 'Automatic'], ['de', 'DE-ICM'], ['hrc', 'As HRC']], f.mttMethod || 'auto', (v) => { f.mttMethod = v; save(); redraw(); }, { label: 'Tournament ICM computed' }), (f.mttMethod || 'auto') === 'auto' ? 'by the players left, decided anew for every solve' : `chosen by hand: stays, whatever the field${f.mttMethod === 'hrc' ? '; an approximation from 100 players elsewhere' : ''}`)) : null,
      xs.length ? button('No other tables', () => { f.fieldStacks = ''; save(); redraw(); }, { kind: 'ghost sm' }) : null));
}
