// theta app: heads-up Badugi. Play vs a bot, last-round solve, and ranking.
// Play: badugi_play_new / act / draw / next / review / state. Last round: badugi_solve_last_round.
// Ranking tryout stays below: badugi_deal, badugi_draw, badugi_showdown.

import { run } from './api.js';
import { h, clear, button, field, segmented, text, showProblem, clearProblem } from './ui.js';
import { cardEl } from './spotparts.js';

const STREETS = { 'pre-draw': 'before the first draw', 'draw 1': 'after draw 1', 'draw 2': 'after draw 2', 'draw 3': 'after draw 3' };
const DRAWS = { 'pre-draw': 'draw 1', 'draw 1': 'draw 2', 'draw 2': 'draw 3' };

function cardsOf(s) {
  return (String(s).match(/[2-9TJQKA][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());
}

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

function drawsText(v, seat) {
  const done = v.draw_counts[seat].slice(0, v.draws_done[seat]);
  return done.length ? ` · drew ${done.join(', ')}` : '';
}

const cap = (s) => s[0].toUpperCase() + s.slice(1);
const SOURCE = { exact: 'exact solve', blueprint: 'blueprint, sampled', 'check-down': 'approximate, assumes a check-down', none: 'no solve for this spot' };
const signed = (x) => (x > -0.05 ? '+' : '−') + Math.abs(x).toFixed(1);

export function badugiTool() {
  const errEl = h('div', { hidden: true });
  const status = h('p', { class: 'bd-result' });
  const table = h('div', { class: 'bd-table', hidden: true });
  const logEl = h('pre', { class: 'bd-log', hidden: true });
  const heroCards = h('div', { class: 'bd-cards' });
  const botCards = h('div', { class: 'bd-cards' });
  const heroLabel = h('div', { class: 'fld-l' });
  const botLabel = h('div', { class: 'fld-l' });
  const acts = h('div', { class: 'row' });
  const thrown = new Set();
  let state = null;
  let busy = false;

  const startBtn = button('Start playing', start, { kind: 'primary' });
  let botKind = 'blueprint';
  const botPick = segmented([['blueprint', 'Blueprint bot'], ['quick', 'Quick bot']], botKind, (v) => { botKind = v; }, { label: 'Bot' });
  const botStatus = h('p', { class: 'small muted' });
  const reviewEl = h('div', { class: 'bd-review', hidden: true });
  let poll = null;

  function paintBot(v) {
    botStatus.textContent = v.bot_status === 'Quick bot.' ? '' : v.bot_status;
    clearTimeout(poll);
    if (v.bot_status.startsWith('Training')) {
      poll = setTimeout(async () => {
        if (!el.isConnected) return;
        try {
          const now = await run('badugi_play_state', { session: v.session });
          if (state && state.session === now.session) paintBot(now);
        } catch { /* the next action reports it */ }
      }, 5000);
    }
  }

  async function review(session) {
    if (busy) return;
    busy = true;
    clearProblem(errEl);
    reviewEl.hidden = false;
    clear(reviewEl, [h('p', { class: 'small muted' }, 'Reviewing your decisions…')]);
    try {
      const r = await run('badugi_play_review', { session });
      clear(reviewEl, [
        h('strong', null, r.decisions.length ? `Review · ${r.total_loss.toFixed(1)} chips lost in all` : 'Review · you had no decisions in this hand'),
        ...r.decisions.map((d) => h('div', { class: `bd-rev ${d.verdict.replace(/ /g, '-')}` },
          h('div', null, `${cap(d.draw ? d.street : STREETS[d.street])} · ${d.cards} · ${d.action}: `, h('strong', null, d.verdict),
            d.loss ? ` · ${d.loss.toFixed(1)} chips lost` : ''),
          d.options.length ? h('div', { class: 'small' }, d.options.map((o) => `${o.action} ${(o.freq * 100).toFixed(0)}% of the time (${signed(o.value)})`).join(' · ')) : null,
          h('div', { class: 'small muted' }, SOURCE[d.source] + (d.error > 0 ? `, ±${d.error.toFixed(1)} chips` : '')))),
      ]);
    } catch (e) {
      reviewEl.hidden = true;
      showProblem(errEl, e);
    } finally {
      busy = false;
    }
  }

  function pick(c) {
    if (busy) return;
    if (thrown.has(c)) thrown.delete(c);
    else thrown.add(c);
    paintHero();
    paintActs();
  }

  function paintHero() {
    paintCards(heroCards, state.hero.cards, state.hero.live, thrown, state.drawing ? pick : null);
  }

  function paintActs() {
    const v = state;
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

  function show(v) {
    state = v;
    thrown.clear();
    table.hidden = false;
    reviewEl.hidden = true;
    paintBot(v);
    logEl.hidden = false;
    startBtn.querySelector('span').textContent = 'New session';
    const me = v.human, bot = 1 - me;
    const seat = (who, s) => `${who} · ${v.stacks[s]} chips${v.button === s ? ' · button' : ''}${drawsText(v, s)}`;
    heroLabel.textContent = `${seat('You', me)} · ${v.hero.name}`;
    botLabel.textContent = `${seat('Bot', bot)}${v.bot ? ` · ${v.bot.name}` : ''}`;
    paintHero();
    paintActs();
    if (v.bot) paintCards(botCards, v.bot.cards, v.bot.live, null, null);
    else clear(botCards, [h('span', { class: 'muted' }, 'Cards hidden')]);
    const over = v.phase === 'showdown' || v.phase === 'over';
    const where = v.phase === 'drawing' ? DRAWS[v.street] : STREETS[v.street];
    status.textContent = (over ? `Hand ${v.hand_no} · ${v.log[v.log.length - 1]}` : `Hand ${v.hand_no} · ${where} · pot ${v.pot}`)
      + (v.last_iterations && v.last_pot ? ` · last-round solve: ${v.last_iterations} iterations, exploitable for ${(100 * v.last_exploitability / v.last_pot).toFixed(1)}% of the pot` : '');
    logEl.textContent = (v.log || []).join('\n');
    logEl.scrollTop = logEl.scrollHeight;
  }

  async function send(message, call) {
    if (busy) return;
    busy = true;
    clearProblem(errEl);
    status.textContent = message;
    for (const b of [startBtn, ...acts.querySelectorAll('button')]) b.disabled = true;
    try {
      show(await call());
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
    return send('Preparing the bot. The first start takes a few seconds…', () => run('badugi_play_new', { seed, bot: botKind }));
  }

  const solveCards = text('As2h3d4c', { mono: true, label: 'Last-round hand' });
  const solveOut = h('p', { class: 'bd-result' });
  const solveErr = h('div', { hidden: true });
  const solveBtn = button('Solve last round', solveLast, { kind: 'primary' });
  async function solveLast() {
    clearProblem(solveErr);
    solveBtn.disabled = true;
    solveOut.textContent = 'Solving the last round on all 270,725 hands…';
    try {
      const r = await run('badugi_solve_last_round', { cards: solveCards.value, iterations: 40, cap: true });
      solveOut.textContent = `${r.cards} (${r.name}): `
        + r.strategy.map((s) => `${s.action} ${(s.freq * 100).toFixed(1)}% of the time`).join(', ')
        + `. Exploitable for ${(100 * r.exploitability / r.pot).toFixed(2)}% of the pot after ${r.iterations} iterations.`;
    } catch (e) {
      solveOut.textContent = '';
      showProblem(solveErr, e);
    } finally {
      solveBtn.disabled = false;
    }
  }

  // Ranking tryout, kept so the earlier operations stay on the page.
  let seed = 1;
  const rankHero = { cards: '', name: '', live: 0, discard: new Set() };
  const rankVill = { cards: '', name: '', live: 0, discard: new Set() };
  const seedBox = text(String(seed), { mono: true, label: 'Seed' });
  const rankResult = h('p', { class: 'small muted' });
  const rankHeroEl = h('div', { class: 'bd-cards' });
  const rankVillEl = h('div', { class: 'bd-cards' });
  function paintRank(side, el) {
    const list = cardsOf(side.cards);
    const live = String(side.live || '');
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
  async function dealRank() {
    seed = Number(seedBox.value) || 1;
    const r = await run('badugi_deal', { seed, hands: 2 });
    rankHero.cards = r.hands[0].cards;
    rankHero.name = r.hands[0].name;
    rankHero.live = r.hands[0].live;
    rankHero.discard = new Set();
    rankVill.cards = r.hands[1].cards;
    rankVill.name = r.hands[1].name;
    rankVill.live = r.hands[1].live;
    rankVill.discard = new Set();
    paintRank(rankHero, rankHeroEl);
    paintRank(rankVill, rankVillEl);
    rankResult.textContent = `${rankHero.name} vs ${rankVill.name}`;
  }
  async function drawRank() {
    const a = await run('badugi_draw', { cards: rankHero.cards, discard: [...rankHero.discard].join(''), seed: seed + 11 });
    const b = await run('badugi_draw', { cards: rankVill.cards, discard: [...rankVill.discard].join(''), seed: seed + 17 });
    rankHero.cards = a.cards; rankHero.name = a.name; rankHero.live = a.live; rankHero.discard = new Set();
    rankVill.cards = b.cards; rankVill.name = b.name; rankVill.live = b.live; rankVill.discard = new Set();
    paintRank(rankHero, rankHeroEl);
    paintRank(rankVill, rankVillEl);
    rankResult.textContent = `${rankHero.name} vs ${rankVill.name}`;
  }
  async function compareRank() {
    const r = await run('badugi_showdown', { hero: rankHero.cards, villain: rankVill.cards });
    rankResult.textContent = r.winner === 1 ? 'First hand wins' : r.winner === -1 ? 'Second hand wins' : 'Split';
  }

  const guarded = (f) => async () => {
    clearProblem(rankErr);
    try { await f(); } catch (e) { showProblem(rankErr, e); }
  };
  const rankErr = h('div', { hidden: true });

  table.append(
    h('div', { class: 'bd-hand' }, botLabel, botCards),
    h('div', { class: 'bd-hand' }, heroLabel, heroCards),
    acts,
  );

  const el = h('div', { class: 'tl-one bd-tool' },
    h('p', { class: 'small muted' }, 'Heads-up Badugi against a bot, under WSOP rules. Stacks 200, blinds 5/10, limits 10/20, no raise cap. Both bots solve the betting after the third draw exactly. The blueprint bot plays earlier bets and draws from a solve of the whole hand, which plays hands with the same live cards alike and allows two draw choices each. It trains once in the background, for a few minutes to half an hour depending on your computer; keep Theta open until it is done. Every hand starts with 200 chips each. The quick bot assumes earlier rounds are checked down and never bluffs by standing pat.'),
    h('div', { class: 'row tl-head' }, botPick, startBtn),
    errEl, botStatus, status, table, reviewEl, logEl,
    h('h3', null, 'Last-round solver'),
    h('p', { class: 'small muted' }, 'Betting after the third draw: pot 8, bet 2, stacks 20. Both ranges are what three draws from a random deal produce, with no earlier betting. Shows the first action, out of position.'),
    h('div', { class: 'row' }, field('Hand', solveCards), solveBtn),
    solveErr, solveOut,
    h('h3', null, 'Ranking'),
    h('div', { class: 'row' }, field('Seed', seedBox), button('Deal', guarded(dealRank)), button('Draw selected', guarded(drawRank)), button('Compare', guarded(compareRank))),
    rankErr, rankHeroEl, rankVillEl, rankResult);
  return { el, run: solveLast };
}
