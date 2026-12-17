// theta app: My hands (operation my_hands, as a job). Drop or paste hand histories; the hero's
// decisions are checked against theta's solves: preflop push / call decisions of short stacks
// against push/fold Nash (ICM with payouts), heads-up postflop decisions against exact flop solves
// (the solve cache keeps them). Left: the file and the settings. Middle: Mistakes (worst first, bb
// cost), Leaks (by street, spot, line, hand, position), You vs the solve (stats on the same
// decisions), Trend (loss by day). Right: the hand replay (← → step, N next mistake, Open in
// Postflop for a postflop decision, Solve in Preflop for a preflop one). Several files at once, from
// this computer or the theta folder.
//
// Ideas from GTOpen's My Hands (github.com/MatthewPDingle/GTOpen, Apache-2.0); reimplemented.

import { h, clear, fmt, field, num, segmented, button, progressBar, runJob, store, toast, handoff } from './ui.js';
import { cardsText } from './rangeviewer.js';
import { run, fs as files } from './api.js';
import { pickServerFile } from './filebrowser.js';
import { spotHandoff } from './importer.js';

export function myHandsPage() {
  const pref = { payouts: '', maxPush: 15, postflop: true, postflopIcm: true, maxPost: 12, ...store.get('myhands.settings', {}) };
  const save = () => store.set('myhands.settings', pref);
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
    fileInfo.textContent = `${fl.length === 1 ? fl[0].name : `${fl.length} files`} · ${fmt.num(kb, 0)} KB`;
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
  postBox.addEventListener('change', () => { pref.postflop = postBox.checked; save(); });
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
    runBtn.disabled = true; stopBtn.hidden = false; pb.el.hidden = false;
    pb.set(null, 'Reading the hands and solving…');
    job = runJob('my_hands', args, (p) => pb.set(p.fraction ?? null, p.status || 'Solving…'));
    try {
      result = await job.promise;
      sel = null;
      store.set('myhands.last', fileName);
      draw();
      toast(`${result.hands} hands · ${result.graded} decisions graded · ${fmt.num(result.loss_bb, 2)} bb lost`);
    } catch (e) { err.textContent = e.message; err.hidden = false; } finally {
      job = null; runBtn.disabled = false; stopBtn.hidden = true; pb.el.hidden = true;
    }
  }

  // ---------- middle: mistakes, leaks, stats, trend ----------
  const centerBody = h('div', { class: 'center-body' });
  const center = h('section', { class: 'center', 'aria-label': 'Review' }, centerBody);
  const sideBody = h('div', { class: 'pane-body' });
  const side = h('aside', { class: 'pane pane-r', 'aria-label': 'Replay' }, h('div', { class: 'pane-head' }, h('h2', null, 'Replay'), h('span', { class: 'small faint' }, '← → step · N next mistake')), sideBody);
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
        h('dt', null, 'Lost to mistakes'), h('dd', null, `${fmt.num(result.loss_bb, 2)} bb · ${fmt.num(result.loss_per_100, 2)} bb / 100 hands`)),
      segmented([['mistakes', 'Mistakes'], ['leaks', 'Leaks'], ['stats', 'You vs the solve'], ['trend', 'Trend']], tab, (v) => { tab = v; store.set('myhands.tab', v); draw(); }, { label: 'View', small: true }));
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
          const tr = h('tr', { class: 'st-row', tabindex: 0, title: 'Replay this hand' },
            h('td', { class: 'small' }, `${m.hand}`, h('div', { class: 'faint' }, m.date || '')),
            h('td', null, m.street), h('td', null, m.spot, m.line ? h('div', { class: 'small faint' }, m.line) : null),
            h('td', null, m.cards ? cardsText(m.cards) : ''), h('td', null, m.action), h('td', null, m.best),
            h('td', { class: 'num' }, fmt.num(m.loss_bb, 2)));
          const open = () => { sel = result.replays.findIndex((r) => r.hand === m.hand); step = 0; drawReplay(); };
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
  function drawReplay() {
    const r = sel == null ? null : result?.replays?.[sel];
    if (!r) { clear(sideBody, h('p', { class: 'small muted' }, 'Click a mistake to replay its hand.')); return; }
    const acts = r.actions || [];
    step = Math.max(0, Math.min(step, acts.length));
    const street = step > 0 ? acts[step - 1].street : 0;
    const boardParts = r.board || [];
    const shown = boardParts.slice(0, street).join('');
    const mine = (result.decisions || []).filter((d) => d.hand === r.hand);
    const list = h('ol', { class: 'mh-acts' }, acts.map((a, i) => {
      const p = r.players[a.player];
      return h('li', { class: `${i < step ? '' : 'faint'}${a.player === r.hero ? ' mh-hero' : ''}${i === step - 1 ? ' mh-now' : ''}` },
        h('span', { class: 'small muted' }, ['pre', 'flop', 'turn', 'river'][a.street] || ''), ' ', h('b', null, p?.name || '?'), ` ${a.action}${a.amount != null ? ` ${fmt.num(a.amount / r.big_blind, 1)} bb` : ''}${a.all_in ? ' (all-in)' : ''}`);
    }));
    const grades = mine.map((d) => h('div', { class: `mh-grade${(d.loss_bb || 0) > 0 ? ' bad' : ''}` },
      h('div', null, h('b', null, `${d.street}: ${d.spot}`), d.line ? h('span', { class: 'small faint' }, ` · ${d.line}`) : null),
      h('div', { class: 'small' }, `Played ${d.action}; theta ${d.best}${d.frequency != null ? ` (it plays yours ${fmt.pct(d.frequency)})` : ''}; ${d.verdict}${(d.loss_bb || 0) > 0 ? `, ${fmt.num(d.loss_bb, 2)} bb` : ''}`),
      d.mix ? h('div', { class: 'small muted' }, d.mix.map((m) => `${m.label} ${fmt.pct(m.frequency)} (EV ${fmt.num(m.ev / r.big_blind, 2)})`).join(' · ')) : d.range ? h('div', { class: 'small muted mono' }, `Nash range: ${d.range}`) : null,
      d.open ? button('Open in Postflop', () => openPostflop(d, r), { kind: 'sm', title: 'Put this spot on the Postflop page (board, pot, stack, the assumed ranges)' }) : null,
      d.street === 'preflop' ? button('Solve in Preflop', () => solvePreflop(r), { kind: 'sm', title: 'This hand\'s stacks, blinds, antes and payouts in the Preflop spot form' }) : null));
    clear(sideBody,
      h('div', { class: 'sec' },
        h('div', { class: 'sec-t' }, `Hand ${r.hand}`, h('span', { class: 'faint' }, r.date || '')),
        h('p', null, h('b', null, r.position), ' · ', r.cards ? cardsText(r.cards) : '', shown ? [' · board ', cardsText(shown)] : null),
        h('div', { class: 'row' }, button('←', () => { step--; drawReplay(); }, { kind: 'sm', title: 'Step back (←)' }), button('→', () => { step++; drawReplay(); }, { kind: 'sm', title: 'Step on (→)' }), button('Next mistake', () => nextMistake(), { kind: 'sm', title: 'N' })),
        list),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Graded decisions'), grades.length ? grades : h('p', { class: 'small muted' }, 'None in this hand.')));
  }

  function nextMistake() {
    const list = result?.mistakes || [];
    if (!list.length) return;
    const cur = sel == null ? -1 : list.findIndex((m) => m.hand === result.replays[sel].hand);
    const m = list[(cur + 1) % list.length];
    sel = result.replays.findIndex((r) => r.hand === m.hand);
    step = 0;
    drawReplay();
  }

  function openPostflop(d, r) {
    const s = d.open.spot;
    const bb = r.big_blind || 1;
    const form = { ...store.get('postflop.form', {}), board: s.board, pot: Math.round((s.pot / bb) * 100) / 100, stack: Math.round((s.stack / bb) * 100) / 100, oop: s.oop_range, ip: s.ip_range };
    store.set('postflop.form', form);
    handoff.postflop = null;
    toast(`Spot of hand ${r.hand} on Postflop (pot and stack in bb; ranges assumed). Solve it to study it.`);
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
      if (!x?.nash) { toast('This hand has no stacks and blinds to set up.', 'error'); return; }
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
