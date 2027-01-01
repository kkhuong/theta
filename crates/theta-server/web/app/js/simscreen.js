// theta app: the Sims screen (the redesign's Study board): the whole hand on one screen. On top the decision strip
// (‹ Solutions, the spot card, then one card per street and per decision of the line: position, stack behind, every
// action with its frequency, most aggressive first; the action taken marked; click a card to go there, an action of
// the current card to play it, a past card's other action to take that line instead; hovering a past card previews
// its range). Under it one layout on every node: the strategy grid of the player to act (always square, sized to the
// window so it never scrolls; views EV, Equity, EQR, Strategy; Normalized | Range height; Vertical | Horizontal),
// then the panels the page gives (postflop: Runouts and Equity, Hand and Insights; preflop: Table, Hand, ICM pressure).
// Phones: the strip is a sticky bar of compact cards, the panels are tabs under the grid, the actions sit in a bar at
// the bottom.
//
//   const s = createSimScreen(adapter)
//   s.el; await s.open(path); s.refresh(); s.dispose(); s.onKey(event) -> handled
//
// adapter (simspost.js for postflop):
//   spot() -> { title, sub, sub2, tag, tagTip, tagEl?, stop? }   the spot card (tagEl: a node shown instead of the
//                                                     tag, e.g. the preflop page's cEV | ICM | Both switch; stop: how
//                                                     the solve stopped, { label, tip } of simsmodel.js stopLabel;
//                                                     bunching: { label, tip } of postflopform.js bunchingLabel; used() shows what the solve used)
//   root() -> path; child(path, token) -> path
//   node(path) -> Promise<node>                       simsmodel.js postflopNode's shape
//   edit()                                            the spot's setup ("Change")
//   save()                                            saves the solved spot (none: nothing to save)
//   cardTools(node) -> [{ label, title, run, off }]   under the current card (Lock, Edit, Report); off: why it cannot be used, greyed
//   streetTools(card) -> [{ label, title, run }]      under a street card (Report)
//   panels: [{ id, title, column: 'mid'|'side', draw(ctx) -> Node }]   ctx: { node, sel, cell, setSel, line, screen }
//   nextCard(node) -> 'TURN' | 'RIVER' | null         what comes after the current decision when it ends the street
//   back() -> { href, label, title }                  the ‹ card (default: ‹ Sims, the Sims home); or s.back = {..}
//   below() -> Node | null                            a line under the strip (the Library's settings strip); or
//                                                     s.below = () => Node on the screen
//
// Seats that folded one after another before the action are one strip card ("U8–CO · Fold ×5", simsmodel.js
// groupFolds); a click opens it into its seats.
//
//   s.overlay(el, { street }) puts a page of its own under the strip in place of the grid and panels (the reports:
//   simsreport.js), the street card `street` marked as open; s.overlay(null) or going to any card closes it.

import { NOT_SOLVED_HAND } from './rarespots.js';
import { h, clear, toast, kv, problemEl, icon, ICONS } from './ui.js';
import { CLASS_NAMES, bare, bb, pct, unitSuffix, cellView, cardText, heat, groupFolds, endText } from './simsmodel.js';
import { fitNumbersIn } from './gridnumber.js';

/** An EV in bb with two decimals and a real minus; a share 0..1 as a percent with one decimal. */
export const ev2 = (x) => (x == null || !Number.isFinite(x) ? '–' : `${x <= -0.005 ? '−' : ''}${Math.abs(x).toFixed(2)}${unitSuffix()}`);
/** EVs of a spot in another unit than big blinds: prizes have none ("12.40"). */
export const evText = (unit) => (unit === 'bb' ? ev2 : (x) => (x == null || !Number.isFinite(x) ? '–' : `${bare(ev2(x))}${unit}`));
export const pc1 = (x) => (x == null || !Number.isFinite(x) ? '–' : `${(x * 100).toFixed(1)}%`);

const VIEWS = [['ev', 'EV'], ['equity', 'Equity'], ['eqr', 'EQR'], ['strategy', 'Strategy']];
const store = {
  get(k, d) { try { const v = JSON.parse(localStorage.getItem(`theta.sims.${k}`)); return v ?? d; } catch { return d; } },
  set(k, v) { try { localStorage.setItem(`theta.sims.${k}`, JSON.stringify(v)); } catch { /* refused */ } },
};

