// theta app: the bunching effect in the Postflop form: on by default for every payout model, one line that says who folded
// and where that comes from, and the ways to say it: theta's charts by the positions (the default), the preflop line, a saved
// preflop solve or GTO Wizard tree. Where the positions are missing or impossible, the form asks before a solve (askFolds),
// and never solves without on its own. The data and what is sent: postflopform.js.
//
//   bunchingSection({ f, save, redraw })   the section
//   playersField({ f, save, redraw })      how many were dealt in, for beside the positions
//   await askFolds(f)                      asks who folded; true: solve (with the folds, or without by choice)
import { h, clear, field, num, text, select, segmented, button, dialog } from './ui.js';
import { openDialog } from './files.js';
import { BUNCHING, POT_TYPES, asksFolds, depthOf, foldsFrom, foldsText, movePositions } from './postflopform.js';
import { dealtChoices, NOBODY, seatsAsk } from './seats.js';
import { POSITIONS } from './positions.js';
import { boardCards } from './boardtext.js';
import { bunchingOff } from './postflopsettings.js';
import { bySeat } from './payouts.js';

const TITLE = 'Players who folded before the flop held weaker cards than random, so the deck is a little richer in high cards';
const cards = (f) => boardCards(f.board).length;

/** The sources the form can offer now: value, label. */
const sourcesOf = (f) => [['charts', '8-max charts'], ...(f.lineFolded ? [['line', 'Preflop line']] : []), ['file', 'Preflop file'], ['gtow', 'GTOW file']];
const pickSource = (f, v) => (v === 'line' ? f.lineFolded : v === 'file' ? { from_preflop: { file: '', node: '' } } : v === 'gtow' ? { from_gtow: { file: '', line: '' } } : null);

/** How many were dealt in, beside the positions: it says who acts first of the blinds, whatever bunching does. Nothing where a table by seat or a line on
 *  which nobody folded says it. */
export const playersField = ({ f, save, redraw }) => (bySeat(f) || f.folded === NOBODY ? null : h('div', { 'data-arg': 'seats.players seats' },
  field('Players at the table', select(dealtChoices(f), String(f.dealt || ''), (v) => { f.dealt = v; save(); redraw(); }, { label: 'Players at the table' }), 'the tournament\'s table, else 8')));

export function bunchingSection({ f, save, redraw, multiway = false }) {
  const from = foldsFrom(f);
  const off = bunchingOff(f);
  const line = h('p', { class: `small${asksFolds(f) ? ' warn-text' : ' muted'} bf-line`, role: 'status' }, off ? `Not used: ${off}` : f.bunching === 'none' ? 'The folded players\' cards are random' : foldsText(f));
  const put = () => { line.textContent = foldsText(f); save(); };
  const change = (part) => { f.folded = { ...f.folded, ...part }; put(); };
  const seg = segmented(multiway ? BUNCHING.slice(0, 2) : BUNCHING, f.bunching || 'auto', (v) => { f.bunching = v; save(); redraw(); }, { label: 'Bunching effect', small: true });
  // Every pair of hands on every board to come: a flop has the most.
  const exact = seg.querySelector('[data-value="exact"]');
  if (exact && cards(f) === 3) exact.title += '. From a flop: many times slower still, for small trees';
  const more = [];
  if (f.bunching !== 'none' && !off) {
    more.push(h('div', { class: 'grid2' }, field('Who folded', select(sourcesOf(f), from, (v) => { f.folded = pickSource(f, v); save(); redraw(); }, { label: 'Who folded' })),
      from === 'charts' ? h('div', { 'data-arg': 'seats.pot_type' }, field('Pot', select(POT_TYPES, f.potType || 'auto', (v) => { f.potType = v; put(); }, { label: 'Pot type' }))) : h('span')));
    if (asksFolds(f)) more.push(h('p', { class: 'small faint' }, `${seatsAsk(f)}. The form asks before it solves.`));
    if (from === 'file') more.push(...fileFields('from_preflop', 'node', 'The last decision', 'its number, or its line: F, F, R250', 'preflop'));
    if (from === 'gtow') more.push(...fileFields('from_gtow', 'line', 'The preflop line', 'GTO Wizard codes: F-F-F-F-F-R2-F-C'));
    // Rarely changed: other stacks before the flop, and how the deals are counted.
    const table = from === 'charts' ? h('div', null,
      h('div', { 'data-arg': 'seats.depth_bb' }, field('Stack before the flop (bb)', num(f.depth, { min: 1, step: 1, label: 'Stacks before the flop', placeholder: String(Math.round(depthOf({ ...f, depth: '' }))), title: 'The nearest chart of 10 15 20 25 30 40 50 60 80 100', onInput: (v) => { f.depth = v ?? ''; put(); } }), 'the effective stack'))) : null;
    more.push(h('details', { class: 'sec-more', open: [f.bunchCount, f.depth].some((x) => String(x || '') !== '') || null }, h('summary', null, 'Stacks before the flop, counting'),
      h('div', { class: 'sec-more-b' }, table, h('div', { 'data-arg': 'bunching.counting' }, field('Deals sampled', text(f.bunchCount, { label: 'Deals counted', placeholder: 'automatic', onInput: (v) => { f.bunchCount = v; save(); } }), 'blank: exact up to 3 folded players, else 500,000 deals; "exact": in groups of 3')))));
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
  g.posGuess = false;
  const draw = () => {
    clear(body, h('p', { class: 'small' }, 'Bunching is on: the cards of the players who folded count. Where did the players of the pot sit?'),
      h('div', { class: 'grid3' }, seats.map(([label, get, set]) => field(label, select(POSITIONS.map((p) => [p, p]), get(), (v) => { set(v); draw(); }, { label }))),
        field('Players dealt in', select(dealtChoices(g), String(g.dealt || ''), (v) => { g.dealt = v; draw(); }, { label: 'Players dealt in' }))),
      said);
    const ask = seatsAsk(g);
    said.textContent = ask ? `${ask}, or solve without.` : foldsText(g);
  };
  const said = h('p', { class: 'small muted', role: 'status' });
  draw();
  for (;;) {
    const go = await dialog({ title: 'Who folded before the flop?', body, width: 520, buttons: [['Cancel', null], ['Solve without bunching', 'none'], ['Solve with these folds', 'charts', 'primary']] });
    if (!go) return false;
    if (go === 'none') { f.bunching = 'none'; return true; }
    if (seatsAsk(g)) continue;
    if (g.live) f.players.forEach((p, i) => { p.pos = g.live[i]; });
    Object.assign(f, g.live ? { live: g.live } : { oopPos: g.oopPos, ipPos: g.ipPos }, { dealt: g.dealt });
    movePositions(f);
    return true;
  }
}
