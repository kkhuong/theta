// theta app: Badugi study. One decision of a solved hand as two squares: three- and four-card hands by their
// two highest live cards, two- and one-card hands by all of them. The line is walked by its actions (badugi_study).

import { run } from './api.js';
import { h, clear, field, text, button, segmented, showProblem, clearProblem } from './ui.js';
import { cardEl } from './spotparts.js';

const RANKS = 'A23456789TJQK';
const SIZE = ['', 'One-card', 'Two-card', 'Three-card', 'Badugi'];
// Most aggressive first, as on every chart.
const ORDER = ['raise', 'bet', 'draw 0', 'draw 1', 'draw 2', 'draw 3', 'call', 'check', 'fold'];
// The draw that follows each betting round.
const DRAWS = { 'pre-draw': 'First draw', 'draw 1': 'Second draw', 'draw 2': 'Third draw' };
const ROUNDS = { 'pre-draw': 'Before the first draw', 'draw 1': 'After draw 1', 'draw 2': 'After draw 2', 'draw 3': 'After draw 3' };
const SEATS = { BTN: 'Button', SB: 'Small blind', BB: 'Big blind', CO: 'Cutoff' };
const WAIT_MS = 5000;

const label = (a) => (a === 'draw 0' ? 'Stand pat' : a[0].toUpperCase() + a.slice(1));
const kind = (a) => `bs-${a.replace(' ', '')}`;
const rank = (c) => RANKS.indexOf(c);

/** The box a hand lies in: [square, row, column], by ranks. */
export function boxOf(live) {
  const r = [...live].map(rank);
  if (r.length === 4) return ['main', r[1], r[0]];
  if (r.length === 3) return ['main', r[0], r[1]];
  return ['low', r[0], r[r.length - 1]];
}

/** Share of the range and mix of some of its hands. */
export function sum(spot, hands) {
  const mix = spot.choices.map(() => 0);
  let weight = 0;
  for (const x of hands) {
    weight += x.weight;
    x.chances.forEach((p, a) => { mix[a] += x.weight * p; });
  }
  return { weight, mix: mix.map((m) => (weight > 0 ? m / weight : 0)) };
}

