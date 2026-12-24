// theta app: the bunching effect in the Postflop form: on by default for every payout model, one line that says who folded
// and where that comes from, and the ways to say it: the preflop line, theta's charts by the two positions, a saved
// preflop solve or GTO Wizard tree. Where nothing says it, the form asks before a solve (askFolds), and never solves
// without on its own. The data and what is sent: postflopform.js.
//
//   bunchingSection({ f, save, redraw })   the section
//   await askFolds(f)                      asks who folded; true: solve (with the folds, or without by choice)
import { h, clear, field, num, text, select, segmented, button, dialog } from './ui.js';
import { openDialog } from './files.js';
import { BUNCHING, POSITIONS, asksFolds, chartFolds, foldsFrom, foldsText, movePositions } from './postflopform.js';
import { bunchingOff } from './postflopsettings.js';

const TITLE = 'Players who folded before the flop held weaker cards than random, so the deck is a little richer in high cards';
const cards = (f) => String(f.board || '').replace(/\s+/g, '').length / 2;

/** The sources the form can offer now: value, label. */
function sourcesOf(f) {
  return [...(f.folded ? [] : [['', 'Not known']]), ...(f.lineFolded ? [['line', 'Preflop line']] : []), ...(chartFolds(f) ? [['charts', '8-max charts']] : []),
    ...(chartFolds(f, null, true) ? [['charts3', '3-bet charts']] : []), ['file', 'Preflop file'], ['gtow', 'GTOW file']];
}
const pickSource = (f, v) => (v === 'line' ? f.lineFolded : v === 'charts' || v === 'charts3' ? chartFolds(f, null, v === 'charts3') : v === 'file' ? { from_preflop: { file: '', node: '' } } : v === 'gtow' ? { from_gtow: { file: '', line: '' } } : null);

export function bunchingSection({ f, save, redraw, multiway = false }) {
  const from = foldsFrom(f);
  const off = bunchingOff(f);
  const line = h('p', { class: `small${asksFolds(f) ? ' warn-text' : ' muted'} bf-line`, role: 'status' }, off ? `Not used: ${off}` : f.bunching === 'none' ? 'The folded players\' cards are random' : foldsText(f));
  const put = () => { line.textContent = foldsText(f); save(); };
  const change = (part) => { f.folded = { ...f.folded, ...part }; put(); };
  // Exact weighs every pair of hands on every board to come: not from a flop.
  const seg = segmented(multiway ? BUNCHING.slice(0, 2) : BUNCHING, f.bunching || 'auto', (v) => { f.bunching = v; save(); redraw(); }, { label: 'Bunching effect', small: true });
  const exact = seg.querySelector('[data-value="exact"]');
  if (exact && cards(f) === 3) { exact.disabled = true; exact.title = 'Exact: from the turn or the river on'; }
  const more = [];
  if (f.bunching !== 'none' && !off) {
    more.push(h('div', { class: 'grid2' }, field('Who folded', select(sourcesOf(f), from, (v) => { f.folded = pickSource(f, v); save(); redraw(); }, { label: 'Who folded' })),
      from.startsWith('charts') ? field('Before the flop (bb)', num(f.folded.depth_bb, { min: 1, step: 1, label: 'Stacks before the flop', title: 'The nearest of 10 15 20 25 30 40 50 60 80 100', onInput: (v) => { if (v > 0) change({ depth_bb: v }); } }), 'the effective stack') : h('span')));
    if (from === '') more.push(h('p', { class: 'small faint' }, 'Set the positions above for Theta\'s charts, or take the spot from a preflop solve. The form asks before it solves.'));
    if (from === 'file') more.push(...fileFields('from_preflop', 'node', 'The last decision', 'its number, or its line: F, F, R250', 'preflop'));
    if (from === 'gtow') more.push(...fileFields('from_gtow', 'line', 'The preflop line', 'GTO Wizard codes: F-F-F-F-F-R2-F-C'));
    // Rarely changed: a table of fewer than eight, and how the deals are counted.
    const dealt = from.startsWith('charts') ? h('div', { 'data-arg': 'bunching.players' }, field('Dealt in', select([8, 7, 6, 5, 4, 3, 2].map((n) => [n, `${n} players`]), f.folded.players || 8, (v) => {
        const was = f.folded;
        f.folded = { ...was, players: Number(v) < 8 ? Number(v) : undefined };
        if (f.folded.players === undefined) delete f.folded.players;
        const next = chartFolds(f, was.depth_bb, from === 'charts3');
        f.folded = next || was;
        save(); redraw();
      }, { label: 'Players dealt in' }), 'seats counted back from the BB')) : null;
    more.push(h('details', { class: 'sec-more', open: String(f.bunchCount || '') !== '' || !!f.folded?.players || null }, h('summary', null, 'Players dealt in, counting'),
      h('div', { class: 'sec-more-b', 'data-arg': 'bunching.counting' }, dealt, field('Deals', text(f.bunchCount, { label: 'Deals counted', placeholder: 'automatic', onInput: (v) => { f.bunchCount = v; save(); } }), 'blank: exact up to 3 folded players, else 500,000 deals; "exact": in groups of 3'))));
  }
  function fileFields(key, second, label, hint, kind) {
    const src = f.folded[key];
    const set = (k, v) => change({ [key]: { ...f.folded[key], [k]: v } });
    const path = text(src.file, { mono: true, label: 'File', placeholder: kind ? 'a .theta, .hrcz or .hrcv file' : 'a kk/1 .json file', onInput: (v) => set('file', v) });
    const browse = kind ? button('Choose…', async () => { const p = await openDialog({ kind }); if (p) { path.value = p; set('file', p); } }, { kind: 'sm' }) : null;
    const act = kind ? field('Action taken there', num(src.action ?? '', { min: 0, step: 1, label: 'Action taken there', onInput: (v) => set('action', v ?? undefined) }), 'its number from 0; the flop comes after it') : null;
    return [h('div', { class: 'row', 'data-arg': `bunching.${key}.file bunching.${key}` }, field('File', path), browse),
      h('div', { class: act ? 'grid2 bf-file' : 'bf-file' }, h('div', { 'data-arg': `bunching.${key}.${second}` }, field(label, text(src[second], { mono: true, label, onInput: (v) => set(second, v) }), hint)), act ? h('div', { 'data-arg': `bunching.${key}.action` }, act) : null)];
  }
  return h('div', { class: 'sec', 'data-arg': 'bunching bunching.method bunching.default' }, h('div', { class: 'sec-t', title: TITLE }, 'Bunching effect'), seg, line, more);
}

