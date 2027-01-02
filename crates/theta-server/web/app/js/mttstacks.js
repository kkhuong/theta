// theta app: the MTT stacks of a tournament spot (ported from Classic's wizard page "MTT Stacks"):
// the stacks at the other tables, generated from players left and the field's average (as
// before) or typed / pasted one per line, with the server's summary of other tables, this table
// and the total, its warning, a chart of the stack distribution, and HRC's "Generate MTT Stacks"
// (total chips, players and average linked; Randomize, shape) through the mtt_stacks operation.
//
//   mttSection({ form, at, onChange, redraw })  (at: the element the form is in)  a folding section for ICM and satellite forms
//
// Stacks are in big blinds in the form (mttText); the server gets chips at CHIPS a big blind.

import { run } from './api.js';
import { CHIPS, postChips } from './spot.js';
import { listText, othersIn } from './typed.js';
import { h, clear, fmt, field, listField, num, segmented, button, toast, dialog, copyText, problemEl } from './ui.js';
import { argumentsOf } from './refusals.js';

const SVG = 'http://www.w3.org/2000/svg';
const svg = (tag, attrs = {}) => { const e = document.createElementNS(SVG, tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v); return e; };

/** Stack distribution: every stack in bb against its percentile, this table's stacks marked. */
function distributionChart(active, others) {
  const all = [...others.map((v) => ({ v, mine: false })), ...active.map((v) => ({ v, mine: true }))].sort((a, b) => a.v - b.v);
  const W = 300;
  const H = 120;
  const P = 26;
  const max = Math.max(1, ...all.map((x) => x.v));
  const s = svg('svg', { viewBox: `0 0 ${W} ${H}`, class: 'mtt-chart', role: 'img', 'aria-label': `Stack distribution: ${all.length} stacks, from ${fmt.num(all[0]?.v ?? 0, 1)} to ${fmt.num(max, 1)} bb; this table's stacks marked` });
  s.append(svg('line', { x1: P, y1: H - 16, x2: W - 4, y2: H - 16, class: 'mtt-axis' }), svg('line', { x1: P, y1: 4, x2: P, y2: H - 16, class: 'mtt-axis' }));
  const yl = svg('text', { x: P - 4, y: 10, class: 'mtt-lbl', 'text-anchor': 'end' }); yl.textContent = fmt.num(max, 0);
  const y0 = svg('text', { x: P - 4, y: H - 16, class: 'mtt-lbl', 'text-anchor': 'end' }); y0.textContent = '0';
  const xl = svg('text', { x: W - 4, y: H - 3, class: 'mtt-lbl', 'text-anchor': 'end' }); xl.textContent = 'percentile →';
  const ul = svg('text', { x: P + 2, y: H - 3, class: 'mtt-lbl' }); ul.textContent = 'bb by percentile';
  s.append(yl, y0, xl, ul);
  const n = all.length;
  all.forEach((x, i) => {
    const cx = P + ((W - P - 8) * (n === 1 ? 0.5 : i / (n - 1))) + 2;
    const cy = (H - 16) - ((H - 22) * x.v) / max;
    const c = svg('circle', { cx, cy, r: x.mine ? 3.2 : 1.6, class: x.mine ? 'mtt-mine' : 'mtt-other' });
    const t = svg('title'); t.textContent = `${fmt.num(x.v, 1)} bb${x.mine ? ' (this table)' : ''}, percentile ${fmt.num(n === 1 ? 50 : (100 * i) / (n - 1), 0)}`;
    c.append(t);
    s.append(c);
  });
  return h('div', { class: 'mtt-chart-box' }, s, h('div', { class: 'small faint' }, h('span', { class: 'mtt-key mine' }), ' this table ', h('span', { class: 'mtt-key' }), ' other tables'));
}

