// theta app: Badugi. Play against bots, heads-up or at a table, draw 3 solve, and ranking.
// Play: badugi_play_new / act / draw / next / review / state. Draw 3: badugi_solve_last_round.
// Ranking tryout stays below: badugi_deal, badugi_draw, badugi_showdown.

import { run } from './api.js';
import { h, clear, button, field, segmented, text, showProblem, clearProblem } from './ui.js';
import { cardEl } from './spotparts.js';
import { badugiTables } from './badugitables.js';

/**
 * The table as every play operation answers it; what a golden's hand had none of is typed here.
 * @typedef {Omit<import('../../../types/operations').Answers['badugi_play_state'], 'bot' | 'shown' | 'draw_hint' | 'drew' | 'last_off'> & { shown: ({ cards: string, live: number, name: string } | null)[], draw_hint: string | null, drew: number[][], last_off: number | null }} View
 */
/** @typedef {{ cards: string, name: string, live: string, discard: Set<string> }} Side */

/** @type {Record<string, string>} */
const STREETS = { 'pre-draw': 'before the first draw', 'draw 1': 'after draw 1', 'draw 2': 'after draw 2', 'draw 3': 'after draw 3' };
/** @type {Record<string, string>} */
const DRAWS = { 'pre-draw': 'draw 1', 'draw 1': 'draw 2', 'draw 2': 'draw 3' };

