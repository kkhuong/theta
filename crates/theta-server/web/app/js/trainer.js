// theta app: the trainer (quiz mode). A hand is dealt from the range of the player to act (by its
// weight and how often it is dealt against the others' ranges), you pick an action (click or 1-9), the solver's mix and each action's EV are shown with
// your EV loss and a verdict; Space or Enter deals the next. The session score (hands, verdicts,
// total EV lost) is kept in this browser.
//
//   openTrainer({ title, deal: () => hand | null, unit, board, fixed, sampled })   fixed: the decision is nodelocked, or its player plays as a model;
//                                                                                  sampled: the EVs are a Monte Carlo solve's
//   hand: { label, cards?: "AhKh" | null, note, actions: decorated actions, strategy: [per action index],
//           aev: [per action index], pot: what the pot is worth in the unit of the EVs (the server's pot_swing) }
//
// The server judges (quiz_grade), before and after the flop by the same rule: how often the solve makes the choice, and what it costs as a share of
// the pot. After the flop the actions are compared by what the server says they are worth (`worthOf`).

import { run } from './api.js';
import { h, clear, fmt, icon, ICONS, store, toast } from './ui.js';
import { signOf } from './gridnumber.js';
import { cardsText } from './rangeviewer.js';
import { dealtOf } from './simsmodel.js';

/** An EV loss with two decimals, or as many as its first digit needs: 0.0042, never 0.00 for what is lost. @param {number} loss */
export const small = (loss) => fmt.num(loss, loss >= 0.01 || loss < 1e-9 ? 2 : Math.ceil(-Math.log10(loss)));

const NO_SCORE = { hands: 0, best: 0, good: 0, ok: 0, close: 0, costly: 0, mistake: 0, loss: 0 };

/** The score with one more hand. What is not judged is no part of it. @param {typeof NO_SCORE} score @param {{ verdict: string, ev_loss: number | null }} graded */
export const scored = (score, graded) => (graded.verdict === 'not_judged' ? score
  : { ...score, hands: score.hands + 1, [graded.verdict]: (score[graded.verdict] ?? 0) + 1, loss: score.loss + (graded.ev_loss ?? 0) });

