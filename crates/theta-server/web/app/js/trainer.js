// theta app: the trainer (quiz mode). A hand is dealt from the range of the player to act (by its
// weight and how often it is dealt against the others' ranges), you pick an action (click or 1-9), the solver's mix and each action's EV are shown with
// your EV loss and a verdict; Space or Enter deals the next. The session score (hands, verdicts,
// total EV lost) is kept in this browser.
//
//   openTrainer({ title, deal: () => hand | null, unit, board, fixed })   fixed: the decision is nodelocked, or its player plays as a model
//   hand: { label, cards?: "AhKh" | null, note, actions: decorated actions, strategy: [per action index],
//           aev: [per action index], closeLoss: EV under which a rare action counts as "close" }
//
// Verdicts (the same rules as the postflop_quiz operation): best (an action with the top EV played
// 5%+, or any action played 50%+), good (25%+), ok (5-25%), close (rarer, but loses less than
// closeLoss: 1% of the pot postflop), mistake. An action without an EV is no free one: rarely played, it is a mistake. After the flop
// the actions are compared by what the server says they are worth (`worthOf`). At a `fixed` decision the mix is what was typed
// in, not an answer: the EV alone judges (best, close, mistake).

import { h, clear, fmt, icon, ICONS, store } from './ui.js';
import { cardsText } from './rangeviewer.js';
import { dealtOf } from './simsmodel.js';

export function grade(strategy, aev, chosen, closeLoss, fixed = false) {
  let best = 0;
  for (let i = 1; i < aev.length; i++) if ((aev[i] ?? -Infinity) > (aev[best] ?? -Infinity)) best = i;
  const known = aev[chosen] != null && aev[best] != null;
  const loss = known ? Math.max(0, aev[best] - aev[chosen]) : 0;
  const f = strategy[chosen] ?? 0;
  if (fixed) return { best, loss, known, frequency: f, verdict: !known ? 'mistake' : loss <= 1e-9 ? 'best' : loss < closeLoss ? 'close' : 'mistake' };
  const verdict = (known && loss <= 1e-9 && f >= 0.05) || f >= 0.5 ? 'best' : f >= 0.25 ? 'good' : f >= 0.05 ? 'ok' : known && loss < closeLoss ? 'close' : 'mistake';
  return { best, loss, known, frequency: f, verdict };
}

const VERDICT = { best: 'Best', good: 'Good: the solver mixes it', ok: 'OK: the solver plays it sometimes', close: 'Close: it costs little', mistake: 'Mistake' };

