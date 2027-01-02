// theta app: the ICM calculator (operations icm, icm_bust_outs, bubble_factors, bubble_export). The table's
// stacks in big blinds and the rest of the field; a payout list (or a structure, or a typical
// curve) or satellite seats with the cash behind them. Out: each player's equity (seat chance in a satellite), the bubble
// factors / risk premiums between the players at the table, and what each bust-out elsewhere is
// worth to a player who folds ("folding into a seat"). At most 20 stacks (the icm operation).
//
//   icmTool()  the Tools page tab: { el, run }

import { run } from './api.js';
import { CHIPS, isMilestone, postChips, typedOthers, typicalPayouts } from './spot.js';
import { seatLabels } from './positions.js';
import { h, clear, fmt, field, listField, num, select, segmented, button, toast, named, problemEl, store, showProblem } from './ui.js';
import { argumentsOf } from './refusals.js';
import { bubbleGrid } from './bubble.js';
import { listText, othersIn, prizesIn } from './typed.js';

const DEFAULTS = { mode: 'payouts', stacks: [12, 31, 7, 22, 45, 18], others: '', seats: 10, seatValue: 215, cash: '', payouts: '50, 30, 20', paid: 9, pool: 100000, show: 'bf', hero: 0, chipsTo: 'biggest' };

/** Who gets the chips of a player who busts (icm_bust_outs' chips_to), beside a seat by its number. */
const CHIPS_TO = [['biggest', 'The biggest stack'], ['others', 'The others but you, by stack'], ['player', 'You']];

/** The prizes of the form's fields, first place first: a satellite's equal seats, then its cash. */
export function prizesOf(f) {
  if (f.mode !== 'satellite') return prizesIn(f.payouts);
  return [...Array(Math.round(Number(f.seats) || 0)).fill(Number(f.seatValue) || 1), ...prizesIn(f.cash, 'Cash after the seats', 'equity.extra')];
}

/** Whether the `left` players still in are all paid the same, whoever goes out first (a place past the prizes pays 0). */
export const nothingAtStake = (prizes, left) => Array.from({ length: left }, (_, i) => prizes[i] ?? 0).every((x, _, all) => x === all[0]);

/** The Preflop page's tournament form as this page's fields, and what this page cannot hold of it: { fields, lost: [text] }. */
export function fieldsFromSpot(t) {
  const fields = { stacks: t.stacks.map(Number) };
  if (t.model === 'satellite') Object.assign(fields, { mode: 'satellite', seats: t.satSeats, seatValue: t.satValue, cash: t.satExtra || '' });
  else Object.assign(fields, { mode: 'payouts', payouts: t.payouts });
  const rest = Math.max(0, Math.round(t.left || 0) - t.stacks.length);
  fields.others = listText(typedOthers(t) || Array(rest).fill(t.avgStack || 20));
  const target = isMilestone(t);
  const pays = { ko: Number(t.koAmount) > 0, pko: (t.bounties || []).slice(0, t.stacks.length).some((x) => x > 0) || (rest > 0 && Number(t.otherBounty) > 0), mystery: Number(t.mysteryPool) > 0 }[t.bountyMode];
  const lost = [];
  if (pays && t.model !== 'chip' && t.model !== 'continuation' && !target) lost.push('the bounties');
  if (target) lost.push('the target stack that wins a seat');
  if (t.model === 'fgs' || (t.model === 'satellite' && t.satFgs && !target)) lost.push('the next hands (FGS)');
  if (t.model === 'continuation') lost.push('the continuation model');
  if (t.model === 'chip') lost.push('chip EV (the payouts are those left in its form)');
  return { fields, lost };
}