export function badugiStudy() {
  const errEl = h('div', { hidden: true });
  const status = h('p', { class: 'small muted' });
  const lineEl = h('div', { class: 'row bs-line' });
  const actsEl = h('div', { class: 'row bs-acts' });
  const mainEl = h('div', { class: 'bs-grid', style: { '--n': 12 } });
  const lowEl = h('div', { class: 'bs-grid bs-low', style: { '--n': 13 } });
  const boxTitle = h('h3');
  const boxInfo = h('p', { class: 'small muted' });
  const listEl = h('div', { class: 'bs-list' });
  const holdsEl = h('div', { class: 'bs-list' });
  const mineEl = h('div');
  const tablesEl = h('div');
  const body = h('div', { class: 'bs-body', hidden: true });
  const hand = text('As2h3dKd', { mono: true, label: 'Your hand', onInput: lookUp });
  let line = [];
  let players = 2;
  let spot = null;
  let boxes = new Map();
  let box = 'main,5,7';
  let asked = 0;
  let poll = null;

  const order = () => spot.choices.map((a, i) => i).sort((x, y) => ORDER.indexOf(spot.choices[x]) - ORDER.indexOf(spot.choices[y]));
  const bars = (mix) => h('span', { class: 'bs-bar' }, order().map((a) => h('i', { class: kind(spot.choices[a]), style: { width: `${100 * mix[a]}%` } })));
  const words = (mix) => order().filter((a) => mix[a] >= 0.005).map((a) => `${label(spot.choices[a])} ${(100 * mix[a]).toFixed(0)}% of the time`).join(', ');
  const share = (w) => `${(100 * w).toFixed(w < 0.001 ? 2 : 1)}%`;

  async function load(next, table = players) {
    clearTimeout(poll);
    clearProblem(errEl);
    const mine = ++asked;
    try {
      const r = await run('badugi_study', { line: next, players: table });
      if (mine !== asked) return;
      line = next;
      players = table;
      status.textContent = r.status;
      if (!r.ready) {
        poll = setTimeout(() => { if (el.isConnected) load(next, table); }, WAIT_MS);
        return;
      }
      spot = r;
      boxes = new Map();
      for (const x of r.hands) {
        const key = boxOf(x.live).join();
        if (!boxes.has(key)) boxes.set(key, []);
        boxes.get(key).push(x);
      }
      clear(tablesEl, r.tables.length < 2 ? [] : [segmented(r.tables.map((n) => [String(n), `${n}-max`]), String(players), (n) => load([], Number(n)), { label: 'Table' })]);
      body.hidden = false;
      paint();
    } catch (e) {
      if (mine === asked) showProblem(errEl, e);
    }
  }

  function paintLine() {
    const step = (name, upTo) => button(name, () => load(line.slice(0, upTo)), { kind: 'ghost sm' });
    clear(lineEl, [step('Deal', 0), ...line.map((a, i) => step(label(a), i + 1))]);
    const all = sum(spot, spot.hands);
    clear(actsEl, order().map((a) => h('button', { type: 'button', class: 'bs-act', disabled: spot.choices[a] === 'fold' || all.mix[a] === 0, onclick: () => load([...line, spot.choices[a]]) },
      h('i', { class: kind(spot.choices[a]) }), `${label(spot.choices[a])} ${(100 * all.mix[a]).toFixed(0)}%`)));
  }

  function cell(key, name) {
    const hands = boxes.get(key);
    const possible = key.startsWith('low') ? Number(key.split(',')[1]) >= Number(key.split(',')[2]) : true;
    if (!possible) return h('span');
    const { weight, mix } = hands ? sum(spot, hands) : { weight: 0, mix: [] };
    return h('button', { type: 'button', class: `bs-cell${weight ? '' : ' none'}${key === box ? ' sel' : ''}`, 'aria-label': `${name}: ${weight ? words(mix) : 'not in this range'}`, onclick: () => { box = key; paintBoxes(); } },
      weight ? bars(mix) : null, h('b', null, name));
  }

  function paintBoxes() {
    const head = (ranks) => [h('span'), ...[...ranks].map((r) => h('span', null, r))];
    const rows = (ranks, square, name) => [...ranks].flatMap((r) => [h('span', null, r), ...[...ranks].map((c) => {
      const [i, j] = [rank(r), rank(c)];
      // No hand of three or more live cards has two highest of the same rank, and no Badugi a second highest of 2.
      return square === 'main' && (i === j || (i < j && i < 2)) ? h('span') : cell(`${square},${i},${j}`, name(i, j));
    })]);
    const high = RANKS.slice(1);
    clear(mainEl, [...head(high), ...rows(high, 'main', (i, j) => RANKS[Math.max(i, j)] + RANKS[Math.min(i, j)])]);
    clear(lowEl, [...head(RANKS), ...rows(RANKS, 'low', (i, j) => (i === j ? RANKS[i] : RANKS[i] + RANKS[j]))]);
    const [square, i, j] = box.split(',').map((x, k) => (k ? Number(x) : x));
    const size = square === 'main' ? (i < j ? 4 : 3) : i === j ? 1 : 2;
    boxTitle.textContent = `${SIZE[size]} ${i === j ? RANKS[i] : `${RANKS[Math.max(i, j)]}-${RANKS[Math.min(i, j)]}`}`;
    const hands = boxes.get(box) || [];
    const all = sum(spot, hands);
    boxInfo.textContent = hands.length ? `${share(all.weight)} of this range. ${words(all.mix)}.` : 'Not in this range.';
    clear(listEl, [...hands].reverse().map((x) => h('div', { class: 'bs-row' }, h('b', null, [...x.live].join('-')), bars(x.chances), h('span', null, share(x.weight)))));
  }

  async function lookUp() {
    const cards = (hand.value.match(/[2-9tjqka][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());
    if (new Set(cards).size !== 4) { clear(mineEl, [h('p', { class: 'small muted' }, 'Four different cards, such as As2h3dKd.')]); return; }
    const typed = hand.value;
    try {
      const r = await run('badugi_hand', { cards: cards.join('') });
      if (typed !== hand.value || !spot) return;
      const live = r.live.match(/../g).sort((a, b) => rank(b[0]) - rank(a[0]));
      const dead = (r.dead.match(/../g) || []);
      const key = live.map((c) => c[0]).join('');
      box = boxOf(key).join();
      paintBoxes();
      const why = (c) => (live.some((x) => x[0] === c[0]) ? 'paired' : 'same suit');
      const row = spot.hands.find((x) => x.live === key);
      clear(mineEl, [
        h('div', { class: 'bd-cards' }, live.map((c) => h('span', { class: 'bd-card live' }, cardEl(c))), dead.map((c) => h('span', { class: 'bd-card dead' }, cardEl(c)))),
        h('p', null, h('b', null, `${SIZE[live.length]} ${[...key].join('-')}`), dead.length ? h('span', { class: 'small muted' }, ` ${dead.map((c) => `${c[0]} is dead (${why(c)})`).join(', ')}`) : null),
        row ? bars(row.chances) : null,
        h('p', { class: 'small muted' }, row ? words(row.chances) : 'This hand does not get here.'),
      ]);
    } catch (e) { showProblem(errEl, e); }
  }

  function paint() {
    paintLine();
    paintBoxes();
    clear(holdsEl, [4, 3, 2, 1].map((n) => {
      const all = sum(spot, spot.hands.filter((x) => x.live.length === n));
      return h('div', { class: 'bs-row' }, h('b', null, SIZE[n]), all.weight ? bars(all.mix) : h('span'), h('span', null, share(all.weight)));
    }));
    // A pot is called by who is left once the betting before the first draw is over.
    const dealt = spot.street === 'pre-draw' && !spot.drawing;
    whereEl.textContent = `${SEATS[spot.actor] || spot.actor} ${spot.drawing ? 'draws' : 'acts'}. ${(spot.drawing ? DRAWS : ROUNDS)[spot.street]}. Pot ${spot.pot}${spot.to_call ? `, ${spot.to_call} to call` : ''}.${players > 2 ? ` ${dealt ? 'Still in' : `${spot.seats.length}-way`}: ${spot.seats.join(', ')}.` : ''}`;
    rareEl.textContent = spot.unseen > 0.01 ? `Rare spot: training never saw ${share(spot.unseen)} of these hands here. They show every choice alike; do not read anything into them.` : '';
    lookUp();
  }

  const whereEl = h('p', { class: 'bs-where' });
  const rareEl = h('p', { class: 'small muted' });
  body.append(
    lineEl, whereEl, rareEl, actsEl,
    h('div', { class: 'bs-cols' },
      h('div', null,
        h('div', { class: 'bs-halves' }, h('span', null, 'Three-card hands'), h('span', null, 'Badugis')), mainEl,
        h('div', { class: 'bs-halves' }, h('span', null, 'Two-card hands, one-card on the diagonal')), lowEl),
      h('div', null, field('Your hand', hand), mineEl, boxTitle, boxInfo, listEl, h('h3', null, 'What this range holds'), holdsEl)));
  const el = h('div', { class: 'tl-one bs-tool' }, errEl, tablesEl, status, body);
  load([]);
  return { el, run: () => load(line) };
}
