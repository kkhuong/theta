// theta app: Practice (operations practice_round, practice_grade, practice_score). Your own decisions from My
// hands, dealt again one at a time: left, your leaks (by spot, hand class, position or street, EV lost worst
// first) and the round's settings; middle, the hand as you faced it, your pick, then Theta's answer (its mix with
// your cards, each action's EV and cost, EV / EQ / EQR / pot odds) beside what you played at the table; right, the
// round's score and Repeat my misses, and your last rounds. Keys: 1-9 pick, Space or Enter next hand.
//
// The review comes from My hands (handoff.review after a review there, else the last one it saved in the theta
// work folder): nothing is solved here. Hand data stays on this computer.
//
// After GTOpen 1.60.0's Practice tab (github.com/MatthewPDingle/GTOpen, Apache-2.0, 52f432edd); reimplemented in
// Theta's design (the Practice board of the redesign canvas).

import { qualityNote } from './qualitynote.js';
import { h, clear, segmented, button, store, toast, handoff } from './ui.js';
import { run, fs as files } from './api.js';
import * as M from './practicemodel.js';
import { solveSpotFields, spotForm } from './postflopform.js';

/** Where My hands keeps its last review, under the theta work folder. */
export const REVIEW_FILE = 'practice/last_review.json';

/** The last review: My hands' in this session, else the one saved in the work folder. */
export async function lastReview() {
  if (handoff.review) return handoff.review;
  try {
    const info = await files.info();
    const sep = info.separator || '/';
    const text = await files.readText(`${info.work}${sep}${REVIEW_FILE.replace('/', sep)}`);
    const r = JSON.parse(text);
    if (Array.isArray(r?.decisions)) { handoff.review = r; return r; }
  } catch { /* none saved */ }
  return null;
}

/** Saves a review for Practice (My hands calls it after each review). Never rejects. */
export async function keepReview(result) {
  handoff.review = result;
  try {
    const info = await files.info();
    const sep = info.separator || '/';
    await files.mkdir(`${info.work}${sep}practice`).catch(() => {});
    await files.write(`${info.work}${sep}${REVIEW_FILE.replace('/', sep)}`, JSON.stringify(result), true);
  } catch { /* kept in this session only */ }
}

function card(c, size = '') {
  return h('span', { class: `pr-card pr-${c.name}${size ? ` pr-card-${size}` : ''}`, 'aria-label': `${c.rank}${c.suit}` }, c.rank, h('span', { class: 'pr-suit' }, c.suit));
}