export function icmTool() {
  const f = { ...DEFAULTS, ...store.get('tools.icm', {}) };
  // What the tournament spot had and this page does not: stands, whatever is changed after, until it is closed or a spot is taken over again.
  const lostEl = h('p', { class: 'small tl-warn', role: 'status' });
  const drawLost = () => { lostEl.hidden = !f.lost?.length; clear(lostEl, f.lost?.length ? [`Not taken over from the spot, and not in these numbers: ${f.lost.join(', ')}. `, h('button', { type: 'button', class: 'btn ghost sm', title: 'Close', 'aria-label': 'Close this note', onclick: () => { f.lost = []; save(); drawLost(); } }, '×')] : null); };
  const save = () => store.set('tools.icm', f);
  const form = h('div', { class: 'tl-form' });
  const out = h('div', { class: 'tl-out', 'aria-live': 'polite' });
  const errEl = h('p', { class: 'err', role: 'alert', hidden: true });
  const bubbleLine = h('p', { class: 'small', role: 'status' });
  const calcBtn = button('Calculate', () => calculate(), { kind: 'primary', keys: '⌘↵' });

  function drawBubble() {
    let left = f.stacks.length;
    try { left += othersIn(f.others, 'Other players').length; } catch { /* shown on Calculate */ }
    let paid = 0;
    let still = false; // everyone is paid, and the prizes still differ
    try { const p = prizesOf(f); paid = f.mode === 'satellite' ? Number(f.seats) || 0 : p.length; still = !nothingAtStake(p, left); } catch { paid = 0; }
    const away = left - paid;
    const what = f.mode === 'satellite' ? 'seats' : 'paid';
    bubbleLine.className = `small ${away === 1 ? 'tl-warn' : away <= 0 && !still ? 'err' : 'muted'}`;
    bubbleLine.textContent = away > 1 ? `${left} players, ${paid} ${what}: ${away} from the money.`
      : away === 1 ? `${left} players, ${paid} ${what}: this is the bubble.`
        : `${left} players and ${paid} ${what}: ${still ? 'everyone is in the money, and plays for the higher prizes' : 'everyone is paid the same, nothing is at stake'}.`;
  }

  function draw() {
    const labels = seatLabels(f.stacks.length);
    const count = select([2, 3, 4, 5, 6, 7, 8, 9, 10].map((n) => [n, `${n} players`]), f.stacks.length, (v) => {
      const n = Number(v);
      const s = f.stacks.slice(-n);
      while (s.length < n) s.unshift(20);
      f.stacks = s;
      f.hero = Math.min(f.hero, n - 1);
      save(); draw();
    }, { label: 'Players at the table' });
    const seats = h('div', { class: 'seats no-bounty' }, h('span', { class: 'hdr' }, 'Seat'), h('span', { class: 'hdr' }, 'Stack (bb)'),
      labels.map((l, i) => [h('span', { class: 'seat-n' }, l), num(f.stacks[i], { needs: true, min: 0.1, step: 0.5, label: `${l} stack in big blinds`, onInput: (v) => { f.stacks[i] = v; save(); drawBubble(); } })]));
    const modeSeg = segmented([['payouts', 'Payout list'], ['satellite', 'Satellite seats']], f.mode, (v) => { f.mode = v; save(); draw(); }, { label: 'Payouts', small: true });
    const model = [];
    if (f.mode === 'satellite') {
      const cash = listField(h('input', { type: 'text', value: f.cash, placeholder: 'none' }));
      cash.addEventListener('input', () => { f.cash = cash.value; save(); });
      model.push(h('div', { class: 'grid2' },
        field('Seats awarded', num(f.seats, { needs: true, int: true, min: 1, step: 1, onInput: (v) => { f.seats = v; save(); drawBubble(); } })),
        field('Seat value ($)', num(f.seatValue, { min: 0, step: 1, onInput: (v) => { f.seatValue = v; save(); } }))),
        field('Cash after the seats ($)', cash, 'For the places right after the seats, separated by commas'));
    } else {
      const pay = h('textarea', { class: 'mono', rows: 2, spellcheck: 'false' });
      pay.value = f.payouts;
      listField(pay);
      pay.addEventListener('input', () => { f.payouts = pay.value; save(); drawBubble(); });
      model.push(named('equity.payouts', field('Payouts ($), first place first', pay)),
        h('div', { class: 'rin-btns' },
          button('Pick a structure…', () => pick(), { kind: 'sm' }),
          button('Typical curve…', () => typical(), { kind: 'sm', title: 'A typical payout curve for a number of places and a prize pool' })));
    }
    const others = h('textarea', { class: 'mono', rows: 2, spellcheck: 'false', placeholder: 'e.g. 30, 25, 19, 40' });
    others.value = f.others;
    listField(others);
    others.addEventListener('input', () => { f.others = others.value; save(); drawBubble(); });
    clear(form,
      h('div', { class: 'row tl-head' }, h('h3', null, 'Stacks'), button('Use my tournament spot', () => fromSpot(), { kind: 'ghost sm', title: 'The stacks and payouts of the Preflop page\'s tournament form' })),
      lostEl, field('Players at the table', count), seats,
      h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Payouts'), modeSeg), ...model,
      named('equity.other_stacks', field('Other players in the tournament (bb)', others, 'Their stacks, separated by commas. Empty if everyone is at this table.')),
      bubbleLine, h('div', { class: 'row' }, calcBtn), errEl);
    drawBubble();
  }
  async function pick() {
    const { pickStructure } = await import('./structures.js');
    try { const s = await pickStructure(); if (!s) return; f.payouts = listText(s.payouts); f.mode = 'payouts'; save(); draw(); } catch (e) { toast(e, 'error'); }
  }
  async function typical() {
    const { dialog } = await import('./ui.js');
    const paid = num(f.paid, { needs: true, int: true, min: 1, step: 1, label: 'Places paid' });
    const pool = num(f.pool, { min: 0, label: 'Prize pool' });
    const ok = await dialog({ title: 'A typical payout curve', body: [h('div', { class: 'grid2' }, field('Places paid', paid), field('Prize pool ($)', pool))], buttons: [['Cancel', null], ['Fill', true, 'primary']], width: 400 });
    if (!ok) return;
    f.paid = Number(paid.value); f.pool = Number(pool.value);
    f.payouts = typicalPayouts(f.paid, f.pool).join(', ');
    f.mode = 'payouts';
    save(); draw();
  }
  function fromSpot() {
    const t = store.get('preflop.tForm', null);
    if (!t?.stacks?.length) { toast('Set up a tournament on the Preflop page first.'); return; }
    let taken;
    try { taken = fieldsFromSpot(t); } catch (e) { toast(e, 'error'); return; }
    Object.assign(f, taken.fields, { hero: Math.min(f.hero, t.stacks.length - 1), lost: taken.lost });
    save(); drawLost(); draw();
    toast('The tournament spot of the Preflop page');
  }

  /** What is asked: the stacks in chips, the payouts, and of a satellite the value of a seat. */
  function asked() {
    const table = f.stacks.map(postChips);
    if (table.some((s) => !(s > 0))) throw new Error('Every seat needs a stack above 0.');
    const others = othersIn(f.others, 'Other players').map(postChips);
    const all = [...table, ...others];
    const prizes = prizesOf(f);
    if (!prizes.length) throw new Error('Enter the payouts.');
    const satellite = f.mode === 'satellite';
    const paid = satellite ? Math.round(Number(f.seats) || 0) : prizes.length;
    const payouts = prizes.slice(0, all.length);
    if (nothingAtStake(payouts, all.length)) throw new Error(`${all.length} players and ${paid} ${satellite ? 'seats' : 'prizes'}: everyone is paid the same, nothing is at stake.`);
    if (all.length > 20) throw new Error('The ICM calculator takes at most 20 stacks in all. For a bigger field, enter the table and a few typical stacks for the rest.');
    const equity = others.length ? { model: 'mtt_icm', payouts, other_stacks: others } : { model: 'icm', payouts: payouts.slice(0, table.length) };
    return { table, others, all, paid, payouts, equity, satellite };
  }
  async function calculate() {
    errEl.hidden = true;
    calcBtn.disabled = true;
    try {
      const { table, others, all, paid, payouts, equity, satellite } = argumentsOf(calcBtn, asked);
      clear(out, h('p', { class: 'small muted' }, 'Calculating…'));
      const [icm, bf, rp] = await Promise.all([
        run('icm', { stacks: all, payouts }),
        run('bubble_factors', { stacks: table, equity }),
        run('bubble_export', { stacks: table, big_blind: CHIPS, equity, format: 'rp_csv' }),
      ]);
      // The chance of a seat is the equity where a seat is worth 1 and nothing else is paid.
      const seats = satellite ? Array(Math.min(paid, all.length)).fill(1) : null;
      const chance = seats && (await run('icm', { stacks: all, payouts: seats })).equities;
      drawResults({ table, others, payouts, all, icm: icm.equities, bf, rp, seats, chance });
    } catch (e) {
      clear(out);
      showProblem(errEl, e, form);
    } finally { calcBtn.disabled = false; }
  }

  function drawResults(r) {
    const labels = seatLabels(r.table.length);
    const names = [...labels, ...r.others.map((_, i) => `Field ${i + 1}`)];
    const pool = r.payouts.reduce((a, b) => a + b, 0);
    const total = r.all.reduce((a, b) => a + b, 0);
    const sat = !!r.chance;
    const largest = Math.max(...r.icm);
    const eqTable = h('table', { class: 'tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Player'), h('th', { class: 'num' }, 'Stack (bb)'), h('th', { class: 'num' }, 'Chips'),
        sat ? h('th', { class: 'num' }, 'Seat chance') : null, h('th', { class: 'num' }, 'Equity ($)'), h('th', { class: 'num' }, 'Prize pool'), h('th', null, h('span', { class: 'sr-only' }, 'Bar')))),
      h('tbody', null, names.map((n, i) => h('tr', null,
        h('td', null, n), h('td', { class: 'num' }, fmt.bb(r.all[i] / CHIPS)), h('td', { class: 'num' }, fmt.pct1(r.all[i] / total)),
        sat ? h('td', { class: 'num' }, fmt.pct1(r.chance[i])) : null,
        h('td', { class: 'num' }, fmt.money(r.icm[i])), h('td', { class: 'num' }, fmt.pct1(r.icm[i] / pool)),
        h('td', { class: 'tl-barc' }, h('span', { class: 'tl-bar', style: { width: `${largest > 0 ? (r.icm[i] / largest) * 100 : 0}%` } }))))),
      h('tfoot', null, h('tr', null, h('td', null, 'Total'), h('td', { class: 'num' }, fmt.bb(total / CHIPS)), h('td'), sat ? h('td') : null, h('td', { class: 'num' }, fmt.money(r.icm.reduce((a, b) => a + b, 0))), h('td'), h('td'))));

    const gridBox = h('div');
    const paint = () => clear(gridBox, bubbleGrid({ bf: r.bf, rp: r.rp, show: f.show }));
    const which = segmented([['bf', 'Bubble factors'], ['rp', 'Risk premiums']], f.show, (v) => { f.show = v; save(); paint(); }, { label: 'The grid shows', small: true });
    paint();

    const hero = select(labels.map((l, i) => [i, l]), f.hero, null, { label: 'You are' });
    const seatOptions = labels.map((l, i) => [String(i), l]);
    const winner = select([...CHIPS_TO, ...seatOptions], [...CHIPS_TO, ...seatOptions].some(([v]) => v === f.chipsTo) ? f.chipsTo : 'biggest', null, { label: 'Their chips go to' });
    const box = h('div');
    let asked = 0;
    const drawBusts = async () => {
      const me = Number(hero.value);
      // (Your own seat is "You".)
      if (winner.value === String(me)) winner.value = 'player';
      for (const option of winner.options) option.hidden = option.value === String(me);
      Object.assign(f, { hero: me, chipsTo: winner.value }); save();
      const at = ++asked;
      const a = await run('icm_bust_outs', { stacks: r.all, payouts: r.seats || r.payouts, player: me, chips_to: /^\d/.test(f.chipsTo) ? Number(f.chipsTo) : f.chipsTo, at_table: r.table.length });
      if (at !== asked) return;
      const notInOneHand = 'Has fewer chips than the player who busts: it takes more than one hand';
      const winnerOf = (b) => (b.chips_to == null ? 'The others' : b.chips_to === me ? 'You' : names[b.chips_to]);
      const rows = a.busts.map((b) => h('tr', { class: b.in_one_hand ? '' : 'faint' }, h('td', null, names[b.player]), h('td', { class: 'num' }, fmt.bb(r.all[b.player] / CHIPS)), h('td', { title: b.in_one_hand ? null : notInOneHand }, `${winnerOf(b)}${b.in_one_hand ? '' : ' *'}`),
        h('td', { class: 'num' }, sat ? fmt.pct1(b.equity) : fmt.money(b.equity)),
        h('td', { class: 'num' }, sat ? `${fmt.signed(b.gain * 100, 1)} pts` : fmt.signed(b.gain, 2))));
      // (With nobody else at the table, the chips of who busts there are yours: then you did not fold.)
      const youWin = a.busts.length > 0 && a.busts.every((b) => b.chips_to === me);
      const folds = !a.busts.some((b) => b.chips_to === me);
      const then = youWin ? `If ${labels[me]} busts ${r.all.length === 2 ? names[1 - me] : 'another player'}:`
        : `If another player busts${folds ? ` while ${labels[me]} folds` : ''}${f.chipsTo === 'others' && folds ? ` (${labels[me]} gets none of the chips, the others at their table share them by the size of their stacks)` : ''}:`;
      clear(box,
        h('p', { class: 'small muted' }, `${labels[me]} ${sat ? `wins a seat ${fmt.pct1(a.equity)} of the time` : `is worth ${fmt.money(a.equity)}`} now. ${then}`),
        rows.length ? h('div', { class: 'tl-scroll' }, h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Busts'), h('th', { class: 'num' }, 'Stack (bb)'), h('th', null, 'Chips to'), h('th', { class: 'num' }, sat ? 'Seat chance' : 'Equity'), h('th', { class: 'num' }, 'Gain'))), h('tbody', null, rows)), a.busts.some((b) => !b.in_one_hand) ? h('p', { class: 'small muted' }, `* ${notInOneHand}.`) : null)
          : h('p', { class: 'small muted' }, `Nobody but ${labels[me]} and ${names[Number(f.chipsTo)]}, who gets the chips, is left to bust.`));
    };
    const redraw = () => drawBusts().catch((e) => clear(box, problemEl(e, { small: true })));
    for (const x of [hero, winner]) x.addEventListener('change', redraw);
    redraw();
    clear(out,
      h('section', { class: 'sec' }, h('div', { class: 'sec-t' }, sat ? 'Seat chances' : 'ICM equity'), h('div', { class: 'tl-scroll' }, eqTable)),
      h('section', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Bubble factors at the table', which), gridBox,
        h('p', { class: 'small faint' }, 'Row player calling an all-in of the column player. Darker cells: tighter calls.')),
      h('section', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Folding into a seat'), h('p', { class: 'small faint' }, 'What each bust-out elsewhere is worth to you without playing a hand: weigh it against the risk of a marginal all-in.'), h('div', { class: 'grid2' }, field('You are', hero), field('Their chips go to', winner)), box));
  }

  draw();
  drawLost();
  const el = h('div', { class: 'tl-cols' }, h('div', { class: 'tl-left' }, form), out);
  calculate();
  return { el, run: calculate };
}