/** A small segmented control in the redesign's look. */
export function seg(options, value, onPick, { label = '', cls = '' } = {}) {
  const el = h('div', { class: `sm-seg ${cls}`, role: 'group', 'aria-label': label });
  const draw = (v) => {
    clear(el, options.map(([id, text, tip]) => h('button', {
      type: 'button', class: id === v ? 'on' : '', 'aria-pressed': id === v ? 'true' : 'false', title: tip || null,
      onclick: () => { draw(id); onPick(id); },
    }, text)));
  };
  draw(value);
  return el;
}

/** A playing card in the four-colour deck: white text on the suit's colour. */
export function cardChip(id, cls = 'sm-card') {
  const c = cardText(id);
  return h('span', { class: cls, style: { background: c.color } }, c.t);
}

export function createSimScreen(adapter) {
  let line = []; // [{ path, node, token }]
  let cur = 0;
  let sel = null;
  let view = store.get('view', 'ev');
  // The numbers the adapter's solver has (`views`; all without it): another one chosen elsewhere falls back to EV.
  const views = VIEWS.filter((v) => !adapter.views || adapter.views.includes(v[0]));
  const shownView = () => (views.some((v) => v[0] === view) ? view : 'ev');
  let height = store.get('height', 'norm');
  let layout = store.get('layout', 'vert');
  let tab = 'hand';
  let busy = 0;
  let overlayEl = null;
  let overlayStreet = null;
  const cache = new Map();
  const openFolds = new Set();

  const stripEl = h('nav', { class: 'sm-strip', 'aria-label': 'Hand' });
  const previewEl = h('div', { class: 'sm-preview', 'aria-hidden': 'true', hidden: true });
  const belowEl = h('div', { class: 'sm-below' });
  const top = h('div', { class: 'sm-top' }, stripEl, previewEl, belowEl);
  const headEl = h('div', { class: 'sm-head' });
  const ctrlEl = h('div', { class: 'sm-ctrl' });
  const noteEl = h('div', { class: 'sm-spotnote', role: 'status', hidden: true });
  const gridEl = h('div', { class: 'sm-grid', role: 'group', 'aria-label': 'Strategy by hand' });
  const gridBox = h('div', { class: 'sm-gridbox' }, gridEl);
  const deckEl = h('div', { class: 'sm-deckpick', hidden: true });
  const mainEl = h('section', { class: 'sm-main', 'aria-label': 'Strategy' }, headEl, noteEl, ctrlEl, gridBox, deckEl);
  const tabsEl = h('div', { class: 'sm-tabs', role: 'tablist', 'aria-label': 'Detail' });
  const midEl = h('div', { class: 'sm-col sm-mid' });
  const sideEl = h('div', { class: 'sm-col sm-side' });
  const bodyEl = h('div', { class: 'sm-body' }, mainEl, tabsEl, midEl, sideEl);
  const actbar = h('nav', { class: 'sm-actbar', 'aria-label': 'Actions' });
  const el = h('div', { class: 'sm-page' }, top, bodyEl, actbar);

  // ---------- navigation ----------

  async function nodeAt(path) {
    if (!cache.has(path)) cache.set(path, adapter.node(path));
    try { return await cache.get(path); } catch (e) { cache.delete(path); throw e; }
  }

  /** Opens a node: the line from the root to it (the steps after it are kept when they continue it). */
  async function open(path = adapter.root()) {
    closeOverlay();
    const my = ++busy;
    const paths = adapter.prefixes(path);
    const nodes = await Promise.all(paths.map((p) => nodeAt(p)));
    if (my !== busy) return;
    const keep = line.length > paths.length && line[paths.length - 1]?.path === path ? line.slice(paths.length) : [];
    line = paths.map((p, i) => ({ path: p, node: nodes[i], token: i < paths.length - 1 ? adapter.stepOf(paths[i + 1]) : (keep.length ? adapter.stepOf(keep[0].path) : null) }));
    line.push(...keep);
    cur = paths.length - 1;
    draw();
  }
  /** Goes to card i of the line (a past or a later step already on the line). */
  function goTo(i) {
    if (i < 0 || i >= line.length) return;
    closeOverlay();
    cur = i;
    draw();
  }
  /** Plays an action (a token) at line step i: follows the line when it is the step already taken. */
  async function play(i, token) {
    const step = line[i];
    if (!step) return;
    if (step.token === token && line[i + 1]) { goTo(i + 1); return; }
    const path = adapter.child(step.path, token);
    const my = ++busy;
    try {
      const node = await nodeAt(path);
      if (my !== busy) return;
      closeOverlay();
      line = line.slice(0, i + 1);
      line[i] = { ...step, token };
      line.push({ path, node, token: null });
      cur = i + 1;
      draw();
    } catch (e) { toast(e, 'error'); }
  }
  const back = () => { if (cur > 0) goTo(cur - 1); };

  // ---------- the strip ----------

  function drawStrip() {
    const cards = groupFolds(adapter.strip(line, cur), openFolds);
    const bk = adapter.back?.() || api.back || { href: '#/', label: 'Sims', title: 'Back to your sims' };
    const backCard = h('a', { class: 'sm-back', href: bk.href, title: bk.title, 'aria-label': bk.title }, h('span', { 'aria-hidden': 'true', class: 'sm-back-i' }, '‹'), h('span', { class: 'sm-sub' }, bk.label));
    clear(belowEl, (adapter.below || api.below)?.() || null);
    const sp = adapter.spot();
    const spotCard = h('div', { class: 'sm-card sm-spot' },
      h('span', { class: 'sm-spot-t' }, sp.title),
      sp.sub ? h('span', { class: 'sm-sub' }, Array.isArray(sp.sub) ? kv(...sp.sub) : sp.sub) : null,
      sp.sub2 ? h('span', { class: 'sm-sub' }, sp.sub2) : null,
      h('span', { class: 'sm-spot-f' }, sp.tagEl || h('span', { class: 'sm-tag', title: sp.tagTip || '' }, sp.tag), sp.stop ? h('span', { class: `sm-tag sm-tag-s sm-stop sm-stop-${sp.stop.kind}`, title: sp.stop.tip }, sp.stop.label) : null, sp.bunching ? h('span', { class: 'sm-tag sm-tag-s', title: sp.bunching.tip }, sp.bunching.label) : null, h('button', { type: 'button', class: 'sm-sub sm-linkbtn', title: 'Edit the spot and solve again', onclick: () => adapter.edit() }, 'Change'), adapter.save ? h('button', { type: 'button', class: 'sm-sub sm-linkbtn', title: 'Save the solved spot as a file (⌘S)', onclick: () => adapter.save() }, 'Save') : null, sp.used ? h('button', { type: 'button', class: 'sm-sub sm-linkbtn', title: 'Accuracy, payouts, bunching, device, storage', onclick: sp.used }, 'Solved with') : null));
    const out = [backCard, spotCard];
    for (const c of cards) out.push(stripCard(c));
    clear(stripEl, out);
    requestAnimationFrame(scrollToCur);
  }
  /** The current card in view: the strip scrolls sideways to it. */
  function scrollToCur() {
    {
      const c = stripEl.querySelector('.sm-cur');
      if (!c) return;
      const left = c.offsetLeft - stripEl.offsetLeft;
      const right = left + c.offsetWidth;
      if (right > stripEl.scrollLeft + stripEl.clientWidth) stripEl.scrollLeft = right - stripEl.clientWidth + 8;
      else if (left < stripEl.scrollLeft) stripEl.scrollLeft = Math.max(0, left - 8);
    }
  }

  function stripCard(c) {
    const cls = `sm-card sm-${c.kind} sm-${c.status}${c.status === 'cur' ? ' sm-cur' : ''}${overlayEl && c.kind === 'street' && c.street === overlayStreet ? ' sm-open' : ''}`;
    if (c.kind === 'street') {
      const go = c.index != null && line[c.index] ? () => goTo(c.index) : null;
      return h('div', { class: cls },
        h('button', { type: 'button', class: 'sm-card-h', title: go ? `Go to the ${c.street.toLowerCase()}` : '', onclick: go || (() => {}) },
          h('span', { class: 'sm-street' }, c.street), h('span', { class: 'sm-pot' }, c.pot != null ? bb(c.pot) : '')),
        h('div', { class: 'sm-cards' }, c.cards.map((id) => cardChip(id)), c.empty ? h('span', { class: 'sm-card-empty', title: 'Pick the card' }) : null),
        (adapter.streetTools?.(c) || []).map((t) => h('button', { type: 'button', class: 'sm-tool', 'aria-disabled': t.off ? 'true' : null, title: t.off || t.title || '', onclick: t.off ? () => toast(t.off) : t.run }, t.label)));
    }
    if (c.kind === 'end') return h('div', { class: cls }, h('span', { class: 'sm-street' }, 'HAND OVER'), h('span', { class: 'sm-pot' }, c.text));
    if (c.kind === 'folds') {
      return h('div', { class: cls },
        h('button', { type: 'button', class: 'sm-card-h', title: `Show ${c.from}–${c.to} one by one`, 'aria-label': `${c.from} to ${c.to} fold: show each seat`, onclick: () => { openFolds.add(c.index); drawStrip(); } },
          h('span', { class: 'sm-pos' }, `${c.from}–${c.to}`)),
        h('span', { class: 'sm-act sm-chosen', title: `All ${c.count} fold at ${pct(c.freq)}` }, h('span', { class: 'sm-sw', style: { background: '#6DA2C0' }, 'aria-hidden': 'true' }), h('span', { class: 'sm-act-t' }, `Fold ×${c.count}`), h('b', null, pct(c.freq))));
    }
    if (c.kind === 'next') return h('div', { class: cls }, h('span', { class: 'sm-street' }, c.text || ''), h('span', { class: 'sm-card-empty' }));
    const isCur = c.status === 'cur';
    const acts = c.acts.length ? c.acts.map((a) => {
      const b = h('button', {
        type: 'button', class: `sm-act${a.chosen && !isCur ? ' sm-chosen' : ''}${isCur ? ' sm-play' : ''}${!a.freq ? ' sm-zero' : ''}`,
        title: isCur ? `Play ${a.label} (at ${pct(a.freq)} frequency)` : a.chosen ? 'Follow the line' : `Take ${a.label} here instead`,
      }, h('span', { class: 'sm-sw', style: { background: a.color }, 'aria-hidden': 'true' }), h('span', { class: 'sm-act-t' }, a.label), h('b', null, pct(a.freq)));
      b.addEventListener('click', (e) => { e.stopPropagation(); play(c.index, a.token); });
      return b;
    }) : [h('span', { class: 'sm-act sm-chosen' }, h('span', { class: 'sm-sw', style: { background: '#D0D0D0' } }), 'to act')];
    const card = h('div', { class: cls },
      h('button', { type: 'button', class: 'sm-card-h', title: `Open ${c.pos}'s decision`, onclick: () => goTo(c.index) },
        h('span', { class: 'sm-pos' }, c.pos), c.locked ? h('span', { class: 'sm-locked', title: 'Nodelocked: not the solved strategy' }, icon(ICONS.lock, 11)) : null, h('span', { class: 'sm-stack' }, bb(c.stack))),
      c.name ? h('span', { class: 'sm-name' }, c.name) : null,
      acts,
      isCur ? h('div', { class: 'sm-tools' }, (adapter.cardTools?.(line[c.index]?.node) || []).map((t) => h('button', { type: 'button', class: 'sm-tool', 'aria-disabled': t.off ? 'true' : null, title: t.off || t.title || '', onclick: t.off ? () => toast(t.off) : t.run }, t.label))) : null);
    if (!isCur && line[c.index]?.node?.cells) {
      card.addEventListener('mouseenter', () => showPreview(card, line[c.index].node));
      card.addEventListener('mouseleave', () => { previewEl.hidden = true; });
    }
    return card;
  }

  function showPreview(card, n) {
    const acts = n.actions || [];
    const cells = CLASS_NAMES.map((cls) => {
      const v = cellView(n.cells[cls], acts, {});
      return h('span', { class: `sm-pv-cell${v.unsolved ? ' sm-unsolved' : ''}` }, v.parts.map((p) => h('span', { style: { flex: `0 0 ${p.flex}%`, background: p.color } })));
    });
    clear(previewEl,
      h('div', { class: 'sm-pv-h' }, h('b', null, `${n.actor}, ${n.street}`), h('span', null, bb(n.behind?.[n.actorKey]))),
      h('div', { class: 'sm-mix sm-mix-s' }, acts.filter((a) => a.freq > 0).map((a) => h('span', { style: { flex: `0 0 ${a.freq * 100}%`, background: a.color } }))),
      h('div', { class: 'sm-pv-grid' }, cells),
      h('div', { class: 'sm-legend' }, acts.filter((a) => a.freq > 0).map((a) => h('span', null, h('span', { class: 'sm-sw', style: { background: a.color } }), `${a.label} `, h('b', null, pct(a.freq))))));
    const t = top.getBoundingClientRect();
    const r = card.getBoundingClientRect();
    previewEl.style.left = `${Math.max(0, Math.min(r.left - t.left, t.width - 224))}px`;
    previewEl.hidden = false;
  }

  // ---------- the grid ----------

  const step = () => line[cur];
  const node = () => step()?.node;

  function defaultSel(n) {
    if (sel && n.cells?.[sel]) return sel;
    // The class with the most combos in range: a hand the range plays.
    let best = null;
    for (const c of Object.values(n.cells || {})) if (!best || c.combos > best.combos) best = c;
    return best?.cls || sel;
  }

  function drawHead(n) {
    // What the page says of the decision itself (adapter.note: a node, or nothing).
    const note = adapter.note?.(n) || null;
    clear(noteEl, note);
    noteEl.hidden = !note;
    if (n.type !== 'decision') { clear(headEl); clear(ctrlEl); return; }
    const acts = n.actions;
    clear(headEl,
      h('div', { class: 'sm-head-l' },
        h('div', { class: 'sm-head-r1' }, h('span', null, 'Pot ', h('b', { class: 'sm-big' }, bb(n.pot))), n.spr != null ? h('span', { title: `${n.street === 'flop' ? 'Flop' : n.street === 'turn' ? 'Turn' : 'River'} SPR: effective stack ÷ the pot when the street started` }, 'SPR ', h('b', null, (Math.round(n.spr * 10) / 10).toString())) : null),
        h('span', { class: 'sm-stacks', title: 'Chips behind each player still in' }, kv(n.stacks.map(([p, s]) => [p, bb(s)])))),
      h('div', { class: 'sm-head-m' },
        h('div', { class: 'sm-mix', role: 'img', 'aria-label': `${n.actor}'s action mix` }, acts.filter((a) => a.freq > 0).map((a) => h('span', { style: { flex: `0 0 ${a.freq * 100}%`, background: a.color } }))),
        h('div', { class: 'sm-legend' }, acts.map((a) => h('span', { title: `${a.label} at ${pct(a.freq)} frequency` }, h('span', { class: 'sm-sw', style: { background: a.color } }), `${a.label} `, h('b', null, `(${pct(a.freq)})`))))));
    clear(ctrlEl,
      seg(views, shownView(), (v) => { view = v; store.set('view', v); drawGrid(); }, { label: 'Value in cells', cls: 'sm-desk' }),
      h('span', { class: 'sm-grow' }),
      seg([['norm', 'Normalized', 'Every cell full height'], ['range', 'Range height', 'Fill height: the share of the class still in range']], height, (v) => { height = v; store.set('height', v); drawGrid(); }, { label: 'Cell height' }),
      seg([['vert', 'Vertical', 'Each cell split by action'], ['horiz', 'Horizontal', 'One bar per exact combo']], layout, (v) => { layout = v; store.set('layout', v); drawGrid(); }, { label: 'Cell layout' }));
  }

  function drawGrid() {
    const n = node();
    if (!n || n.type !== 'decision') { clear(gridEl); return; }
    const acts = n.actions;
    const byClass = layout === 'horiz' ? groupHands(n.hands) : null;
    const showNum = view !== 'strategy' && !el.classList.contains('sm-phone');
    const evs = showNum && shownView() === 'ev';
    clear(gridEl, CLASS_NAMES.map((cls) => {
      const cell = n.cells[cls] || null;
      const v = cellView(cell, acts, { view: showNum ? shownView() : 'strategy', height, layout, combos: byClass?.get(cls) });
      const fill = v.bars.length
        ? h('span', { class: 'sm-fill sm-bars', style: { height: `${v.fill}%` } }, v.bars.map((bar) => h('span', { class: 'sm-bar' }, bar.map((p) => h('span', { style: { flex: `0 0 ${p.flex}%`, background: p.color } })))))
        : h('span', { class: 'sm-fill', style: { height: `${v.fill}%` } }, v.parts.map((p) => h('span', { style: { flex: `0 0 ${p.flex}%`, background: p.color } })));
      const b = h('button', {
        type: 'button', class: `sm-cell${v.inRange ? '' : ' sm-out'}${v.unsolved ? ' sm-unsolved' : ''}${cls === sel ? ' sm-sel' : ''}`,
        'aria-label': v.unsolved ? `${cls}: not solved` : cell ? `${cls}: ${acts.map((a) => `${a.label} ${pct(cell.strategy[a.index] || 0)}`).join(', ')}` : `${cls}: not in range`,
        'data-cls': cls,
        title: v.unsolved ? NOT_SOLVED_HAND : evs && cell?.ev != null ? `${cls}: EV ${bare(ev2(cell.ev))}` : null,
      }, fill, h('span', { class: 'sm-ink', style: { color: v.inRange ? v.ink : '#9A9A9A' } }, h('span', { class: 'sm-cname' }, cls), h('span', { class: 'sm-cnum', 'data-fit': evs && cell?.ev != null ? cell.ev : null }, v.num)));
      b.addEventListener('click', () => { sel = cls; tab = 'hand'; drawGridSel(); drawPanels(); });
      return b;
    }));
    fitGrid();
  }
  function drawGridSel() {
    for (const b of gridEl.children) b.classList.toggle('sm-sel', b.dataset.cls === sel);
  }
  function groupHands(hands = []) {
    const m = new Map();
    for (const x of hands) { if (!m.has(x.cls)) m.set(x.cls, []); m.get(x.cls).push(x); }
    return m;
  }

  /** The grid's side: as wide as its column allows and never past the window's bottom edge (no scrolling). */
  function fitGrid() {
    if (!el.isConnected) return;
    const phone = el.classList.contains('sm-phone');
    // a short landscape window (app.css, "short landscape windows": the grid beside the head) may go to 200px, the
    // hands' names only, rather than past the window's bottom
    const short = !phone && window.innerHeight <= 600 && el.clientWidth < 1100;
    const least = phone ? 240 : short ? 200 : 260;
    // The grid's side moves what is above it (the head wraps to the column's width), so measure again until it
    // holds (2026-12-19: a tablet turned from portrait to landscape kept a grid 40px past the window's bottom).
    for (let pass = 0; pass < 3; pass++) {
      const boxW = gridBox.clientWidth || mainEl.clientWidth - 28;
      const topY = gridBox.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop;
      const avail = el.clientHeight - topY - (phone ? 70 : 16) - (deckEl.hidden || short ? 0 : deckEl.offsetHeight);
      const s = `${Math.floor(Math.max(least, Math.min(boxW, avail, 760)))}px`;
      if (gridEl.style.width === s && gridEl.style.height === s) break;
      gridEl.style.width = s;
      gridEl.style.height = s;
    }
    gridEl.classList.toggle('sm-tiny', parseFloat(gridEl.style.width) < 300);
    fitNumbersIn(el);
  }

  // ---------- a chance node: pick the card ----------

  function drawDeck(n) {
    if (n.type === 'decision') { deckEl.hidden = true; clear(deckEl); return; }
    if (n.type !== 'chance') {
      deckEl.hidden = false;
      clear(deckEl,
        h('h2', null, endText(line, cur)),
        h('p', { class: 'sm-note' }, n.end === 'flop' ? 'The flop comes next: "Study the flop" on its card solves it with these ranges.' : 'The hand ends here.'),
        h('div', null, h('button', { type: 'button', class: 'sm-tool', onclick: back }, 'One step back')));
      return;
    }
    const can = new Set(n.cards || []);
    const RK = 'AKQJT98765432';
    const nextName = n.board.length === 3 ? 'turn' : 'river';
    deckEl.hidden = false;
    clear(deckEl,
      h('div', { class: 'sm-deck-h' }, h('b', null, `Pick the ${nextName}`), h('span', null, n.board.map((c) => cardText(c).t).join(' '))),
      h('div', { class: 'sm-deck' }, ['s', 'h', 'd', 'c'].flatMap((s) => [...RK].map((r) => {
        const id = r + s;
        const ok = can.has(id);
        const c = cardText(id);
        const b = h('button', { type: 'button', class: 'sm-deck-c', disabled: !ok, style: ok ? { background: c.color } : null, 'aria-label': ok ? `${nextName} ${c.t}` : `${c.t} is not in the deck` }, c.t);
        if (ok) b.addEventListener('click', () => play(cur, id));
        return b;
      }))));
  }

  // ---------- panels ----------

  function drawPanels() {
    const n = node();
    if (!n) return;
    if (n.type === 'decision') sel = defaultSel(n);
    const ctx = { node: n, sel, cell: n.cells?.[sel] || null, setSel: (c) => { sel = c; drawGridSel(); drawPanels(); }, line, cur, screen: api, open, play, step: step() };
    const panels = (adapter.panels || []).filter((p) => !p.when || p.when(n));
    clear(tabsEl, panels.map((p) => h('button', { type: 'button', role: 'tab', 'aria-selected': p.id === tab ? 'true' : 'false', class: p.id === tab ? 'on' : '', onclick: () => { tab = p.id; drawPanels(); } }, p.tab || p.title)));
    tabsEl.style.setProperty('--n', String(panels.length || 1));
    if (!panels.some((p) => p.id === tab)) tab = panels[0]?.id || 'hand';
    clear(midEl); clear(sideEl);
    for (const p of panels) {
      let body;
      try { body = p.draw(ctx); } catch (e) { console.error(e); body = problemEl(e, { small: true }); }
      if (!body) continue;
      const sec = h('section', { class: `sm-panel sm-p-${p.id}${p.id === tab ? ' sm-tab-on' : ''}`, 'aria-label': p.title }, body);
      (p.column === 'mid' ? midEl : sideEl).append(sec);
    }
    midEl.hidden = !midEl.childElementCount;
    fitNumbersIn(sideEl);
    fitNumbersIn(midEl);
  }

  // ---------- phone: the action bar ----------

  function drawActbar(n) {
    const i = cur;
    clear(actbar, n?.type === 'decision' ? n.actions.map((a) => h('button', { type: 'button', title: `Play ${a.label}`, onclick: () => play(i, a.token) },
      h('span', { class: 'sm-ab-sw', style: { background: a.color } }), h('span', { class: 'sm-ab-t' }, h('span', null, a.label), h('span', { class: 'sm-ab-p' }, `(${pct(a.freq)})`)))) : null);
  }

  function draw() {
    const n = node();
    drawStrip();
    if (!n) return;
    drawHead(n);
    drawDeck(n);
    gridBox.hidden = n.type !== 'decision';
    ctrlEl.hidden = n.type !== 'decision';
    if (n.type === 'decision') sel = defaultSel(n);
    drawGrid();
    drawPanels();
    drawActbar(n);
    adapter.onNode?.(n, step());
  }

  // ---------- a page under the strip (a report) ----------

  /** Shows `x` under the strip instead of the grid and the panels (null: back to them). */
  function overlay(x, { street = null } = {}) {
    if (overlayEl && overlayEl !== x) overlayEl.remove();
    overlayEl = x || null;
    overlayStreet = x ? street : null;
    bodyEl.hidden = !!x;
    actbar.hidden = !!x;
    el.classList.toggle('sm-overlaid', !!x);
    if (x && x.parentNode !== el) top.after(x);
    if (line.length) drawStrip();
    if (!x) requestAnimationFrame(fitGrid);
  }
  function closeOverlay() {
    if (!overlayEl) return;
    overlay(null);
    adapter.onOverlayClose?.();
  }

  // ---------- size: phone layout, the grid's side ----------

  const ro = typeof ResizeObserver === 'function' ? new ResizeObserver(() => {
    const phone = el.clientWidth > 0 && el.clientWidth <= 640;
    if (phone !== el.classList.contains('sm-phone')) { el.classList.toggle('sm-phone', phone); drawGrid(); }
    el.classList.toggle('sm-narrow', el.clientWidth > 640 && el.clientWidth < 1100);
    fitGrid();
    scrollToCur();
  }) : null;
  ro?.observe(el);
  // what sits above the grid (the strip, the head) changing height moves the grid: fit it again
  const roTop = typeof ResizeObserver === 'function' ? new ResizeObserver(() => fitGrid()) : null;
  roTop?.observe(headEl);
  roTop?.observe(top);

  function onKey(e) {
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT')) return false;
    if (e.metaKey || e.ctrlKey || e.altKey) return false;
    if (overlayEl) {
      if (e.key === 'Escape') { closeOverlay(); return true; }
      return false;
    }
    const n = node();
    if (e.key === 'Backspace') { back(); return true; }
    if (e.key === 'Home') { goTo(0); return true; }
    if (e.key === 'ArrowLeft' && !e.shiftKey && cur > 0) { goTo(cur - 1); return true; }
    if (e.key === 'ArrowRight' && !e.shiftKey && cur < line.length - 1) { goTo(cur + 1); return true; }
    if (/^[1-9]$/.test(e.key) && n?.type === 'decision') {
      const a = n.actions[Number(e.key) - 1];
      if (a) { play(cur, a.token); return true; }
    }
    return false;
  }

  const api = {
    el, open, play, goTo, back, onKey, overlay,
    get overlaid() { return overlayEl; },
    get line() { return line; }, get cur() { return cur; }, get sel() { return sel; }, get node() { return node(); },
    refresh: () => draw(), fit: fitGrid,
    clearCache: () => cache.clear(),
    dispose: () => { ro?.disconnect(); roTop?.disconnect(); },
    heat,
  };
  return api;
}

