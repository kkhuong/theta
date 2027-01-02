// theta app, the Postflop page: one decision: the line to it, its actions, the grid and the table of hands. (postflop.js puts the parts on the page.)
import { qualityNote } from '../qualitynote.js';
import { run } from '../api.js';
import { decorate } from '../actions.js';
import { createRangeViewer, cardsText } from '../rangeviewer.js';
import { CLASS_NAMES, CLASS_INDEX, combosIn, canonCombo, RANKS } from '../range.js';
import { filteredCells } from '../handcells.js';
import { h, clear, fmt, segmented, button, toast, store, icon, ICONS, kv } from '../ui.js';
import { setCrumbs } from '../main.js';
import { createStudy } from '../study.js';
import { sideBySide } from '../sidebyside.js';
import { openTurnCards } from '../turncards.js';
import { helpLink } from '../help.js';
import { boardCards } from '../boardtext.js';
import { cardEl } from '../spotparts.js';
import { amountUnit, dealtOf } from '../simsmodel.js';
import { shortLabel } from './common.js';

const SUITS = ['s', 'h', 'd', 'c'];

const SUIT_GLYPH = { s: '♠', h: '♥', d: '♦', c: '♣' };

function boardEls(board) { return boardCards(board).map((c) => cardEl(c, true)); }

function classOfHand(hand) {
  const c = canonCombo(hand);
  const a = RANKS.indexOf(c[0]);
  const b = RANKS.indexOf(c[2]);
  if (a === b) return 14 * a;
  return c[1] === c[3] ? 13 * a + b : 13 * b + a;
}

/** Pio's 1326 index of a hand "AhKd" (card = rank * 4 + suit, suits c d h s; higher card first). */
function pioIndex(hand) {
  const card = (c) => '23456789TJQKA'.indexOf(c[0].toUpperCase()) * 4 + 'cdhs'.indexOf(c[1].toLowerCase());
  let a = card(hand.slice(0, 2));
  let b = card(hand.slice(2, 4));
  if (b > a) [a, b] = [b, a];
  return (a * (a - 1)) / 2 + b;
}

/**
 * Fills each hand's and each grid cell's EV and equity from the players' 1326 rows when the node
 * report left them out (the server drops a row that has a hand without a value, e.g. blocked).
 */
function enrichNode(n) {
  if (n.type !== 'decision') return n;
  const me = n.player === 'OOP' ? n.players?.oop : n.players?.ip;
  const ev = me?.hand_ev;
  const eq = me?.hand_equity;
  const eqr = me?.hand_eqr;
  if (!Array.isArray(ev) && !Array.isArray(eq)) return n;
  const sums = new Map();
  for (const x of n.hands || []) {
    const i = pioIndex(x.hand);
    if (x.ev == null && ev?.[i] != null) x.ev = ev[i];
    if (x.equity == null && eq?.[i] != null) x.equity = eq[i];
    if (x.eqr == null && eqr?.[i] != null) x.eqr = eqr[i];
    const k = CLASS_NAMES[classOfHand(x.hand)];
    const s = sums.get(k) || { w: 0, ev: 0, evw: 0, eq: 0, eqw: 0 };
    const d = dealtOf(x);
    if (x.ev != null) { s.ev += d * x.ev; s.evw += d; }
    if (x.equity != null) { s.eq += d * x.equity; s.eqw += d; }
    sums.set(k, s);
  }
  for (const [k, c] of Object.entries(n.grid || {})) {
    const s = sums.get(k);
    if (!s) continue;
    if (c.ev == null && s.evw > 0) c.ev = s.ev / s.evw;
    if (c.equity == null && s.eqw > 0) c.equity = s.eq / s.eqw;
  }
  return n;
}

