// ICM and satellites: the equity of every stack (seat chances in a satellite), the bubble
// factors and risk premiums between the players at the table, and what a bust-out elsewhere
// is worth to each of them ("folding into a seat").

import { run } from '../../js/api.js';
import { CHIPS, seatLabels, typicalPayouts } from './spot.js';
import { card, clear, field, fmt, h, learnButton, numberInput, parseList, segmented, select, textInput } from './ui.js';

function defaults() {
  return { mode: 'satellite', stacks: [12, 31, 7, 22, 45, 18], others: '30, 25, 19, 40, 14', seats: 10, seatValue: 215, payouts: typicalPayouts(9, 100000).join(', '), view: 'bf', hero: 0 };
}

let saved = null;

export function icmPage({ state } = {}) {
  const form = saved || defaults();
  saved = form;
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'ICM and satellites'), h('p', null, 'What each stack is worth, how much a lost all-in costs against each opponent, and what you gain by folding while others bust.'))));
  const inputs = h('div');
  const out = h('div', { class: 'stack' });
  el.append(inputs, out);

  function drawInputs() {
    const labels = seatLabels(form.stacks.length);
    const rows = form.stacks.map((s, i) => {
      const input = numberInput(s, { min: 0.1, step: 0.5 });
      input.setAttribute('aria-label', `${labels[i]} stack in big blinds`);
      input.addEventListener('input', () => { form.stacks[i] = Number(input.value); });
      return h('tr', null, h('td', { class: 'seat' }, labels[i]), h('td', { class: 'num' }, input));
    });
    const count = select([2, 3, 4, 5, 6, 7, 8, 9, 10].map((n) => [n, `${n} players`]), form.stacks.length);
    count.addEventListener('change', () => {
      const n = Number(count.value);
      const s = form.stacks.slice(-n);
      while (s.length < n) s.unshift(20);
      form.stacks = s;
      form.hero = Math.min(form.hero, n - 1);
      drawInputs();
    });
    const others = h('textarea', { rows: 2, spellcheck: false });
    others.value = form.others;
    others.addEventListener('input', () => { form.others = others.value; drawBubble(); });
    const model = h('div', { class: 'stack' });
    const bubbleLine = h('div', { class: 'callout', role: 'status' });
    function drawBubble() {
      let left = form.stacks.length;
      try { left += parseList(form.others, 'Other stacks').length; } catch { /* shown on Calculate */ }
      const paid = form.mode === 'satellite' ? form.seats : (() => { try { return parseList(form.payouts, 'Payouts').length; } catch { return 0; } })();
      const away = left - paid;
      bubbleLine.className = `callout ${away === 1 ? 'warn' : away <= 0 ? 'bad' : ''}`;
      bubbleLine.textContent = away > 1 ? `${left} players, ${paid} ${form.mode === 'satellite' ? 'seats' : 'paid'}: ${away} from the money.`
        : away === 1 ? `${left} players, ${paid} ${form.mode === 'satellite' ? 'seats' : 'paid'}: this is the bubble.`
          : `${left} players and ${paid} ${form.mode === 'satellite' ? 'seats: everyone already has a seat' : 'paid: everyone is in the money'}.`;
    }
    const seg = segmented('Payouts', [['satellite', 'Satellite seats'], ['payouts', 'Payout list']], form.mode, (v) => { form.mode = v; fillModel(); drawBubble(); });
    function fillModel() {
      clear(model);
      if (form.mode === 'satellite') {
        const seats = numberInput(form.seats, { min: 1, step: 1 });
        seats.addEventListener('input', () => { form.seats = Number(seats.value); drawBubble(); });
        const value = numberInput(form.seatValue, { min: 0, step: 1 });
        value.addEventListener('input', () => { form.seatValue = Number(value.value); });
        model.append(h('div', { class: 'form-row' }, field('Seats awarded', seats), field('Seat value ($)', value)));
      } else {
        const payouts = h('textarea', { rows: 2, spellcheck: false });
        payouts.value = form.payouts;
        payouts.addEventListener('input', () => { form.payouts = payouts.value; drawBubble(); });
        model.append(field('Payouts ($), top prize first', payouts));
      }
    }
    fillModel();
    drawBubble();
    const fromSpot = state?.tournamentForm ? h('button', { type: 'button', class: 'btn secondary small' }, 'Use my tournament spot') : null;
    fromSpot?.addEventListener('click', () => {
      const t = state.tournamentForm;
      form.stacks = [...t.stacks];
      if (t.model === 'satellite') { form.mode = 'satellite'; form.seats = t.satSeats; form.seatValue = t.satValue; }
      else { form.mode = 'payouts'; form.payouts = t.payouts; }
      const rest = Math.max(0, Math.round(t.left) - t.players);
      form.others = rest ? Array(rest).fill(t.avgStack).join(', ') : '';
      drawInputs();
    });
    const calc = h('button', { type: 'button', class: 'btn large' }, 'Calculate');
    const err = h('div', { class: 'error-box', role: 'alert', hidden: true });
    calc.addEventListener('click', async () => {
      err.hidden = true;
      calc.disabled = true;
      try {
        await calculate();
      } catch (e) {
        err.textContent = e.message;
        err.hidden = false;
      } finally {
        calc.disabled = false;
      }
    });
    clear(inputs).append(card('Stacks and payouts', { sub: 'Stacks in big blinds. The table first; the rest of the field below.', actions: fromSpot ? [fromSpot] : [] },
      h('div', { class: 'split' },
        h('div', { class: 'stack' }, field('Players at the table', count),
          h('div', { class: 'table-wrap' }, h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', { class: 'num' }, 'Stack (BB)'))), h('tbody', null, rows)))),
        h('div', { class: 'stack' },
          seg.el, model,
          field('Other players in the tournament (BB)', others, 'Their stacks, separated by commas. Leave empty if everyone is at this table.'),
          bubbleLine,
          h('div', { class: 'row' }, calc, learnButton('satellite', 'How satellites work'))),
      ), err));
  }

  async function calculate() {
    const table = form.stacks.map((s) => Math.round(s * CHIPS));
    if (table.some((s) => !(s > 0))) throw new Error('Every seat needs a stack above 0.');
    const others = parseList(form.others, 'Other players').map((s) => Math.round(s * CHIPS)).filter((s) => s > 0);
    const payouts = form.mode === 'satellite' ? Array(Math.round(form.seats)).fill(Number(form.seatValue) || 1) : parseList(form.payouts, 'Payouts');
    if (!payouts.length) throw new Error('Enter the payouts.');
    const all = [...table, ...others];
    if (payouts.length >= all.length) throw new Error(`${all.length} players and ${payouts.length} ${form.mode === 'satellite' ? 'seats' : 'prizes'}: everyone is already paid.`);
    if (all.length > 20) throw new Error('The ICM calculator takes at most 20 stacks in all. For a bigger field, enter the table and a few typical stacks for the rest.');
    const equity = others.length
      ? { model: 'mtt_icm', payouts, other_stacks: others }
      : { model: 'icm', payouts: payouts.slice(0, table.length) };
    const [icm, bf, rp] = await Promise.all([
      run('icm', { stacks: all, payouts }),
      run('bubble_factors', { stacks: table, equity }),
      run('bubble_export', { stacks: table, big_blind: CHIPS, equity, format: 'rp_csv' }),
    ]);
    // A bust-out elsewhere: the ICM of the field without that player.
    const busts = await Promise.all(all.map((_, j) => (all.length > 2
      ? run('icm', { stacks: all.filter((__, k) => k !== j), payouts: payouts.slice(0, all.length - 1) })
      : Promise.resolve(null))));
    drawResults({ table, others, payouts, all, icm: icm.equities, bf, rp, busts });
  }

  function drawResults(r) {
    const labels = seatLabels(r.table.length);
    const names = [...labels, ...r.others.map((_, i) => `Field ${i + 1}`)];
    const pool = r.payouts.reduce((a, b) => a + b, 0);
    const total = r.all.reduce((a, b) => a + b, 0);
    const sat = form.mode === 'satellite';
    const seatValue = Number(form.seatValue) || 1;
    clear(out);

    // equity table
    out.append(card(sat ? 'Seat chances' : 'ICM equity', { learn: 'icm' },
      h('div', { class: 'table-wrap' }, h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Player'), h('th', { class: 'num' }, 'Stack'), h('th', { class: 'num' }, 'Chips'),
          sat ? h('th', { class: 'num' }, 'Seat chance') : null, h('th', { class: 'num' }, 'Equity ($)'), h('th', { class: 'num' }, 'Prize pool'))),
        h('tbody', null, names.map((n, i) => h('tr', null,
          h('td', { class: 'seat' }, n), h('td', { class: 'num' }, fmt.bb(r.all[i] / CHIPS)), h('td', { class: 'num' }, fmt.pct(r.all[i] / total, 1)),
          sat ? h('td', { class: 'num' }, fmt.pct(r.icm[i] / seatValue, 1)) : null,
          h('td', { class: 'num' }, fmt.money(r.icm[i])), h('td', { class: 'num' }, fmt.pct(r.icm[i] / pool, 2)))))))));

    // bubble factors / risk premium grid
    const gridBox = h('div', { class: 'table-wrap' });
    const which = segmented('Show', [['bf', 'Bubble factor'], ['rp', 'Risk premium']], form.view, (v) => { form.view = v; paint(); });
    function paint() {
      const rp = form.view === 'rp';
      const m = rp ? r.rp.risk_premiums : r.bf.bubble_factors;
      // Darkness on a fixed scale, so the grid reads the same from spot to spot: bubble factors
      // from 1 (chip EV) to 10 and more on a log scale, risk premiums from 0 to 40%.
      const shade = (v) => (rp ? v / 40 : Math.log(Math.max(1, v)) / Math.log(10));
      clear(gridBox).append(h('table', { class: 'tbl heat' },
        h('thead', null, h('tr', null, h('th', null, 'Calling ↓  against →'), labels.map((l) => h('th', { class: 'num' }, l)))),
        h('tbody', null, m.map((row, i) => h('tr', null, h('td', { class: 'seat' }, `${labels[i]} (${fmt.bb(r.table[i] / CHIPS, 0)})`),
          row.map((v, j) => {
            const td = h('td', { class: 'cell' }, i === j || v == null || v < 0 ? '' : rp ? `${fmt.num(v, 1)}%` : fmt.num(v, 2));
            if (i !== j && v != null && v >= 0) {
              const t = Math.max(0, Math.min(1, shade(v)));
              td.style.background = `color-mix(in srgb, var(--heat-high) ${Math.round(t * 85)}%, var(--heat-low))`;
              td.style.color = t > 0.5 ? 'var(--heat-ink-high)' : 'var(--text)';
            }
            return td;
          }))))));
    }
    paint();
    out.append(card('Bubble factors', { learn: 'bubble', sub: 'Row player calling an all-in from the column player. Darker cells: tighter calls.' },
      h('div', { class: 'stack' }, which.el, gridBox)));

    // folding into a seat
    const hero = select(labels.map((l, i) => [i, l]), form.hero);
    hero.style.width = 'auto';
    hero.style.minWidth = '160px';
    hero.style.alignSelf = 'flex-start';
    const box = h('div', { class: 'table-wrap' });
    const drawBusts = () => {
      const me = Number(hero.value);
      form.hero = me;
      const now = r.icm[me];
      const rows = r.all.map((_, j) => {
        if (j === me || !r.busts[j]) return null;
        const after = r.busts[j].equities[me > j ? me - 1 : me];
        return h('tr', null, h('td', { class: 'seat' }, names[j]), h('td', { class: 'num' }, fmt.bb(r.all[j] / CHIPS)),
          h('td', { class: 'num' }, sat ? fmt.pct(after / seatValue, 1) : fmt.money(after)),
          h('td', { class: 'num' }, sat ? `+${fmt.num(((after - now) / seatValue) * 100, 1)} pts` : `+${fmt.money(after - now)}`));
      }).filter(Boolean);
      clear(box).append(
        h('p', { class: 'muted' }, sat ? `${labels[me]} wins a seat ${fmt.pct(now / seatValue, 1)} of the time now. If another player busts while ${labels[me]} folds:` : `${labels[me]} is worth ${fmt.money(now)} now. If another player busts while ${labels[me]} folds:`),
        rows.length ? h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Busts'), h('th', { class: 'num' }, 'Their stack'), h('th', { class: 'num' }, sat ? 'Your seat chance' : 'Your equity'), h('th', { class: 'num' }, 'Gain'))), h('tbody', null, rows))
          : h('p', { class: 'muted' }, 'The next bust-out ends the bubble for everyone.'));
    };
    hero.addEventListener('change', drawBusts);
    drawBusts();
    out.append(card('Folding into a seat', { sub: 'What each bust-out elsewhere is worth to you, without playing a hand. Weigh it against the risk of a marginal all-in.' },
      h('div', { class: 'stack' }, field('You are', hero), box)));
  }

  drawInputs();
  return { el };
}

export { textInput };
