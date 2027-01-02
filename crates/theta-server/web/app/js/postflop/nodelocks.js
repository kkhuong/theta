// theta app, the Postflop page: nodelocks, trust the read and player models on the open spot. (postflop.js puts the parts on the page.)
import { run } from '../api.js';
import { CLASS_NAMES, canonCombo, comboIndex } from '../range.js';
import { openRangeEditor } from '../editor.js';
import { h, clear, fmt, num, segmented, button, toast, dialog, store, problemEl } from '../ui.js';
import { stopText } from '../problem.js';
import { createLocks, trustPanel } from '../exploit.js';
import { openNodelock } from '../nodelock.js';
import { bonusText, listBonuses, openBonus } from '../incentives.js';
import { inNodeOrder, oneTyped, planOf, sharesOf, shownShares } from '../frequencies.js';
import { boardCards } from '../boardtext.js';
import { shortLabel } from './common.js';

export function createNodelocks(onScreen, pageParts) {
  /** What ended the solve, as the end of a sentence: ". Stopped at ..."; empty where it got to its accuracy. */
  const howItStopped = () => { const why = stopText(onScreen.solveInfo); return why ? `. ${why}` : ''; };
  let lockCompare = null;
  let lockSays = null; // what the last nodelock warned of: { handle, path, texts }; shown while it is on
  let trustState = { level: 1, points: [], on: false, hero: null };
  const lockOpts = store.get('postflop.lockOpts', { solve: true, freeze: false, fit: 'ev' });
  const locks = createLocks({ handle: () => onScreen.handle, go: (p) => pageParts.decision.goLine(p), resolve: () => pageParts.solving.resolveAgain(), onChange: () => { onScreen.solveTick++; pageParts.files.markTree(true); pageParts.decision.go(onScreen.path); }, onBest: () => pageParts.bestresponse.setView('best'), onModel: () => toggleTrustDrop(), nameOf: (who) => pageParts.decision.nameOf(who) });
  // Trust the read drops down over the grid from the model's chip (GTOpen's Play as model); the chip, × or Esc close it.
  const trustDrop = h('div', { class: 'trust-drop', hidden: true });
  function toggleTrustDrop(open = trustDrop.hidden) {
    trustDrop.hidden = !open;
    if (!open) return;
    clear(trustDrop, h('div', { class: 'row', style: { justifyContent: 'flex-end' } }, h('button', { type: 'button', class: 'btn ghost sm', 'aria-label': 'Close trust the read', onclick: () => toggleTrustDrop(false) }, '×')),
      trustPanel({ ...trustState, unit: pageParts.values.unitOf() }, (lv) => runTrust(lv)));
    trustDrop.querySelector('input[type=range]')?.focus();
  }

  /** Why the open spot takes no nodelock ('' it does): one opened to study has nothing to go on from. */
  const strategiesAlone = () => onScreen.solveInfo?.file_info?.contents === 'strategy';
  const noLock = () => (strategiesAlone() ? 'Opened to study: this file has the strategies only. To nodelock it, solve it again from the start.' : '');

  /** Play as model (models.js) as a job with the page's progress. */
  async function runModel(op, args) {
    if (!onScreen.handle || pageParts.solving.solve.isBusy) return null;
    return pageParts.solving.solve.during({ doing: args.off ? 'Removing the model…' : 'Locking the model and solving…' }, async (ask) => {
      const r = await ask(op, pageParts.setup.byTheForm(() => ({ ...pageParts.setup.again(), ...args })));
      await pageParts.solving.solvedAgain(r);
      lockCompare = null;
      return r;
    });
  }

  const asModel = {
    handle: () => onScreen.handle, model: () => locks.model, toStudy: () => !!noLock(), busy: () => pageParts.solving.solve.isBusy, runJobFn: runModel,
    onDone: async () => {
      onScreen.solveTick++;
      locks.solved();
      await locks.refresh();
      await pageParts.decision.go(onScreen.path);
      if (!pageParts.sims.simHost.hidden) pageParts.sims.showSims(store.get('postflop.simPath', 'r:0'));
    },
  };

  /** Reads the nodelocks of a spot just opened. The page may be there before them: a player model that is on is said on it. */
  async function readLocks() {
    await locks.refresh();
    if (!locks.model) return;
    if (!pageParts.sims.simHost.hidden) pageParts.sims.showSims(store.get('postflop.simPath', 'r:0'));
    else if (onScreen.node) pageParts.decision.draw();
  }

  async function runTrust(level) {
    if (!onScreen.handle || pageParts.solving.solve.isBusy) return;
    const doing = level === 'sweep' ? 'Sweeping trust levels…' : level == null ? 'Turning trust off…' : `Solving at trust ${Math.round(level * 100)}%…`;
    await pageParts.solving.solve.during({ doing }, async (ask) => {
      const r = await ask('postflop_trust', pageParts.setup.byTheForm(() => ({ handle: onScreen.handle, ...pageParts.setup.again(), ...(level === 'sweep' ? { sweep: true } : { trust: level }) })));
      await pageParts.solving.solvedAgain(r);
      lockCompare = null;
      onScreen.solveTick++;
      locks.solved();
      if (level === 'sweep') trustState.points = r.points || [];
      else if (level != null) { const pt = (r.points || [])[0]; if (pt) trustState.points = [...trustState.points.filter((x) => Math.abs(x.trust - pt.trust) > 1e-9), pt]; }
      trustState.on = r.trust != null;
      trustState.level = r.trust ?? 1;
      trustState.hero = r.hero || trustState.hero;
      await locks.refresh();
      toast(level == null ? 'Trust the read: off' : `Trust ${Math.round((r.trust ?? 0) * 100)}%: ${r.hero} plays this level now${howItStopped()}`);
      await pageParts.decision.go(onScreen.path);
    }).catch((why) => toast(why, 'error'));
  }

  function lockSection(deco) {
    const sel = pageParts.decision.rv.selected;
    const s = h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Nodelock this decision', onScreen.node.locked ? h('span', { class: 'pill lock', title: 'This decision\'s strategy is fixed' }, 'nodelocked') : null));
    if (noLock()) {
      s.append(h('p', { class: 'small muted' }, noLock()), h('div', { class: 'rin-btns' }, button('Solve from the start', () => pageParts.solving.resolveAgain(), { kind: 'sm' })));
      return s;
    }
    const opt = (key, label, title) => {
      const cb = h('input', { type: 'checkbox', checked: !!lockOpts[key] });
      cb.addEventListener('change', () => { lockOpts[key] = cb.checked; store.set('postflop.lockOpts', lockOpts); });
      return h('label', { class: 'chk small', title }, cb, ` ${label}`);
    };
    s.append(h('p', { class: 'small muted' }, 'Fix this strategy and solve again: the rest of the tree adapts.'),
      h('div', { class: 'row', style: { gap: '12px', flexWrap: 'wrap' } },
        opt('solve', 'Solve after locking', 'Off: lock now and Re-solve later (the strategies shown stay the old solve\'s until then)'),
        opt('freeze', 'Freeze earlier decisions', 'Also lock every decision on the way here at its current strategy, so both ranges arrive as solved')),
      h('div', { class: 'rin-btns' },
        button('Nodelock…', () => openPanel(deco), { kind: 'sm primary', keys: 'N', title: 'Set this decision\'s strategy by range or by hand, choose what else re-solves' }),
        button('Nodelock as is', () => doLock({}), { kind: 'sm', keys: 'L' }),
        button('Set frequencies…', () => lockFrequencies(deco), { kind: 'sm', title: 'e.g. c-bet 80%: hands chosen by EV' }),
        button('Paint an action…', () => lockPaint(deco), { kind: 'sm', title: 'Paint the combos that take an action with the range editor' }),
        sel != null ? button(`Set ${CLASS_NAMES[sel]}…`, () => lockHand(deco, CLASS_NAMES[sel]), { kind: 'sm' }) : null,
        button('Bonus…', () => openBonus({ handle: onScreen.handle, path: onScreen.path, actions: deco, laterStreet: boardCards(onScreen.node.board).length > 3 || onScreen.path.split(':').length > 2, solve: pageParts.solving.resolveAgain }), { kind: 'sm', title: 'A bonus in bb on an action while solving: the range takes it more, without a fixed frequency' }),
        button('Exploit…', () => pageParts.bestresponse.setView('ladder'), { kind: 'sm', title: 'Exploit ladder: lock a leak in steps (+5, +10, +20 points) and solve each again (X)' }),
        onScreen.node.locked ? button('Unlock', () => doLock({ unlock: true }), { kind: 'sm danger' }) : null));
    const bonus = h('p', { class: 'small', hidden: true });
    s.append(bonus);
    if (/^theta/.test(onScreen.solveInfo?.algorithm || 'theta')) listBonuses(onScreen.handle).then((l) => { bonus.textContent = l.length ? `${bonusText(l)}: not an equilibrium of the game itself.` : ''; bonus.hidden = !l.length; }, () => {});
    const note = sharesNote();
    if (note) s.append(note);
    if (onScreen.node.locked && lockSays?.handle === onScreen.handle && lockSays.path === onScreen.path) for (const text of lockSays.texts) s.append(h('p', { class: 'small warn-text', role: 'status' }, `${text}.`));
    if (lockCompare) {
      const b = lockCompare.before?.game_value || {};
      const a = lockCompare.after?.game_value || {};
      s.append(h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Game value'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'After'), h('th', { class: 'num' }, 'Change'))),
        h('tbody', null, ['oop', 'ip'].map((p) => h('tr', null, h('td', null, pageParts.decision.nameOf(p)), h('td', { class: 'num' }, fmt.num(b[p], 2)), h('td', { class: 'num' }, fmt.num(a[p], 2)), h('td', { class: 'num' }, fmt.signed((a[p] ?? 0) - (b[p] ?? 0), 2)))))),
      lockCompare.path === onScreen.path && lockCompare.replies?.length ? h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Reply'), h('th', { class: 'num' }, 'Before'), h('th', { class: 'num' }, 'After'))),
        h('tbody', null, lockCompare.replies.flatMap((rep) => rep.actions.map((a, i) => h('tr', null,
          h('td', null, i === 0 ? h('span', { class: 'faint' }, `after ${shortLabel(rep.label)}: `) : null, shortLabel(a.label)),
          h('td', { class: 'num' }, fmt.pct(a.frequency)),
          h('td', { class: 'num' }, fmt.pct(rep.after[i]?.frequency))))))) : null,
      h('p', { class: 'small muted' }, 'Replies: how the other player answers each action of this node, before and after the lock.'));
    }
    return s;
  }

  /** Another range gets to this nodelocked decision than the one its frequencies were set for: the server's sentence. */
  const sharesNote = () => onScreen.node.set_shares_note ? h('p', { class: 'small warn-text', role: 'status' }, `${onScreen.node.set_shares_note}.`) : null;

  /** A nodelock's warnings (a number out of reach, a bet the solve hardly ever makes): said at once, and kept beside the decision. */
  function heedWarnings(r, lockedPath) {
    lockSays = { handle: onScreen.handle, path: lockedPath, texts: r.warnings || [] };
    for (const text of [...lockSays.texts, ...(r.model_note ? [r.model_note] : [])]) toast(text);
  }

  async function doLock(extra) {
    if (!onScreen.handle) return;
    if (noLock()) { toast(noLock()); return; }
    // (The form is read now, before anything is waited for: mended later, it must not start what was refused.)
    let goingOn;
    try { goingOn = pageParts.setup.again(); } catch (e) { toast(e, 'error'); return; }
    const solveNow = lockOpts.solve !== false;
    extra = { ...extra, ...(lockOpts.freeze && !extra.unlock ? { freeze_line: true } : {}), ...(solveNow ? {} : { max_iterations: 0 }) };
    const lockedPath = onScreen.path;
    await pageParts.solving.solve.during({ doing: extra.unlock ? 'Unlocking and solving again…' : 'Locking and solving again…' }, async (ask) => {
      const beforeLock = await locks.capture(lockedPath).catch(() => null);
      const before = await responses(lockedPath).catch(() => []);
      const r = await ask('postflop_lock', pageParts.setup.byTheForm(() => ({ handle: onScreen.handle, line: lockedPath, ...goingOn, ...extra })));
      heedWarnings(r, lockedPath);
      const after = await responses(lockedPath).catch(() => []);
      if (solveNow) await pageParts.solving.solvedAgain(r);
      lockCompare = { ...r, path: lockedPath, replies: before.map((b) => ({ ...b, after: after.find((x) => x.token === b.token)?.actions || [] })) };
      onScreen.solveTick++;
      for (const fp of r.frozen || []) await locks.record(fp, null, solveNow);
      await locks.record(lockedPath, beforeLock, solveNow);
      if (solveNow) locks.solved();
      toast(`${extra.unlock ? 'Unlocked' : 'Nodelocked'}${!solveNow ? ': Re-solve when ready' : howItStopped() || '; solved again'}`);
      await pageParts.decision.go(onScreen.path);
    }).catch((why) => toast(why, 'error'));
  }

  /** The nodelock panel (nodelock.js): its edits run as postflop_lock jobs with this page's progress bar. */
  function openPanel(deco) {
    if (noLock()) { toast(noLock()); return; }
    if (!onScreen.handle || onScreen.node.type !== 'decision') return;
    const lockedPath = onScreen.path;
    let goingOn; // (One reading of the form for what the panel says and what it runs.)
    try { goingOn = pageParts.setup.again(); } catch (why) { toast(why, 'error'); return; }
    openNodelock({
      names: (() => { const n = pageParts.decision.sideNames(); return { OOP: n.oop, IP: n.ip }; })(),
      handle: onScreen.handle, path: lockedPath, node: onScreen.node, deco, goingOn,
      runLock: async (args) => {
        // (What is read of the spot before and after belongs to the work too: it waits for a solve, and would begin after it.)
        return pageParts.solving.solve.during({ doing: 'Nodelocking and solving again…' }, (ask) => locks.around(async () => {
          const r = await ask('postflop_lock', pageParts.setup.byTheForm(() => ({ ...goingOn, ...args })));
          heedWarnings(r, lockedPath);
          if (args.max_iterations !== 0) await pageParts.solving.solvedAgain(r);
          return r;
        }));
      },
      // The table's nodelock (Before / After) is not this one: an edit here may have taken it away.
      onDone: async () => { lockCompare = null; onScreen.solveTick++; locks.solved(); await locks.refresh(); await pageParts.decision.go(lockedPath); },
    });
  }

  /** The decisions right after each action of a node: [{ token, label, actions: [{label, frequency}] }]. */
  async function responses(p) {
    const n = await run('postflop_node', { handle: onScreen.handle, line: p });
    const out = [];
    for (const a of n.actions || []) {
      if (a.action === 'fold') continue;
      try {
        const c = await run('postflop_node', { handle: onScreen.handle, line: `${p}:${a.token}` });
        if (c.type === 'decision') out.push({ token: a.token, label: a.label, actions: c.actions.map((x) => ({ label: x.label, frequency: x.frequency })) });
      } catch { /* an end of the hand */ }
    }
    return out;
  }

  /** Paint the hands that take one action with the range editor; the server gives what is left of each to its other actions. */
  async function lockPaint(deco) {
    const pick = await dialog({ title: 'Nodelock by painting', body: h('p', null, 'Which action\'s hands do you want to paint? Each combo\'s weight becomes how often it takes the action.'), buttons: [['Cancel', null], ...deco.map((a) => [a.label, a.index, ''])] });
    if (pick == null) return;
    const a = deco.find((x) => x.index === pick);
    const hands = (onScreen.node.hands || []).filter((x) => x.weight > 0);
    const initial = new Float64Array(1326);
    for (const x of hands) initial[comboIndex(canonCombo(x.hand))] = x.strategy?.[pick] ?? 0;
    const w = await openRangeEditor({ title: `Lock: how often each combo takes ${a.label}`, initial });
    if (!w) return;
    await doLock({ painted: { action: a.token, hands: Object.fromEntries(hands.map((x) => [x.hand, w[comboIndex(canonCombo(x.hand))]])) } });
  }

  /** A field per action for its frequency: what is typed stays, the actions left alone take the rest (frequencies.js). `now`: the
   *  shares before, in deco order. shares() throws what is wrong with them; `fit`: the way chosen
   *  where a nodelock has one (planOf). */
  function frequencyFields(deco, now, fit = () => null) {
    const typed = deco.map(() => null);
    const inputs = deco.map((a, i) => num(Math.round((now[i] ?? 0) * 100), { min: 0, max: 100, step: 1, label: `${a.label}, %`, width: '80px' }));
    const says = h('div', { class: 'small', role: 'status' });
    const shares = () => { if (fit() && fit() !== 'ev') oneTyped(now, typed); return sharesOf(now, typed); };
    const show = (at = -1) => {
      try {
        shares();
        const all = shownShares(now, typed, fit());
        inputs.forEach((y, j) => { if (typed[j] == null && j !== at && y.dataset.unread === undefined) { y.value = all[j] == null ? '' : Math.round(all[j] * 1000) / 10; y.placeholder = all[j] == null ? 'by hands' : ''; y.title = all[j] == null ? 'Set by the hands: each keeps its own proportions of the other actions' : ''; } });
        clear(says);
      } catch (e) { clear(says, problemEl(e, { small: true })); }
    };
    inputs.forEach((x, i) => x.addEventListener('input', () => { typed[i] = x.value.trim() === '' ? null : x.value; show(i); }));
    return { show, shares, typed, says, el: [h('div', { class: 'kv' }, deco.map((a, i) => [h('dt', null, h('span', { class: 'sw', style: { background: a.color } }), a.label), h('dd', null, inputs[i], ' %')])), says] };
  }
  /** Asks with such fields until the frequencies can be kept as typed; null: cancelled. */
  async function askFrequencies(fields, options) {
    for (;;) {
      if (!await dialog({ ...options, buttons: [['Cancel', null], ['Nodelock and solve', true, 'primary']] })) return null;
      try { return fields.shares(); } catch (e) { clear(fields.says, problemEl(e, { small: true })); }
    }
  }

  async function lockFrequencies(deco) {
    let fit = lockOpts.fit || 'ev';
    const now = deco.map((a) => a.frequency ?? 0);
    const fields = frequencyFields(deco, now, () => fit);
    const FITS = { ev: 'The hands that lose least by switching switch, in EV order; the last hand in part (GTO Wizard\'s way). Instant, but a perfect counter can punish it.', scale: 'Every hand\'s frequency of the action changes by the same factor (the other actions in proportion): the solution keeps its shape; a hand that never took the action still does not when it goes down.', exploit: 'The solve finds the way to your number that gives the other player the least (a price per action tuned while solving), then locks it. Takes a solve.' };
    const fitText = h('p', { class: 'small muted' }, FITS[fit]);
    const fitSeg = segmented([['ev', 'Least EV loss'], ['scale', 'Scale'], ['exploit', 'Least exploitable']], fit, (v) => { fit = v; lockOpts.fit = v; store.set('postflop.lockOpts', lockOpts); fitText.textContent = FITS[v]; fields.show(); }, { label: 'Which hands change', small: true });
    const shares = await askFrequencies(fields, {
      title: 'Nodelock overall frequencies',
      body: [sharesNote(), fields.el,
        h('div', { class: 'row', style: { alignItems: 'center', gap: '8px' } }, h('span', { class: 'small muted' }, 'Which hands change'), fitSeg), fitText],
    });
    if (!shares) return;
    const plan = planOf(now, fields.typed, fit);
    if (plan.action != null) { await doLock({ frequency: { action: deco[plan.action].token, frequency: plan.share }, fit }); return; }
    await doLock({ frequencies: inNodeOrder(deco, plan.shares) });
  }

  async function lockHand(deco, name) {
    const cell = onScreen.node.grid?.[name];
    const fields = frequencyFields(deco, deco.map((a) => cell?.strategy?.[a.index] ?? 0));
    const shares = await askFrequencies(fields, { title: `Nodelock ${name}`, body: [fields.el, h('p', { class: 'small muted' }, 'Every combo of the hand plays this mix; the other hands keep their solved strategy. The decision is nodelocked and solved again.')] });
    if (!shares) return;
    const row = new Array(onScreen.node.actions.length).fill(0);
    deco.forEach((a, i) => { row[a.index] = shares[i]; });
    await doLock({ strategy: { [name]: row } });
  }

  return {
    asModel,
    doLock,
    get lockCompare() { return lockCompare; },
    set lockCompare(next) { lockCompare = next; },
    get trustState() { return trustState; },
    set trustState(next) { trustState = next; },
    lockSection,
    locks,
    noLock,
    openPanel,
    readLocks,
    runTrust,
    strategiesAlone,
    toggleTrustDrop,
    trustDrop,
  };
}
