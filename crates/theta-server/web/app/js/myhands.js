// theta app: My hands (operation my_hands, as a job). Drop or paste hand histories; the hero's
// decisions are checked against theta's solves: preflop push / call decisions of short stacks
// against push/fold Nash (ICM with payouts), heads-up postflop decisions against exact flop solves
// (the solve cache keeps them). Left: the file and the settings. Middle: Mistakes (worst first, bb
// cost), Leaks (by street, spot, line, hand, position), You vs the solve (stats on the same
// decisions), Trend (loss by day). Right: the hand replay (← → step, N next mistake, Open in
// Postflop for a postflop decision, Solve in Preflop for a preflop one). Several files at once, from
// this computer or the theta folder.
//
// Ideas from GTOpen's My Hands (github.com/MatthewPDingle/GTOpen, Apache-2.0); reimplemented. From
// GTOpen 1.46.0-1.49.0 (results/gtopen3_2026-12-17): a hand read twice is kept once; an opened hand
// replays from the deal with the players still in it standing out and ends with how the hand ended;
// WHY at each postflop decision; Open in Postflop fills the bet sizing with the hand's sizes and
// common ones, as wide as memory allows; the Played text takes the action's colour; the opened
// hand's rows are outlined all the way round. From GTOpen 1.52-1.54 (results/gtopen_port_2026-12-20): WHY
// against every other choice at a decision, folds included, best first (`whys`; a call against the fold in
// the call's own words), and ODDS (`odds`: pot odds, equity, the call's EQR, call minus fold, MDF, the folds a
// bluff needs), computed by my_hands from the solve; the page only draws them.

import { pageAdvanced } from './pageadvanced.js';
import { MY_HANDS_SETTINGS } from './pagesettings.js';
import { h, clear, fmt, field, num, segmented, button, progressBar, runJob, store, toast, handoff, kv } from './ui.js';
import { cardsText } from './rangeviewer.js';
import { run, fs as files } from './api.js';
import { pickServerFile } from './filebrowser.js';
import { spotHandoff } from './importer.js';
import { POSITIONS, spotForm, solveSpotFields } from './postflopform.js';
import { REASONS, COSTS } from './exploit.js';

/** A call explained against the fold: the call's parts in its own words (GTOpen 1.52.0's). */
const CALL_WORDS = {
  value: { label: 'Ahead', tip: 'Hands you beat now: the call wins against them' },
  draw: { label: 'Catches up', tip: 'Hands ahead of you now that the call still gains against by the river' },
  pays: { label: 'Loses', tip: 'Hands ahead of you that stay ahead: the call pays them' },
  bloat: { label: 'Loses later', tip: 'Hands you beat now that win by the river' },
  split: { label: 'Chops', tip: 'The same hand: the call splits the pot with it' },
};

/** Tooltips of the ODDS rows: the definitions (formulas in docs/reference/my_hands_odds.md). */
const ODDS_TIPS = {
  odds: 'Pot odds: the call ÷ (the pot + the call), the share of the pot with your call in it that the call has to win back',
  eq: 'Equity: how often your two cards win against the range that bets here, the rest of the board dealt with no more betting; a tie counts half',
  eqr: 'Call EQR: the share of your equity the call turns into chips, by the solve\'s play from here on: (EV call − EV fold + call) ÷ ((pot + call) × equity). 100% after a river or all-in call (no rake)',
  net: 'Call − fold: EV of the call minus EV of the fold for your hand; equals (what the call gets − pot odds) × (pot + call)',
  mdf: 'Minimum defence frequency: pot before the bet ÷ (that pot + the bet), the share of your range that has to continue so that a bet with any two cards does not profit; beside it, the share the solve continues with',
  bluff: 'Folds a bluff needs: the bet ÷ (the bet + the pot), to break even with no chance when called (a draw needs fewer); beside it, how often the solve\'s other player folds to it against your two cards',
};

/** The kind of an action's text, for its colour: fold, check or call, bet or raise, all-in. */
function actionKind(text) {
  const t = String(text || '').toLowerCase();
  if (/all-?in|push|jam/.test(t)) return 'allin';
  if (/^(bet|raise|open)/.test(t)) return 'raise';
  if (/^(check|call|limp)/.test(t)) return 'call';
  if (/^fold/.test(t)) return 'fold';
  return '';
}

/** What the hero played, in the action's colour (the colours of the charts, darkened for text). */
function played(text) {
  const k = actionKind(text);
  return h('span', { class: k ? `mh-act mh-act-${k}` : null }, text || '');
}

