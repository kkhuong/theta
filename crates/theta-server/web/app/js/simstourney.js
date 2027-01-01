// theta app: the tournament setup (the redesign's Tournament board): the Quick MTT form (tourneyform.js quickParts,
// the same inputs and model as the Preflop page's left pane) laid out in cards, with live ICM. On top where the table
// stands (players left, places paid, entries, the prize everyone left is sure of, the next pay jump); the Tournament
// card (name, entries, prize pool, players left with − / +, the stage buttons Bubble / FT bubble / Final table and a
// slider from the final table to the entries); Payouts (Standard / Lobby ladder, WSOP, Day 1 flight, the ladder as
// bars and its first bands); This table (players, blinds in one field "2M/4M(4M)", each seat's player and stack, the
// other tables' stacks); ICM equity (each seat's $ equity as you type, `icm`; up to 20 players left with every stack
// known); a bar with the model and Solve. Editing one input never changes another one the user typed: players left
// keeps the stacks, the blinds field changes only the blinds and the ante.
//
//   tournamentSetup({ form, solveBar, setKind }) -> { el, draw(), dispose() }
//     form: the Preflop page's spot form (spotform.js); solveBar: the page's solve bar (Solve, Stop, progress, the
//     memory line; moved into this page's bar while it shows); setKind(k): the Tournament or Cash form

import { run } from './api.js';
import { h, clear, fmt, named, segmented, button, toast, kv, problemEl } from './ui.js';
import { argumentsOf, checked } from './refusals.js';
import { whyNotReadBy } from './problem.js';
import { quickParts } from './tourneyform.js';
import { seatLabels } from './positions.js';
import { preflopAdvanced } from './preflopadvanced.js';
import {
  contextOfForm,
  blindsText, parseBlinds, stages, prizeAt, nextJump, payoutBands, leftToSlider, sliderToLeft, placesPaid, modelOf,
  tableChips, fieldChips,
} from './tourney.js';

const usd = (x) => (x == null || !Number.isFinite(x) ? '–' : `$${Math.round(x).toLocaleString('en-US')}`);
const usdShort = (x) => {
  if (!Number.isFinite(x)) return '–';
  const a = Math.abs(x);
  const t = (v) => String(Math.round(v * 10) / 10);
  return `${x < 0 ? '−' : ''}$${a >= 1e6 ? `${t(a / 1e6)}M` : a >= 1e4 ? `${Math.round(a / 1e3)}K` : Math.round(a).toLocaleString('en-US')}`;
};
const ordinal = (n) => `${n}${n % 100 >= 11 && n % 100 <= 13 ? 'th' : ['th', 'st', 'nd', 'rd'][n % 10] || 'th'}`;
const bbText = (x) => `${Math.round(x * 10) / 10}bb`;