export function createDecision(onScreen, pageParts) {
  const lineEl = h('nav', { class: 'line', 'aria-label': 'Line' });
  const nodeHead = h('div', { class: 'node-info' });
  const actsEl = h('div', { class: 'acts', role: 'toolbar', 'aria-label': 'Actions' });
  const rv = createRangeViewer({ title: '', onUnit: () => draw() });
  const study = createStudy({ onFilter: () => draw(), nameOf: (who) => nameOf(who) });
  const pair = sideBySide(rv);
  let studied = null;
  /** Reads the study of the node on screen, once for each solve of it. */
  function studyNode(deco) {
    const key = `${onScreen.handle}|${onScreen.path}|${onScreen.solveTick}`;
    if (studied === key) return;
    studied = key;
    study.load(onScreen.handle, onScreen.path, deco).then(() => { if (deco.length && studied === key) study.setNode(onScreen.node); });
  }
  const centerBody = h('div', { class: 'center-body' });
  const center = h('section', { class: 'center', 'aria-label': 'Strategy' }, lineEl, pageParts.nodelocks.locks.el, pageParts.nodelocks.trustDrop, centerBody);
  const history = []; // [{ path, node }] from the root to the current node

  function emptyState(msg) {
    clear(lineEl, h('span', { class: 'muted' }, 'No solve yet'));
    clear(centerBody, h('div', { class: 'empty' },
      h('h2', null, msg || 'Build a spot, then solve it'),
      h('ol', null,
        h('li', null, 'Pick the board, the pot and the stack. Ranges: edit, paste (HRC, Pio, GTO Wizard) or take them from a preflop solve.'),
        h('li', null, 'Choose a bet-size preset. The tree\'s memory is shown under the form; one size per street keeps it small.'),
        h('li', null, 'Solve. Then click actions to walk the tree; at a turn or river, pick the card.'))));
    clear(pageParts.side.sideBody, h('p', { class: 'muted small' }, 'The hand you hover, every combo, both ranges and node locks show here after a solve.'));
  }

  async function go(p) {
    if (!onScreen.handle) return;
    try {
      const n = enrichNode(await pageParts.bestresponse.slow.before(() => run('postflop_node', { handle: onScreen.handle, line: p, hands: true })));
      onScreen.node = n;
      onScreen.path = p;
      setCrumbs(['Postflop', '#/postflop'], [String(onScreen.solveInfo?.board || n.board || 'Spot').replace(/\s+/g, '')]);
      // keep the history as the line from the root
      const i = history.findIndex((x) => x.path === p);
      if (i >= 0) history.length = i + 1;
      else if (p === 'r:0') history.splice(0, history.length, { path: p, node: n });
      else history.push({ path: p, node: n });
      draw();
    } catch (e) {
      if (e.code === 'gone') { onScreen.handle = null; pageParts.nodelocks.locks.reset(); emptyState(`${e.plain} ${e.fix}`); return; }
      toast(e, 'error');
    }
  }

  function decoOf(n) {
    return decorate((n.actions || []).map((a) => ({ ...a, kind: a.allin ? 'allin' : a.action, size: a.amount ?? 0, label: a.label })));
  }

  function draw() {
    // line: board, then each step
    clear(lineEl);
    lineEl.append(h('button', { type: 'button', class: 'ln-step', title: 'Back to the root (Home)', onclick: () => go('r:0') }, h('span', { class: 'ln-board' }, boardEls(onScreen.solveInfo?.board || history[0]?.node.board || ''))));
    history.forEach((st, i) => {
      const next = history[i + 1];
      if (!next) {
        lineEl.append(h('span', { class: 'ln-sep' }, '›'));
        const label = st.node.type === 'decision' ? [h('b', null, nameOf(st.node.player)), h('span', { class: 'faint' }, 'to act')] : st.node.type === 'chance' ? [h('span', { class: 'faint' }, 'next card')] : [h('span', { class: 'faint' }, 'end of hand')];
        lineEl.append(h('span', { class: 'ln-step current', 'aria-current': 'step' }, label, st.node.locked ? icon(ICONS.lock, 12) : null));
        return;
      }
      const tok = next.path.slice(st.path.length + 1);
      lineEl.append(h('span', { class: 'ln-sep' }, '›'));
      if (st.node.type === 'chance') {
        lineEl.append(h('button', { type: 'button', class: 'ln-step', onclick: () => go(st.path), title: 'Pick another card' }, cardEl(tok, true)));
      } else {
        const a = decoOf(st.node).find((x) => x.token === tok);
        lineEl.append(h('button', { type: 'button', class: 'ln-step', onclick: () => go(st.path), title: `Back to ${nameOf(st.node.player)}'s decision` },
          h('b', null, nameOf(st.node.player)), h('span', { class: 'ln-act' }, h('span', { class: 'sw', style: { background: a?.color } }), a?.label || tok), st.node.locked ? icon(ICONS.lock, 12) : null));
        // Branch: take another action at this past decision (the line from there on is dropped).
        const others = decoOf(st.node).filter((x) => x.token !== tok);
        if (others.length) {
          const sel = h('select', { class: 'ln-branch', 'aria-label': `Another action for ${nameOf(st.node.player)} here`, title: 'Take another action here' },
            h('option', { value: '' }, '▾'), others.map((x) => h('option', { value: x.token }, x.label)));
          sel.addEventListener('change', () => { if (!sel.value) return; history.length = i + 1; go(`${st.path}:${sel.value}`); });
          lineEl.append(sel);
        }
      }
    });

    if (onScreen.node.type === 'chance') return drawChance();
    if (onScreen.node.type === 'end') {
      clear(centerBody, h('div', { class: 'empty' }, h('h2', null, 'The hand ends here'), h('p', null, onScreen.node.what || ''), button('Back', pageParts.sims.back, { ico: 'back' })));
      pageParts.side.drawSide(null);
      return;
    }
    const deco = decoOf(onScreen.node);
    clear(nodeHead,
      h('span', null, h('b', null, nameOf(onScreen.node.player)), ' to act'),
      h('span', null, 'Pot ', h('b', null, `${fmt.bb(onScreen.node.pot)} ${amountUnit()}`)),
      onScreen.node.to_call > 0 ? h('span', null, 'To call ', h('b', null, `${fmt.bb(onScreen.node.to_call)} ${amountUnit()}`)) : null,
      h('span', null, 'Board ', h('span', { class: 'ln-board' }, boardEls(onScreen.node.board))),
      onScreen.node.locked ? h('span', { class: 'pill lock' }, 'nodelocked') : null,
      // Nodelocks changed and no solve since (undo, lock only, incentives): the mixes shown are from before.
      onScreen.node.stale ? h('span', { class: 'pill warn', title: onScreen.node.stale }, 'Not re-solved') : null,
      // Opened in a smaller storage than it was solved in.
      onScreen.solveInfo?.storage_note ? h('span', { class: 'pill warn', title: onScreen.solveInfo.storage_note }, 'Rounded') : null);
    clear(actsEl, deco.map((a, i) => {
      const b = h('button', { type: 'button', class: 'act-btn', title: `${a.label} (${i + 1})` },
        h('span', { class: 'ab-c', style: { background: a.color } }),
        h('span', { class: 'ab-t' }, h('span', { class: 'ab-l' }, a.label), h('span', { class: 'ab-f' }, kv(fmt.pct1(a.frequency), a.ev != null ? ['EV', fmt.num(a.ev, 2)] : null))),
        i < 9 ? h('kbd', null, String(i + 1)) : null);
      b.addEventListener('click', () => go(`${onScreen.path}:${a.token}`));
      return b;
    }));
    const cells = study.filter ? filteredCells((onScreen.node.hands || []).filter((x) => study.matches(x.hand)), onScreen.node.actions.length) : new Array(169).fill(null);
    if (!study.filter) {
      for (const [name, c] of Object.entries(onScreen.node.grid || {})) {
        const k = CLASS_INDEX.get(name);
        if (k == null) continue;
        cells[k] = { w: c.combos / combosIn(k), s: c.strategy, ev: c.ev, eq: c.equity, eqr: c.eqr, chip: c.chip_ev, aev: c.action_ev };
      }
    }
    const combos = new Map();
    for (const x of onScreen.node.hands || []) {
      if (!study.matches(x.hand)) continue;
      const k = classOfHand(x.hand);
      const name = CLASS_NAMES[k];
      if (!combos.has(name)) combos.set(name, []);
      combos.get(name).push({ hand: canonCombo(x.hand), w: x.weight, s: x.strategy, ev: x.ev, eq: x.equity, eqr: x.eqr, chip: x.chip_ev, aev: x.action_ev });
    }
    rv.setTitle(`${nameOf(onScreen.node.player)} strategy${study.filter ? `, ${study.filter.label}` : ''}`);
    // Under a study filter the legend gives the filtered combos' frequencies, not the node's.
    rv.set({ actions: study.filter ? deco.map((a) => ({ ...a, frequency: undefined, ev: undefined })) : deco, cells, combos, unit: onScreen.node.ev_units === 'payout' ? '$' : amountUnit(), evUnits: pageParts.values.evUnitsOf(), ...pageParts.values.eqrExtras() });
    const viewSeg = segmented([['solved', 'Solved', 'The solved strategy'], ['best', 'Best response', 'Each hand\'s best reply to the other player as he plays now, locks included, without solving again (B)'], ['why', 'Insights', 'Insights: why hands bet, the gain over the check split into value, bluff, denial and draw (W)'], ['ladder', 'Ladder', 'Exploit ladder: a leak locked in steps, each solved again (X)']], onScreen.view, (v) => pageParts.bestresponse.setView(v), { label: 'Grid view', small: true });
    actsEl.append(viewSeg, button('Quiz', () => pageParts.side.quiz(), { kind: 'ghost', title: 'Trainer: a hand from this range, you choose, the solver grades (Q)', keys: 'Q' }));
    // (Only where the solve dealt the turn card: a spot that starts on the turn has no other ones.)
    if (boardCards(onScreen.node.board).length === 4 && /:[2-9TJQKA][shdc](:|$)/.test(onScreen.path)) actsEl.append(button('Turn cards…', () => openTurnCards({ handle: onScreen.handle, path: onScreen.path, onPick: (p) => go(p) }), { kind: 'ghost', title: 'This turn decision by what the turn card did to the flop: overcard, pairs, flush card, straight card, blank' }));
    const alt = pageParts.bestresponse.altView(deco);
    const opp = onScreen.node.player === 'OOP' ? 'ip' : 'oop';
    const ow = new Float64Array(169);
    for (const [name, c] of Object.entries(onScreen.node.players?.[opp]?.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) ow[k] = c / combosIn(k); }
    pair.set([{ id: opp, label: nameOf(opp), weights: ow }], opp);
    const onHand = onScreen.node.quality?.to_do?.do === 'solve_on' && !pageParts.solving.solve.isBusy && !pageParts.nodelocks.strategiesAlone();
    const quality = qualityNote(onScreen.node.quality, { later: onScreen.node.path !== 'r:0', help: onHand ? (todo) => pageParts.solving.resolveAgain(todo.accuracy) : null });
    if (alt?.replace) clear(centerBody, h('div', { class: 'rv' }, nodeHead, quality, actsEl), alt.panel);
    else clear(centerBody, h('div', { class: 'rv' }, nodeHead, quality, actsEl, pair.el), alt?.panel, study.el, comboTable(deco));
    studyNode(deco);
    study.setNode(onScreen.node);
    pageParts.side.drawSide(deco);
    pageParts.side.publishRanges();
  }

  /** The two players by their positions, where the spot or the form says them. */
  const nameOf = (who) => sideNames()[String(who).toLowerCase() === 'oop' ? 'oop' : 'ip'];
  function sideNames() {
    const sp = store.get('postflop.solvedSpot', {}) || {};
    const ok = (x) => x && x !== 'OOP' && x !== 'IP';
    return { oop: ok(sp.oop) ? sp.oop : pageParts.setup.f.oopPos || 'OOP', ip: ok(sp.ip) ? sp.ip : pageParts.setup.f.ipPos || 'IP' };
  }

  async function goLine(p) {
    const toks = p.split(':');
    for (let i = 2; i <= toks.length; i++) await go(toks.slice(0, i).join(':'));
  }

  function drawChance() {
    const cards = onScreen.node.cards || [];
    const deck = h('div', { class: 'deck', role: 'group', 'aria-label': 'Pick the next card' });
    for (const s of SUITS) {
      for (const r of [...RANKS].reverse()) {
        const c = r + s;
        const ok = cards.some((x) => x.toLowerCase() === c.toLowerCase());
        const b = h('button', { type: 'button', class: `s-${s}`, disabled: !ok, title: c }, r, h('span', { class: 'cd-s' }, SUIT_GLYPH[s]));
        if (ok) b.addEventListener('click', () => go(`${onScreen.path}:${cards.find((x) => x.toLowerCase() === c.toLowerCase())}`));
        deck.append(b);
      }
    }
    clear(nodeHead, h('span', null, 'Board ', h('span', { class: 'ln-board' }, boardEls(onScreen.node.board))), h('span', null, `${cards.length} cards can come`));
    studyNode([]);
    clear(centerBody, h('div', { class: 'rv', style: { maxWidth: '640px' } }, nodeHead, h('h2', null, boardCards(onScreen.node.board).length >= 4 ? 'Pick the river' : 'Pick the turn'), deck,
      h('p', { class: 'small muted' }, 'Then ← → step through the cards and compare.'),
      boardCards(onScreen.node.board).length === 3 ? button('Turn cards…', () => openTurnCards({ handle: onScreen.handle, path: onScreen.path, isChance: true, onPick: (p) => go(p) }), { kind: 'ghost', title: 'The first turn decision by what the turn card does to the flop: overcard, pairs, flush card, straight card, blank' }) : null), study.el);
    pageParts.side.drawSide(null);
  }

  let sortKey = 'ev';
  let sortDir = -1;
  let tableFilter = null;
  function comboTable(deco) {
    const hands = (onScreen.node.hands || []).filter((x) => x.weight > 0.0005);
    const sel = rv.selected;
    const rows = hands.filter((x) => (sel == null ? true : classOfHand(x.hand) === sel) && study.matches(x.hand));
    const icm = onScreen.node.ev_units === 'payout';
    // The range viewer's EV unit, when it is one of the ICM units (CSTE, % of pot, $EV, TEQ).
    const eu = icm ? rv.evUnit() : null;
    const inUnit = eu && !eu.native && eu.id !== 'bb' ? (x) => eu.value({ ev: x.ev }) : null;
    if (!inUnit && sortKey === 'u') sortKey = 'ev';
    const val = (x) => (sortKey === 'ev' ? x.ev : sortKey === 'eq' ? x.equity : sortKey === 'eqr' ? x.eqr : sortKey === 'chip' ? x.chip_ev : sortKey === 'u' && inUnit ? inUnit(x) : sortKey === 'w' ? x.weight : sortKey === 'hand' ? 0 : x.strategy?.[Number(sortKey.slice(1))]) ?? -Infinity;
    rows.sort((a, b) => (sortKey === 'hand' ? sortDir * a.hand.localeCompare(b.hand) : sortDir * (val(a) - val(b))));
    const th = (key, label, cls = 'num') => {
      const t = h('th', { class: `${cls} sortable`, 'aria-sort': sortKey === key ? (sortDir < 0 ? 'descending' : 'ascending') : null, tabindex: 0 }, label);
      const act = () => { if (sortKey === key) sortDir = -sortDir; else { sortKey = key; sortDir = -1; } draw(); };
      t.addEventListener('click', act);
      t.addEventListener('keydown', (e) => { if (e.key === 'Enter') act(); });
      return t;
    };
    const withEqr = pageParts.values.nodeHasEqr();
    if (!withEqr && sortKey === 'eqr') sortKey = 'ev';
    const head = h('tr', { title: pageParts.values.EQR_HELP }, th('hand', 'Hand', ''), th('w', 'Weight'), th('eq', 'EQ'), th('ev', icm ? 'EV $' : 'EV'), icm ? th('chip', 'Chip EV') : null, inUnit ? th('u', eu.label) : null, withEqr ? th('eqr', 'EQR') : null, deco.map((a) => th(`a${a.index}`, h('span', null, h('span', { class: 'sw', style: { background: a.color } }), shortLabel(a.label)))));
    const shown = rows.slice(0, 300);
    const body = shown.map((x) => h('tr', null,
      h('td', null, cardsText(canonCombo(x.hand))),
      h('td', { class: 'num' }, fmt.pct(x.weight)),
      h('td', { class: 'num' }, fmt.pct1(x.equity)),
      h('td', { class: 'num' }, fmt.num(x.ev, 2)),
      icm ? h('td', { class: 'num' }, fmt.num(x.chip_ev, 2)) : null,
      inUnit ? h('td', { class: 'num' }, fmt.num(inUnit(x), 2)) : null,
      withEqr ? h('td', { class: 'num', title: x.eqr == null ? (onScreen.node.eqr_note || 'EQR is not defined where EQ is 0') : null }, x.eqr == null ? '–' : fmt.pct(x.eqr)) : null,
      deco.map((a) => h('td', { class: 'num' }, fmt.pct(x.strategy?.[a.index])))));
    return h('div', { class: 'sec' },
      h('div', { class: 'sec-t' }, sel == null ? `${study.filter ? study.filter.label : 'Every combo'} (${rows.length})` : `${CLASS_NAMES[sel]} combos`,
        h('span', { class: 'row', style: { alignItems: 'center' } }, h('span', { class: 'faint' }, sel == null ? 'click a hand on the grid to narrow' : 'click the hand again for all'), helpLink('eqr'),
          button('CSV', () => exportCsv(rows, deco), { kind: 'ghost sm', ico: 'download', title: 'Download these combos as a CSV file' }))),
      h('div', { style: { overflow: 'auto', maxHeight: '420px' } }, h('table', { class: 'tbl' }, h('thead', null, head), h('tbody', null, body))),
      rows.length > shown.length ? h('p', { class: 'small faint' }, `First ${shown.length} of ${rows.length}, sorted`) : null);
  }

  function exportCsv(rows, deco) {
    const head = ['hand', 'weight', 'equity', 'ev', 'eqr', ...deco.map((a) => a.label)];
    const lines = [head.join(',')].concat(rows.map((x) => [x.hand, x.weight, x.equity, x.ev, x.eqr, ...deco.map((a) => x.strategy?.[a.index])].map((v) => (v == null ? '' : typeof v === 'number' ? Number(v.toFixed(5)) : `"${String(v).replace(/"/g, '""')}"`)).join(',')));
    const blob = new Blob([lines.join('\n') + '\n'], { type: 'text/csv' });
    const a = h('a', { href: URL.createObjectURL(blob), download: `theta-${(onScreen.node.board || 'node').replace(/\s+/g, '')}-${onScreen.path.replace(/:/g, '_')}.csv` });
    document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }

  function stepCard(dir) {
    // At a node right after a card: the previous/next card at the same chance node.
    const i = history.length - 1;
    const prev = history[i - 1];
    if (!prev || prev.node.type !== 'chance') return false;
    const cards = prev.node.cards || [];
    const cur = onScreen.path.split(':').pop();
    const j = cards.indexOf(cur);
    if (j < 0) return false;
    const next = cards[(j + dir + cards.length) % cards.length];
    history.length = i;
    go(`${prev.path}:${next}`);
    return true;
  }

  return {
    center,
    decoOf,
    draw,
    emptyState,
    go,
    goLine,
    history,
    nameOf,
    pair,
    rv,
    sideNames,
    stepCard,
    study,
  };
}
