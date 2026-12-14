// The tournament spot: its form, presets and the nash arguments it stands for.
// Stacks are entered in big blinds; the server gets chips at 100 a big blind.

import { run, schemaOf } from '../../js/api.js';
import { seatNames } from '../../js/hand.js';
import {
  card, clear, field, fmt, h, learnButton, numberInput, parseList, put, readNumber, segmented, select, textInput, toast,
} from './ui.js';

export const CHIPS = 100;

/** Seat names counted back from the BB: n-handed = the last n of U9 U8 U7 LJ HJ CO BTN SB BB
 * (heads-up: SB, BB). Ten or more players add U10, U11 ... before U9. */
const OUR_SEATS = ['U9', 'U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
export const seatLabels = (n) => {
  if (n <= 2) return ['SB', 'BB'].slice(2 - n);
  const extra = Array.from({ length: Math.max(0, n - 9) }, (_, i) => `U${n - i}`);
  return [...extra, ...OUR_SEATS.slice(Math.max(0, 9 - n))];
};

/** A typical MTT payout curve (for a quick start; the real payouts are in the lobby). */
export function typicalPayouts(paid, pool) {
  const w = Array.from({ length: paid }, (_, i) => 1 / Math.pow(i + 1, 0.85));
  const sum = w.reduce((a, b) => a + b, 0);
  return w.map((x) => Math.round((x / sum) * pool));
}

export const PRESETS = {
  final: {
    title: 'Final table', text: '9 left, everyone paid, ICM push or fold.',
    form: { players: 9, stacks: [22, 14, 31, 9, 17, 6, 19, 12, 25], model: 'icm', left: 9, payouts: typicalPayouts(9, 100000).join(', '), bountyMode: 'none', engine: 'pushfold' },
  },
  bubble: {
    title: 'Money bubble', text: '19 left, 18 paid, one table of the field.',
    form: { players: 8, stacks: [15, 28, 9, 40, 18, 12, 22, 6], model: 'icm', left: 19, payouts: typicalPayouts(18, 50000).join(', '), avgStack: 22, bountyMode: 'none', engine: 'pushfold' },
  },
  satellite: {
    title: 'Satellite bubble', text: '11 left, 10 seats. Every seat is worth the same.',
    form: { players: 6, stacks: [12, 31, 7, 22, 45, 18], model: 'satellite', left: 11, satSeats: 10, satValue: 215, avgStack: 25, bountyMode: 'none', engine: 'pushfold' },
  },
  pko: {
    title: 'PKO late reg', text: '120 left, 18 paid, progressive bounties.',
    form: { players: 8, stacks: [18, 25, 12, 35, 20, 9, 14, 30], model: 'icm', left: 120, payouts: typicalPayouts(18, 20000).join(', '), avgStack: 30, bountyMode: 'pko', bounties: [50, 50, 75, 50, 100, 50, 50, 62.5], otherBounty: 55, engine: 'pushfold' },
  },
};

export function defaultForm() {
  return {
    preset: 'final', players: 9, stacks: [22, 14, 31, 9, 17, 6, 19, 12, 25], bounties: [], sb: 0.5, anteMode: 'bb', ante: 1,
    model: 'icm', left: 9, payouts: typicalPayouts(9, 100000).join(', '), satSeats: 10, satValue: 215, avgStack: 25,
    bountyMode: 'none', koAmount: 25, mysteryPool: 50000, mysteryEnvelopes: 200, otherBounty: 50, engine: 'pushfold', iterations: 300,
    openSize: 2.2, threeBet: 3, postflop: true, geo: 66, samples: 10_000_000, targetCi: '', name: '',
  };
}

export function applyPreset(form, id) {
  const p = PRESETS[id];
  const base = defaultForm();
  return { ...base, ...p.form, preset: id, bounties: p.form.bounties || [], name: p.title };
}

/** The prizes a form stands for (satellite: N equal seats). */
export function payoutsOf(form) {
  if (form.model === 'satellite') return Array(Math.max(0, Math.round(form.satSeats))).fill(Number(form.satValue) || 1);
  if (form.model === 'chip') return [];
  return parseList(form.payouts, 'Payouts');
}

const ordinal = (n) => `${n}${n % 100 >= 11 && n % 100 <= 13 ? "th" : ["th", "st", "nd", "rd"][n % 10] || "th"}`;

/** Where things stand on the bubble: { paid, left, away, text }. */
export function bubbleOf(form) {
  const paid = form.model === 'satellite' ? Math.round(form.satSeats) : (() => { try { return payoutsOf(form).filter((p) => p > 0).length; } catch { return 0; } })();
  const left = Math.round(form.left);
  const away = left - paid;
  let text;
  if (!paid) text = '';
  else if (away > 1) text = `${away} players from the money: ${left} left, ${paid} ${form.model === 'satellite' ? 'seats' : 'paid'}.`;
  else if (away === 1) text = `On the bubble: ${left} left, ${paid} ${form.model === 'satellite' ? 'seats' : 'paid'}. The next player out gets nothing${form.model === 'satellite' ? ', everyone else wins a seat' : ''}.`;
  else if (away <= 0 && form.model === 'satellite') text = 'Everyone left already has a seat.';
  else text = `In the money: ${left} left, every one of them paid at least the ${ordinal(left)} prize.`;
  return { paid, left, away, text };
}

/** The nash arguments of a tournament form; throws a readable error. Async: MTT stacks come from the server. */
export async function argsOf(form) {
  const n = form.players;
  if (form.stacks.length !== n) throw new Error('Every seat needs a stack.');
  form.stacks.forEach((s, i) => { if (!(s > 0)) throw new Error(`${seatLabels(n)[i]}: enter a stack above 0.`); });
  const stacks = form.stacks.map((s) => Math.round(s * CHIPS));
  const args = { stacks, big_blind: CHIPS, small_blind: Math.round(form.sb * CHIPS) };
  if (form.anteMode !== 'none' && form.ante > 0) {
    args.ante = Math.round(form.ante * CHIPS);
    args.ante_type = form.anteMode === 'bb' ? 'bb_ante_first' : 'regular';
  }
  const left = Math.round(form.left);
  if (form.model !== 'chip' && left < n) throw new Error(`Players left (${left}) cannot be fewer than the players at this table (${n}).`);
  let equity;
  if (form.model === 'chip') {
    equity = { model: 'chip_ev' };
  } else {
    let payouts = payoutsOf(form);
    if (!payouts.length) throw new Error('Enter the payouts, top prize first.');
    if (form.model === 'satellite' && payouts.length >= left) throw new Error(`With ${payouts.length} seats and ${left} players left, everyone already has a seat. Lower the seats or raise players left.`);
    let bounty = null;
    if (form.bountyMode === 'pko') {
      const b = form.bounties.slice(0, n);
      if (b.length !== n || b.some((x) => !(x >= 0))) throw new Error('PKO: enter the bounty of every seat.');
      bounty = { type: 'progressive', bounties: b, factor: 0.5 };
    } else if (form.bountyMode === 'ko') {
      bounty = { type: 'knockout', amount: Number(form.koAmount) || 0 };
    } else if (form.bountyMode === 'mystery') {
      // A mystery bounty is a knockout worth the average envelope still in the draw (README,
      // "Mystery bounties"): the same on every player, not growing on the winner's head.
      const pool = Number(form.mysteryPool);
      const envelopes = Math.round(Number(form.mysteryEnvelopes));
      if (!(pool >= 0) || !(envelopes >= 1)) throw new Error('Mystery bounty: enter the money left in the envelopes and how many envelopes are left.');
      bounty = { type: 'knockout', amount: pool / envelopes };
    }
    if (form.model === 'fgs' || (form.model === 'satellite' && form.satFgs)) {
      if (left !== n) throw new Error('FGS plays the next hands at this table, so it needs the whole field here: set players left to the players at the table.');
      equity = { model: 'fgs', payouts: payouts.slice(0, n), depth_rules: 'auto' };
    } else if (left === n) {
      equity = { model: 'icm', payouts: payouts.slice(0, n) };
    } else {
      if (!(form.avgStack > 0)) throw new Error('Enter the average stack of the field.');
      const gen = await run('mtt_stacks', { stacks, big_blind: CHIPS, players: left, average: form.avgStack * CHIPS });
      equity = { model: 'mtt_icm', payouts: payouts.slice(0, left), other_stacks: gen.other_stacks.map((x) => Math.round(x)) };
      if (bounty?.type === 'progressive') equity.other_bounty = Number(form.otherBounty) || 0;
    }
    if (bounty) equity.bounty = bounty;
  }
  args.equity = equity;
  if (form.engine === 'full') {
    args.tree = {
      type: 'general',
      sizes_open_others: `${form.openSize}bb`, sizes_open_bu: `${form.openSize}bb`,
      sizes_3bet_ip: `${form.threeBet}x`, sizes_3bet_bb_vs_other: `${form.threeBet + 0.5}x`, sizes_3bet_sb_vs_other: `${form.threeBet + 0.5}x`,
    };
    args.postflop = form.postflop ? { type: 'basic', postflop_geo: [[Number(form.geo) || 66], [Number(form.geo) || 66]] } : { type: 'off' };
  }
  return args;
}

/** The spot the solver takes from a form. */
export async function spotOf(form, kind = 'tournament') {
  const args = await argsOf(form);
  const n = form.players;
  return {
    kind, name: form.name || PRESETS[form.preset]?.title || 'Tournament spot', form: structuredClone(form), args,
    engine: form.engine === 'full' ? 'monte_carlo' : 'enumerated',
    iterations: form.engine === 'full' ? Math.round(form.samples) : 300,
    targetCi: form.engine === 'full' && Number(form.targetCi) > 0 ? Number(form.targetCi) : null,
    seats: seatLabels(n), bb: CHIPS,
    prizePool: form.model === 'chip' ? null : payoutsOf(form).slice(0, Math.round(form.left)).reduce((a, b) => a + b, 0) + (form.bountyMode === 'pko' ? form.bounties.reduce((a, b) => a + (b || 0), 0) : form.bountyMode === 'mystery' ? Number(form.mysteryPool) || 0 : form.bountyMode === 'ko' ? (Number(form.koAmount) || 0) * Math.round(form.left) : 0),
    model: form.model,
  };
}

// ---------- the form ----------

/**
 * The tournament setup page. `onSolve(spot)` is called with the spot to calculate.
 * Returns { el, setForm(form) }.
 */
export function tournamentForm({ form: initial, onSolve, busy }) {
  let form = initial || defaultForm();
  const el = h('div', { class: 'stack' });

  function draw() {
    clear(el).append(presetCard(), tableCard(), modelCard(), engineCard(), runCard());
  }

  function presetCard() {
    const tiles = Object.entries(PRESETS).map(([id, p]) => {
      const b = h('button', { type: 'button', class: 'tile', 'aria-pressed': String(form.preset === id) }, h('strong', null, p.title), h('span', null, p.text));
      b.addEventListener('click', () => { form = applyPreset(form, id); draw(); });
      return b;
    });
    return card('Start from a preset', { sub: 'Then change stacks, payouts or players to match your table.' }, h('div', { class: 'tiles' }, tiles));
  }

  function tableCard() {
    const players = select([2, 3, 4, 5, 6, 7, 8, 9].map((n) => [n, `${n} players`]), form.players);
    players.addEventListener('change', () => {
      const n = Number(players.value);
      const s = form.stacks.slice(-n);
      while (s.length < n) s.unshift(20);
      const b = form.bounties.slice(-n);
      while (b.length < n) b.unshift(b[0] ?? 50);
      form.players = n;
      form.stacks = s;
      form.bounties = b;
      if (form.model === 'fgs' || form.left < n) form.left = Math.max(form.left, n);
      if (form.model === 'fgs') form.left = n;
      form.preset = null;
      draw();
    });
    const labels = seatLabels(form.players);
    const pko = form.bountyMode === 'pko';
    const rows = labels.map((label, i) => {
      const stack = numberInput(form.stacks[i], { min: 0.1, step: 0.5 });
      stack.setAttribute('aria-label', `${label} stack in big blinds`);
      stack.addEventListener('input', () => { form.stacks[i] = Number(stack.value); totals(); });
      const bounty = pko ? numberInput(form.bounties[i] ?? 50, { min: 0, step: 1 }) : null;
      if (bounty) {
        bounty.setAttribute('aria-label', `${label} bounty in dollars`);
        bounty.addEventListener('input', () => { form.bounties[i] = Number(bounty.value); });
      }
      return h('tr', null, h('td', { class: 'seat' }, label), h('td', { class: 'num' }, stack), pko ? h('td', { class: 'num' }, bounty) : null);
    });
    const sum = h('p', { class: 'small muted tnum' });
    function totals() {
      const s = form.stacks.filter((x) => x > 0);
      const avg = s.reduce((a, b) => a + b, 0) / (s.length || 1);
      const sorted = [...s].sort((a, b) => a - b);
      sum.textContent = `Average ${fmt.num(avg, 1)} BB, shortest ${fmt.num(sorted[0] ?? 0, 1)} BB, biggest ${fmt.num(sorted[sorted.length - 1] ?? 0, 1)} BB.`;
    }
    totals();
    const sb = numberInput(form.sb, { min: 0, step: 0.1 });
    sb.addEventListener('input', () => { form.sb = Number(sb.value); });
    const anteMode = select([['bb', 'Big blind ante'], ['all', 'Ante from every player'], ['none', 'No ante']], form.anteMode);
    const ante = numberInput(form.ante, { min: 0, step: 0.05 });
    const anteHint = () => (form.anteMode === 'bb' ? 'The big blind pays the ante for the table, usually 1 BB.' : form.anteMode === 'all' ? 'Each player, usually 0.1 to 0.125 BB.' : '');
    const anteField = field('Ante (BB)', ante, anteHint());
    anteMode.addEventListener('change', () => {
      form.anteMode = anteMode.value;
      if (form.anteMode === 'bb') form.ante = 1;
      if (form.anteMode === 'all') form.ante = 0.125;
      ante.value = form.ante;
      anteField.hidden = form.anteMode === 'none';
      anteField.querySelector('.hint').textContent = anteHint();
    });
    ante.addEventListener('input', () => { form.ante = Number(ante.value); });
    anteField.hidden = form.anteMode === 'none';
    return card('Table', { sub: 'Stacks in big blinds, in seat order from first to act to the big blind.' },
      h('div', { class: 'split' },
        h('div', { class: 'stack' },
          h('div', { class: 'table-wrap' }, h('table', { class: 'tbl' },
            h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', { class: 'num' }, 'Stack (BB)'), pko ? h('th', { class: 'num' }, 'Bounty ($)') : null)),
            h('tbody', null, rows))),
          sum),
        h('div', { class: 'stack' },
          field('Players at the table', players),
          field('Small blind (BB)', sb),
          field('Ante', anteMode),
          anteField)));
  }

  function modelCard() {
    const body = h('div', { class: 'stack' });
    const seg = segmented('Equity model', [['icm', 'ICM'], ['fgs', 'FGS'], ['satellite', 'Satellite'], ['chip', 'Chip EV']], form.model, (v) => {
      form.model = v;
      if (v === 'fgs') form.left = form.players;
      form.preset = null;
      fill();
    });
    function fill() {
      clear(body);
      const bubbleLine = h('div', { class: 'callout', role: 'status' });
      const updateBubble = () => {
        const b = bubbleOf(form);
        bubbleLine.textContent = b.text;
        bubbleLine.className = `callout ${b.away === 1 ? 'warn' : b.away <= 0 && form.model === 'satellite' ? 'bad' : ''}`;
        bubbleLine.hidden = !b.text;
      };
      const left = numberInput(form.left, { min: 2, step: 1 });
      left.addEventListener('input', () => { form.left = Number(left.value); updateBubble(); avgField.hidden = !(form.left > form.players); });
      const avg = numberInput(form.avgStack, { min: 1, step: 1 });
      avg.addEventListener('input', () => { form.avgStack = Number(avg.value); });
      const avgField = field('Average stack of the field (BB)', avg, 'The other tables’ stacks are spread around this average.');
      avgField.hidden = !(form.left > form.players);

      if (form.model === 'chip') {
        put(body, h('p', { class: 'muted' }, 'Every chip is worth the same. Use this as the baseline, or for a spot far from the money.'), learnButton('chipev', 'What is chip EV?'));
        return;
      }
      if (form.model === 'satellite') {
        const seats = numberInput(form.satSeats, { min: 1, step: 1 });
        seats.addEventListener('input', () => { form.satSeats = Number(seats.value); updateBubble(); });
        const value = numberInput(form.satValue, { min: 0, step: 1 });
        value.addEventListener('input', () => { form.satValue = Number(value.value); });
        // Seats are ICM with a flat structure; with the whole field at this table FGS can value them too.
        const how = select([['icm', 'ICM'], ['fgs', 'FGS (whole field at this table)']], form.satFgs ? 'fgs' : 'icm');
        const depthNote = h('p', { class: 'small muted tnum' });
        how.addEventListener('change', () => {
          form.satFgs = how.value === 'fgs';
          if (form.satFgs) form.left = form.players;
          fill();
        });
        if (form.satFgs) {
          left.disabled = true;
          run('fgs_depth', { players: form.players }).then((d) => {
            depthNote.textContent = `FGS, auto depth for ${form.players} players: ${d.depth} ${d.depth === 1 ? 'hand' : 'hands'} ahead.`;
          }).catch(() => {});
        }
        put(body, 
          h('div', { class: 'form-grid' },
            field('Seats awarded', seats, 'Everyone in the top N wins the same seat.'),
            field('Players left', left, 'Including this table.'),
            field('Seat value ($)', value, 'Only scales the dollar figures.'),
            field('Valued with', how),
            avgField),
          form.satFgs ? depthNote : null,
          bubbleLine,
          h('div', { class: 'row' }, learnButton('satellite', 'How satellites change the strategy'), form.satFgs ? learnButton('fgs', 'What FGS adds') : null));
        updateBubble();
        return;
      }
      const payouts = h('textarea', { rows: 2, spellcheck: false }, form.payouts);
      payouts.value = form.payouts;
      payouts.addEventListener('input', () => { form.payouts = payouts.value; updateBubble(); });
      const pool = numberInput(100000, { min: 1, step: 100 });
      const paid = numberInput(Math.max(1, (() => { try { return payoutsOf(form).length; } catch { return 9; } })()), { min: 1, step: 1 });
      const fillCurve = h('button', { type: 'button', class: 'btn secondary small' }, 'Fill a typical curve');
      fillCurve.addEventListener('click', () => {
        form.payouts = typicalPayouts(Math.max(1, Math.round(Number(paid.value))), Number(pool.value) || 100000).join(', ');
        payouts.value = form.payouts;
        updateBubble();
      });
      const bounty = select([['none', 'No bounties'], ['pko', 'Progressive knockout (PKO)'], ['ko', 'Knockout, fixed bounty'], ['mystery', 'Mystery bounty']], form.bountyMode);
      const mysteryValue = h('p', { class: 'small muted tnum' });
      const showMystery = () => {
        const v = Number(form.mysteryPool) / Math.max(1, Math.round(Number(form.mysteryEnvelopes)));
        mysteryValue.textContent = Number.isFinite(v) ? `One knockout is worth ${fmt.money(v)} on average (money left / envelopes left).` : '';
      };
      const mPool = numberInput(form.mysteryPool, { min: 0, step: 100 });
      mPool.addEventListener('input', () => { form.mysteryPool = Number(mPool.value); showMystery(); });
      const mEnv = numberInput(form.mysteryEnvelopes, { min: 1, step: 1 });
      mEnv.addEventListener('input', () => { form.mysteryEnvelopes = Number(mEnv.value); showMystery(); });
      showMystery();
      const ko = numberInput(form.koAmount, { min: 0, step: 1 });
      ko.addEventListener('input', () => { form.koAmount = Number(ko.value); });
      const other = numberInput(form.otherBounty, { min: 0, step: 1 });
      other.addEventListener('input', () => { form.otherBounty = Number(other.value); });
      bounty.addEventListener('change', () => { form.bountyMode = bounty.value; draw(); });
      const depthNote = h('p', { class: 'small muted tnum' });
      if (form.model === 'fgs') {
        left.disabled = true;
        run('fgs_depth', { players: form.players }).then((d) => {
          depthNote.textContent = `Auto depth for ${form.players} players: ${d.depth} ${d.depth === 1 ? 'hand' : 'hands'} ahead.`;
        }).catch(() => {});
      }
      put(body, 
        field('Payouts ($), top prize first', payouts, 'Paste them from the tournament lobby, separated by commas or spaces.'),
        h('div', { class: 'form-row' }, field('Paid places', paid), field('Prize pool ($)', pool), h('div', { class: 'field' }, fillCurve)),
        h('div', { class: 'form-grid' },
          field('Players left', left, form.model === 'fgs' ? 'FGS needs the whole field at this table.' : 'Including this table.'),
          avgField,
          field('Bounties', bounty),
          form.bountyMode === 'ko' ? field('Bounty per player ($)', ko) : null,
          form.bountyMode === 'mystery' ? field('Bounty money left in the envelopes ($)', mPool, 'Usually only in the bounty phase, e.g. once in the money.') : null,
          form.bountyMode === 'mystery' ? field('Envelopes left', mEnv) : null),
        form.bountyMode === 'mystery' ? mysteryValue : null,
        form.bountyMode === 'pko' && form.left > form.players ? h('div', { class: 'form-grid' }, field('Average bounty elsewhere ($)', other)) : null,
        form.model === 'fgs' ? depthNote : null,
        bubbleLine,
        h('div', { class: 'row' },
          learnButton(form.model === 'fgs' ? 'fgs' : 'icm', form.model === 'fgs' ? 'What FGS adds to ICM' : 'What ICM does'),
          form.bountyMode === 'mystery' ? learnButton('mystery', 'How mystery bounties are counted') : form.bountyMode !== 'none' ? learnButton('pko', 'How bounties are counted') : null));
      updateBubble();
    }
    fill();
    return card('Payouts and equity model', { sub: 'How chips turn into money.' }, h('div', { class: 'stack' }, seg.el, body));
  }

  function engineCard() {
    const name = `eng-${Math.random().toString(36).slice(2)}`;
    const choice = (value, title, text) => {
      const input = h('input', { type: 'radio', name, value, checked: form.engine === value });
      input.addEventListener('change', () => { form.engine = value; draw(); });
      return h('label', { class: 'choice' }, input, h('div', null, h('strong', null, title), h('span', null, text)));
    };
    const extra = h('div', { class: 'stack' });
    if (form.engine === 'full') {
      const open = numberInput(form.openSize, { min: 2, step: 0.1 });
      open.addEventListener('input', () => { form.openSize = Number(open.value); });
      const three = numberInput(form.threeBet, { min: 2, step: 0.1 });
      three.addEventListener('input', () => { form.threeBet = Number(three.value); });
      const post = h('input', { type: 'checkbox', checked: form.postflop });
      post.addEventListener('change', () => { form.postflop = post.checked; geoField.hidden = !post.checked; });
      const geo = numberInput(form.geo, { min: 10, max: 200, step: 1 });
      geo.addEventListener('input', () => { form.geo = Number(geo.value); });
      const geoField = field('Postflop bet size (% of pot)', geo, 'One main size; all-in is added at low stack-to-pot ratios.');
      geoField.hidden = !form.postflop;
      const samples = select([[2_000_000, '2 million (a quick look)'], [10_000_000, '10 million'], [50_000_000, '50 million'], [200_000_000, '200 million (long)']], form.samples);
      samples.addEventListener('change', () => { form.samples = Number(samples.value); });
      const ci = textInput(form.targetCi, 'optional, e.g. 5');
      ci.addEventListener('input', () => { form.targetCi = ci.value; });
      extra.append(
        h('div', { class: 'form-grid' },
          field('Open size (BB)', open),
          field('3-bet size (x the open)', three),
          field('Samples', samples, 'The most it deals; stop it any time.'),
          field('Stop at CI', ci, 'Ends earlier once the convergence indicator is below this.'),
          h('label', { class: 'check' }, post, 'Play after the flop'),
          geoField),
        h('div', { class: 'row' }, learnButton('montecarlo', 'Samples and the CI'), learnButton('abstraction', 'How postflop is simplified')));
    }
    return card('Engine', { sub: 'What the players may do, and how it is solved.' },
      h('div', { class: 'stack' },
        h('div', { class: 'choice-cards', role: 'radiogroup', 'aria-label': 'Engine' },
          choice('pushfold', 'Push or fold, exact', 'Each player folds or goes all-in. Exact, seconds. Up to about 15 BB.'),
          choice('full', 'Full hand, Monte Carlo', 'Raises, calls and postflop play. Learns from sampled hands; minutes.')),
        h('div', null, learnButton('engines', 'Which one to use')),
        extra));
  }

  function runCard() {
    const name = textInput(form.name, 'e.g. Sunday satellite, 11 left');
    name.addEventListener('input', () => { form.name = name.value; });
    const go = h('button', { type: 'button', class: 'btn large' }, 'Solve');
    const err = h('div', { class: 'error-box', role: 'alert', hidden: true });
    go.addEventListener('click', async () => {
      err.hidden = true;
      go.disabled = true;
      try {
        const spot = await spotOf(form);
        await onSolve(spot);
      } catch (e) {
        err.textContent = e.message;
        err.hidden = false;
      } finally {
        go.disabled = false;
      }
    });
    return card(null, { label: 'Solve' }, h('div', { class: 'form-row' }, field('Name of this spot', name), h('div', { class: 'field' }, go)), err,
      busy?.() ? h('p', { class: 'small muted' }, 'A calculation is running; solving this spot stops it.') : null);
  }

  draw();
  return {
    el,
    get form() { return form; },
    setForm(f) { form = { ...defaultForm(), ...f }; draw(); },
  };
}

export const CAP_KEYS = ['max_bet', 'max_raises', 'bet_increment', 'min_bet'];

/** The names the server gives each cap, before and after the flop (crates/theta-api/src/nash/caps.rs). */
const CAP_NAMES = {
  max_bet: ['max_bet', 'postflop_max_bet'],
  max_raises: ['max_raises_per_street', 'postflop_max_raises_per_street', 'max_raises'],
  bet_increment: ['bet_increment', 'postflop_bet_increment'],
  min_bet: ['min_bet', 'postflop_min_bet'],
};

/**
 * The bet caps the server knows: for each cap, every place in the nash arguments that takes it
 * ({name, where: 'tree' | 'postflop' | 'top', variant, schema}). Empty when the server has none.
 */
export async function capSettings() {
  const schema = await schemaOf('nash');
  const found = {};
  const look = (props, where, variant) => {
    for (const key of CAP_KEYS) {
      for (const name of CAP_NAMES[key]) {
        if (props?.[name]) (found[key] ||= []).push({ name, where, variant, schema: props[name] });
      }
    }
  };
  look(schema.properties, 'top');
  for (const where of ['tree', 'postflop']) {
    for (const v of schema.properties[where]?.oneOf || []) look(v.properties, where, v.properties?.type?.const);
  }
  return found;
}

/** Puts a cap into nash arguments wherever the schema has it for the tree types in use (every street). */
export function setCap(args, cap, value) {
  if (!cap || value == null || value === '' || Number.isNaN(value)) return;
  for (const place of cap) {
    const s = place.schema;
    const v = s.type === 'array' && s.minItems === 2 ? [value, value] : value;
    if (place.where === 'top') args[place.name] = v;
    else if (args[place.where] && (!place.variant || args[place.where].type === place.variant)) args[place.where][place.name] = v;
  }
}

export { toast, readNumber };
