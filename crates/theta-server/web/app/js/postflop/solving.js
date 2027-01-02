// theta app, the Postflop page: Solve, Solve further, Exact and the packs; the progress; how exact the answer is. (postflop.js puts the parts on the page.)
import { run, holders, letGo as letThingGo } from '../api.js';
import { wasAsked } from '../formandsolve.js';
import { createSolve, drawControls, hasReport, isAtWork, solveControls } from '../solvestate.js';
import { sleep } from '../follower.js';
import { h, clear, fmt, segmented, button, progressBar, toast, dialog, store, showProblem, problemEl, clearProblem } from '../ui.js';
import { startOver } from '../refusals.js';
import { Problem, stopText, weakerBeside } from '../problem.js';
import { setStatus } from '../main.js';
import * as desktop from '../desktop.js';
import { heldPct, wayGone } from '../stoprule.js';
import { deviceLabel } from '../devicelabel.js';
import { averagingLabel, againArgs, spotForm, solveSpotFields, bunchingLabel, treeFits } from '../postflopform.js';
import { reUnit, viewNow, viewed } from '../answerunit.js';
import { showIn } from '../amounts.js';
import { asksAnte } from '../payouts.js';
import { usedSettings } from '../usedsettings.js';
import { stopLabel } from '../simsmodel.js';
import { saidLines, sayInPassing } from '../usedsettings.js';
import { solveSays, solvedOverFile } from '../usedmodel.js';
import { treeMemory, fmtMb } from './common.js';