export function openTrainer({ title, deal, unit = 'bb', board = '', fixed = false, sampled = false }) {
  let score = store.get('trainer.score', NO_SCORE);
  const d = h('dialog', { class: 'dlg', style: { width: 'min(620px, calc(100vw - 32px))' } });
  const bodyEl = h('div', { class: 'dlg-body tr', tabindex: '-1', style: { outline: 'none' } });
  const scoreEl = h('span', { class: 'small muted num' });
  const close = () => { d.close(); d.remove(); };
  d.append(
    h('header', null, h('h2', null, title), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: close }, icon(ICONS.close))),
    bodyEl,
    h('footer', null, scoreEl, h('span', { style: { flex: '1' } }),
      h('button', { type: 'button', class: 'btn sm ghost', onclick: () => { score = NO_SCORE; store.set('trainer.score', score); drawScore(); } }, 'Reset score'),
      h('button', { type: 'button', class: 'btn', onclick: close }, 'Close')));
  d.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  document.body.append(d);
  d.showModal();

  let hand = null;
  let answered = null;
  let asking = false;
  function drawScore() {
    const good = score.best + score.good + score.ok;
    scoreEl.textContent = score.hands ? `${score.hands} hand${score.hands === 1 ? '' : 's'}, ${fmt.pct(good / score.hands)} in the solver's mix, ${score.mistake} mistakes, EV lost ${fmt.num(score.loss, 2)} ${unit}` : 'No hands yet';
  }
  function next() {
    hand = deal();
    answered = null;
    draw();
  }
  async function choose(action) {
    if (answered || asking || !hand) return;
    asking = true;
    let graded;
    try {
      graded = await run('quiz_grade', { strategy: hand.strategy, evs: hand.aev, action, pot_swing: hand.pot, fixed });
    } catch (error) { toast(error, 'error'); return; } finally { asking = false; }
    answered = { chosen: action, ...graded };
    score = scored(score, graded);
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
    const acts = h('div', { class: 'tr-acts' }, hand.actions.map((action, place) => {
      const key = h('button', { type: 'button', class: 'act-btn', disabled: !!answered },
        h('span', { class: 'ab-c', style: { background: action.color } }), h('span', { class: 'ab-t' }, h('span', { class: 'ab-l' }, action.label)), place < 9 ? h('kbd', null, String(place + 1)) : null);
      key.addEventListener('click', () => choose(action.index));
      if (answered && answered.chosen === action.index) key.classList.add('tr-chosen');
      return key;
    }));
    const parts = [head, h('p', { class: 'small muted' }, answered ? [fixed ? 'This decision is nodelocked or played as a model: your choice is graded by EV, not by the mix.' : '', sampled ? 'These EVs are sampled (Monte Carlo): a small loss can be chance.' : ''].filter(Boolean).join(' ') : 'What do you do? Click an action or press 1–9.'), acts];
    if (answered) {
      const unknown = hand.actions.find((action) => action.index === answered.without_ev);
      parts.push(h('div', { class: `tr-verdict tr-${answered.verdict}` }, h('b', null, answered.words),
        answered.ev_loss >= 1e-9 ? h('span', { class: 'num' }, `, EV loss ${small(answered.ev_loss)} ${unit}`)
          : h('span', null, answered.ev_loss != null ? ', no EV lost' : `: ${unknown?.label ?? 'it'} has no EV in this solve. The hand does not count in the score`)));
      parts.push(h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Solver'), h('th', null, ''), h('th', { class: 'num' }, 'Freq'), h('th', { class: 'num' }, `EV (${unit})`))),
        h('tbody', null, hand.actions.map((action) => h('tr', { class: action.index === answered.chosen ? 'tr-row-chosen' : '' },
          h('td', null, h('span', { class: 'sw', style: { background: action.color } }), action.label, action.index === answered.best ? h('span', { class: 'pill accent', style: { marginLeft: '6px' } }, 'best EV') : null),
          h('td', { style: { width: '40%' } }, h('span', { class: 'tr-bar' }, h('span', { style: { width: `${(hand.strategy[action.index] ?? 0) * 100}%`, background: action.color } }))),
          h('td', { class: 'num' }, fmt.pct1(hand.strategy[action.index])),
          h('td', { class: 'num' }, `${signOf(hand.aev[action.index] ?? 0, 2)}${fmt.num(hand.aev[action.index] == null ? null : Math.abs(hand.aev[action.index]), 2)}`))))));
      parts.push(h('div', { class: 'row' }, h('button', { type: 'button', class: 'btn primary', onclick: next }, 'Next hand', h('kbd', null, 'Space'))));
    }
    clear(bodyEl, parts);
    // (What had the focus is gone with the last drawing: without one in the dialog it hears no key.)
    (answered ? bodyEl.querySelector('.btn.primary') : bodyEl)?.focus({ preventScroll: true });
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
  const hands = (node.hands || []).filter((hand) => hand.weight > 0 && keep(hand.hand));
  const total = hands.reduce((sum, hand) => sum + dealtOf(hand), 0);
  if (!(total > 0)) return null;
  let left = Math.random() * total;
  let dealt = hands[hands.length - 1];
  for (const hand of hands) { left -= dealtOf(hand); if (left <= 0) { dealt = hand; break; } }
  return {
    cards: dealt.hand, label: dealt.hand,
    note: dealt.equity != null ? `equity ${fmt.pct(dealt.equity)} against the range` : '',
    actions: deco, strategy: dealt.strategy.map((number) => number ?? 0), aev: dealt.action_ev.map((number) => number ?? null),
    pot: ('pot_swing' in node ? node.pot_swing : node.pot_value) ?? null, // (Null: a pot worth nothing to him.)
  };
}

/** Deals a hand class at a preflop decision from 169 cells ({ w, s, aev }), by weight x combos x `dealt`: how often the class is dealt against
 *  the others' ranges (handdata.js dealtAt; null: not known, after the flop). `pot`: the decision's pot_swing. */
export function preflopDeal(cells, deco, combosIn, names, dealt = null, pot = null) {
  const live = [];
  let total = 0;
  cells.forEach((cell, index) => {
    if (!(cell?.w > 0) || !cell.aev?.some((ev) => ev != null)) return;
    const often = cell.w * combosIn(index) * (dealt ? dealt[index] : 1);
    live.push([index, often]);
    total += often;
  });
  if (!(total > 0)) return null;
  let left = Math.random() * total;
  let chosen = live[live.length - 1][0];
  for (const [index, often] of live) { left -= often; if (left <= 0) { chosen = index; break; } }
  const cell = cells[chosen];
  return { label: names[chosen], cards: null, note: 'every combo of a class plays alike preflop', actions: deco, strategy: cell.s.map((number) => number ?? 0), aev: cell.aev.map((number) => number ?? null), pot };
}
