// theta app: Badugi study. The hand is walked on the same strip as a Hold'em sim (strip.js); the decision it stands on
// is drawn as two squares: three- and four-card hands by their two highest live cards, two- and one-card hands by all
// of them (badugi_study; the model is badugimodel.js).

import { run } from './api.js';
import { h, clear, field, text, button, segmented, showProblem, clearProblem, toast, runJob } from './ui.js';
import { bb, groupFolds } from './simsmodel.js';
import { keepInView, stripCard } from './strip.js';
import { badugiTables } from './badugitables.js';
import { divergingFill, heatFill, heatLegend } from './heat.js';
import { cardDeck, cardEl, clicked } from './spotparts.js';
import { COLORS, RANKS, boxOf, ending, label, ordered, priced, stripOf, sum, walk, worth } from './badugimodel.js';

/** @typedef {import('./badugimodel.js').Spot} Spot */
/** @typedef {import('./badugimodel.js').Row} Row */

const SIZE = ['', 'One-card', 'Two-card', 'Three-card', 'Badugi'];
// The draw that follows each betting round.
/** @type {Record<string, string>} */
const DRAWS = { 'pre-draw': 'First draw', 'draw 1': 'Second draw', 'draw 2': 'Third draw' };
/** @type {Record<string, string>} */
const ROUNDS = { 'pre-draw': 'Before the first draw', 'draw 1': 'After draw 1', 'draw 2': 'After draw 2', 'draw 3': 'After draw 3' };
/** @type {Record<string, string>} */
const SEATS = { BTN: 'Button', SB: 'Small blind', BB: 'Big blind', CO: 'Cutoff' };
const WAIT_MS = 5000;

// How exact the rest of the hand is solved, in percent of the pot: fine enough to study, or finer and slower.
const TARGETS = ['0.5', '0.2', '0.1', '0.05'];
const TARGET_KEY = 'theta.badugi.draw3';
// What the squares show: how often, what a hand wins as it is played, or what one action loses against its best.
/** @typedef {'strategy' | 'ev' | 'loss'} Look */
const LOOK_KEY = 'theta.badugi.look';
const lookKept = () => { const x = localStorage.getItem(LOOK_KEY); return /** @type {Look} */ (x === 'ev' || x === 'loss' ? x : 'strategy'); };
const remembered = () => { const x = localStorage.getItem(TARGET_KEY); return x && TARGETS.includes(x) ? x : '0.2'; };

/** @param {string} c */
const rank = (c) => RANKS.indexOf(c);