export function createSolving(onScreen, pageParts) {
  const { solve_button: solveBtn, stop_button: stopBtn, bar: pb } = solveControls({ start: () => startSolve(), stop: () => solve.stop() });
  // The accuracy the last solve reached, and Exact after a Fast answer.
  const accEl = h('div', { class: 'acc-line small', role: 'status', hidden: true });

  const solve = createSolve({ operation: 'postflop_solve', key: 'postflop.job', form: 'postflop.form', draw: drawSolve, fail: (why) => { showProblem(pageParts.setup.formErr, why, pageParts.setup.formBody); if (!onScreen.handle) pageParts.setup.stale.clear(); } });

  async function startSolve() {
    if (solve.isBusy) return;
    clearProblem(pageParts.setup.formErr, pageParts.setup.formBody);
    let args;
    try { args = pageParts.setup.argsOf(); asksAnte(pageParts.setup.f); } catch (error) { pageParts.setup.formError(error); return; }
    const isTooLate = () => solve.isBusy || solve.isLeft;
    if (!await pageParts.setup.foldsKnown() || isTooLate()) return;
    // The positions may have changed with the answer: a seat the payout model's table does not have is said here.
    try { args = pageParts.setup.argsOf(); } catch (error) { pageParts.setup.formError(error); return; }
    // Ask before a big tree.
    try {
      pageParts.setup.memInfo = await treeMemory(args);
      const big = pageParts.setup.memInfo.mb > 1000 || (pageParts.setup.memInfo.availableMb && pageParts.setup.memInfo.mb > pageParts.setup.memInfo.availableMb * 0.5);
      if (big) {
        const fits = treeFits(pageParts.setup.memInfo, 0.85);
        const ok = await dialog({
          title: fits ? 'This is a big tree' : 'This tree does not fit in memory',
          body: [h('dl', { class: 'kv' },
            h('dt', null, 'Tree'), h('dd', null, fmtMb(pageParts.setup.memInfo.mb)),
            pageParts.setup.memInfo.storage !== 'f32' ? [h('dt', null, 'Storage'), h('dd', null, `${pageParts.setup.memInfo.storage}, ${fmtMb(pageParts.setup.memInfo.storageMb)}`)] : null,
            h('dt', null, 'Free memory'), h('dd', null, pageParts.setup.memInfo.availableMb ? fmtMb(pageParts.setup.memInfo.availableMb) : 'unknown'),
            h('dt', null, 'Threads'), h('dd', null, args.threads ? String(args.threads) : 'all cores')),
          h('p', { class: 'small muted' }, fits ? 'The time is estimated once the first iterations are done and shown with the progress.' : 'Running it would make the machine swap. Use fewer bet sizes, a lower cap, or narrower ranges.')],
          buttons: [['Cancel', null], [fits ? 'Solve anyway' : 'Solve anyway (swap)', true, fits ? 'primary' : 'danger']],
        });
        if (!ok) return;
      }
    } catch { /* the solve itself says what is wrong */ }
    if (isTooLate()) return;
    const nodelocks = onScreen.handle ? await pageParts.nodelocks.locks.keep(onScreen.solveInfo?.board).catch(() => null) : null;
    if (isTooLate()) return;
    // Its memory first: the server chooses the storage, or refuses, by what is free when the solve starts. (At most 2 s: a sleeping window can
    // keep the list of who shows what.)
    const closing = Promise.race([letGo(), sleep(2000)]);
    onScreen.handle = null;
    onScreen.node = null;
    onScreen.path = 'r:0';
    pageParts.nodelocks.lockCompare = null;
    onScreen.solveTick++;
    pageParts.nodelocks.trustState = { level: 1, points: [], on: false, hero: null };
    pageParts.nodelocks.locks.reset();
    pageParts.ladder.ladderReset();
    const goingOn = pageParts.setup.again(); // (What a second solve for the nodelocks goes by: the form of now, not of when this one ends.)
    showIn(pageParts.setup.f, args);
    store.set('postflop.form', pageParts.setup.f);
    pageParts.setup.stale.solved(args);
    await solve.begin(args, { doing: 'Building the tree…', carried: { nodelocks }, before: closing, shown: (result, ask, say) => showSolved(result, args, { nodelocks, goingOn, ask, say }) });
  }

  /** A solve the server has already, begun by this page before a reload or by another tab: the form, the progress and Stop of it, and then its answer. */
  function followSolve() {
    let with_nodelocks = null;
    let goingOn = null;
    return solve.follow({
      fill(args, { own = false, asked = null, nodelocks = null }) {
        // (`own`: the form of this tab is the one it began from. Else it is another tab's spot.)
        if (!own) {
          const { fields, note } = solveSpotFields(args, 1, pageParts.setup.f.amounts);
          pageParts.setup.f = spotForm(pageParts.setup.f, fields);
          store.set('postflop.form', pageParts.setup.f);
          wasAsked('postflop.form');
          pageParts.setup.drawForm();
          if (note) toast(`The form was set up in ${note}.`);
          else asked = pageParts.setup.formNow(); // (the same question, in the form's words)
        } else pageParts.setup.drawForm();
        asked ??= args;
        pageParts.setup.stale.solved(asked, pageParts.setup.formNow());
        pageParts.sims.showSetup();
        showIn(pageParts.setup.f, args);
        with_nodelocks = nodelocks;
        goingOn = againArgs(pageParts.setup.f, pageParts.setup.ruleTyped);
        return { asked, carried: { nodelocks } };
      },
      shown: (result, ask, say, { asked }) => showSolved(result, asked, { nodelocks: with_nodelocks, goingOn, ask, say }),
    });
  }

  /** The answer of the page's solve. `nodelocks`: those of the spot before, to put back; `goingOn`: what a second solve for them goes by. */
  async function showSolved(result, args, { nodelocks, goingOn, ask, say }) {
    onScreen.handle = result.handle;
    onScreen.solveInfo = result;
    store.set('postflop.handle', onScreen.handle);
    holders.hold(`spot:${onScreen.handle}`);
    store.set('postflop.solvedArgs', args);
    store.set('postflop.solvedSpot', { oop: args.seats?.oop ?? pageParts.setup.f.oopPos, ip: args.seats?.ip ?? pageParts.setup.f.ipPos, big_blind: args.big_blind, model: args.equity ? 'icm' : 'chip', pot: args.pot, stack: args.stack, board: args.board });
    pageParts.setup.stale.solved(args, pageParts.setup.formNow());
    pageParts.nodelocks.locks.refresh();
    pageParts.files.treeFile = null;
    pageParts.files.treeAuto = null;
    pageParts.files.autosaveTree();
    showAccuracy(result, args);
    // A range that says something twice, or a weight above 1, is solved as the warning says: told, with whose range it is. (A
    // piece that cannot be read is refused before.)
    if (result.range_warnings?.length) {
      const isIp = result.range_warnings[0].range === args.ip_range;
      const warning = new Problem(`${isIp ? 'IP' : 'OOP'}'s range: ${result.range_warnings[0].warning}.`, { fix: 'If that is not what you meant, change the range and solve again.', field: isIp ? 'ip_range' : 'oop_range', details: result.range_warnings.map((w) => `${w.range}: ${w.warning}`).join('\n') });
      showProblem(pageParts.setup.formErr, warning, pageParts.setup.formBody);
      toast(warning, 'error');
    }
    const kept = nodelocks ? await nodelockAgain(nodelocks, goingOn, !result.run?.cancelled, { ask, say }) : '';
    toast(kept || stopText(result) || (result.accuracy?.text ? `Solved: ${result.accuracy.text}` : `Solved: ${fmt.share(result.exploitability_pct)} of the pot exploitable on average${weakerBeside(result)}`));
    await pageParts.decision.go('r:0');
    if (pageParts.sims.simOn) { pageParts.sims.showSims('r:0'); sayInPassing(solveSays({ ...result, range_warnings: null })); }
  }

  /** The nodelocks of the spot solved before, in this one: put back, and solved with. Resolves to what to say of it. `kept`: exploit.js keep; `goingOn`: the accuracy and limits of the
   *  solve it belongs to. */
  async function nodelockAgain(kept, goingOn, isWhole, { ask, say }) {
    const back = await pageParts.nodelocks.locks.putBack(kept, onScreen.solveInfo?.board);
    // (Stopped: they are in the tree, and the next Re-solve goes on with them.)
    const stopped = 'Stopped. Your nodelocks are set, and the answer is not solved with them to the end: Re-solve goes on.';
    if (back.put && !isWhole) { await pageParts.nodelocks.locks.refresh(); return stopped; }
    if (back.put) {
      say('Solving again with the nodelocks…');
      const r = await ask('postflop_resolve', { handle: onScreen.handle, ...goingOn });
      await solvedAgain(r);
      pageParts.nodelocks.locks.solved();
      await pageParts.nodelocks.locks.refresh();
      if (r.run?.cancelled) return stopped;
    }
    return back.text;
  }

  /** What the page knows of the open spot's solve beside its nodes, kept for the page opened again: without its numbers by hand
   *  and by check. */
  function keepSolve() {
    if (!onScreen.handle || !onScreen.solveInfo) return;
    const { root: _r, tree: _t, results: _n, ...info } = onScreen.solveInfo;
    if (info.run) {
      const { checks: _c, check_times: _ct, ...said } = info.run;
      info.run = said.settle ? { ...said, settle: { ...said.settle, history: undefined } } : said;
    }
    store.set('postflop.solvedInfo', { handle: onScreen.handle, info, unit: viewed() });
  }
  /** What was kept of this handle's solve ({}: nothing), null when `n` (its first decision now) is another spot. */
  function keptSolve(n) {
    const was = store.get('postflop.solvedInfo', null);
    const sp = store.get('postflop.solvedSpot', null) || {};
    const flat = (b) => String(b || '').replace(/\s+/g, '').toLowerCase();
    const same = (!sp.board || flat(sp.board) === flat(n.board)) && (sp.pot == null || Math.abs(sp.pot / viewNow().per - n.pot) < 0.011 * Math.max(1, n.pot));
    return same ? (was?.handle === onScreen.handle && reUnit(was.info, was.unit)) || {} : null;
  }

  /** The accuracy line under the Solve button: what the answer reached, and Exact after a Fast answer. */
  function showAccuracy(r, args) {
    keepSolve();
    const a = r?.accuracy;
    if (!a) { accEl.hidden = true; return; }
    const tag = r.mode === 'fast' ? 'Fast' : 'Default';
    const from = a.default_from_cache ? ' (exact, from the fast pack / cache)' : r.cached ? ' (from the cache)' : '';
    clear(accEl, h('span', { class: `acc-tag acc-${r.mode}` }, tag), ' ', h('span', null, `${a.text}${from}`), stopBadge(r), bunchingBadge(r), unstableBadge(r), unsettledBadge(r), averagingBadge(r), deviceBadge(r), usedSettings(r, args),
      a.exact_available ? button('Exact', () => exactSolve(args), { kind: 'sm', title: 'Solve this spot to the Default accuracy; when Fast kept the full tree, its solve is continued' }) : null,
      // (The device and the bunching have badges, the ranges their own message.)
      saidLines(solveSays({ ...r, range_warnings: null })));
    accEl.hidden = false;
  }

  /** The spot shown before is closed, but not while another window shows it. */
  function letGo() {
    return onScreen.handle ? letThingGo(`spot:${onScreen.handle}`).catch(() => {}) : Promise.resolve();
  }

  /** The open spot was solved again (nodelocks, a bonus, trust the read, a player model): what the page says of the solve is the new
   *  one's. `r`: that answer, also of a solve with nothing left to solve (a model that fixes every decision: 0 iterations). Not for an edit
   *  without a solve: that changes nothing here (the node says "Not re-solved"). */
  async function solvedAgain(r) {
    onScreen.solveTick++;
    if (!onScreen.handle || !onScreen.solveInfo) return;
    // (A sweep of trust levels says nothing of its last solve: how that one stopped is not known, only what it reached.)
    const n = await run('postflop_node', { handle: onScreen.handle, line: 'r:0' }).catch(() => null);
    if (!n?.results) return;
    const { accuracy: _a, accuracy_warning: _w, settle_warning: _s, last_iterate_note: _l, cached: _c, ...kept } = solvedOverFile(onScreen.solveInfo);
    // What the new run does not say (its size, the folds counted) is the spot's, as before.
    const said = Object.fromEntries(Object.entries(r?.run || {}).filter(([, v]) => v != null));
    const { accuracy_warning: _rw, settle_warning: _rs, last_iterate_note: _rl, stopped_by: _rb, settle: _rt, converged: _rc, iterations: _ri, total_iterations: _rn, ...before } = onScreen.solveInfo.run || {};
    onScreen.solveInfo = { ...kept, ...n.results, run: { ...before, ...said }, accuracy: { text: `accurate to ${fmt.share(n.results.exploitability_pct)} of the pot on average${weakerBeside(n.results)}` }, ...(onScreen.solveInfo.mode ? { mode: 'default' } : {}) };
    showAccuracy(onScreen.solveInfo, onScreen.solveInfo.spot || store.get('postflop.solvedArgs', null));
  }

  /** A turn or river of the open spot was solved on by itself (fromhere.js): its views are stale, its run is the one it had. */
  function solvedFromHere(answer) {
    if (answer.ending !== 'put_in') return;
    onScreen.solveTick++;
    if (pageParts.sims.sims) pageParts.sims.sims.solveTick = onScreen.solveTick; // (that screen reads itself again)
    pageParts.files.markTree(true);
    solvedAgain({ run: onScreen.solveInfo?.run });
  }

  /** How the solve stopped: Settled (the early stop) or Target; the numbers in the tooltip (simsmodel.js stopLabel). */
  function stopBadge(r) {
    const s = stopLabel(r);
    return s ? h('span', { class: `pill${s.kind === 'settled' ? ' accent' : s.kind === 'moving' ? ' warn' : ''}`, title: s.tip }, s.label) : null;
  }

  /** The bunching the solve used, or none and why (run.bunching; postflopform.js bunchingLabel). */
  function bunchingBadge(r) {
    const b = bunchingLabel(r);
    return b ? [h('span', { class: `pill${b.warning ? ' warn' : ''}`, title: b.tip }, b.label), b.warning ? h('p', { class: 'small warn-text pf-narrow', role: 'status' }, `${b.warning[0].toUpperCase()}${b.warning.slice(1)}.`) : null] : null;
  }

  /** "Unstable" on a solve the spike guard flagged (accuracy_warning: the last iterate still spiking when its grace
   *  ran out); the numbers in the tooltip. */
  function unstableBadge(r) {
    const w = r?.accuracy_warning || r?.run?.accuracy_warning;
    if (!w) return null;
    const tip = `Final ${fmt.num(w.exploitability_pct, 2)}%\nBest ${fmt.num(w.best_exploitability_pct, 2)}% (it ${fmt.num(w.best_iteration, 0)})\nGrace +${fmt.num(w.grace_iterations, 0)} it, ${fmt.num(w.grace_seconds, 1)} s`;
    return h('span', { class: 'pill warn', title: tip }, 'Unstable');
  }

  /** "Unsettled" on a solve the settled-root check flagged (settle_warning: its first decisions still moving when a
   *  limit stopped it); the numbers in the tooltip. */
  function unsettledBadge(r) {
    const w = r?.settle_warning || r?.run?.settle_warning;
    if (!w) return null;
    const tip = `Moved ${w.movement_pp == null ? '–' : fmt.num(w.movement_pp, 1)} pts\nBand ${fmt.num(w.band_pp, 1)} pts\n${fmt.num(w.iterations, 0)} it`;
    return h('span', { class: 'pill warn', title: tip }, 'Unsettled');
  }

  /** Where the solve ran (run.device): GPU, CPU+GPU, or the CPU with why when a GPU is there (device_warning: not
   *  usable, with the fix; being measured; not measured; measured slower). Nothing on a machine without a GPU. */
  function deviceBadge(r) {
    const d = deviceLabel(r?.run);
    return d ? h('span', { class: d.kind ? `pill ${d.kind}` : 'pill', title: d.tip }, d.text) : null;
  }

  /** The averaging the solve used, where the run names it (a choice, or Automatic on a flop or a turn). */
  function averagingBadge(r) {
    const used = averagingLabel(r?.run);
    return used ? h('span', { class: 'pill', title: `Averaging: iteration t counts ${used} in the average strategy` }, used) : null;
  }

  /** Exact after a Fast answer: the same spot in Default mode on the same handle (continued by the server where it can). */
  async function exactSolve(fastArgs) {
    if (solve.isBusy || !onScreen.handle) return;
    const args = { ...fastArgs, mode: 'default', accuracy: pageParts.setup.accuracyOf(), handle: onScreen.handle };
    await solve.during({ doing: 'Solving to the Default accuracy…' }, async (ask) => {
      const r = await ask('postflop_solve', pageParts.setup.byTheForm(() => args));
      onScreen.handle = r.handle;
      onScreen.solveInfo = r;
      onScreen.solveTick++;
      pageParts.files.autosaveTree();
      showAccuracy(r, args);
      toast(stopText(r) || (r.run?.continued_from != null ? `Exact (continued the Fast solve): ${r.accuracy?.text || ''}` : `Exact: ${r.accuracy?.text || ''}`));
      await pageParts.decision.go(onScreen.path);
    }).catch((why) => showProblem(pageParts.setup.formErr, why, pageParts.setup.formBody));
  }

  /** Fast packs: the server's packs, how many spots are ready; run one (a job), or open one of its spots. */
  async function openPacks() {
    let list;
    try { list = (await run('fast_pack', { action: 'list' })).packs || []; } catch (e) { toast(e, 'error'); return; }
    const body = h('div', { class: 'packs' });
    const draw = async (name) => {
      const p = await run('fast_pack', { action: 'show', pack: name });
      const rows = (p.list || []).map((sp) => h('tr', null,
        h('td', null, sp.ready ? h('span', { class: 'acc-tag acc-default', title: 'Solved exactly: answers at once' }, 'ready') : h('span', { class: 'small muted' }, '—')),
        h('td', null, sp.label),
        h('td', null, sp.operation === 'postflop_solve' ? button('Open', () => { closeDialog(); openPackSpot(sp.args); }, { kind: 'ghost sm', title: 'Fill the spot form with this spot and solve it (instant when ready)' }) : h('span', { class: 'small muted', title: 'A preflop spot: solve it on the Preflop page' }, 'preflop'))));
      clear(body,
        h('p', { class: 'small' }, p.description || ''),
        h('p', { class: 'small muted' }, `${p.ready} of ${p.spots} spots ready, ${fmtMb((p.disk_bytes || 0) / 1e6)} in the solve cache, ${p.ante || ''}`),
        h('div', { class: 'row' },
          button('Run pack (overnight)', () => { closeDialog(); runPack(name); }, { kind: 'primary sm', title: 'Solve every spot not ready yet, exactly, into the solve cache (a job: progress, Stop)' }),
          button('Clear', async () => { await run('fast_pack', { action: 'clear', pack: name }); draw(name); }, { kind: 'ghost sm', title: 'Remove this pack\'s answers from the solve cache' })),
        h('table', { class: 'tbl' }, h('tbody', null, rows)));
    };
    const closeDialog = () => body.closest('dialog')?.querySelector('header .icon-only')?.click();
    const pick = list.length ? list[0].name : null;
    if (!pick) { toast('No fast packs on this server'); return; }
    draw(pick).catch((e) => clear(body, problemEl(e)));
    await dialog({ title: 'Fast packs', body: [h('p', { class: 'small muted' }, 'Spots solved ahead of time in Default mode (exact). During a break, the same spot answers at once, in Fast mode too. Answers are solved again after theta is updated.'),
      list.length > 1 ? segmented(list.map((p) => [p.name, p.name, p.title]), pick, (v) => draw(v), { label: 'Pack', small: true }) : null, body], width: 720, buttons: [['Close', null]] });
  }

  async function runPack(name) {
    if (solve.isBusy) return;
    await solve.during({ doing: `Fast pack ${name}…` }, async (ask) => {
      const r = await ask('fast_pack', { action: 'run', pack: name });
      toast(`${name}: ${r.ready} of ${r.spots} spots ready${r.failed?.length ? `, ${r.failed.length} failed` : ''}${r.cancelled ? ' (stopped)' : ''}`);
    }).catch((why) => toast(why, 'error'));
  }

  /** A pack spot into the form (pot, stack, ranges, sizes, board) and solved: the cache answers a ready spot. */
  function openPackSpot(a) {
    // The pack's question exactly: nothing of the form's last spot stays (postflopform.js).
    startOver(pageParts.setup.formBody);
    pageParts.setup.f = spotForm(pageParts.setup.f, { ...solveSpotFields(a, 1, pageParts.setup.f.amounts).fields, ...(a.accuracy ? { accuracy: a.accuracy } : {}) });
    store.set('postflop.form', pageParts.setup.f);
    pageParts.setup.drawForm();
    startSolve();
  }

  /** The gain of the first report, which the bar counts from. */
  let first_gain_pct = null;
  /** Solve, Stop, the progress bar and the top bar, from what the server does (solvestate.js). */
  function drawSolve(now) {
    const is_busy = isAtWork(now);
    if (solveBtn.disabled !== is_busy) desktop.refreshMenu();
    drawControls({ solve_button: solveBtn, stop_button: stopBtn, bar: pb }, now);
    if (!is_busy || !now.report) first_gain_pct = null;
    if (!is_busy) setStatus();
    else if (hasReport(now)) drawProgress(now);
  }
  function drawProgress({ about: { started }, report }) {
    const elapsed_s = (Date.now() - started) / 1000;
    const estimate = report.estimate;
    let standing = report.status || '';
    if (report.exploitability_pct != null) standing = `${fmt.share(report.exploitability_pct)} exploitable on average${weakerBeside(report)}, ${fmt.num(report.iterations, 0)} it`;
    if (report.spike_guard) standing += `, spike guard to ${fmt.num(report.spike_guard.max_iterations, 0)} it`;
    standing += `, ${fmt.time(elapsed_s)}`;
    if (estimate?.est_seconds) standing += ` of ~${fmt.time(estimate.est_seconds)}`;
    if (estimate?.memory_bytes) standing += `, ${fmtMb(estimate.memory_bytes / 1e6)}`;
    // Progress toward the accuracy target (log scale), else iterations.
    let share_done = report.fraction ?? null;
    first_gain_pct ??= heldPct(report, report.accuracy_of);
    const share_of_way = wayGone(report, first_gain_pct);
    if (share_of_way != null) share_done = Math.max(share_done || 0, share_of_way);
    pb.set(share_done, standing);
    if (report.ladder) { setStatus(`Ladder step ${report.ladder.step} of ${report.ladder.steps} (+${report.ladder.points})`); return; }
    const mini = progressBar();
    mini.set(share_done, '');
    setStatus(h('span', { class: 'small muted' }, `Postflop ${fmt.time(elapsed_s)}`), mini.el);
  }

  /** `accuracy`: to another one than before, % of the pot. */
  async function resolveAgain(accuracy = null) {
    if (!onScreen.handle || solve.isBusy) return;
    // A spot saved small holds no regrets to go on from: solved again from the start, its nodelocks kept.
    const from_start = onScreen.solveInfo?.file_info?.contents === 'strategy';
    await solve.during({ doing: pageParts.nodelocks.noLock() ? 'Solving from the start…' : 'Solving on…' }, async (ask) => {
      const r = await ask('postflop_resolve', pageParts.setup.byTheForm(() => ({ handle: onScreen.handle, ...pageParts.setup.again(), ...(accuracy && { accuracy }), ...(from_start && { from_start }) })));
      await solvedAgain(r);
      pageParts.nodelocks.lockCompare = null; // the last nodelock's: this solve may be without it
      onScreen.solveTick++;
      pageParts.nodelocks.locks.solved();
      toast(stopText(onScreen.solveInfo) || 'Solved again');
      await pageParts.decision.go(onScreen.path);
    }).catch((why) => toast(why, 'error'));
  }

  return {
    accEl,
    followSolve,
    keptSolve,
    letGo,
    openPacks,
    pb,
    resolveAgain,
    showAccuracy,
    solve,
    solveBtn,
    solvedAgain,
    solvedFromHere,
    startSolve,
    stopBtn,
    unsettledBadge,
    unstableBadge,
  };
}