/** HRC's Generate MTT Stacks: resolves to stacks in bb or null. */
async function generateDialog(form) {
  const active = form.stacks.map(Number);
  const activeTotal = active.reduce((a, b) => a + b, 0);
  let players = Math.max(form.players + 1, Math.round(form.left) || form.players * 2);
  let avg = Number(form.avgStack) || activeTotal / form.players;
  const total = num(Math.round(avg * players), { min: 1, label: 'Total chips (bb)' });
  const pl = num(players, { needs: true, int: true, min: form.players + 1, step: 1, label: 'Remaining players' });
  const av = num(fmt.num(avg, 1).replace(/,/g, ''), { needs: true, min: 0.1, label: 'Average stack (bb)' });
  const sync = (from) => {
    const t = Number(total.value); const p = Number(pl.value); const a = Number(av.value);
    if (from === 'total' && p > 0) av.value = (t / p).toFixed(1);
    if (from === 'players' && a > 0) total.value = Math.round(a * p);
    if (from === 'avg' && p > 0) total.value = Math.round(a * p);
  };
  total.addEventListener('input', () => sync('total'));
  pl.addEventListener('input', () => sync('players'));
  av.addEventListener('input', () => sync('avg'));
  const rnd = h('input', { type: 'checkbox' });
  const auto = h('input', { type: 'checkbox', checked: true });
  const shape = h('input', { type: 'range', min: 0, max: 2, step: 0.05, value: 1, disabled: true, 'aria-label': 'Shape' });
  const shapeOut = h('output', { class: 'small num' }, '1.00');
  shape.addEventListener('input', () => { shapeOut.textContent = Number(shape.value).toFixed(2); });
  auto.addEventListener('change', () => { shape.disabled = auto.checked; });
  const seed = num(1, { min: 0, step: 1, label: 'Seed' });
  const ok = await dialog({
    title: 'Generate the stacks at the other tables',
    body: [h('div', { class: 'grid3' }, field('Total chips (bb)', total), field('Remaining players', pl, 'this table included'), field('Average stack (bb)', av)),
      h('div', { class: 'row', style: { alignItems: 'center' } }, h('label', { class: 'check' }, rnd, 'Randomize'), field('Seed', seed)),
      h('div', { class: 'row', style: { alignItems: 'center' } }, h('label', { class: 'check' }, auto, 'Auto shape'), h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'Shape (0 = everyone the average, 2 = widely spread)'), h('span', { class: 'row' }, shape, shapeOut))),
      h('p', { class: 'small muted' }, 'A log-normal distribution of the stacks of the other players (HRC\'s Generate MTT Stacks). Randomize takes a random sample instead of evenly spaced quantiles.')],
    buttons: [['Cancel', null], ['Generate', true, 'primary']],
  });
  if (!ok) return null;
  players = Math.round(Number(pl.value));
  avg = Number(av.value);
  if (!(players > form.players) || !(avg > 0)) { toast('Enter more players than this table has and an average stack.', 'error'); return null; }
  const args = { stacks: active.map(postChips), big_blind: CHIPS, players, average: avg * CHIPS, randomize: rnd.checked, seed: Math.round(Number(seed.value)) || 1 };
  if (!auto.checked) args.shape = Number(shape.value);
  const r = await run('mtt_stacks', args);
  return r.other_stacks.map((x) => Math.round((x / CHIPS) * 100) / 100);
}