export function myHandsPage() {
  const pref = { payouts: '', maxPush: 15, postflop: true, postflopIcm: true, maxPost: 12, ...store.get('myhands.settings', {}) };
  const save = () => store.set('myhands.settings', pref);
  pref.more ??= {};
  const adv = pageAdvanced({ id: 'myhands', settings: MY_HANDS_SETTINGS, more: pref.more, form: () => ({ postflop: pref.postflop }), save });
  let textValue = '';
  let fileName = '';
  let result = null;
  let job = null;
  let tab = store.get('myhands.tab', 'mistakes');
  let leakBy = 'spot';
  let sel = null; // replay index
  let step = 0; // replay action step

  // ---------- left: file and settings ----------
  const drop = h('label', { class: 'mh-drop', tabindex: 0 }, h('b', null, 'Drop hand-history files'), h('span', { class: 'small muted' }, 'or click to choose them (several at once); most sites are read'));
  const input = h('input', { type: 'file', accept: '.txt,.xml,.log', hidden: true, multiple: true });
  drop.append(input);
  const fileInfo = h('p', { class: 'small muted' });
  const paste = h('textarea', { class: 'mono', rows: 4, placeholder: 'or paste hands here', spellcheck: 'false' });
  paste.addEventListener('input', () => { textValue = paste.value; fileName = ''; nashById = null; fileInfo.textContent = textValue ? 'Pasted text' : ''; });
  let nashById = null; // import_hands of the same text, for Solve in Preflop
  async function readFiles(list) {
    const fl = [...(list || [])];
    if (!fl.length) return;
    const texts = await Promise.all(fl.map((f) => f.text()));
    textValue = texts.join('\n\n\n');
    fileName = fl.map((f) => f.name).join(', ');
    nashById = null;
    const kb = fl.reduce((a, f) => a + (f.size || 0), 0) / 1024;
    fileInfo.textContent = `${fl.length === 1 ? fl[0].name : `${fl.length} files`}, ${fmt.num(kb, 0)} KB`;
    fileInfo.title = fileName;
  }
  async function readServerFiles() {
    const paths = await pickServerFile({ title: 'Hand histories in the theta folder', exts: ['txt', 'xml', 'log'], multiple: true });
    if (!paths?.length) return;
    try {
      const texts = await Promise.all(paths.map((p) => files.readText(p)));
      textValue = texts.join('\n\n\n');
      fileName = paths.map((p) => p.split(/[\\/]/).pop()).join(', ');
      nashById = null;
      fileInfo.textContent = paths.length === 1 ? fileName : `${paths.length} files from the theta folder`;
      fileInfo.title = fileName;
    } catch (e) { toast(e.message, 'error'); }
  }
  input.addEventListener('change', () => readFiles(input.files));
  drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
  drop.addEventListener('dragleave', () => drop.classList.remove('over'));
  drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); readFiles(e.dataTransfer?.files); });
  const pb = progressBar();
  pb.el.hidden = true;
  const err = h('p', { class: 'err', hidden: true });
  const runBtn = button('Review', () => review(), { kind: 'primary' });
  const stopBtn = button('Stop', () => job?.cancel(), {});
  stopBtn.hidden = true;
  const postBox = h('input', { type: 'checkbox', checked: pref.postflop });
  postBox.addEventListener('change', () => { pref.postflop = postBox.checked; save(); adv.refresh(); });
  // With payouts the server grades postflop under ICM (my_hands postflop_icm, on by default); off: chip EV.
  const icmBox = h('input', { type: 'checkbox', checked: pref.postflopIcm !== false });
  icmBox.addEventListener('change', () => { pref.postflopIcm = icmBox.checked; save(); });
  const left = h('aside', { class: 'pane pane-l', 'aria-label': 'Hand histories' },
    h('div', { class: 'pane-head' }, h('h2', null, 'My hands')),
    h('div', { class: 'pane-body' },
      h('div', { class: 'sec' }, drop, h('div', { class: 'row' }, button('Theta folder…', () => readServerFiles(), { kind: 'sm', title: 'Hand histories already in the theta folder (several at once)' })), fileInfo, paste),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Check against'),
        field('Payouts (ICM), 1st first', h('input', { type: 'text', class: 'mono', value: pref.payouts, placeholder: 'empty: chip EV', oninput: (e) => { pref.payouts = e.target.value; save(); } })),
        h('div', { class: 'grid2' }, field('Push/fold up to (bb)', num(pref.maxPush, { min: 1, step: 1, onInput: (v) => { pref.maxPush = v; save(); } })), field('Postflop spots', num(pref.maxPost, { min: 0, step: 1, onInput: (v) => { pref.maxPost = v; save(); } }))),
        h('label', { class: 'chk small' }, postBox, ' Solve heads-up flops (exact; cached)'),
        h('label', { class: 'chk small', title: 'With payouts, each flop is solved under ICM with the hand\'s stacks, and postflop losses are prize money (shown in big blinds at what the pot is worth). Off: postflop in chip EV.' }, icmBox, ' Postflop under ICM (with payouts)'),
        h('p', { class: 'small faint' }, 'Preflop: push, call and overcall decisions of short stacks against push/fold Nash. Postflop: heads-up pots, each flop solved with a small tree; the ranges are assumed from the preflop line (top shares by position), not solved.'))),
    h('div', { class: 'solve-bar' }, err, pb.el, h('div', { class: 'row' }, runBtn, stopBtn)));
  left.querySelector('.pane-body').append(h('div', { class: 'sec' }, adv.el));

  async function review() {
    if (job) return;
    if (!textValue.trim()) { toast('Drop or paste hand histories first.'); return; }
    err.hidden = true;
    const payouts = String(pref.payouts).split(/[,\s]+/).filter(Boolean).map(Number).filter((x) => x >= 0);
    const args = { text: textValue, max_push_bb: Number(pref.maxPush) || 15, postflop: !!pref.postflop, max_postflop: Math.round(pref.maxPost) || 0 };
    if (payouts.length > 1) {
      args.payouts = payouts;
      if (pref.postflopIcm === false) args.postflop_icm = false;
    }
    try { adv.send(args); } catch (e) { err.textContent = e.message; err.hidden = false; return; }
    runBtn.disabled = true; stopBtn.hidden = false; pb.el.hidden = false;
    pb.set(null, 'Reading the hands and solving…');
    job = runJob('my_hands', args, (p) => pb.set(p.fraction ?? null, p.status || 'Solving…'));
    try {
      result = await job.promise;
      // For Practice: this review, in this session and in the theta work folder (practice.js).
      import('./practice.js').then((m) => m.keepReview(result)).catch(() => {});
      sel = null;
      store.set('myhands.last', fileName);
      draw();
      if (result.duplicates) fileInfo.textContent = `${fileInfo.textContent ? `${fileInfo.textContent}, ` : ''}${result.duplicates} repeated hand${result.duplicates === 1 ? '' : 's'} skipped`;
      toast(`${result.hands} hands${result.duplicates ? ` (${result.duplicates} repeats skipped)` : ''}, ${result.graded} decisions graded, ${fmt.num(result.loss_bb, 2)} bb lost`);
    } catch (e) { err.textContent = e.message; err.hidden = false; } finally {
      job = null; runBtn.disabled = false; stopBtn.hidden = true; pb.el.hidden = true;
    }
  }

  // ---------- middle: mistakes, leaks, stats, trend ----------
  const centerBody = h('div', { class: 'center-body' });
  const center = h('section', { class: 'center', 'aria-label': 'Review' }, centerBody);
  const sideBody = h('div', { class: 'pane-body' });
  const side = h('aside', { class: 'pane pane-r', 'aria-label': 'Replay' }, h('div', { class: 'pane-head' }, h('h2', null, 'Replay'), h('span', { class: 'small faint' }, '← → step, N next mistake')), sideBody);
  const el = h('div', { class: 'study' }, left, center, side);

  function draw() {
    if (!result) {
      clear(centerBody, h('div', { class: 'empty' }, h('h2', null, 'Check your decisions against theta'),
        h('ol', null, h('li', null, 'Drop a hand-history file (PokerStars, GG, Winamax, iPoker and more) or paste hands.'),
          h('li', null, 'Review: short-stack push and call decisions against push/fold Nash; heads-up postflop decisions against exact flop solves.'),
          h('li', null, 'Read the mistakes worst first, the leaks they add up to, and replay each hand.'))));
      clear(sideBody, h('p', { class: 'small muted' }, 'Pick a hand to replay it.'));
      return;
    }
    const head = h('div', { class: 'mh-head' },
      h('dl', { class: 'kv' },
        h('dt', null, 'Hands'), h('dd', null, String(result.hands)),
        h('dt', null, 'Decisions graded'), h('dd', null, `${result.graded} (${result.postflop_solved} postflop spots solved)`),
        h('dt', null, 'Lost to mistakes'), h('dd', null, `${fmt.num(result.loss_bb, 2)} bb (${fmt.num(result.loss_per_100, 2)} bb / 100 hands)`)),
      segmented([['mistakes', 'Mistakes'], ['leaks', 'Leaks'], ['stats', 'You vs the solve'], ['trend', 'Trend']], tab, (v) => { tab = v; store.set('myhands.tab', v); draw(); }, { label: 'View', small: true }),
      button('Practice', () => { location.hash = '#/practice'; }, { kind: 'sm', title: 'Play these decisions again, your leaks first (X)' }));
    let body;
    if (tab === 'leaks') body = leaks();
    else if (tab === 'stats') body = stats();
    else if (tab === 'trend') body = trend();
    else body = mistakes();
    clear(centerBody, h('div', { class: 'sec' }, head), body, (result.notes || []).length ? h('details', { class: 'small muted' }, h('summary', null, `${result.notes.length} notes`), result.notes.map((n) => h('div', null, n))) : null);
    drawReplay();
  }

  function mistakes() {
    const list = result.mistakes || [];
    if (!list.length) return h('p', { class: 'small muted' }, 'No mistake found in the graded decisions.');
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, `Mistakes, worst first (${list.length})`),
      h('div', { style: { overflow: 'auto', maxHeight: '560px' } }, h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Hand'), h('th', null, 'Street'), h('th', null, 'Spot'), h('th', null, 'Cards'), h('th', null, 'Played'), h('th', null, 'theta'), h('th', { class: 'num' }, 'Cost (bb)'))),
        h('tbody', null, list.map((m) => {
          const opened = sel != null && result.replays[sel]?.hand === m.hand;
          const tr = h('tr', { class: `st-row${opened ? ' mh-open' : ''}`, tabindex: 0, title: 'Replay this hand', 'data-hand': m.hand },
            h('td', { class: 'small' }, `${m.hand}`, h('div', { class: 'faint' }, m.date || '')),
            h('td', null, m.street), h('td', null, m.spot, m.line ? h('div', { class: 'small faint' }, m.line) : null),
            h('td', null, m.cards ? cardsText(m.cards) : ''), h('td', null, played(m.played || m.action)), h('td', null, m.best),
            h('td', { class: 'num' }, fmt.num(m.loss_bb, 2)));
          const open = () => { sel = result.replays.findIndex((r) => r.hand === m.hand); step = 0; markOpened(); drawReplay(); };
          tr.addEventListener('click', open);
          tr.addEventListener('keydown', (e) => { if (e.key === 'Enter') open(); });
          return tr;
        })))));
  }

  function leaks() {
    const rows = result.leaks?.[leakBy] || [];
    const max = Math.max(1e-9, ...rows.map((r) => r.loss_bb || 0));
    return h('div', { class: 'sec' },
      h('div', { class: 'sec-t' }, 'Leaks', segmented([['street', 'Street'], ['spot', 'Spot'], ['line', 'Line'], ['class', 'Hand'], ['position', 'Position']], leakBy, (v) => { leakBy = v; draw(); }, { label: 'Group by', small: true })),
      h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Group'), h('th', { class: 'num' }, 'Decisions'), h('th', { class: 'num' }, 'Mistakes'), h('th', { class: 'num' }, 'Lost (bb)'), h('th', { class: 'num' }, 'Per decision'), h('th', null, ''))),
        h('tbody', null, rows.map((r) => h('tr', null, h('td', null, r.key || '–'), h('td', { class: 'num' }, r.decisions), h('td', { class: 'num' }, r.mistakes), h('td', { class: 'num' }, fmt.num(r.loss_bb, 2)), h('td', { class: 'num' }, fmt.num(r.loss_per_decision, 3)),
          h('td', { style: { width: '30%' } }, h('span', { class: 'mh-bar', style: { width: `${((r.loss_bb || 0) / max) * 100}%` } })))))));
  }

  function stats() {
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'You vs the solve'),
      h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Stat'), h('th', { class: 'num' }, 'You'), h('th', { class: 'num' }, 'Hands'), h('th', { class: 'num' }, 'theta'), h('th', { class: 'num' }, 'Graded'))),
        h('tbody', null, (result.stats || []).map((s) => h('tr', null, h('td', null, s.stat), h('td', { class: 'num' }, fmt.pct1(s.you)), h('td', { class: 'num' }, s.chances), h('td', { class: 'num' }, s.solve == null ? '–' : fmt.pct1(s.solve)), h('td', { class: 'num' }, s.solve_chances ?? '–'))))),
      h('p', { class: 'small faint' }, 'theta\'s number is its frequency on the same graded decisions (with your cards); VPIP, PFR and 3-bet count every hand and are not graded preflop beyond push/fold.'));
  }

  function trend() {
    const t = result.trend || [];
    if (!t.length) return h('p', { class: 'small muted' }, 'No dates in these hands.');
    const W = 520; const H = 160; const L = 40; const B = 24;
    const vals = t.map((d) => d.loss_per_100 || 0);
    const hi = Math.max(0.01, ...vals);
    const bw = (W - L - 8) / t.length;
    const ns = 'http://www.w3.org/2000/svg';
    const s = document.createElementNS(ns, 'svg');
    s.setAttribute('viewBox', `0 0 ${W} ${H}`);
    s.setAttribute('class', 'mh-trend');
    s.setAttribute('role', 'img');
    s.setAttribute('aria-label', 'bb lost per 100 hands, by day');
    t.forEach((d, i) => {
      const hgt = ((d.loss_per_100 || 0) / hi) * (H - B - 10);
      const r = document.createElementNS(ns, 'rect');
      r.setAttribute('x', L + i * bw + 2); r.setAttribute('y', H - B - hgt); r.setAttribute('width', Math.max(2, bw - 4)); r.setAttribute('height', hgt);
      const ti = document.createElementNS(ns, 'title'); ti.textContent = `${d.day}: ${d.hands} hands, ${fmt.num(d.loss_bb, 2)} bb lost (${fmt.num(d.loss_per_100, 2)} / 100)`;
      r.append(ti);
      s.append(r);
      const tx = document.createElementNS(ns, 'text');
      tx.setAttribute('x', L + i * bw + bw / 2); tx.setAttribute('y', H - 8); tx.setAttribute('text-anchor', 'middle'); tx.textContent = d.day.slice(5);
      s.append(tx);
    });
    const ax = document.createElementNS(ns, 'text');
    ax.setAttribute('x', 2); ax.setAttribute('y', 12); ax.textContent = `${fmt.num(hi, 1)} bb/100`;
    s.append(ax);
    return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'bb lost per 100 hands, by day'), s);
  }

  // ---------- right: replay ----------
  /** The rows of the opened hand get the outline (all the way round), the others lose it. */
  function markOpened() {
    const hand = sel == null ? null : result?.replays?.[sel]?.hand;
    for (const tr of centerBody.querySelectorAll('tr[data-hand]')) tr.classList.toggle('mh-open', tr.dataset.hand === hand);
  }

  /** Who is still in the hand after the first `upTo` actions (folds so far). */
  function liveAfter(r, upTo) {
    const live = r.players.map(() => true);
    (r.actions || []).slice(0, upTo).forEach((a) => { if (a.action === 'fold') live[a.player] = false; });
    return live;
  }

  /** Chips in bb, one decimal (two under 10 bb). */
  function bbs(r, chips) { const x = chips / (r.big_blind || 1); return `${fmt.num(x, Math.abs(x) < 10 ? 2 : 1)} bb`; }

  function drawReplay() {
    const r = sel == null ? null : result?.replays?.[sel];
    if (!r) { clear(sideBody, h('p', { class: 'small muted' }, 'Click a mistake to replay its hand.')); return; }
    const acts = r.actions || [];
    // Step 0 is the deal; one step per action; a last step for how the hand ended.
    const last = acts.length + (r.end ? 1 : 0);
    step = Math.max(0, Math.min(step, last));
    const atEnd = r.end && step === last;
    const shownActs = Math.min(step, acts.length);
    const street = atEnd ? (r.board || []).length : shownActs > 0 ? acts[shownActs - 1].street : 0;
    const boardParts = r.board || [];
    const shown = boardParts.slice(0, street).join('');
    const mine = (result.decisions || []).filter((d) => d.hand === r.hand);
    const live = liveAfter(r, shownActs);
    const seats = h('div', { class: 'mh-seats' }, r.players.map((p, i) => {
      const cards = i === r.hero ? r.cards : atEnd ? r.end.shown?.[i] : null;
      return h('div', { class: `mh-seat${live[i] ? ' live' : ' out'}${i === r.hero ? ' hero' : ''}`, title: live[i] ? 'In the hand' : 'Folded' },
        h('span', { class: 'mh-pos' }, r.positions?.[i] || ''), h('span', { class: 'mh-name' }, i === r.hero ? 'You' : p.name || '?'),
        h('span', { class: 'mh-cards' }, cards ? cardsText(cards) : live[i] ? h('span', { class: 'mh-back', 'aria-label': 'cards' }) : ''),
        h('span', { class: 'num small muted' }, bbs(r, p.stack)));
    }));
    const list = h('ol', { class: 'mh-acts' }, acts.map((a, i) => {
      const p = r.players[a.player];
      // `text` (my_hands, 2026-12-17): bets and raises told apart, in bb; `chips` the same in the hand's chips.
      return h('li', { class: `${i < shownActs ? '' : 'faint'}${a.player === r.hero ? ' mh-hero' : ''}${!atEnd && i === step - 1 ? ' mh-now' : ''}`, title: a.chips || null },
        h('span', { class: 'small muted' }, ['pre', 'flop', 'turn', 'river'][a.street] || ''), ' ', h('b', null, a.player === r.hero ? 'You' : p?.name || '?'), a.text ? ` ${a.text}` : ` ${a.action}${a.amount != null ? ` ${fmt.num(a.amount / r.big_blind, 1)} bb` : ''}${a.all_in ? ' (all-in)' : ''}`);
    }));
    const grades = mine.map((d) => h('div', { class: `mh-grade${(d.loss_bb || 0) > 0 ? ' bad' : ''}` },
      h('div', null, h('b', null, `${d.street}: ${d.spot}`), d.line ? h('span', { class: 'small faint' }, ` ${d.line}`) : null),
      h('div', { class: 'small', title: d.action_chips ? `In chips: played ${d.action_chips}, theta ${d.best_chips}` : null }, 'Played ', played(d.played || d.action), `; theta ${d.best}${d.frequency != null ? ` (it plays yours ${fmt.pct(d.frequency)})` : ''}; ${d.verdict}${(d.loss_bb || 0) > 0 ? `, ${fmt.num(d.loss_bb, 2)} bb` : ''}`),
      d.mapped || d.tree_note ? h('div', { class: 'small muted' }, [d.mapped, d.tree_note].filter(Boolean).join('; ')) : null,
      d.mix ? h('div', { class: 'small muted' }, d.mix.map((m) => `${m.label} ${fmt.pct(m.frequency)} (EV ${fmt.num(m.ev_bb ?? m.ev / r.big_blind, 2)})`).join(', ')) : d.range ? h('div', { class: 'small muted mono' }, `Nash range: ${d.range}`) : null,
      d.odds ? oddsBlock(d.odds) : null,
      d.whys?.length ? d.whys.map((w) => whyBlock(d, w)) : d.why ? whyBlock(d, d.why) : null,
      d.open ? button('Open in Postflop', () => openPostflop(d, r), { kind: 'sm', title: 'Put this spot on the Postflop page: board, pot, stack, the assumed ranges, and bet sizing with the hand\'s own sizes and common ones (as many as fit in memory)' }) : null,
      d.street === 'preflop' ? button('Solve in Preflop', () => solvePreflop(r), { kind: 'sm', title: 'This hand\'s stacks, blinds, antes and payouts in the Preflop spot form' }) : null));
    const stepLabel = step === 0 ? 'The deal' : atEnd ? 'Result' : `Step ${step} of ${acts.length}`;
    clear(sideBody,
      h('div', { class: 'sec' },
        h('div', { class: 'sec-t' }, `Hand ${r.hand}`, h('span', { class: 'faint' }, r.date || '')),
        h('p', null, kv(h('b', null, r.position), r.cards ? cardsText(r.cards) : '', shown ? ['Board', cardsText(shown)] : null)),
        h('div', { class: 'row' }, button('←', () => { step--; drawReplay(); }, { kind: 'sm', title: 'Step back (←)' }), button('→', () => { step++; drawReplay(); }, { kind: 'sm', title: 'Step on (→)' }), button('Next mistake', () => nextMistake(), { kind: 'sm', title: 'N' }), h('span', { class: 'small muted' }, stepLabel)),
        seats,
        atEnd ? endBlock(r) : null,
        list),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Graded decisions'), grades.length ? grades : h('p', { class: 'small muted' }, 'None in this hand.')));
  }

  /** The replay's last step: showdown or fold, who took what, the cards shown, your result, rake. */
  function endBlock(r) {
    const e = r.end;
    const name = (i) => (i === r.hero ? 'You' : r.players[i]?.name || r.positions?.[i] || '?');
    const won = e.won || null;
    const winners = won ? won.map((x, i) => [i, x]).filter(([, x]) => x > 0).sort((a, b) => b[1] - a[1]) : [];
    const title = !won ? 'Showdown (the file does not say who won)'
      : winners.length === 1 ? `${name(winners[0][0])} ${winners[0][0] === r.hero ? 'win' : 'wins'} the pot, ${bbs(r, winners[0][1])}`
        : winners.length ? `${winners.map(([i]) => name(i)).join(' and ')} share the pot` : 'The hand is over';
    const net = e.hero_net;
    const putIn = e.put_in?.[r.hero] || 0;
    const showdown = e.how === 'showdown';
    const rows = showdown ? r.players.map((p, i) => i).filter((i) => e.live[i] || e.shown?.[i]).map((i) => {
      const cards = i === r.hero ? r.cards : e.shown?.[i];
      return h('div', { class: 'mh-endrow' }, h('b', null, name(i)), ' ', cards ? cardsText(cards) : h('span', { class: 'faint' }, 'did not show'),
        e.rank?.[i] ? h('span', { class: 'small muted' }, ` ${e.rank[i]}`) : null,
        won && won[i] > 0 ? h('span', { class: 'num' }, ` +${bbs(r, won[i])}`) : null);
    }) : [];
    return h('div', { class: 'mh-end' },
      h('div', { class: 'mh-end-h' }, h('b', null, showdown ? 'Showdown' : 'End of the hand'), ', ', title),
      rows,
      net != null && (Math.abs(net) > 1e-9 || putIn > 0) ? h('div', { class: `mh-net ${net > 0 ? 'up' : net < 0 ? 'down' : ''}` }, `Your result ${net > 0 ? '+' : net < 0 ? '−' : ''}${bbs(r, Math.abs(net))}`) : null,
      h('div', { class: 'small muted' }, `Pot ${bbs(r, e.pot)}`,
        e.rake != null ? `, rake ${bbs(r, e.rake)}` : '',
        e.unexplained != null ? `, ${bbs(r, Math.abs(e.unexplained))} of the pot ${e.unexplained > 0 ? 'is not paid out' : 'more is paid out'} in the file (too much to be rake)` : '',
        !e.from_text && won ? ', from the actions (the file does not say who took the pot)' : ''));
  }

  /** WHY at a postflop decision: what the louder action gains over the quieter one for your hand, in bb. `w`: one
   *  of `d.whys` (your action against another, `other`; `best` when that one is the solve's best) or the older
   *  `d.why` (the bet against the check). A call against the fold (`closes`) reads in the call's own words. */
  function whyBlock(d, w) {
    const parts = w.parts || {};
    const from = (key) => (w.who?.[key] || []).slice().sort((a, b) => Math.abs(b.amount) - Math.abs(a.amount)).slice(0, 2).map((o) => o.kind).join(', ');
    const words = (x) => (w.closes && CALL_WORDS[x.key]) || x;
    const row = (x, sign) => {
      const v = parts[x.key] || 0;
      if (Math.abs(v) < 0.005) return null;
      const f = from(x.key);
      const t = words(x);
      return h('div', { class: 'mh-why-row', title: t.tip }, h('span', { class: `sw${sign > 0 ? '' : ' cost'}`, style: sign > 0 ? { background: x.color } : null }), h('span', null, t.label), h('span', { class: 'num' }, fmt.signed(v, 2)), h('span', { class: 'faint' }, f ? `from ${f}` : ''));
    };
    const mark = (side) => (w.yours === side ? h('span', { class: 'faint' }, ' (yours)') : null);
    const kind = [w.kind, w.bet && w.bet !== 'none' ? w.bet : null].filter(Boolean).join(', ');
    const head = w.other == null
      ? [`${w.target} over ${w.base}`, /bet|raise|all-in/i.test(d.action || '') ? '' : ' (the solve\'s most played bet)']
      : [w.best ? h('span', { class: 'mh-tag', title: 'The solve\'s best action with your hand' }, 'Best') : null, w.target, mark('target'), ' over ', w.base, mark('base')];
    return h('details', { class: 'mh-why', open: true },
      h('summary', { title: w.edge_bb != null ? `Your EV minus ${w.other}'s: ${fmt.signed(w.edge_bb, 2)} bb` : null }, h('b', null, 'Why '), ...head, ': ',
        h('span', { class: 'num' }, `${fmt.signed(w.gain_bb, 2)} bb`), kind ? `, ${kind}` : '', w.frequency != null && !w.closes ? `, ${fmt.pct(w.frequency)}` : ''),
      h('div', { class: 'mh-why-rows small' }, REASONS.map((x) => row(x, 1)), COSTS.map((x) => row(x, -1))),
      w.solved === false || (w.notes || []).length ? h('div', { class: 'small faint' }, (w.notes || []).join('; ') || 'Hardly played line: rough split') : null);
  }

  /** ODDS at a postflop decision (`d.odds`, my_hands): numbers in bb, the sums in the hand's amounts. */
  function oddsBlock(o) {
    const n = (x) => fmt.num(x, Math.abs(x) < 10 ? 2 : 1);
    const p1 = (x) => `${(x * 100).toFixed(1)}%`;
    const bar = (fill, mark) => (fill == null && mark == null ? h('span') : h('span', { class: 'mh-odds-bar' },
      fill != null ? h('i', { style: { width: `${Math.max(0, Math.min(1, fill)) * 100}%` } }) : null,
      mark != null ? h('b', { style: { left: `${Math.max(0, Math.min(1, mark)) * 100}%` } }) : null));
    const row = (label, tip, value, fill, mark, sum, ok) => h('div', { class: 'mh-odds-row', title: tip },
      h('span', null, label), h('span', { class: `num${ok === true ? ' up' : ok === false ? ' down' : ''}` }, value), bar(fill, mark), h('span', { class: 'faint' }, sum || ''));
    const rows = [];
    const sum = [];
    const c = o.call;
    if (c) {
      rows.push(row('Pot odds', ODDS_TIPS.odds, fmt.pct(c.pot_odds), c.pot_odds, null, `${n(c.call)} ÷ (${n(c.pot)} + ${n(c.call)})`));
      sum.push(`pot odds ${fmt.pct(c.pot_odds)}`);
      if (c.equity != null) { rows.push(row('Equity', ODDS_TIPS.eq, fmt.pct(c.equity), c.equity, c.pot_odds, null)); sum.push(`equity ${fmt.pct(c.equity)}`); }
      if (c.eqr != null) { rows.push(row('Call EQR', ODDS_TIPS.eqr, fmt.pct(c.eqr), c.got, c.pot_odds, `${fmt.pct(c.equity)} × ${fmt.pct(c.eqr)} = ${p1(c.got)}`, c.got >= c.pot_odds)); sum.push(`EQR ${fmt.pct(c.eqr)}`); }
      if (c.gain != null) {
        rows.push(row('Call − fold', ODDS_TIPS.net, `${fmt.signed(c.gain, 2)} bb`, null, null, `(${p1(c.got)} − ${p1(c.pot_odds)}) × ${n(c.pot + c.call)}`, c.gain >= 0));
      }
    }
    if (o.mdf) {
      const m = o.mdf;
      rows.push(h('div', { class: 'mh-odds-sep' }));
      rows.push(row('MDF', ODDS_TIPS.mdf, fmt.pct(m.mdf), m.defends, m.mdf, `${n(m.before)} ÷ (${n(m.before)} + ${n(m.bet)}), continues ${fmt.pct(m.defends)}`, m.defends >= m.mdf));
      sum.push(`MDF ${fmt.pct(m.mdf)}`);
    }
    if (o.bluffs?.length) {
      rows.push(h('div', { class: 'mh-odds-sep' }));
      for (const b of o.bluffs) {
        rows.push(row('Bluff needs', ODDS_TIPS.bluff, fmt.pct(b.needs), b.folds, b.needs,
          `${b.action}${b.mine ? ' (yours)' : ''}: ${n(b.risk)} ÷ (${n(b.risk)} + ${n(b.pot)})${b.folds != null ? `, folds ${fmt.pct(b.folds)}` : ''}${b.semi ? ', semi-bluff' : ''}`,
          b.folds != null ? b.folds >= b.needs : null));
      }
      sum.push(`bluff needs ${o.bluffs.map((b) => fmt.pct(b.needs)).join(', ')}`);
    }
    if (!rows.length) return null;
    return h('details', { class: 'mh-why', open: true }, h('summary', null, h('b', null, 'Odds '), sum.join(', ')), h('div', { class: 'mh-odds small' }, rows));
  }

  function nextMistake() {
    const list = result?.mistakes || [];
    if (!list.length) return;
    const cur = sel == null ? -1 : list.findIndex((m) => m.hand === result.replays[sel].hand);
    const m = list[(cur + 1) % list.length];
    sel = result.replays.findIndex((r) => r.hand === m.hand);
    // Straight to the mistake: the hero's first action on its street is the step shown.
    const r = result.replays[sel];
    const st = ['preflop', 'flop', 'turn', 'river'].indexOf(m.street);
    const at = (r?.actions || []).findIndex((a) => a.player === r.hero && a.street === st);
    step = at >= 0 ? at + 1 : 0;
    markOpened();
    drawReplay();
  }

  /**
   * The bet sizing for Open in Postflop (after GTOpen 1.47.0): the hand's own sizes plus common ones (33 %, 75 %,
   * 125 % bets and a 60 % raise each street); a real size close to a common one takes its place. The widest set
   * that fits in memory (theta's tree-memory estimate against the free memory, as the Postflop page warns at 70 %)
   * wins; it steps down by dropping the flop overbet, then the turn's common sizes, then the river's, then keeps
   * only the hand's sizes, then the review's own tree.
   */
  function sizingLevels(d) {
    const real = d.open.sizes || {};
    const COMMON = { bet: [33, 75, 125], raise: [60] };
    const merge = (st, kind, commons) => {
      const mine = (real[st]?.[kind] || []).filter((x) => x !== 'a').map(Number);
      const allIn = (real[st]?.[kind] || []).includes('a');
      const out = commons.filter((c) => !mine.some((m) => Math.abs(m - c) <= 0.2 * c));
      const all = [...new Set([...out, ...mine])].sort((a, b) => a - b).map(String);
      if (allIn || kind === 'raise') all.push('a');
      return all.join(',');
    };
    const level = (drop) => {
      const bets = {};
      for (const st of ['flop', 'turn', 'river']) {
        const keep = !drop.includes(st);
        const bet = keep ? COMMON.bet.filter((c) => !(st === 'flop' && drop.includes('flop-over') && c === 125)) : [];
        bets[st] = [merge(st, 'bet', bet) || (d.open.spot.bets?.[st]?.bet ?? '50'), merge(st, 'raise', keep ? COMMON.raise : []) || 'a'];
      }
      return bets;
    };
    return [level([]), level(['flop-over']), level(['flop-over', 'turn']), level(['flop-over', 'turn', 'river']), level(['flop-over', 'turn', 'river', 'flop'])];
  }

  async function openPostflop(d, r) {
    const s = d.open.spot;
    const bb = r.big_blind || 1;
    const own = Object.fromEntries(['flop', 'turn', 'river'].map((st) => [st, [String(s.bets?.[st]?.bet ?? ''), String(s.bets?.[st]?.raise ?? '')]]));
    let bets = own;
    let note = 'the review\'s own sizes (no room for more)';
    try {
      const { treeMemory } = await import('./postflop.js');
      const levels = sizingLevels(d);
      for (let k = 0; k < levels.length; k++) {
        const args = { ...s, bets: Object.fromEntries(Object.entries(levels[k]).map(([st, [b, ra]]) => [st, { bet: b, raise: ra }])), cap: Math.max(2, s.cap || 2) };
        delete args.handle;
        const m = await treeMemory(args);
        if (!m.availableMb || m.mb <= m.availableMb * 0.7) {
          bets = levels[k];
          note = ['the hand\'s sizes and the common ones', 'the hand\'s sizes and the common ones but the flop overbet', 'the hand\'s sizes, common ones on the flop and river', 'the hand\'s sizes, common ones on the flop', 'the hand\'s own sizes'][k];
          break;
        }
      }
    } catch { /* no estimate: the review's own sizes */ }
    const pos = (i) => (i != null && POSITIONS.includes(r.positions?.[i]) ? r.positions[i] : null);
    const { fields, note: model } = solveSpotFields(s, bb);
    store.set('postflop.form', spotForm(store.get('postflop.form', {}), { ...fields, bets, cap: Math.max(2, s.cap || 2), oopPos: fields.oopPos ?? pos(d.open.oop), ipPos: fields.ipPos ?? pos(d.open.ip) }));
    handoff.postflop = null;
    toast(`Spot of hand ${r.hand} on Postflop (pot and stack in bb; ranges assumed; bet sizing: ${note}${model ? `; set up in ${model}` : ''}). Solve it to study it.`);
    location.hash = '#/postflop';
  }

  /** The hand's stacks and blinds (import_hands of the same text) into the Preflop spot form. */
  async function solvePreflop(r) {
    try {
      if (!nashById) {
        const got = await run('import_hands', { text: textValue, include_text: true });
        nashById = new Map((got.hands || []).map((x) => [String(x.id), x]));
      }
      const x = nashById.get(String(r.hand));
      if (!x?.nash) { toast(x?.not_solvable ? `This hand cannot be solved: ${x.not_solvable}.` : 'This hand has no stacks and blinds to set up.', 'error'); return; }
      const payouts = String(pref.payouts).split(/[,\s]+/).filter(Boolean).map(Number).filter((v) => v >= 0);
      handoff.spot = spotHandoff(x, payouts.length > 1 ? { payouts } : {});
      toast(`Hand ${r.hand}: its stacks and blinds are in the Preflop spot form`);
      location.hash = '#/preflop';
    } catch (e) { toast(e.message, 'error'); }
  }

  function onKey(e) {
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT')) return false;
    if (e.metaKey || e.ctrlKey || e.altKey || !result) return false;
    if (e.key === 'ArrowLeft' && sel != null) { step--; drawReplay(); return true; }
    if (e.key === 'ArrowRight' && sel != null) { step++; drawReplay(); return true; }
    if (e.key === 'n') { nextMistake(); return true; }
    return false;
  }

  draw();
  return { el, onKey, dispose: () => job?.cancel() };
}