export function practicePage() {
  const pref = { by: 'spot', hands: 12, mixRight: true, closeOnly: false, ...store.get('practice.settings', {}) };
  const save = () => store.set('practice.settings', pref);
  let review = null;
  let leaks = [];
  let leak = null; // key of the chosen leak
  let round = null; // { name, items, i, answers: Map id -> graded, results: [bool], score }
  let graded = null; // the answer to the hand on the table
  let busy = false;

  const leftBody = h('div', { class: 'pane-body' });
  const left = h('aside', { class: 'pane pane-l', 'aria-label': 'Leaks' }, h('div', { class: 'pane-head' }, h('h2', null, 'Your leaks'), h('span', { class: 'small faint pr-src' })), leftBody);
  const centerBody = h('div', { class: 'center-body pr-center' });
  const center = h('section', { class: 'center', 'aria-label': 'Drill' }, centerBody);
  const rightBody = h('div', { class: 'pane-body' });
  const right = h('aside', { class: 'pane pane-r', 'aria-label': 'Round' }, h('div', { class: 'pane-head' }, h('h2', null, 'This round')), rightBody);
  const el = h('div', { class: 'study pr-page' }, left, center, right);

  async function call(op, args) {
    busy = true;
    try { return await run(op, args); } finally { busy = false; }
  }

  async function loadLeaks() {
    try {
      const r = await call('practice_round', M.roundArgs({ review, by: pref.by, hands: 1 }));
      leaks = r.leaks || [];
      if (!leaks.some((l) => l.key === leak)) leak = leaks[0]?.key ?? null;
    } catch (e) { toast(e, 'error'); leaks = []; }
    drawLeft();
  }

  async function start(name, extra) {
    try {
      const r = await call('practice_round', M.roundArgs({ review, by: pref.by, hands: pref.hands, mixRight: pref.mixRight, closeOnly: pref.closeOnly, closeBb: pref.closeBb, seed: Date.now() % 1e9, ...extra }));
      if (!r.items?.length) { toast(pref.closeOnly ? 'No close hands in this leak.' : 'No hands to deal in this leak.'); return; }
      round = { name, items: r.items, i: 0, answers: new Map(), results: [], score: null };
      graded = null;
      drawAll();
    } catch (e) { toast(e, 'error'); }
  }

  async function pick(index) {
    if (!round || busy) return;
    const item = round.items[round.i];
    if (!item || graded) return;
    try {
      graded = await call('practice_grade', { item, choice: index });
      // The first answer counts.
      if (!round.answers.has(item.id)) {
        round.answers.set(item.id, graded);
        round.results[round.i] = !!graded.as_theta;
        round.score = await call('practice_score', { answers: [...round.answers.values()] });
      }
      drawAll();
    } catch (e) { toast(e, 'error'); }
  }

  function next() {
    if (!round || !graded) return;
    graded = null;
    round.i += 1;
    if (round.i >= round.items.length && round.score) {
      store.set('practice.lately', M.addLately(store.get('practice.lately', []), M.latelyEntry(round.name, round.score)));
    }
    drawAll();
  }

  function repeatMisses() {
    const ids = round?.score?.miss_ids || [];
    if (!ids.length) { toast('No misses to repeat.'); return; }
    start('Repeat my misses', { only: ids, hands: ids.length });
  }

  function openInSims(item) {
    const s = item.open?.spot;
    if (!s) return;
    const big = item.big_blind || 1;
    const bets = Object.fromEntries(['flop', 'turn', 'river'].map((st) => [st, [String(s.bets?.[st]?.bet ?? ''), String(s.bets?.[st]?.raise ?? '')]]));
    // The decision's own question: nothing of the form's last spot stays (postflopform.js).
    const { fields, note } = solveSpotFields(s, big, 'bb');
    store.set('postflop.form', spotForm(store.get('postflop.form', {}), { ...fields, bets, cap: Math.max(2, s.cap || 2) }));
    if (note) toast(`The form was set up in ${note}.`);
    handoff.postflop = null;
    location.hash = '#/postflop';
  }

  // ---------- left: leaks and the round's settings ----------
  function drawLeft() {
    left.querySelector('.pr-src').textContent = review ? `${review.hands} hands, ${review.graded} decisions` : '';
    left.querySelector('.pr-src').title = 'From My hands: your hand histories, every decision graded against Theta\'s solve';
    if (!review) {
      clear(leftBody, h('p', { class: 'small muted' }, 'No reviewed hands.'), button('Open My hands', () => { location.hash = '#/hands'; }, { kind: 'primary' }));
      return;
    }
    const rows = M.leakRows(leaks);
    const hands = h('input', { type: 'number', min: 1, max: 40, step: 1, value: pref.hands, class: 'pr-num', id: 'pr-hands', oninput: (e) => { pref.hands = Number(e.target.value) || 12; save(); } });
    const mixBox = h('input', { type: 'checkbox', checked: pref.mixRight, onchange: (e) => { pref.mixRight = e.target.checked; save(); } });
    const closeIn = h('input', { type: 'number', min: 0.01, step: 0.05, value: pref.closeBb ?? '', placeholder: '0.3', disabled: !pref.closeOnly, class: 'pr-num', 'aria-label': 'Close means within (bb)', oninput: (e) => { pref.closeBb = e.target.value; save(); } });
    const closeBox = h('input', { type: 'checkbox', checked: pref.closeOnly, onchange: (e) => { pref.closeOnly = e.target.checked; closeIn.disabled = !pref.closeOnly; save(); } });
    clear(leftBody,
      segmented(M.GROUPS.map(([id, t]) => [id, t]), pref.by, (v) => { pref.by = v; save(); loadLeaks(); }, { label: 'Group by', small: true }),
      h('div', { class: 'pr-leak-head small faint' }, h('span', null, M.GROUPS.find((g) => g[0] === pref.by)?.[1] || ''), h('span', { title: 'Misses ÷ decisions' }, 'Misses'), h('span', { title: 'EV lost at the table, in bb: Theta\'s best action\'s EV minus the EV of what you did, added up' }, 'EV lost')),
      rows.length ? h('div', { class: 'pr-leaks', role: 'listbox', 'aria-label': 'Leaks' }, rows.map((r) => h('button', {
        type: 'button', class: `pr-leak${r.key === leak ? ' on' : ''}`, role: 'option', 'aria-selected': String(r.key === leak), title: r.tip,
        onclick: () => { leak = r.key; drawLeft(); },
      }, h('span', { class: 'pr-leak-name' }, h('span', null, r.label), h('span', { class: 'pr-bar', 'aria-hidden': 'true' }, h('span', { style: { width: `${r.bar}%` } }))),
      h('span', { class: 'pr-miss' }, r.misses), h('b', null, r.lost)))) : h('p', { class: 'small muted' }, 'No graded decisions.'),
      h('div', { class: 'pr-settings' },
        h('label', { class: 'pr-set', for: 'pr-hands' }, h('span', null, 'Hands a round'), hands),
        h('label', { class: 'pr-set', title: 'Mix in decisions you got right, one for every two misses' }, h('span', null, 'Mix in hands you got right'), mixBox),
        h('label', { class: 'pr-set', title: 'Only hands whose two best actions are this close to each other' }, h('span', null, 'Close ones only'), closeBox),
        h('label', { class: 'pr-set' }, h('span', null, 'Within (bb)'), closeIn),
        h('div', { class: 'row' },
          button(leak ? `Drill ${M.leakShort(leak)}` : 'Drill', () => leak && start(leak, { leak }), { kind: 'primary', disabled: !leak }),
          button('Mix all', () => start('Mix all', {}), { title: 'A round from every leak, worst misses first' }))));
  }

  // ---------- middle: the hand, the pick, Theta's answer ----------
  function drawCenter() {
    if (!review) {
      clear(centerBody, h('div', { class: 'empty' }, h('h2', null, 'Practice'), h('p', { class: 'muted' }, 'Review your hands in My hands first.')));
      return;
    }
    if (!round) {
      clear(centerBody, h('div', { class: 'empty' }, h('h2', null, 'Practice'), h('p', { class: 'muted' }, 'Pick a leak, then Drill.')));
      return;
    }
    if (round.i >= round.items.length) { drawEnd(); return; }
    const item = round.items[round.i];
    const spot = M.spotCard(item);
    const stripEl = h('nav', { class: 'pr-strip', 'aria-label': 'Hand' },
      h('div', { class: 'pr-chip pr-chip-spot' }, h('b', null, spot.title), h('span', null, spot.sub), h('span', { title: 'Played on this day; the hand is your own' }, spot.date)),
      M.strip(item).map((c) => h('div', { class: `pr-chip${c.now ? ' pr-chip-now' : ''}` },
        h('span', { class: 'pr-chip-h' }, c.head),
        c.cards?.length ? h('span', { class: 'pr-cards' }, c.cards.map((x) => card(x, 's'))) : null,
        (c.lines || []).map((l) => h('span', { class: 'pr-chip-l' }, l.seat ? h('b', null, l.seat, ' ') : null, l.text)))));
    const table = h('div', { class: 'pr-table' },
      h('div', { class: 'pr-hole' }, h('span', { class: 'small muted' }, `You ${item.seat}`), h('span', { class: 'pr-cards' }, M.cardFaces(item.cards).map((x) => card(x, 'l')))),
      item.board ? h('div', { class: 'pr-hole' }, h('span', { class: 'small muted' }, 'Board'), h('span', { class: 'pr-cards' }, M.cardFaces(item.board).map((x) => card(x, 'm')))) : null,
      h('dl', { class: 'pr-facts' }, M.tableFacts(item).map((f) => [h('dt', { title: f.tip }, f.t), h('dd', null, f.v)])));
    const acts = h('div', { class: 'pr-acts', role: 'group', 'aria-label': 'Your action' }, M.choiceButtons(item).map((c) => h('button', {
      type: 'button', class: `pr-act pr-k-${c.kind}${graded && graded.pick === c.index ? ' picked' : ''}${graded && graded.best === c.index ? ' best' : ''}`,
      title: `${c.name} (${c.key})`, disabled: !!graded, onclick: () => pick(c.index),
    }, c.name)));
    clear(centerBody,
      stripEl,
      h('div', { class: 'pr-drill' },
        h('div', { class: 'pr-drill-head' }, h('h1', null, item.spot_label), h('span', { class: 'small muted' }, `Hand ${round.i + 1} of ${round.items.length}`)),
        table,
        h('div', { class: 'pr-ask' }, h('span', { class: 'small muted' }, 'Your action'), acts),
        graded ? answer(item) : null));
  }

  function answer(item) {
    const v = M.verdict(graded);
    return h('div', { class: 'pr-answer' },
      h('div', { class: 'pr-verdict' }, h('span', { class: `pr-chipv ${v.ok ? 'ok' : 'bad'}` }, v.text), h('span', null, v.line), h('span', { class: 'pr-grow' }),
        h('span', { class: 'small muted', title: 'What you did when you played this hand' }, 'At the table: ', h('b', null, v.table))),
      graded.too_close ? h('p', { class: 'small muted' }, 'Too close to call: the loss is smaller than what this solve can tell apart.') : null,
      qualityNote(graded.quality),
      h('div', { class: 'pr-ans-row' },
        h('table', { class: 'tbl pr-mix', 'aria-label': 'Theta\'s strategy for your cards' },
          h('thead', null, h('tr', null, h('th', null, `Theta ${M.cardsText(item.cards)}`), h('th', { class: 'num', title: 'How often Theta takes the action with these two cards' }, 'Frequency'),
            h('th', { class: 'num', title: 'The action\'s EV in bb, against folding now' }, 'EV'), h('th', { class: 'num', title: 'EV given up next to Theta\'s best action, in bb' }, 'Cost'))),
          h('tbody', null, M.answerRows(graded).map((r) => h('tr', { class: r.picked ? 'pr-picked' : null },
            h('td', null, h('span', { class: `pr-sw pr-k-${r.kind}`, 'aria-hidden': 'true' }), r.name),
            h('td', { class: 'num' }, h('span', { class: 'pr-fbar', 'aria-hidden': 'true' }, h('span', { class: `pr-k-${r.kind}`, style: { width: `${(r.frequency * 100).toFixed(1)}%` } })), r.often),
            h('td', { class: 'num' }, r.ev), h('td', { class: 'num muted' }, r.cost))))),
        h('div', { class: 'pr-vals' }, M.valueRows(graded).map((x) => h('div', { title: x.tip }, h('span', null, x.t), h('b', null, x.v))))),
      h('div', { class: 'row pr-end' },
        item.open?.spot ? button('Open in Sims', () => openInSims(item), { title: 'This flop in Postflop, ranges assumed as My hands assumed them' }) : null,
        button(round.i + 1 < round.items.length ? 'Next hand' : 'Round score', () => next(), { kind: 'primary', keys: 'Space' })));
  }

  function drawEnd() {
    const sc = round.score || { done: 0, as_theta: 0, loss_bb: 0, table_loss_bb: 0, miss_ids: [] };
    const missIds = new Set(sc.miss_ids || []);
    const missed = round.items.filter((x) => missIds.has(x.id));
    clear(centerBody, h('div', { class: 'pr-drill' },
      h('div', { class: 'pr-drill-head' }, h('h1', null, `Round done: ${round.name}`), h('span', { class: 'small muted' }, `${round.items.length} hands`)),
      h('div', { class: 'pr-tiles' },
        h('div', { title: 'Hands you played as Theta: its best action, or one it takes at least 10% of the time' }, h('span', null, 'As Theta'), h('b', null, `${sc.as_theta} of ${sc.done}`), h('span', null, M.pct(sc.share, 0))),
        h('div', { title: 'EV given up this round, in bb' }, h('span', null, 'EV lost'), h('b', null, M.bb(sc.loss_bb)), h('span', null, `${M.bb(sc.done ? sc.loss_bb / sc.done : 0)} a hand`)),
        h('div', { title: 'What these decisions cost when you played them' }, h('span', null, 'At the table'), h('b', null, M.bb(sc.table_loss_bb)), h('span', null, `the same ${sc.done} decisions`))),
      missed.length ? h('table', { class: 'tbl', 'aria-label': 'Misses this round' },
        h('thead', null, h('tr', null, h('th', null, 'Miss'), h('th', null, 'Spot'), h('th', null, 'You'), h('th', null, 'Theta'), h('th', { class: 'num', title: 'EV given up in practice, in bb' }, 'Cost'), h('th', { class: 'num', title: 'What the same decision cost at the table, in bb' }, 'At the table'))),
        h('tbody', null, missed.map((x) => {
          const g = round.answers.get(x.id);
          const top = (g?.mix || []).find((m) => m.best);
          return h('tr', null, h('td', null, M.cardsText(x.cards)), h('td', null, x.spot_label), h('td', null, g?.picked ?? ''),
            h('td', null, top ? `${top.name.split(' (')[0]} ${M.pct(top.frequency, 0)}` : ''), h('td', { class: 'num' }, M.bb(g?.loss_bb)), h('td', { class: 'num muted' }, M.bb(x.table?.loss_bb)));
        }))) : null,
      h('div', { class: 'row pr-end' },
        button('New round', () => (leak ? start(leak, { leak }) : start('Mix all', {})), {}),
        button(`Repeat my misses (${missed.length})`, () => repeatMisses(), { kind: 'primary', disabled: !missed.length, title: 'Deal only the hands you missed this round' }))));
  }

  // ---------- right: the round's score, Lately ----------
  function drawRight() {
    const lately = store.get('practice.lately', []);
    const latelyEl = h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Lately'),
      lately.length ? lately.slice(0, 8).map((l) => h('div', { class: 'pr-lately', title: l.tip }, h('span', { class: 'muted' }, l.d), h('span', null, l.t), h('b', null, l.s))) : h('p', { class: 'small faint' }, 'No rounds yet.'));
    if (!round) { clear(rightBody, latelyEl); return; }
    const p = M.scorePanel(round.score, round.items.length, round.results);
    clear(rightBody,
      h('div', { class: 'sec' },
        h('div', { class: 'pr-big', title: 'Hands you played as Theta: its best action, or one it takes at least 10% of the time' }, h('b', null, String(p.right)), h('span', { class: 'muted' }, ` of ${p.done} as Theta`)),
        h('div', { class: 'pr-dots', 'aria-label': 'Hands this round' }, p.dots.map((d) => h('span', { class: `pr-dot ${d.state}`, title: d.tip }))),
        p.rows.map((r) => h('div', { class: 'pr-row', title: r.tip }, h('span', { class: 'muted' }, r.t), h('b', null, r.v))),
        button(`Repeat my misses (${p.misses})`, () => repeatMisses(), { disabled: !p.misses, title: 'Deal only the hands you missed' })),
      latelyEl);
  }

  function drawAll() { drawLeft(); drawCenter(); drawRight(); }

  (async () => {
    review = await lastReview();
    drawAll();
    if (review) loadLeaks();
  })();

  return {
    el,
    onKey(e) {
      const t = e.target;
      if (!round || e.metaKey || e.ctrlKey || e.altKey || (t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return false;
      if (/^[1-9]$/.test(e.key) && !graded) { const i = Number(e.key) - 1; if (i < (round.items[round.i]?.choices || []).length) { pick(i); return true; } }
      if ((e.key === ' ' || e.key === 'Enter') && graded) { next(); return true; }
      return false;
    },
  };
}