export function mttSection({ form, at, onChange, redraw }) {
  const box = h('div', { class: 'mtt-body' });
  const summaryEl = h('div', { class: 'mtt-summary', 'aria-live': 'polite' });
  let seq = 0;
  let timer = null;

  async function summarize() {
    const mine = ++seq;
    let others;
    try { others = argumentsOf(at, () => othersIn(form.mttText)); } catch (e) { clear(summaryEl, problemEl(e)); return; }
    if (!others.length) { clear(summaryEl, h('p', { class: 'small faint' }, 'No stacks typed yet.')); return; }
    try {
      const args = { stacks: form.stacks.map(postChips), big_blind: CHIPS, other_stacks: others.map(postChips) };
      if (form.bountyMode === 'pko') { args.bounties = form.bounties.slice(0, form.players).map((b) => Number(b) || 0); if (Number(form.otherBounty) > 0) args.other_bounty = Number(form.otherBounty); }
      const r = await run('mtt_stacks', args);
      if (mine !== seq) return;
      const s = r.summary;
      const row = (name, x) => h('tr', null, h('th', { scope: 'row' }, name), h('td', { class: 'num' }, fmt.num(x.players, 0)), h('td', { class: 'num' }, fmt.num(x.chips / CHIPS, 0)), h('td', { class: 'num' }, fmt.num(x.avg_chips / CHIPS, 1)),
        x.bounty_pool != null ? h('td', { class: 'num' }, fmt.num(x.bounty_pool, 0)) : null, x.avg_bounty != null ? h('td', { class: 'num' }, fmt.num(x.avg_bounty, 2)) : null);
      const bounties = s.total?.bounty_pool != null;
      clear(summaryEl,
        h('table', { class: 'tbl mtt-tbl' }, h('thead', null, h('tr', null, h('th', null, ''), h('th', { class: 'num' }, 'Players'), h('th', { class: 'num' }, 'Chips (bb)'), h('th', { class: 'num' }, 'Average'), bounties ? h('th', { class: 'num' }, 'Bounties') : null, bounties ? h('th', { class: 'num' }, 'Avg bounty') : null)),
          h('tbody', null, row('Other tables', s.other), row('This table', s.active), row('Total', s.total))),
        r.warning ? h('p', { class: 'err small', role: 'alert' }, r.warning) : null,
        distributionChart(form.stacks.map(Number), others));
    } catch (e) { if (mine === seq) clear(summaryEl, problemEl(e)); }
  }

  function draw() {
    const mode = segmented([['average', 'From the field average'], ['typed', 'Typed stacks']], form.mttMode || 'average', (v) => { form.mttMode = v; onChange(); redraw(); }, { small: true, label: 'Stacks at the other tables' });
    if ((form.mttMode || 'average') === 'average') {
      clear(box, mode, h('p', { class: 'small faint' }, 'The other tables\' stacks are generated from players left and the field\'s average (above) when the spot is solved. Type or generate them to see and change them.'));
      return;
    }
    const ta = h('textarea', { class: 'mono', rows: 6, spellcheck: 'false', 'aria-label': 'Stacks at the other tables, in big blinds, one per line', placeholder: 'One stack per line, in bb' }, form.mttText || '');
    listField(ta);
    ta.addEventListener('input', () => {
      form.mttText = ta.value;
      try { form.left = form.players + othersIn(ta.value).length; } catch { /* the summary says */ }
      onChange();
      clearTimeout(timer);
      timer = setTimeout(summarize, 350);
    });
    const setText = (list) => { form.mttText = listText(list, '\n'); ta.value = form.mttText; form.left = form.players + list.length; onChange(); summarize(); };
    clear(box, mode,
      field('Stacks at the other tables (bb)', ta, 'Players left = this table + these. Paste from a lobby: numbers separated by lines, commas or spaces.'),
      h('div', { class: 'row' },
        button('Generate…', async () => { try { const list = await generateDialog(form); if (list) setText(list); } catch (e) { toast(e, 'error'); } }, { kind: 'sm' }),
        button('Copy', () => copyText(form.mttText || '', 'Stacks copied'), { kind: 'ghost sm' }),
        button('Paste', async () => { try { const t = await navigator.clipboard.readText(); setText(othersIn(t)); } catch (e) { toast(e.message ? e : 'The clipboard could not be read: paste into the box.', 'error'); } }, { kind: 'ghost sm' }),
        button('Clear', () => setText([]), { kind: 'ghost sm' })),
      summaryEl);
    queueMicrotask(summarize); // (When the form around it is drawn: only then does it say what is refused in it.)
  }
  draw();
  return h('details', { class: 'sec-more', open: form.mttMode === 'typed' }, h('summary', null, 'MTT stacks', h('span', { class: 'small faint' }, form.mttMode === 'typed' ? ' typed' : ' from the average')), box);
}