/** The hand panel: the class's mix, each action's frequency and EV, EV / EQ / EQR, and every combo. */
/** The selected hand: its mix, EV and equity, each combo. `ev` writes an EV (evText); `equity` / `actionEv`: the solver gives them. */
export function handPanel(c, { evLabel = 'EV', evTip = null, ev = ev2, equity = true, actionEv = true } = {}) {
  const n = c.node;
  if (n.type !== 'decision') return null;
  const cls = c.sel;
  const cell = c.cell;
  const head = h('div', { class: 'sm-hand-h' }, h('h2', null, cls || '–'), h('span', null, cell ? `${trimN(cell.combos)} combo${cell.combos === 1 ? '' : 's'}` : ''));
  if (!cell) return h('div', null, head, h('p', { class: 'sm-note' }, `Not in ${n.actor}'s range here.`));
  if (cell.unsolved) return h('div', null, head, h('p', { class: 'sm-note' }, `${NOT_SOLVED_HAND}.`));
  const acts = n.actions;
  const best = Math.max(...acts.map((a) => (cell.strategy[a.index] > 0 ? cell.actionEv[a.index] ?? -Infinity : -Infinity)));
  const eqrOk = cell.eqr != null && cell.equity > 0;
  const combos = (n.hands || []).filter((x) => x.cls === cls).sort((a, b) => (b.ev ?? 0) - (a.ev ?? 0));
  return h('div', null, head,
    h('div', { class: 'sm-mix sm-mix-l', 'aria-hidden': 'true' }, acts.map((a) => ({ a, f: cell.strategy[a.index] || 0 })).filter((x) => x.f > 0).map((x) => h('span', { style: { flex: `0 0 ${x.f * 100}%`, background: x.a.color } }))),
    h('table', { class: 'sm-tbl sm-handtbl' },
      h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', null, 'Frequency'), actionEv ? h('th', { title: evTip }, evLabel) : null)),
      h('tbody', null, acts.map((a) => {
        const f = cell.strategy[a.index] || 0;
        const e = cell.actionEv[a.index];
        return h('tr', { class: f > 0 ? '' : 'sm-zero' }, h('td', null, h('i', { class: 'sm-dot', style: { background: a.color } }), a.label), h('td', null, pct(f)), actionEv ? h('td', { class: f > 0 && e === best ? 'sm-best' : '', 'data-num': e, 'data-unit': ev(0).replace('0.00', '') }, ev(e)) : null);
      }))),
    h('div', { class: 'sm-tiles' },
      h('div', { title: evTip }, h('span', null, evLabel), h('b', null, ev(cell.ev))),
      equity ? h('div', null, h('span', null, 'EQ'), h('b', null, pc1(cell.equity))) : null,
      eqrOk ? h('div', { title: 'EV ÷ (EQ × pot)' }, h('span', null, 'EQR'), h('b', null, pc1(cell.eqr))) : null),
    combos.length ? h('section', { class: 'sm-combos', 'aria-label': 'Each combo' },
      h('div', { class: 'sm-ph' }, h('h3', null, 'Each combo'), h('span', { class: 'sm-psub' }, 'Frequency, EV')),
      h('div', { class: 'sm-ctab', style: { '--n': String(acts.length) } },
        h('span'), acts.map((a) => h('span', { class: 'sm-ct-h' }, h('i', { class: 'sm-dot', style: { background: a.color } }), a.short || a.label)),
        combos.map((x) => {
          const bestX = Math.max(...acts.map((a) => (x.strategy[a.index] > 0 ? x.actionEv[a.index] ?? -Infinity : -Infinity)));
          return [h('span', { class: 'sm-ct-c', title: `${x.combo}: EV ${ev(x.ev)}` }, h('span', { class: 'sm-ct-cards' }, [x.combo.slice(0, 2), x.combo.slice(2, 4)].map((id) => { const t = cardText(id); return h('span', { style: { color: t.color } }, t.t); })), h('span', { class: 'sm-ct-ev', 'data-fit': x.ev, 'data-unit': ev(0).replace('0.00', '') }, ev(x.ev))),
            acts.map((a) => {
              const f = x.strategy[a.index] || 0;
              const e = x.actionEv[a.index];
              return h('span', { class: 'sm-ct-v', style: { background: f > 0 ? `${a.color}${Math.round(40 + 120 * f).toString(16).padStart(2, '0')}` : '#F6F6F6' }, title: `${x.combo} ${a.label}: at ${pct(f)} frequency${e == null ? '' : `, EV ${ev(e)}`}` },
                h('span', null, pct(f, 0)), actionEv ? h('span', { class: f > 0 && e === bestX ? 'sm-best' : '', 'data-fit': e }, e == null ? '–' : (Math.round(e * 100) / 100).toFixed(2)) : null);
            })];
        }))) : null);
}

function trimN(x) { return String(Math.round(x * 100) / 100); }