export function openTrainer({ title, deal, unit = 'bb', board = '', fixed = false }) {
  const score = store.get('trainer.score', { hands: 0, best: 0, good: 0, ok: 0, close: 0, mistake: 0, loss: 0 });
  const d = h('dialog', { class: 'dlg', style: { width: 'min(620px, calc(100vw - 32px))' } });
  const bodyEl = h('div', { class: 'dlg-body tr' });
  const scoreEl = h('span', { class: 'small muted num' });
  const close = () => { d.close(); d.remove(); };
  d.append(
    h('header', null, h('h2', null, title), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: close }, icon(ICONS.close))),
    bodyEl,
    h('footer', null, scoreEl, h('span', { style: { flex: '1' } }),
      h('button', { type: 'button', class: 'btn sm ghost', onclick: () => { Object.assign(score, { hands: 0, best: 0, good: 0, ok: 0, close: 0, mistake: 0, loss: 0 }); store.set('trainer.score', score); drawScore(); } }, 'Reset score'),
      h('button', { type: 'button', class: 'btn', onclick: close }, 'Close')));
  d.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  document.body.append(d);
  d.showModal();

  let hand = null;
  let answered = null;
  function drawScore() {
    const good = score.best + score.good + score.ok;
    scoreEl.textContent = score.hands ? `${score.hands} hand${score.hands === 1 ? '' : 's'}, ${fmt.pct(good / score.hands)} in the solver's mix, ${score.mistake} mistakes, EV lost ${fmt.num(score.loss, 2)} ${unit}` : 'No hands yet';
  }
  function next() {
    hand = deal();
    answered = null;
    draw();
  }
  function choose(i) {
    if (answered || !hand) return;
    const g = grade(hand.strategy, hand.aev, i, hand.closeLoss ?? 0, fixed);
    answered = { chosen: i, ...g };
    score.hands += 1;
    score[g.verdict] += 1;
    score.loss += g.loss;
    store.set('trainer.score', score);
    draw();
  }
  function draw() {
    drawScore();
    if (!hand) { clear(bodyEl, h('p', { class: 'muted' }, 'No hand to deal here (empty range or filter).')); return; }
    const head = h('div', { class: 'tr-hand' },
      h('span', { class: 'tr-cards' }, hand.cards ? cardsText(hand.cards) : h('b', null, hand.label)),
      board ? h('span', { class: 'small muted' }, 'on ', h('span', { class: 'mono' }, board)) : null,
      hand.note ? h('span', { class: 'small muted' }, hand.note) : null);
    const acts = h('div', { class: 'tr-acts' }, hand.actions.map((a, k) => {
      const b = h('button', { type: 'button', class: 'act-btn', disabled: !!answered },
        h('span', { class: 'ab-c', style: { background: a.color } }), h('span', { class: 'ab-t' }, h('span', { class: 'ab-l' }, a.label)), k < 9 ? h('kbd', null, String(k + 1)) : null);
      b.addEventListener('click', () => choose(a.index));
      if (answered && answered.chosen === a.index) b.classList.add('tr-chosen');
      return b;
    }));
    const parts = [head, h('p', { class: 'small muted' }, answered ? (fixed ? 'This decision is nodelocked or played as a model: your choice is graded by EV, not by the mix.' : '') : 'What do you do? Click an action or press 1–9.'), acts];
    if (answered) {
      const v = answered.verdict;
      parts.push(h('div', { class: `tr-verdict tr-${v}` }, h('b', null, VERDICT[v]),
        answered.loss > 0.0005 ? h('span', { class: 'num' }, `, EV loss ${fmt.num(answered.loss, 2)} ${unit}`) : h('span', null, answered.known ? ', no EV lost' : ', its EV is not known: the solver does not play it')));
      parts.push(h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Solver'), h('th', null, ''), h('th', { class: 'num' }, 'Freq'), h('th', { class: 'num' }, `EV (${unit})`))),
        h('tbody', null, hand.actions.map((a) => h('tr', { class: a.index === answered.chosen ? 'tr-row-chosen' : '' },
          h('td', null, h('span', { class: 'sw', style: { background: a.color } }), a.label, a.index === answered.best ? h('span', { class: 'pill accent', style: { marginLeft: '6px' } }, 'best EV') : null),
          h('td', { style: { width: '40%' } }, h('span', { class: 'tr-bar' }, h('span', { style: { width: `${(hand.strategy[a.index] ?? 0) * 100}%`, background: a.color } }))),
          h('td', { class: 'num' }, fmt.pct1(hand.strategy[a.index])),
          h('td', { class: 'num' }, fmt.num(hand.aev[a.index], 2)))))));
      parts.push(h('div', { class: 'row' }, h('button', { type: 'button', class: 'btn primary', onclick: next }, 'Next hand', h('kbd', null, 'Space'))));
    }
    clear(bodyEl, parts);
    if (answered) bodyEl.querySelector('.btn.primary')?.focus({ preventScroll: true });
  }
  d.addEventListener('keydown', (e) => {
    if (/^[1-9]$/.test(e.key) && hand && !answered) { const a = hand.actions[Number(e.key) - 1]; if (a) { choose(a.index); e.preventDefault(); } }
    else if ((e.key === ' ' || e.key === 'Enter') && answered) { next(); e.preventDefault(); }
  });
  next();
}

/** postflop_node's `hands` with what every action is worth to them as `action_ev`, as postflop_quiz grades them: `worth` of `exploit`, postflop_exploit's
 *  answer at the decision (null: there is none, the hands as they are). */
export function worthOf(hands, exploit) {
  const worth = new Map((exploit?.hands || []).map((x) => [x.hand, x.worth]));
  return hands.map((x) => (worth.has(x.hand) ? { ...x, action_ev: worth.get(x.hand) } : x));
}

/** Deals a combo of the player to act at a postflop decision, as often as it is dealt there (only combos passing `keep`). */
export function postflopDeal(node, deco, keep = () => true) {
  const hands = (node.hands || []).filter((x) => x.weight > 0 && keep(x.hand));
  const total = hands.reduce((s, x) => s + dealtOf(x), 0);
  if (!(total > 0)) return null;
  let t = Math.random() * total;
  let x = hands[hands.length - 1];
  for (const y of hands) { t -= dealtOf(y); if (t <= 0) { x = y; break; } }
  return {
    cards: x.hand, label: x.hand,
    note: x.equity != null ? `equity ${fmt.pct(x.equity)} against the range` : '',
    actions: deco, strategy: x.strategy.map((v) => v ?? 0), aev: x.action_ev.map((v) => v ?? null),
    closeLoss: 0.01 * (node.pot_value ?? node.pot ?? 0), // in the unit of the EVs: prize money under a payout model
  };
}

/** Deals a hand class at a preflop decision from 169 cells ({ w, s, aev }), by weight x combos x `dealt`: how often the class is dealt against
 *  the others' ranges (handdata.js dealtAt; null: not known, after the flop). */
export function preflopDeal(cells, deco, combosIn, names, dealt = null) {
  const live = [];
  let total = 0;
  cells.forEach((c, k) => { if (c && c.w > 0 && c.aev?.some((v) => v != null)) { const w = c.w * combosIn(k) * (dealt ? dealt[k] : 1); live.push([k, w]); total += w; } });
  if (!(total > 0)) return null;
  let t = Math.random() * total;
  let k = live[live.length - 1][0];
  for (const [kk, w] of live) { t -= w; if (t <= 0) { k = kk; break; } }
  const c = cells[k];
  return { label: names[k], cards: null, note: 'every combo of a class plays alike preflop', actions: deco, strategy: c.s.map((v) => v ?? 0), aev: c.aev.map((v) => v ?? null), closeLoss: 0.05 };
}