/** Asks who folded, where bunching is on and nothing says it. Resolves true to solve: with the folds chosen, or without. */
export async function askFolds(f) {
  if (!asksFolds(f)) return true;
  const g = structuredClone(f);
  const seats = g.live ? g.live.map((_, i) => [`Player ${i + 1}`, () => g.live[i], (v) => { g.live[i] = v; }])
    : [['Out of position', () => g.oopPos, (v) => { g.oopPos = v; }], ['In position', () => g.ipPos, (v) => { g.ipPos = v; }]];
  const body = h('div', { class: 'bf-ask' });
  const draw = () => {
    g.folded = chartFolds(g);
    clear(body, h('p', { class: 'small' }, 'Bunching is on: the cards of the players who folded count. Where do the players of the pot sit?'),
      h('div', { class: 'grid3' }, seats.map(([label, get, set]) => field(label, select(POSITIONS.map((p) => [p, p]), get(), (v) => { set(v); draw(); }, { label }))),
        field('Before the flop (bb)', num(g.folded?.depth_bb ?? '', { min: 1, label: 'Stacks before the flop', onInput: (v) => { if (v > 0 && g.folded) { g.folded.depth_bb = v; said.textContent = foldsText(g); } } }))),
      said);
    said.textContent = g.folded ? foldsText(g) : 'The charts have no pot of these seats: choose others, or solve without.';
  };
  const said = h('p', { class: 'small muted', role: 'status' });
  draw();
  for (;;) {
    const go = await dialog({ title: 'Who folded before the flop?', body, width: 520, buttons: [['Cancel', null], ['Solve without bunching', 'none'], ['Solve with these folds', 'charts', 'primary']] });
    if (!go) return false;
    if (go === 'none') { f.bunching = 'none'; return true; }
    if (!g.folded) continue;
    if (g.live) f.players.forEach((p, i) => { p.pos = g.live[i]; });
    Object.assign(f, g.live ? { live: g.live } : { oopPos: g.oopPos, ipPos: g.ipPos });
    movePositions(f);
    f.folded = g.folded;
    return true;
  }
}