export function badugiStudy() {
  const errEl = h('div', { hidden: true });
  const status = h('p', { class: 'small muted' });
  const stripEl = h('nav', { class: 'sm-strip', 'aria-label': 'Hand' });
  const mixEl = h('div', { class: 'bs-mix' });
  const lookEl = h('div', { class: 'bs-look' });
  const mainEl = h('div', { class: 'bs-grid', style: { '--n': 12 } });
  const lowEl = h('div', { class: 'bs-grid bs-low', style: { '--n': 13 } });
  const boxTitle = h('h3');
  const boxInfo = h('p', { class: 'small muted' });
  const listEl = h('div', { class: 'bs-list' });
  const holdsEl = h('div', { class: 'bs-list' });
  const mineEl = h('div');
  const tablesEl = h('div', { class: 'bs-tables' });
  const body = h('div', { class: 'bs-body', hidden: true });
  const hand = text('', { mono: true, placeholder: 'As2h3dKd', label: 'Your hand', onInput: lookUp });
  const threw = text('', { mono: true, placeholder: 'KdQs', label: 'Cards you threw', onInput: lookUp });
  /** Four cards of the hand first, then those it threw; a second click takes one back. */
  const deck = cardDeck('Pick your cards', (c) => {
    const mine = cardsOf(hand.value), out = drawnBefore() ? cardsOf(threw.value) : [];
    if (mine.includes(c) || (mine.length < 4 && !out.includes(c))) hand.value = clicked(mine, c, 4).join('');
    else threw.value = clicked(out, c, drawnBefore()).join('');
    lookUp();
  });
  const threwEl = h('div', { hidden: true }, field('Cards you threw', threw));
  /** The count for the typed hand. @type {ReturnType<typeof runJob> | null} */
  let trying = null;
  /** Which look at the hand is the newest: an older one says nothing any more. */
  let looked = 0;
  /** @type {import('./badugimodel.js').Walked | null} */
  let walked = null;
  /** @type {Set<number>} */
  let openFolds = new Set();
  let players = 2;
  /** Big blinds each; null: the table's usual stack. @type {number | null} */
  let stack = null;
  /** The decision shown last. @type {Spot | null} */
  let spot = null;
  /** @type {Map<string, Row[]>} */
  let boxes = new Map();
  let box = 'main,5,7';
  let asked = 0;
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let poll;
  /** @type {{ table: string, before: string[] } | null} */
  let solved = null;
  let target = remembered();
  let look = lookKept();
  /** The action whose loss is shown; null: the one taken most. @type {string | null} */
  let losing = null;
  /** The solve under way, which nobody waits for once another decision is asked for. @type {{ cancel: () => Promise<void> } | null} */
  let solving = null;

  /** What is drawn is drawn of a decision. */
  const here = () => { if (!spot) throw new Error('no decision is shown'); return spot; };
  const order = () => ordered(here().choices);
  const bars = (/** @type {number[]} */ mix) => h('span', { class: 'bs-bar' }, order().map((a) => h('i', { style: { width: `${100 * mix[a]}%`, background: COLORS[here().choices[a]] } })));
  const words = (/** @type {number[]} */ mix) => order().filter((a) => mix[a] >= 0.005).map((a) => `${label(here().choices[a])} ${(100 * mix[a]).toFixed(0)}% of the time`).join(', ');
  const share = (/** @type {number} */ w) => `${(100 * w).toFixed(w < 0.001 ? 2 : 1)}%`;

  /** Whether an answer to `line` is ready: it goes on from the solved round, and no later one begins on the way. @param {string[]} line @param {number} n @param {number | null} each */
  const isSolved = (line, n, each) => solved != null && solved.table === `${n} ${each}` && solved.before.every((a, i) => a === line[i])
    && line.slice(solved.before.length).filter((a) => a.startsWith('draw ')).length < 2;

  /** @param {import('../../../types/operations').Arguments['badugi_study']} args */
  const study = async (args) => /** @type {import('./badugimodel.js').Study} */ (await run('badugi_study', args));

  /** From draw 2 on the trained answer is shown at once and makes room for the exact one. @param {string[]} next @param {number} mine */
  async function solveRest(next, mine) {
    const say = h('span', {}, 'Solving the rest of the hand for these two ranges…');
    const args = { line: next, players, stack_bb: stack ?? undefined, exact: true, exact_target_pct: Number(target), values: true };
    const job = runJob('badugi_study', args, (p) => {
      if (!el.isConnected) job.cancel();
      if (p.status) say.textContent = `${p.status}…`;
    });
    solving = job;
    clear(exactEl, ['The trained answer. ', say, ' ', button('Stop', () => job.cancel(), { kind: 'ghost' })]);
    try {
      const r = /** @type {import('./badugimodel.js').Study} */ (await job.promise);
      if (solving === job) solving = null;
      if (mine !== asked || !r.ready) return;
      show(r);
      if (r.exact_off == null) exactEl.textContent = 'The trained answer. The solve of the rest was stopped.';
    } catch (e) {
      if (mine === asked) exactEl.textContent = `The trained answer. The rest could not be solved: ${e instanceof Error ? e.message : e}`;
    }
  }

  /** What the choices win, for an answer that stands already. Draw 1 takes a while. @param {string[]} next @param {number} mine @param {boolean} exact */
  async function price(next, mine, exact) {
    const job = runJob('badugi_study', { line: next, players, stack_bb: stack ?? undefined, exact, exact_target_pct: Number(target), values: true });
    solving = job;
    try {
      const r = /** @type {import('./badugimodel.js').Study} */ (await job.promise);
      if (solving === job) solving = null;
      if (mine === asked && r.ready) show(r);
    } catch (e) {
      if (mine === asked) showProblem(errEl, e);
    }
  }

  /** What each choice wins some hands, best first. @param {ReadonlyArray<Pick<Row, 'weight' | 'values'>>} hands */
  const wins = (hands) => {
    const all = worth(here(), hands).sort((a, b) => a.less - b.less);
    const line = all.map((x) => `${label(x.choice)} ${signed(x.wins)}${x.less >= 0.005 * here().big_blind ? `, ${bb(x.less / here().big_blind, 'bb')} less than the best` : ''}`);
    return all.length ? h('p', { class: 'small muted bs-ev' }, `EV: ${line.join('; ')}`) : null;
  };
  const signed = (/** @type {number} */ x) => { const s = (x / here().big_blind).toFixed(2); return `${Number(s) > 0 ? '+' : ''}${Number(s) === 0 ? '0.00' : s.replace('-', '−')}bb`; };

  /** @param {string[]} next @param {number} [table] @param {number | null} [each] */
  async function load(next, table = players, each = table === players ? stack : null) {
    clearTimeout(poll);
    clearProblem(errEl);
    const mine = ++asked;
    solving?.cancel();
    solving = null;
    stopTrying();
    try {
      const r = await study({ line: next, players: table, stack_bb: each ?? undefined, exact: isSolved(next, table, each), exact_target_pct: Number(target) });
      if (mine !== asked) return;
      if (table !== players || each !== stack) { walked = null; openFolds = new Set(); }
      players = table;
      stack = r.ready ? r.stack_bb : each;
      status.textContent = r.ready && r.net_problem ? `${r.status} Draw 1 cannot be solved: ${r.net_problem}.` : r.status;
      if (!r.ready) {
        poll = setTimeout(() => { if (el.isConnected) load(next, table, each); }, WAIT_MS);
        return;
      }
      show(r);
      if (r.exact_possible && r.exact_off == null) solveRest(next, mine);
      else if (priced(r) && !r.exact_by_net) price(next, mine, r.exact_off != null);
    } catch (e) {
      if (mine === asked) { showProblem(errEl, e); if (spot) lookUp(); }
    }
  }

  /** @param {Spot | import('./badugimodel.js').Over} r */
  function show(r) {
    walked = walk(walked, r);
    const deep = (/** @type {number} */ x) => x > r.deep_above_bb;
    clear(tablesEl, [
      r.tables.length > 1 && segmented(r.tables.map((n) => [String(n), `${n}-max`]), String(players), (n) => load([], Number(n)), { label: 'Table' }),
      r.stacks_bb.length > 1 && segmented(r.stacks_bb.map((x) => [String(x), deep(x) ? `Over ${r.deep_above_bb}bb` : `${x}bb`]), String(r.stack_bb), (x) => load([], players, Number(x)), { label: 'Stacks' }),
    ].filter(Boolean));
    body.hidden = false;
    paintStrip(r.big_blind);
    colsEl.hidden = r.over;
    targetEl.hidden = !r.exact_possible;
    if (r.exact_off != null) solved = { table: `${players} ${stack}`, before: r.line.slice(0, r.exact_after) };
    const off = r.exact_off == null ? '' : `${(100 * r.exact_off).toFixed(2)}% of the pot, for the two ranges the earlier play brings.`;
    exactEl.textContent = !off ? '' : r.exact_by_net ? `Draw 1 solved with a neural net for what follows, by its own count to ${off}` : `Solved from ${r.exact_from} on, to ${off}`;
    if (r.over) {
      const { pot, seats } = r;
      whereEl.textContent = `The hand is over. ${ending({ pot, seats }, (x) => bb(x / r.big_blind, 'bb'))}.`;
      rareEl.textContent = '';
      clear(mixEl);
      return;
    }
    spot = r;
    boxes = new Map();
    for (const x of r.hands) {
      const key = boxOf(x.live).join();
      boxes.set(key, [...(boxes.get(key) || []), x]);
    }
    paint();
  }

  /** The actions before decision `i`. @param {number} i */
  const upTo = (i) => (walked ? walked.steps.slice(0, i).flatMap((x) => (x.took ? [x.took] : [])) : []);

  /** @param {number} bigBlind */
  function paintStrip(bigBlind) {
    const on = walked;
    if (!on) return;
    /** @type {import('./strip.js').Does} */
    const does = {
      amount: (x) => bb(x, 'bb'),
      goTo: (i) => load(upTo(i)),
      play: (i, token) => {
        const { choices, mix } = on.steps[i];
        if (mix[choices.indexOf(token)] > 0) load([...upTo(i), token]);
        else toast('No hand does that here, so there is nothing after it.');
      },
      openFolds: (i) => { openFolds.add(i); paintStrip(bigBlind); },
    };
    clear(stripEl, groupFolds(stripOf(on, bigBlind), openFolds).map((c) => stripCard(c, does)));
    requestAnimationFrame(() => keepInView(stripEl));
  }

  /** The chips each hand of a square wins as it is played. @param {Row[]} hands */
  const won = (hands) => {
    let [weight, total] = [0, 0];
    for (const x of hands) x.chances.forEach((c, i) => { const v = x.values?.[i]; if (v != null) { weight += x.weight * c; total += x.weight * c * v; } });
    return weight > 0 ? total / weight : null;
  };
  const counted = () => here().hands.some((x) => x.values?.some((v) => v != null));
  const mostTaken = () => { const { choices, mix } = here(); return choices[mix.indexOf(Math.max(...mix))]; };
  const lossOf = () => (losing && here().choices.includes(losing) ? losing : mostTaken());
  /** What the look makes of a square, in chips; null where nothing was counted. @param {Row[]} hands */
  const heat = (hands) => (look === 'ev' ? won(hands) : worth(here(), hands).find((x) => x.choice === lossOf())?.less ?? null);
  /** The chips at the dark end. A loss of half the pot or more is as dark as it gets. */
  let full = 1;

  function paintLook() {
    const possible = priced(here()) && !here().exact_by_net, ready = possible && counted();
    const on = ready ? look : 'strategy';
    if (ready && look !== 'strategy') {
      const all = [...boxes.values()].map((x) => heat(x) ?? 0);
      const most = Math.max(...all, 0);
      full = Math.max(look === 'loss' ? Math.min(most, here().pot / 2) : most, 1e-9);
      if (most <= 0) full = 1;
    }
    const big = here().big_blind, end = (/** @type {boolean} */ more) => `${bb(full / big, 'bb')}${more ? ' or more' : ''}`;
    clear(lookEl, [
      segmented([['strategy', 'Strategy', 'How often each hand takes each action'], ['ev', 'EV', 'What each hand wins from here on, folding being 0'], ['loss', 'EV loss', 'What an action gives up against the best one']], on,
        (x) => { look = /** @type {Look} */ (x); localStorage.setItem(LOOK_KEY, x); paintLook(); paintBoxes(); }, { label: 'What the chart shows' }),
      on === 'loss' ? segmented(order().map((i) => [here().choices[i], label(here().choices[i])]), lossOf(), (x) => { losing = x; paintLook(); paintBoxes(); }, { label: 'Action', small: true }) : null,
      on === 'ev' ? heatLegend('0', end(false)) : on === 'loss' ? heatLegend('0', end(full < Math.max(...[...boxes.values()].map((x) => heat(x) ?? 0))), { up: true }) : null,
      ready ? null : h('span', { class: 'small muted' }, possible ? 'EV is being counted…' : here().exact_by_net ? 'No EV where a net solved draw 1 alone.' : 'The chart has EV between two players, after the first draw. Anywhere else, pick your hand for its EV.'),
      on === 'strategy' ? null : h('span', { class: 'small muted' }, 'Each EV is the average of all hands with those live cards.'),
    ].filter(Boolean));
    if (!ready) for (const b of lookEl.querySelectorAll('button')) if (b.dataset.value !== 'strategy') b.disabled = true;
    return on;
  }

  /** @param {string} key @param {string} name */
  function cell(key, name) {
    const hands = boxes.get(key);
    const possible = key.startsWith('low') ? Number(key.split(',')[1]) >= Number(key.split(',')[2]) : true;
    if (!possible) return h('span');
    const { weight, mix } = hands ? sum(here(), hands) : { weight: 0, mix: [] };
    const shown = hands && look !== 'strategy' && counted() ? heat(hands) : undefined;
    const fill = shown == null ? null : look === 'ev' ? heatFill(shown / full) : divergingFill(shown / full);
    const said = shown == null ? '' : `, ${look === 'ev' ? 'wins' : `${label(lossOf())} loses`} ${bb(shown / here().big_blind, 'bb')}`;
    return h('button', { type: 'button', class: `bs-cell${weight ? '' : ' none'}${key === box ? ' sel' : ''}`, 'aria-label': `${name}: ${weight ? words(mix) : 'not in this range'}${said}`, title: weight ? `${name}: ${words(mix)}${said}` : null, style: fill, onclick: () => { box = key; paintBoxes(); } },
      weight && shown === undefined ? bars(mix) : null, h('b', null, name), shown != null ? h('small', null, (shown / here().big_blind).toFixed(2)) : null);
  }

  function paintBoxes() {
    const head = (/** @type {string} */ ranks) => [h('span'), ...[...ranks].map((r) => h('span', null, r))];
    const rows = (/** @type {string} */ ranks, /** @type {string} */ square, /** @type {(i: number, j: number) => string} */ name) => [...ranks].flatMap((r) => [h('span', null, r), ...[...ranks].map((c) => {
      const [i, j] = [rank(r), rank(c)];
      // No hand of three or more live cards has two highest of the same rank, and no Badugi a second highest of 2.
      return square === 'main' && (i === j || (i < j && i < 2)) ? h('span') : cell(`${square},${i},${j}`, name(i, j));
    })]);
    const high = RANKS.slice(1);
    clear(mainEl, [...head(high), ...rows(high, 'main', (i, j) => RANKS[Math.max(i, j)] + RANKS[Math.min(i, j)])]);
    clear(lowEl, [...head(RANKS), ...rows(RANKS, 'low', (i, j) => (i === j ? RANKS[i] : RANKS[i] + RANKS[j]))]);
    const [square, ...at] = box.split(',');
    const [i, j] = at.map(Number);
    const size = square === 'main' ? (i < j ? 4 : 3) : i === j ? 1 : 2;
    boxTitle.textContent = `${SIZE[size]} ${i === j ? RANKS[i] : `${RANKS[Math.max(i, j)]}-${RANKS[Math.min(i, j)]}`}`;
    const hands = boxes.get(box) || [];
    const all = sum(here(), hands);
    boxInfo.textContent = hands.length ? `${share(all.weight)} of this range. ${words(all.mix)}.` : 'Not in this range.';
    clear(listEl, [...hands].reverse().flatMap((x) => [h('div', { class: 'bs-row' }, h('b', null, [...x.live].join('-')), bars(x.chances), h('span', null, share(x.weight))), wins([x])]).filter(Boolean));
  }

  /** What the choices of the typed hand win where the chart says nothing of it, by the trained strategy: with more than two players, before
   *  the first draw, with a hand that does not get here. `solved`: the chart beside it is another strategy's. @param {string} cards @param {string[]} thrown @param {HTMLElement} to @param {boolean} solved */
  async function winsOf(cards, thrown, to, solved) {
    if (!spot || !walked) return;
    const { choices, big_blind: big } = spot;
    to.textContent = 'EV is being counted…';
    const job = runJob('badugi_study', { line: upTo(walked.cur), players, stack_bb: stack ?? undefined, hand: cards, thrown: thrown.join('') });
    trying?.cancel();
    trying = job;
    try {
      const r = /** @type {import('./badugimodel.js').Study} */ (await job.promise);
      if (trying !== job) return;
      trying = null;
      const yours = r.ready ? r.yours : null;
      if (!yours || yours.problem) { to.textContent = `No EV: ${yours?.problem ?? 'none came'}.`; return; }
      const values = choices.map((c) => yours.choices.find((x) => x.choice === c)?.wins ?? null);
      const most = (/** @type {'error' | 'wins_error'} */ what) => bb(2 * Math.max(...yours.choices.map((x) => x[what])) / big, 'bb');
      const said = yours.choices.filter((x) => x.chance > 0.005).map((x) => `${label(x.choice)} ${Math.round(100 * x.chance)}% of the time`).join(', ');
      clear(to, [wins([{ weight: 1, values }]), h('p', { class: 'small muted' }, `These four cards, played out 20,000 times by the trained strategy. 19 times in 20, each EV is right to within ${most('wins_error')} and the gaps to within ${most('error')}. Where the best EV and the strategy differ, trust the EV.`,
        solved ? ` It is not the solve above: trained, this hand plays ${said}.` : '', yours.known ? '' : ' Rough: the strategy hardly ever gets here with this hand.')].filter(Boolean));
    } catch (e) { if (trying === job) { trying = null; to.textContent = ''; showProblem(errEl, e); } }
  }
  function stopTrying() { looked++; trying?.cancel(); trying = null; }

  /** @param {string} s */
  const cardsOf = (s) => (s.match(/[2-9tjqka][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());
  /** How many cards the player to act has drawn on this line. */
  const drawnBefore = () => (walked && spot ? walked.steps.slice(0, walked.cur).filter((x) => x.actor === here().actor && x.took?.startsWith('draw ')).reduce((n, x) => n + Number((x.took || '').slice(5)), 0) : 0);

  async function lookUp() {
    stopTrying();
    const mine = looked;
    const drew = drawnBefore();
    threwEl.hidden = !drew;
    const cards = cardsOf(hand.value), thrown = drew ? cardsOf(threw.value) : [];
    deck.press(cards, thrown);
    if (new Set(cards).size !== 4) { clear(mineEl, [h('p', { class: 'small muted' }, 'Type or tap four cards, then those you threw.')]); return; }
    if (new Set([...cards, ...thrown]).size !== 4 + thrown.length || thrown.length > drew) { clear(mineEl, [h('p', { class: 'small muted' }, thrown.length > drew ? `You drew ${drew} so far, so no more than ${drew} can be thrown.` : 'A card you threw cannot be in your hand, or thrown twice.')]); return; }
    try {
      const r = await run('badugi_hand', { cards: cards.join('') });
      if (mine !== looked || !spot) return;
      const live = (r.live.match(/../g) || []).sort((a, b) => rank(b[0]) - rank(a[0]));
      const dead = r.dead.match(/../g) || [];
      const key = live.map((c) => c[0]).join('');
      box = boxOf(key).join();
      paintBoxes();
      const why = (/** @type {string} */ c) => (live.some((x) => x[0] === c[0]) ? 'paired' : 'same suit');
      const row = spot.hands.find((x) => x.live === key);
      const own = !priced(here()) || here().exact_by_net || !row ? h('div', { class: 'small muted', role: 'status' }) : null;
      clear(mineEl, [
        h('div', { class: 'bd-cards' }, live.map((c) => h('span', { class: 'bd-card live' }, cardEl(c))), dead.map((c) => h('span', { class: 'bd-card dead' }, cardEl(c)))),
        h('p', null, h('b', null, `${SIZE[live.length]} ${[...key].join('-')}`), dead.length ? h('span', { class: 'small muted' }, ` ${dead.map((c) => `${c[0]} is dead (${why(c)})`).join(', ')}`) : null),
        row ? bars(row.chances) : null,
        h('p', { class: 'small muted' }, row ? words(row.chances) : 'This hand does not get here.'),
        own ?? (row ? wins([row]) : null),
        !own && thrown.length && counted() ? h('p', { class: 'small muted' }, 'This EV is for the two whole ranges, which do not know the cards you threw.') : null,
      ]);
      if (own) winsOf(cards.join(''), thrown, own, here().exact_off != null);
    } catch (e) { if (mine === looked) showProblem(errEl, e); }
  }

  const chips = (/** @type {number} */ x) => bb(x / here().big_blind, 'bb');

  function paint() {
    const spot = here();
    clear(mixEl, [bars(spot.mix), h('p', { class: 'small' }, `The whole range: ${words(spot.mix)}.`)]);
    paintLook();
    paintBoxes();
    clear(holdsEl, [4, 3, 2, 1].map((n) => {
      const all = sum(spot, spot.hands.filter((x) => x.live.length === n));
      return h('div', { class: 'bs-row' }, h('b', null, SIZE[n]), all.weight ? bars(all.mix) : h('span'), h('span', null, share(all.weight)));
    }));
    // A pot is called by who is left once the betting before the first draw is over.
    const dealt = spot.street === 'pre-draw' && !spot.drawing;
    whereEl.textContent = `${SEATS[spot.actor] || spot.actor} ${spot.drawing ? 'draws' : 'acts'}. ${(spot.drawing ? DRAWS : ROUNDS)[spot.street]}. Pot ${chips(spot.pot)}${spot.to_call ? `, ${chips(spot.to_call)} to call` : ''}.${players > 2 ? ` ${dealt ? 'Still in' : `${spot.seats.length}-way`}: ${spot.seats.join(', ')}.` : ''}`;
    rareEl.textContent = spot.unseen > 0.01 ? `Rare spot: training never saw ${share(spot.unseen)} of these hands here. They show every choice alike; do not read anything into them.` : '';
    lookUp();
  }

  const whereEl = h('p', { class: 'bs-where' });
  const rareEl = h('p', { class: 'small muted' });
  const exactEl = h('p', { class: 'small muted', role: 'status' });
  const targetEl = h('div', { class: 'row bs-target', hidden: true }, h('span', { class: 'small muted' }, 'Accuracy, % of the pot'),
    segmented(TARGETS.map((x) => [x, x]), target, (x) => { target = x; localStorage.setItem(TARGET_KEY, x); load(walked ? upTo(walked.cur) : []); }, { label: 'Accuracy' }));
  const colsEl = h('div', { class: 'bs-cols' },
    h('div', null, lookEl,
      h('div', { class: 'bs-halves' }, h('span', null, 'Three-card hands'), h('span', null, 'Badugis')), mainEl,
      h('div', { class: 'bs-halves' }, h('span', null, 'Two-card hands, one-card on the diagonal')), lowEl),
    h('div', null, field('Your hand', hand), threwEl, deck.el, mineEl, boxTitle, boxInfo, listEl, h('h3', null, 'What this range holds'), holdsEl));
  body.append(h('div', { class: 'bs-strip' }, stripEl), whereEl, targetEl, exactEl, rareEl, mixEl, colsEl);
  // A new table is a new choice above: the answer on the page is asked for again.
  const more = badugiTables((f) => (walked || !f.players ? load(walked ? upTo(walked.cur) : []) : load([], f.players, f.stack_bb)));
  const el = h('div', { class: 'tl-one bs-tool' }, errEl, h('div', { class: 'bt-head' }, tablesEl, more.button), more.panel, status, body);
  load([]);
  return { el, run: () => load(walked ? upTo(walked.cur) : []) };
}