export function tournamentSetup({ form, solveBar, setKind }) {
  const el = h('div', { class: 'ts-page' });
  form.alsoIn(el);
  let icmSeq = 0;
  let icmTimer = null;
  let parts = null;
  let barSlot = null;
  const live = { hero: null, chart: null, icm: null, blinds: null };

  const onChange = () => { form.save(); refreshLive(); live.advanced?.refresh(); };

  function draw() {
    const f = form.qForm;
    parts = quickParts({ form: f, onChange, redraw: () => draw(), toFull: (nash, name) => form.quickToFull(nash, name) });
    const p = parts;

    // ---------- where the table stands ----------
    live.hero = h('section', { class: 'ts-hero', 'aria-label': 'Where the table stands' });

    // ---------- the tournament ----------
    p.name.classList.add('ts-title');
    const minus = h('button', { type: 'button', class: 'ts-step', 'aria-label': 'One fewer player' }, '−');
    const plus = h('button', { type: 'button', class: 'ts-step', 'aria-label': 'One more player' }, '+');
    minus.addEventListener('click', () => { p.setLeft(Math.round(Number(f.left)) - 1); });
    plus.addEventListener('click', () => { p.setLeft(Math.round(Number(f.left)) + 1); });
    p.leftIn.classList.add('ts-left');
    const stageBox = h('div', { class: 'ts-stages', role: 'group', 'aria-label': 'Stages' });
    const slider = h('input', { type: 'range', min: 0, max: 1000, class: 'ts-slider', 'aria-label': 'Players left' });
    slider.addEventListener('input', () => p.setLeft(sliderToLeft(slider.value, f.players, Math.round(Number(f.entries)) || f.players)));
    const ticks = h('div', { class: 'ts-ticks' });
    live.stage = { stageBox, slider, ticks };
    const tournament = h('section', { class: 'ts-card', 'aria-label': 'Tournament' },
      h('div', { class: 'ts-name' }, p.name, h('span', { class: 'ts-links' }, p.openBtn, p.fullBtn)),
      h('div', { class: 'ts-cols3' }, lab('Entries', p.entriesIn), lab(f.flight ? 'Flight prize pool' : 'Prize pool', p.poolIn), h('div', { class: 'ts-fld' }, h('span', null, 'Places paid'), h('b', { class: 'ts-paid' }))),
      h('div', { class: 'ts-leftrow' }, h('label', { class: 'ts-fl' }, 'Players left'), h('div', { class: 'ts-stepper' }, minus, p.leftIn, plus), stageBox),
      slider, ticks, p.standText);

    // ---------- payouts ----------
    live.chart = h('div', { class: 'ts-chart', role: 'img' });
    live.bands = h('div', { class: 'ts-bands' });
    const payouts = h('section', { class: 'ts-card', 'aria-label': 'Payouts' },
      h('div', { class: 'ts-ch' }, h('h2', null, 'Payouts'), p.mode),
      ...p.payoutRows.filter((x) => x !== p.ladderInfo), live.chart, live.bands, p.ladderInfo);

    // ---------- this table ----------
    // (100/200(?) is how the field says that nobody chose the ante: the buttons beside it do.)
    const whyNoBlinds = whyNotReadBy(parseBlinds);
    const wrong = (t) => (/\(\?\)\s*$/.test(t) ? null : whyNoBlinds(t));
    const blinds = checked(h('input', { type: 'text', class: 'ts-blinds', value: blindsText({ sb: f.sb, bb: f.bb, ante: f.ante, anteKind: f.anteKind }), spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Blinds' }), wrong);
    live.anteNote = h('p', { class: 'ts-note' }, p.anteNoteOf());
    const blindsErr = h('small', { class: 'ts-err', role: 'alert' });
    const orderSegOf = () => (f.anteKind === 'bb' ? segmented([['blind_first', 'Blind first'], ['ante_first', 'Ante first']], f.bbOrder || 'blind_first', (v) => { f.bbOrder = v; onChange(); }, { small: true, label: 'Big blind ante order' }) : null);
    const orderBox = h('span', { class: 'ts-order' }, orderSegOf());
    blinds.addEventListener('input', () => {
      blindsErr.textContent = wrong(blinds.value) ?? '';
      if (blindsErr.textContent) return;
      try {
        const b = parseBlinds(blinds.value);
        const kindChanged = b.anteKind !== f.anteKind;
        Object.assign(f, b);
        onChange();
        live.anteNote.textContent = p.anteNoteOf();
        if (kindChanged) { p.anteSeg.setValue(f.anteKind); clear(orderBox, orderSegOf()); }
        drawSeatsBb();
      } catch { /* the ante is still asked for */ }
    });
    live.blinds = blinds;
    const nameIn = (i, pos) => {
      const x = h('input', { type: 'text', class: 'ts-pname', value: f.names?.[i] || '', placeholder: 'Player', spellcheck: 'false', autocomplete: 'off', 'aria-label': `${pos} player` });
      x.addEventListener('input', () => { f.names = Array.from({ length: f.players }, (_, k) => (k === i ? x.value : f.names?.[k] || '')); form.save(); });
      return x;
    };
    const seatRows = p.seats.map((s, i) => h('tr', null, h('td', null, h('b', null, s.pos)), h('td', null, nameIn(i, s.pos)),
      h('td', null, h('span', { class: 'ts-stack' }, s.input, h('span', { class: 'ts-unit' }, f.unit === 'bb' ? 'bb' : 'chips')), s.hint)));
    const table = h('section', { class: 'ts-card', 'aria-label': 'Table' },
      h('div', { class: 'ts-ch' }, h('h2', null, 'This table'), h('span', { class: 'ts-tools' }, p.unitSeg, p.players)),
      h('div', { class: 'ts-blindrow' }, named('big_blind small_blind ante', lab('Blinds', blinds)), h('div', { class: 'ts-fld' }, h('span', null, 'Who posts the ante'), p.anteSeg), orderBox), blindsErr, live.anteNote,
      h('table', { class: 'ts-seats' }, h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', null, 'Player'), h('th', null, 'Stack'))), h('tbody', null, seatRows)),
      h('div', { class: 'ts-field' }, h('h3', null, 'Other tables'), ...p.fieldRows));

    // ---------- the settings of the solve ----------
    f.more ??= {};
    live.advanced = preflopAdvanced({ more: () => f.more, context: () => contextOfForm(f), units: { unit: 'bb', chips: Number(f.bb) || 1 }, onChange: () => form.save(), quick: true });
    const advanced = h('section', { class: 'ts-card ts-adv', 'aria-label': 'Advanced settings' }, live.advanced.el);

    // ---------- live ICM ----------
    live.icm = h('aside', { class: 'ts-card ts-icm', 'aria-label': 'ICM equity' });

    // ---------- the bar ----------
    const kinds = segmented([['quick', 'Quick MTT'], ['tournament', 'Tournament'], ['cash', 'Cash']], 'quick', (v) => { if (v !== 'quick') setKind(v); }, { label: 'Game', small: true });
    barSlot = h('div', { class: 'ts-bar-s' }, solveBar);
    const bar = h('div', { class: 'ts-bar' }, h('div', { class: 'ts-bar-t' }, p.modelEl), barSlot);

    // Phones: the board's title row ("‹ Tournament setup · Change") in place of the site header; Change shows the
    // game's kinds (Quick MTT, Tournament, Cash), which wider screens show on the right above the band.
    const top = h('div', { class: 'ts-top' }, h('div', { class: 'ts-kinds' }, kinds));
    live.sub = h('span', { class: 'ts-psub' }, f.name || 'Quick MTT');
    const change = h('button', { type: 'button', class: 'ts-change', 'aria-expanded': 'false', title: 'Quick MTT, Tournament or Cash' }, 'Change');
    change.addEventListener('click', () => { const on = top.classList.toggle('ts-kinds-open'); change.setAttribute('aria-expanded', on ? 'true' : 'false'); });
    const phead = h('div', { class: 'ts-phead' },
      h('a', { class: 'ts-back', href: '#/', title: 'Back to your sims', 'aria-label': 'Back to your sims' }, h('span', { 'aria-hidden': 'true' }, '‹')),
      h('div', { class: 'ts-ptitle' }, h('b', null, 'Tournament setup'), live.sub), change);
    clear(el,
      phead,
      top,
      live.hero,
      h('div', { class: 'ts-grid' },
        h('div', { class: 'ts-col' }, tournament, payouts),
        h('div', { class: 'ts-col' }, table, advanced),
        h('div', { class: 'ts-col ts-col-side' }, live.icm)),
      bar);
    refreshLive(true);
  }
  const lab = (t, control) => h('label', { class: 'ts-fld' }, h('span', null, t), control);
  function drawSeatsBb() {
    // The bb hints of the seats follow the big blind (quickParts shows them in chips mode).
    const f = form.qForm;
    if (f.unit !== 'chips') return;
    parts.seats.forEach((s, i) => { s.hint.textContent = `${fmt.num(Number(f.stacks[i]) / (Number(f.bb) || 1), 1)}bb`; });
  }

  /** Everything derived: the hero, the stage buttons and slider, the chart and bands, the live ICM. */
  function refreshLive(now = false) {
    const f = form.qForm;
    const left = Math.round(Number(f.left));
    const paid = placesPaid(f);
    const entries = Math.round(Number(f.entries)) || left;
    const sure = prizeAt(f, left);
    const jump = nextJump(f);
    clear(live.hero,
      stat(Number.isFinite(left) ? left.toLocaleString('en-US') : '–', 'players left'),
      stat(paid.toLocaleString('en-US'), 'places paid'),
      stat(entries.toLocaleString('en-US'), f.flight ? 'flight entries' : 'entries'),
      stat(sure > 0 ? usdShort(sure) : '$0', 'locked up each'),
      jump ? stat(`+${usdShort(jump.gain)}`, `next jump, ${ordinal(jump.from)} to ${ordinal(jump.to)}`) : null);
    if (live.sub) live.sub.textContent = f.name || 'Quick MTT';
    el.querySelector('.ts-paid') && (el.querySelector('.ts-paid').textContent = paid.toLocaleString('en-US'));
    // stages and the slider
    const st = live.stage;
    if (st) {
      clear(st.stageBox, stages(f).map((s) => h('button', { type: 'button', class: `ts-chip${s.left === left ? ' on' : ''}`, 'aria-pressed': s.left === left ? 'true' : 'false', onclick: () => parts.setLeft(s.left) }, s.label)));
      st.slider.value = String(leftToSlider(left, f.players, entries));
      st.slider.setAttribute('aria-valuetext', `${left} players left`);
      // A label sits at its place on the slider, its own share of it left of the mark (the first flush left, the
      // last flush right); one that would touch the label before it goes to a second row (layoutTicks).
      const tick = (v, label) => { const at = leftToSlider(v, f.players, entries) / 10; return h('span', { style: { left: `${at}%`, transform: `translateX(-${at}%)` } }, label); };
      clear(st.ticks, tick(f.players, `Final table ${f.players}`), paid > f.players && paid < entries ? tick(paid, `In the money ${paid}`) : null, tick(entries, entries.toLocaleString('en-US')));
      requestAnimationFrame(layoutTicks);
    }
    drawChart(f);
    clearTimeout(icmTimer);
    if (now) drawIcm(); else icmTimer = setTimeout(drawIcm, 200);
  }
  /** Ticks that would overlap: the later one moves to the second row (the box grows to two rows). */
  function layoutTicks() {
    const box = live.stage?.ticks;
    if (!box || !box.isConnected) return;
    const spans = [...box.children];
    for (const s of spans) s.classList.remove('ts-tick-low');
    let low = false;
    let prev = null;
    for (const s of spans) {
      const r = s.getBoundingClientRect();
      if (prev && r.left < prev.right + 8) { s.classList.add('ts-tick-low'); low = true; } else prev = r;
    }
    box.classList.toggle('ts-ticks-2', low);
  }
  if (typeof ResizeObserver === 'function') new ResizeObserver(() => layoutTicks()).observe(el);
  const stat = (big, small) => h('div', null, h('span', { class: 'ts-big' }, big), h('span', null, small));

  function drawChart(f) {
    const p = (f.payouts || []).map(Number);
    if (!p.length) { clear(live.chart); clear(live.bands); return; }
    const pool = p.reduce((a, b) => a + b, 0);
    const bands = payoutBands(p);
    const left = Math.round(Number(f.left));
    // Up to 15 bars: the first places one by one, the rest as their bands.
    const bars = bands.slice(0, 15);
    const top = bars[0].prize || 1;
    live.chart.setAttribute('aria-label', `Prize by place: 1st ${usd(p[0])} down to ${usd(p[p.length - 1])} for the last paid`);
    clear(live.chart, bars.map((b) => h('div', { class: `ts-barc${b.to >= left && b.from <= left ? ' here' : b.from > left ? ' gone' : ''}`, title: `${b.from === b.to ? ordinal(b.from) : `${ordinal(b.from)}–${ordinal(b.to)}`}: ${usd(b.prize)}` },
      h('div', { class: 'ts-bar-f', style: { height: `${Math.max(2, (b.prize / top) * 100)}%` } }),
      h('span', null, b.from === b.to ? String(b.from) : `${b.from}–${b.to}`))));
    const rows = bands.slice(0, 10);
    const more = bands.length - rows.length;
    const lastBand = bands[bands.length - 1];
    clear(live.bands, h('table', { class: 'ts-ptab' },
      h('thead', null, h('tr', null, h('th', null, 'Place'), h('th', null, 'Prize'), h('th', null, 'Share of the pool'))),
      h('tbody', null, rows.map((b) => h('tr', { class: b.to >= left && b.from <= left ? 'here' : '' }, h('td', null, b.from === b.to ? ordinal(b.from) : `${ordinal(b.from)}–${ordinal(b.to)}`), h('td', null, usd(b.prize)), h('td', null, `${(b.prize / pool * 100).toFixed(2)}%`))),
        more > 0 ? h('tr', null, h('td', { colspan: 3, class: 'ts-more' }, `… ${more} more bands down to ${ordinal(lastBand.from)}${lastBand.to > lastBand.from ? `–${ordinal(lastBand.to)}` : ''}, ${usd(lastBand.prize)} each`)) : null)));
  }

  /** The table's ICM equity: exact (`icm`, Malmuth-Harville) when every stack left is known and at most 20. */
  async function drawIcm() {
    const f = form.qForm;
    const box = live.icm;
    if (!box) return;
    const left = Math.round(Number(f.left));
    const labels = seatLabels(f.players);
    const head = h('div', { class: 'ts-ch' }, h('h2', null, 'ICM equity'), h('span', { class: 'ts-live' }, 'Live'));
    let all;
    try {
      const table = argumentsOf(box, () => tableChips(f));
      if (table.some((x) => !(x > 0))) throw new Error('Every seat needs a stack.');
      if (left === f.players) all = table;
      else if (f.fieldMode === 'list') { const o = fieldChips(f); if (o.length !== left - f.players) throw new Error(`The field's list has ${o.length} stacks; ${left - f.players} are at other tables.`); all = [...table, ...o]; }
      else throw new Error(`MTT ICM over ${left} players: the equities come with the solve (or list the field's stacks).`);
      if (all.length > 20) throw new Error(`MTT ICM over ${left} players: the equities come with the solve.`);
      if (!(f.payouts || []).length) throw new Error('No payouts yet.');
    } catch (e) { clear(box, head, problemEl(e, { small: true })); return; }
    const seq = ++icmSeq;
    const payouts = f.payouts.slice(0, all.length).map(Number);
    try {
      const r = await run('icm', { stacks: all, payouts });
      if (seq !== icmSeq) return;
      const left$ = payouts.reduce((a, b) => a + b, 0);
      const bb = Number(f.bb) || 1;
      const rows = labels.map((pos, i) => ({ pos, bb: all[i] / bb, eq: r.equities[i] })).sort((a, b) => b.eq - a.eq);
      const top = rows[0]?.eq || 1;
      clear(box, head, h('div', { class: 'ts-note' }, `Of the ${usd(left$)} still to be paid`),
        h('div', { class: 'ts-eqrows' }, rows.map((x) => h('div', { class: 'ts-eqrow' },
          h('div', { class: 'ts-eqt' }, h('span', null, kv(h('b', null, x.pos), bbText(x.bb))), h('span', null, usd(x.eq))),
          h('div', { class: 'ts-eqbar', 'aria-hidden': 'true' }, h('div', { style: { width: `${(x.eq / top) * 100}%` } }))))),
        all.length > f.players ? h('p', { class: 'ts-note' }, `With the ${all.length - f.players} other stacks listed (${all.length} left)`) : null);
    } catch (e) { if (seq === icmSeq) clear(box, head, problemEl(e, { small: true })); }
  }

  draw();
  void modelOf; void toast; void button;
  return { el, draw, attachBar: () => barSlot?.append(solveBar), dispose: () => { clearTimeout(icmTimer); icmSeq++; } };
}