/** @param {string} s */
function cardsOf(s) {
  return (String(s).match(/[2-9TJQKA][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());
}

/** @param {HTMLElement} el @param {string} cards @param {number} liveMask @param {Set<string> | null} thrown @param {((card: string) => unknown) | null} onPick */
function paintCards(el, cards, liveMask, thrown, onPick) {
  clear(el, cardsOf(cards).map((c, i) => {
    const live = (liveMask & (1 << i)) !== 0;
    const toss = thrown && thrown.has(c);
    return h('button', {
      type: 'button',
      class: `bd-card ${live ? 'live' : 'dead'}${toss ? ' throw' : ''}`,
      'aria-pressed': String(!!toss),
      'aria-label': c,
      disabled: !onPick,
      onclick: onPick ? () => onPick(c) : null,
    }, cardEl(c));
  }));
}

const drawsText = (/** @type {View} */ v, /** @type {number} */ seat) => (v.drew[seat].length ? [`drew ${v.drew[seat].join(', ')}`] : []);
/** What a review adds up, and how many decisions that leaves out. @param {import('../../../types/operations').Answers['badugi_play_review']} r */
const reviewed = (r) => {
  if (!r.decisions.length) return 'you had no decisions in this hand';
  const left = r.not_judged ? `${r.not_judged} of your ${r.decisions.length} decisions not judged` : '';
  return r.judged ? `${r.total_loss.toFixed(1)} chips lost${left ? `, ${left}` : ' in all'}` : 'none of your decisions could be judged';
};

const cap = (/** @type {string} */ s) => s[0].toUpperCase() + s.slice(1);
/** @type {Record<string, string>} */
const SOURCE = { exact: 'exact solve', blueprint: 'blueprint, sampled', table: 'the trained table, played out many times', 'check-down': 'approximate, assumes a check-down', none: 'no solve for this spot' };
const signed = (/** @type {number} */ x) => (x > -0.05 ? '+' : '−') + Math.abs(x).toFixed(1);

export function badugiTool() {
  const errEl = h('div', { hidden: true });
  const status = h('p', { class: 'bd-result' });
  const table = h('div', { class: 'bd-table', hidden: true });
  const logEl = h('pre', { class: 'bd-log', hidden: true });
  const heroCards = h('div', { class: 'bd-cards' });
  const othersEl = h('div', { class: 'bd-others' });
  const heroLabel = h('div', { class: 'fld-l' });
  const acts = h('div', { class: 'row' });
  /** @type {Set<string>} */
  const thrown = new Set();
  /** @type {View | null} */
  let state = null;
  let busy = false;

  const startBtn = button('Start playing', start, { kind: 'primary' });
  /** @type {'quick' | 'blueprint' | 'table'} */
  let botKind = 'blueprint';
  let players = 2;
  /** Counts the tables picked: only the last one is shown. */
  let offered = 0;
  /** Big blinds each; null: the table's usual stack. @type {number | null} */
  let stack = null;
  const pickEl = h('div', { class: 'bs-tables' });
  /** The tables there is a strategy for, and how deep each is. The bot can be chosen only where there is more than one.
   * @param {number} n @param {number | null} [each] */
  async function offer(n, each = null) {
    // No start before the table that is picked is there: it would be one of the table before.
    const mine = ++offered;
    startBtn.disabled = true;
    try {
      const r = /** @type {import('./badugimodel.js').Study} */ (await run('badugi_study', { players: n, stack_bb: each ?? undefined }));
      if (mine !== offered) return;
      players = n;
      const stacks = r.ready ? r.stacks_bb : [], deepAbove = r.ready ? r.deep_above_bb : Infinity;
      stack = r.ready ? r.stack_bb : null;
      clear(pickEl, [
        r.tables.length > 1 && segmented(r.tables.map((x) => [String(x), `${x}-max`]), String(n), (x) => offer(Number(x)), { label: 'Table' }),
        stacks.length > 1 && segmented(stacks.map((x) => [String(x), x > deepAbove ? `Over ${deepAbove}bb` : `${x}bb`]), String(stack), (x) => { stack = Number(x); bots(); }, { label: 'Stacks' }),
      ].filter(Boolean));
      bots();
    } catch (e) { showProblem(errEl, e); } finally { if (mine === offered && !busy) startBtn.disabled = false; }
  }
  /** Heads-up with 20 big blinds there are bots who solve as they go. */
  const solvers = () => players === 2 && (stack == null || stack === 20);
  const botEl = h('div');
  function bots() {
    if (!solvers()) botKind = 'table';
    else if (botKind === 'table') botKind = 'blueprint';
    clear(botEl, solvers() ? [segmented([['blueprint', 'Blueprint bot'], ['quick', 'Quick bot']], botKind, (v) => { botKind = v; }, { label: 'Bot' })] : []);
  }
  const botStatus = h('p', { class: 'small muted' });
  const reviewEl = h('div', { class: 'bd-review', hidden: true });
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let poll;

  /** @param {View} v */
  function paintBot(v) {
    botStatus.textContent = v.bot_status;
    clearTimeout(poll);
    if (v.bot_training) {
      poll = setTimeout(async () => {
        if (!el.isConnected) return;
        try {
          const now = await run('badugi_play_state', { session: v.session });
          if (state && state.session === now.session) paintBot(now);
        } catch { /* the next action reports it */ }
      }, 5000);
    }
  }

  /** @param {number} session */
  async function review(session) {
    if (busy) return;
    busy = true;
    clearProblem(errEl);
    reviewEl.hidden = false;
    clear(reviewEl, [h('p', { class: 'small muted' }, 'Reviewing your decisions…')]);
    try {
      const r = await run('badugi_play_review', { session });
      clear(reviewEl, [
        h('strong', null, `Review: ${reviewed(r)}`),
        ...r.decisions.map((d) => h('div', { class: `bd-rev ${d.verdict}` },
          h('div', null, `${cap(d.draw ? d.street : STREETS[d.street])}, ${d.cards}, ${d.action}: `, h('strong', null, d.words), d.outside_choices ? ', outside the solver\'s choices' : '',
            d.loss ? `, ${d.loss.toFixed(1)} chips lost` : ''),
          d.options.length ? h('div', { class: 'small' }, d.options.map((o) => `${o.action} ${(o.freq * 100).toFixed(0)}% of the time (${signed(o.value)})`).join(', ')) : null,
          h('div', { class: 'small muted' }, cap(SOURCE[d.source]) + (d.error > 0 ? `, ±${d.error.toFixed(1)} chips` : '') + (d.rough ? '. The strategy never gets here with this hand, so take it as rough' : '') + '.'))),
      ]);
    } catch (e) {
      reviewEl.hidden = true;
      showProblem(errEl, e);
    } finally {
      busy = false;
    }
  }

  /** @param {string} c */
  function pick(c) {
    if (busy) return;
    if (thrown.has(c)) thrown.delete(c);
    else thrown.add(c);
    paintHero();
    paintActs();
  }

  function paintHero() {
    if (!state) return;
    paintCards(heroCards, state.hero.cards, state.hero.live, thrown, state.drawing ? pick : null);
  }

  function paintActs() {
    const v = state;
    if (!v) return;
    const session = v.session;
    clear(acts);
    if (v.phase === 'showdown' || v.phase === 'over') {
      acts.append(button('Next hand', () => send('Dealing…', () => run('badugi_play_next', { session })), { kind: 'primary' }));
      acts.append(button('Review hand', () => review(session)));
    } else if (v.drawing) {
      acts.append(button(thrown.size ? `Draw ${thrown.size}` : 'Stand pat',
        () => send('Bot thinking…', () => run('badugi_play_draw', { session, discard: [...thrown].join('') })), { kind: 'primary' }));
      acts.append(h('span', { class: 'small muted' }, `Click cards to throw them. Suggested: ${v.draw_hint}`));
    } else if (v.your_turn) {
      for (const action of v.legal) {
        acts.append(button(cap(action), () => send('Bot thinking…', () => run('badugi_play_act', { session, action })),
          { kind: action === 'fold' ? 'danger' : 'primary' }));
      }
    }
  }

  /** @param {View} v */
  function show(v) {
    state = v;
    thrown.clear();
    table.hidden = false;
    reviewEl.hidden = true;
    paintBot(v);
    logEl.hidden = false;
    const name = startBtn.querySelector('span');
    if (name) name.textContent = 'New session';
    const two = v.seats.length === 2;
    const seat = (/** @type {number} */ s) => {
      const who = s === v.human ? `You${two ? '' : ` (${v.seats[s]})`}` : two ? 'Bot' : v.seats[s];
      return [who, `${v.stacks[s]} chips`, ...(two && v.button === s ? ['button'] : []), ...(v.folded[s] ? ['folded'] : []), ...drawsText(v, s)].join(', ');
    };
    heroLabel.textContent = `${seat(v.human)}: ${v.hero.name}`;
    // Around the table from the human's left.
    const others = v.seats.slice(1).map((_, i) => (v.human + 1 + i) % v.seats.length);
    clear(othersEl, others.map((s) => {
      const shown = v.shown[s], cards = h('div', { class: 'bd-cards' });
      if (shown) paintCards(cards, shown.cards, shown.live, null, null);
      const acts = v.actor === s ? ' act' : '';
      return h('div', { class: `bd-hand bd-seat${v.folded[s] ? ' out' : ''}${acts}` }, h('div', { class: 'fld-l' }, `${seat(s)}${shown ? `: ${shown.name}` : ''}`), shown ? cards : null);
    }));
    paintHero();
    paintActs();
    const over = v.phase === 'showdown' || v.phase === 'over';
    const where = v.phase === 'drawing' ? DRAWS[v.street] : STREETS[v.street];
    status.textContent = (over ? `Hand ${v.hand_no}. ${v.log[v.log.length - 1]}` : `Hand ${v.hand_no}, ${where}, pot ${v.pot}`)
      + (v.last_off != null ? `${over ? '' : '.'} Draw 3 solve: ${v.last_iterations} iterations, exploitable for ${(100 * v.last_off).toFixed(1)}% of the pot` : '');
    logEl.textContent = (v.log || []).join('\n');
    logEl.scrollTop = logEl.scrollHeight;
  }

  /** @param {string} message @param {() => Promise<unknown>} call */
  async function send(message, call) {
    if (busy) return;
    busy = true;
    clearProblem(errEl);
    status.textContent = message;
    for (const b of [startBtn, ...acts.querySelectorAll('button')]) b.disabled = true;
    try {
      show(/** @type {View} */ (await call()));
    } catch (e) {
      if (state) show(state);
      else status.textContent = '';
      showProblem(errEl, e);
    } finally {
      busy = false;
      startBtn.disabled = false;
    }
  }

  function start() {
    const seed = Math.floor(Math.random() * 2 ** 31);
    return send('Preparing the bot. The first start takes a few seconds…', () => run('badugi_play_new', { seed, bot: botKind, ...(solvers() ? {} : { players, stack_bb: stack ?? undefined }) }));
  }

  const solveCards = text('As2h3d4c', { mono: true, label: 'Draw 3 hand' });
  const solveOut = h('p', { class: 'bd-result' });
  const solveErr = h('div', { hidden: true });
  const solveBtn = button('Solve draw 3', solveLast, { kind: 'primary' });
  async function solveLast() {
    clearProblem(solveErr);
    solveBtn.disabled = true;
    solveOut.textContent = 'Solving the betting after draw 3 on all 270,725 hands…';
    try {
      const r = await run('badugi_solve_last_round', { cards: solveCards.value, iterations: 40, cap: true });
      solveOut.textContent = `${r.cards} (${r.name}): `
        + r.strategy.map((s) => `${s.action} ${(s.freq * 100).toFixed(1)}% of the time`).join(', ')
        + `. Exploitable for ${(100 * r.off).toFixed(2)}% of the pot after ${r.iterations} iterations.`;
    } catch (e) {
      solveOut.textContent = '';
      showProblem(solveErr, e);
    } finally {
      solveBtn.disabled = false;
    }
  }

  // Ranking tryout, kept so the earlier operations stay on the page.
  let seed = 1;
  /** @type {Side} */
  const rankHero = { cards: '', name: '', live: '', discard: new Set() };
  /** @type {Side} */
  const rankVill = { cards: '', name: '', live: '', discard: new Set() };
  const seedBox = text(String(seed), { mono: true, label: 'Seed' });
  const rankResult = h('p', { class: 'small muted' });
  const rankHeroEl = h('div', { class: 'bd-cards' });
  const rankVillEl = h('div', { class: 'bd-cards' });
  /** @param {Side} side @param {HTMLElement} el */
  function paintRank(side, el) {
    const list = cardsOf(side.cards);
    const { live } = side;
    clear(el, list.map((c) => {
      const btn = h('button', {
        type: 'button',
        class: `bd-card${live.includes(c) ? ' live' : ''}${side.discard.has(c) ? ' throw' : ''}`,
      }, cardEl(c));
      btn.onclick = () => {
        if (side.discard.has(c)) side.discard.delete(c);
        else side.discard.add(c);
        paintRank(side, el);
      };
      return btn;
    }));
  }
  /** @param {Side} side @param {HTMLElement} el @param {Omit<Side, 'discard'>} hand */
  function setRank(side, el, { cards, name, live }) {
    Object.assign(side, { cards, name, live, discard: new Set() });
    paintRank(side, el);
  }
  /** Both hands, after a deal or a draw. @param {Omit<Side, 'discard'>} hero @param {Omit<Side, 'discard'>} vill */
  function showRank(hero, vill) {
    setRank(rankHero, rankHeroEl, hero);
    setRank(rankVill, rankVillEl, vill);
    rankResult.textContent = `${rankHero.name} vs ${rankVill.name}`;
  }
  async function dealRank() {
    seed = Number(seedBox.value) || 1;
    const r = await run('badugi_deal', { seed, hands: 2 });
    showRank(r.hands[0], r.hands[1]);
  }
  async function drawRank() {
    const r = await run('badugi_draw', { cards: rankHero.cards, discard: [...rankHero.discard].join(''), other: rankVill.cards, other_discard: [...rankVill.discard].join(''), seed: seed + 11 });
    if (r.other) showRank(r, r.other);
  }
  async function compareRank() {
    const r = await run('badugi_showdown', { hero: rankHero.cards, villain: rankVill.cards });
    rankResult.textContent = r.winner === 1 ? 'First hand wins' : r.winner === -1 ? 'Second hand wins' : 'Split';
  }

  const guarded = (/** @type {() => Promise<unknown>} */ f) => async () => {
    clearProblem(rankErr);
    try { await f(); } catch (e) { showProblem(rankErr, e); }
  };
  const rankErr = h('div', { hidden: true });

  table.append(
    othersEl,
    h('div', { class: 'bd-hand' }, heroLabel, heroCards),
    acts,
  );

  const more = badugiTables((f) => offer(f.players ?? players, f.players ? f.stack_bb : stack));
  const el = h('div', { class: 'tl-one bd-tool' },
    h('p', { class: 'small muted' }, 'Badugi against bots, under WSOP rules: blinds 5/10, limits 10/20. At a table the bots play the trained strategy that Badugi study shows, and after each hand you can see what every decision of yours won or lost. Heads-up with 20 big blinds there are two bots that solve as they go, with no raise cap. Both solve the betting after the third draw exactly. The blueprint bot plays earlier bets and draws from a solve of the whole hand, which plays hands with the same live cards alike and allows two draw choices each. It trains once in the background, for a few minutes to half an hour depending on your computer; keep Theta open until it is done. Every hand starts with 200 chips each. The quick bot assumes earlier rounds are checked down and never bluffs by standing pat.'),
    h('div', { class: 'bt-head' }, pickEl, more.button), more.panel,
    h('div', { class: 'row tl-head' }, botEl, startBtn),
    errEl, botStatus, status, table, reviewEl, logEl,
    h('h3', null, 'Draw 3 solver'),
    h('p', { class: 'small muted' }, 'Betting after the third draw: pot 8, bet 2, stacks 20. Both ranges are what three draws from a random deal produce, with no earlier betting. Shows the first action, out of position.'),
    h('div', { class: 'row' }, field('Hand', solveCards), solveBtn),
    solveErr, solveOut,
    h('h3', null, 'Ranking'),
    h('div', { class: 'row' }, field('Seed', seedBox), button('Deal', guarded(dealRank)), button('Draw selected', guarded(drawRank)), button('Compare', guarded(compareRank))),
    rankErr, rankHeroEl, rankVillEl, rankResult);
  bots();
  offer(2);
  return { el, run: solveLast };
}
