// theta app: the ICM calculator (operations icm, bubble_factors, bubble_export). The table's
// stacks in big blinds and the rest of the field; a payout list (or a structure, or a typical
// curve) or satellite seats. Out: each player's equity (seat chance in a satellite), the bubble
// factors / risk premiums between the players at the table, and what each bust-out elsewhere is
// worth to a player who folds ("folding into a seat"). At most 20 stacks (the icm operation).
//
//   icmTool()  the Tools page tab: { el, run }

import { run } from './api.js';
import { CHIPS, seatLabels, typicalPayouts } from './spot.js';
import { h, clear, fmt, field, num, select, segmented, button, toast, store } from './ui.js';
import { bubbleGrid } from './bubble.js';

const list = (t, name) => {
  const v = String(t || '').split(/[\s,;]+/).filter(Boolean).map((x) => Number(x.replace(/[$%]/g, '')));
  if (v.some((x) => !Number.isFinite(x) || x < 0)) throw new Error(`${name}: numbers separated by commas.`);
  return v;
};
const DEFAULTS = { mode: 'payouts', stacks: [12, 31, 7, 22, 45, 18], others: '', seats: 10, seatValue: 215, payouts: '50, 30, 20', paid: 9, pool: 100000, show: 'bf', hero: 0 };

export function icmTool() {
  const f = { ...DEFAULTS, ...store.get('tools.icm', {}) };
  const save = () => store.set('tools.icm', f);
  const form = h('div', { class: 'tl-form' });
  const out = h('div', { class: 'tl-out', 'aria-live': 'polite' });
  const errEl = h('p', { class: 'err', role: 'alert', hidden: true });
  const bubbleLine = h('p', { class: 'small', role: 'status' });
  const calcBtn = button('Calculate', () => calculate(), { kind: 'primary', keys: '⌘↵' });

  function drawBubble() {
    let left = f.stacks.length;
    try { left += list(f.others, 'Other players').length; } catch { /* shown on Calculate */ }
    let paid = 0;
    try { paid = f.mode === 'satellite' ? Number(f.seats) || 0 : list(f.payouts, 'Payouts').length; } catch { paid = 0; }
    const away = left - paid;
    const what = f.mode === 'satellite' ? 'seats' : 'paid';
    bubbleLine.className = `small ${away === 1 ? 'tl-warn' : away <= 0 ? 'err' : 'muted'}`;
    bubbleLine.textContent = away > 1 ? `${left} players, ${paid} ${what}: ${away} from the money.`
      : away === 1 ? `${left} players, ${paid} ${what}: this is the bubble.`
        : `${left} players and ${paid} ${what}: everyone is already ${f.mode === 'satellite' ? 'in a seat' : 'in the money'}.`;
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
      labels.map((l, i) => [h('span', { class: 'seat-n' }, l), num(f.stacks[i], { min: 0.1, step: 0.5, label: `${l} stack in big blinds`, onInput: (v) => { f.stacks[i] = v; save(); drawBubble(); } })]));
    const modeSeg = segmented([['payouts', 'Payout list'], ['satellite', 'Satellite seats']], f.mode, (v) => { f.mode = v; save(); draw(); }, { label: 'Payouts', small: true });
    const model = [];
    if (f.mode === 'satellite') {
      model.push(h('div', { class: 'grid2' },
        field('Seats awarded', num(f.seats, { min: 1, step: 1, onInput: (v) => { f.seats = v; save(); drawBubble(); } })),
        field('Seat value ($)', num(f.seatValue, { min: 0, step: 1, onInput: (v) => { f.seatValue = v; save(); } }))));
    } else {
      const pay = h('textarea', { class: 'mono', rows: 2, spellcheck: 'false' });
      pay.value = f.payouts;
      pay.addEventListener('input', () => { f.payouts = pay.value; save(); drawBubble(); });
      model.push(field('Payouts ($), first place first', pay),
        h('div', { class: 'rin-btns' },
          button('Pick a structure…', () => pick(), { kind: 'sm' }),
          button('Typical curve…', () => typical(), { kind: 'sm', title: 'A typical payout curve for a number of places and a prize pool' })));
    }
    const others = h('textarea', { class: 'mono', rows: 2, spellcheck: 'false', placeholder: 'e.g. 30, 25, 19, 40' });
    others.value = f.others;
    others.addEventListener('input', () => { f.others = others.value; save(); drawBubble(); });
    clear(form,
      h('div', { class: 'row tl-head' }, h('h3', null, 'Stacks'), button('Use my tournament spot', () => fromSpot(), { kind: 'ghost sm', title: 'The stacks and payouts of the Preflop page\'s tournament form' })),
      field('Players at the table', count), seats,
      h('div', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Payouts'), modeSeg), ...model,
      field('Other players in the tournament (bb)', others, 'Their stacks, separated by commas. Empty if everyone is at this table.'),
      bubbleLine, h('div', { class: 'row' }, calcBtn), errEl);
    drawBubble();
  }
  async function pick() {
    const { pickStructure } = await import('./structures.js');
    try { const s = await pickStructure(); if (!s) return; f.payouts = s.payouts.join(', '); f.mode = 'payouts'; save(); draw(); } catch (e) { toast(e.message, 'error'); }
  }
  async function typical() {
    const { dialog } = await import('./ui.js');
    const paid = num(f.paid, { min: 1, step: 1, label: 'Places paid' });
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
    f.stacks = t.stacks.map(Number);
    if (t.model === 'satellite') { f.mode = 'satellite'; f.seats = t.satSeats; f.seatValue = t.satValue; } else { f.mode = 'payouts'; f.payouts = t.payouts; }
    const rest = Math.max(0, Math.round(t.left || 0) - t.stacks.length);
    f.others = rest ? Array(rest).fill(t.avgStack || 20).join(', ') : '';
    f.hero = Math.min(f.hero, f.stacks.length - 1);
    save(); draw();
    toast('The tournament spot of the Preflop page');
  }

  async function calculate() {
    errEl.hidden = true;
    calcBtn.disabled = true;
    try {
      const table = f.stacks.map((s) => Math.round(Number(s) * CHIPS));
      if (table.some((s) => !(s > 0))) throw new Error('Every seat needs a stack above 0.');
      const others = list(f.others, 'Other players').map((s) => Math.round(s * CHIPS)).filter((s) => s > 0);
      const payouts = f.mode === 'satellite' ? Array(Math.round(Number(f.seats) || 0)).fill(Number(f.seatValue) || 1) : list(f.payouts, 'Payouts');
      if (!payouts.length) throw new Error('Enter the payouts.');
      const all = [...table, ...others];
      if (payouts.length >= all.length) throw new Error(`${all.length} players and ${payouts.length} ${f.mode === 'satellite' ? 'seats' : 'prizes'}: everyone is already paid.`);
      if (all.length > 20) throw new Error('The ICM calculator takes at most 20 stacks in all. For a bigger field, enter the table and a few typical stacks for the rest.');
      const equity = others.length ? { model: 'mtt_icm', payouts, other_stacks: others } : { model: 'icm', payouts: payouts.slice(0, table.length) };
      clear(out, h('p', { class: 'small muted' }, 'Calculating…'));
      const [icm, bf, rp] = await Promise.all([
        run('icm', { stacks: all, payouts }),
        run('bubble_factors', { stacks: table, equity }),
        run('bubble_export', { stacks: table, big_blind: CHIPS, equity, format: 'rp_csv' }),
      ]);
      // A bust-out elsewhere: the ICM of the field without that player.
      const busts = await Promise.all(all.map((_, j) => (all.length > 2 ? run('icm', { stacks: all.filter((__, k) => k !== j), payouts: payouts.slice(0, all.length - 1) }) : Promise.resolve(null))));
      drawResults({ table, others, payouts, all, icm: icm.equities, bf, rp, busts });
    } catch (e) {
      clear(out);
      errEl.textContent = e.message;
      errEl.hidden = false;
    } finally { calcBtn.disabled = false; }
  }

  function drawResults(r) {
    const labels = seatLabels(r.table.length);
    const names = [...labels, ...r.others.map((_, i) => `Field ${i + 1}`)];
    const pool = r.payouts.reduce((a, b) => a + b, 0);
    const total = r.all.reduce((a, b) => a + b, 0);
    const sat = f.mode === 'satellite';
    const seatValue = Number(f.seatValue) || 1;
    const largest = Math.max(...r.icm);
    const eqTable = h('table', { class: 'tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Player'), h('th', { class: 'num' }, 'Stack (bb)'), h('th', { class: 'num' }, 'Chips'),
        sat ? h('th', { class: 'num' }, 'Seat chance') : null, h('th', { class: 'num' }, 'Equity ($)'), h('th', { class: 'num' }, 'Prize pool'), h('th', null, h('span', { class: 'sr-only' }, 'Bar')))),
      h('tbody', null, names.map((n, i) => h('tr', null,
        h('td', null, n), h('td', { class: 'num' }, fmt.bb(r.all[i] / CHIPS)), h('td', { class: 'num' }, fmt.pct1(r.all[i] / total)),
        sat ? h('td', { class: 'num' }, fmt.pct1(r.icm[i] / seatValue)) : null,
        h('td', { class: 'num' }, fmt.money(r.icm[i])), h('td', { class: 'num' }, fmt.pct1(r.icm[i] / pool)),
        h('td', { class: 'tl-barc' }, h('span', { class: 'tl-bar', style: { width: `${largest > 0 ? (r.icm[i] / largest) * 100 : 0}%` } }))))),
      h('tfoot', null, h('tr', null, h('td', null, 'Total'), h('td', { class: 'num' }, fmt.bb(total / CHIPS)), h('td'), sat ? h('td') : null, h('td', { class: 'num' }, fmt.money(r.icm.reduce((a, b) => a + b, 0))), h('td'), h('td'))));

    const gridBox = h('div');
    const paint = () => clear(gridBox, bubbleGrid({ bf: r.bf, rp: r.rp, show: f.show }));
    const which = segmented([['bf', 'Bubble factors'], ['rp', 'Risk premiums']], f.show, (v) => { f.show = v; save(); paint(); }, { label: 'The grid shows', small: true });
    paint();

    const hero = select(labels.map((l, i) => [i, l]), f.hero, null, { label: 'You are' });
    const box = h('div');
    const drawBusts = () => {
      const me = Number(hero.value);
      f.hero = me; save();
      const now = r.icm[me];
      const rows = r.all.map((_, j) => {
        if (j === me || !r.busts[j]) return null;
        const after = r.busts[j].equities[me > j ? me - 1 : me];
        return h('tr', null, h('td', null, names[j]), h('td', { class: 'num' }, fmt.bb(r.all[j] / CHIPS)),
          h('td', { class: 'num' }, sat ? fmt.pct1(after / seatValue) : fmt.money(after)),
          h('td', { class: 'num' }, sat ? `${fmt.signed(((after - now) / seatValue) * 100, 1)} pts` : fmt.signed(after - now, 2)));
      }).filter(Boolean);
      clear(box,
        h('p', { class: 'small muted' }, sat ? `${labels[me]} wins a seat ${fmt.pct1(now / seatValue)} of the time now. If another player busts while ${labels[me]} folds:` : `${labels[me]} is worth ${fmt.money(now)} now. If another player busts while ${labels[me]} folds:`),
        rows.length ? h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Busts'), h('th', { class: 'num' }, 'Their stack (bb)'), h('th', { class: 'num' }, sat ? 'Your seat chance' : 'Your equity'), h('th', { class: 'num' }, 'Gain'))), h('tbody', null, rows))
          : h('p', { class: 'small muted' }, 'The next bust-out ends the bubble for everyone.'));
    };
    hero.addEventListener('change', drawBusts);
    drawBusts();
    clear(out,
      h('section', { class: 'sec' }, h('div', { class: 'sec-t' }, sat ? 'Seat chances' : 'ICM equity'), h('div', { class: 'tl-scroll' }, eqTable)),
      h('section', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Bubble factors at the table', which), gridBox,
        h('p', { class: 'small faint' }, 'Row player calling an all-in of the column player. Darker cells: tighter calls.')),
      h('section', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Folding into a seat'), h('p', { class: 'small faint' }, 'What each bust-out elsewhere is worth to you without playing a hand: weigh it against the risk of a marginal all-in.'), field('You are', hero), box));
  }

  draw();
  calculate();
  const el = h('div', { class: 'tl-cols' }, h('div', { class: 'tl-left' }, form), out);
  return { el, run: calculate };
}
