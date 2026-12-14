// The hand setup wizard: "Basic Hand Data", "MTT Stacks" (for MTT ICM) and
// "Betting Setup", as pages of one tab. The pages edit one object, the
// arguments of the nash operation; Finish makes a hand of them.
//
// A page is { id, title, el, show(model), leave(model), enter?(model) }:
//   show(model)   fills the inputs from the arguments (once, and after a file was read)
//   leave(model)  writes the inputs into the arguments; throws an Error naming what is wrong
//   enter(model)  called each time the page comes up (to refresh what depends on other pages)

import { h, clear, showError } from '../dom.js';
import { createFromWizard, nameProblem } from '../files.js';
import { runHand } from './run-dialog.js';
import { prefs, setStatus } from '../state.js';
import { closeTab, registerView, retitle } from '../workspace.js';
import { createBasicPage } from './wizard-basic.js';
import { createBettingPage } from './wizard-betting.js';
import { createMttPage } from './wizard-mtt.js';
import { equityModelJob } from './wizard-settings.js';

const EXAMPLE = { stacks: [1500, 1500, 1500], big_blind: 100, small_blind: 50, ante: 0 };
/** A new hand starts in the calculation mode used last, as in HRC. */
const defaultEquity = (model) => (['icm', 'fgs', 'mtt_icm'].includes(model) ? { model, payouts: [50, 30, 20] } : { model: 'chip_ev' });

function createWizard(tab, operations) {
  const schema = operations.find((op) => op.name === 'nash')?.input_schema;
  const given = tab.params.args;
  const model = {
    name: tab.params.name || 'New hand',
    args: given ? structuredClone(given) : { ...structuredClone(EXAMPLE), equity: defaultEquity(prefs.get('equityModel')) },
    // The hand history the hand comes from (an import result, "Paste hand history"): the hand's Hand History page.
    history: tab.params.history || null,
  };
  model.args.engine = tab.params.engine || model.args.engine || 'monte_carlo';
  delete model.args.subtree;

  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const busy = h('span', { class: 'status', role: 'status' });
  const busyCancel = h('button', { type: 'button', class: 'small', hidden: true, title: 'Give up the equity calculation and stay on this page' }, 'Cancel calculation');
  const ctx = { model, schema, setBusy: (text) => { busy.textContent = text || ''; }, showError: (message) => showError(error, message) };
  const pages = [createBasicPage(ctx), createMttPage(ctx), createBettingPage(ctx)];
  const used = () => pages.filter((p) => p.id !== 'mtt' || model.args.equity?.model === 'mtt_icm');
  let current = pages[0];

  const steps = h('ol', { class: 'wizard-steps' });
  const pageBox = h('div', { class: 'wizard-page' });
  const back = h('button', { type: 'button', onclick: () => go(-1) }, 'Back');
  const next = h('button', { type: 'button', class: 'primary', onclick: () => go(1) }, 'Next');
  const finish = h('button', { type: 'button', onclick: () => done(false), title: 'Build the tree and open the hand' }, 'Finish');
  const finishRun = h('button', { type: 'button', class: 'primary', onclick: () => done(true), title: 'Build the tree, open the hand and open the run dialog' }, 'Finish and run...');
  const cancel = h('button', { type: 'button', onclick: () => closeTab(tab.id, { force: true }) }, 'Cancel');
  const notes = h('div', { class: 'hand-notes' }, (tab.params.notes || []).map((n) => h('p', { class: 'note' }, n)));

  function draw() {
    const list = used();
    clear(steps).append(...list.map((page, i) => h('li', { class: page === current ? 'current' : '', 'aria-current': page === current ? 'step' : null },
      h('button', { type: 'button', class: 'link', onclick: () => jump(page) }, `${i + 1}. ${page.title}`))));
    for (const page of pages) page.el.hidden = page !== current;
    const at = list.indexOf(current);
    back.disabled = at === 0;
    next.hidden = at === list.length - 1;
    finishRun.hidden = at !== list.length - 1;
  }

  /** Leaves the current page: its inputs go into the arguments and the server checks them. */
  async function leave() {
    showError(error, '');
    try {
      current.leave(model);
      if (current.id === 'basic') {
        // HRC's "Calculating Equity Model" step: the hand and its equity model must hold together.
        const { stacks, big_blind, small_blind, ante, ante_type, straddle, skip_sb, moving_button, equity } = model.args;
        for (const button of [next, finish, finishRun, back]) button.disabled = true;
        try {
          await equityModelJob({ stacks, big_blind, small_blind, ante, ante_type, straddle, skip_sb, moving_button, equity }, { setBusy: ctx.setBusy, cancel: busyCancel });
        } finally {
          for (const button of [next, finish, finishRun]) button.disabled = false;
          draw();
        }
      }
      return true;
    } catch (e) {
      showError(error, e.message);
      return false;
    } finally {
      ctx.setBusy('');
    }
  }

  async function jump(page) {
    if (page === current) return;
    const list = used();
    // Going forward passes every page between, so none is skipped unchecked.
    if (list.indexOf(page) > list.indexOf(current) && !(await leave())) return;
    if (list.indexOf(page) < list.indexOf(current)) {
      try {
        current.leave(model);
      } catch {
        // Going back never fails: what is wrong is found again on the way forward.
      }
    }
    current = used().includes(page) ? page : used()[0];
    showError(error, '');
    draw();
    current.enter?.(model);
    pageBox.scrollIntoView({ block: 'start' });
  }

  function go(step) {
    const list = used();
    const target = list[list.indexOf(current) + step];
    if (target) jump(target);
  }

  async function done(andRun) {
    if (!(await leave())) return;
    const problem = nameProblem(model.name);
    if (problem) return showError(error, problem);
    for (const button of [finish, finishRun, next, back]) button.disabled = true;
    ctx.setBusy('Building the tree...');
    try {
      prefs.set('equityModel', model.args.equity?.model || 'chip_ev');
      const { engine, ...args } = model.args;
      const hand = await createFromWizard({ name: model.name.trim(), engine, args: { ...args, engine }, history: model.history });
      setStatus(`${hand.name}: the tree has ${hand.result.selection?.decisions ?? hand.result.nodes.length} decisions`);
      await closeTab(tab.id, { force: true });
      if (andRun) runHand(hand).catch((e) => showError(error, e.message));
    } catch (e) {
      showError(error, e.message);
      for (const button of [finish, finishRun, next]) button.disabled = false;
      draw();
    } finally {
      ctx.setBusy('');
    }
    return undefined;
  }

  ctx.rename = () => { tab.title = `Setup: ${model.name}`; retitle(); };
  ctx.refreshSteps = draw;
  for (const page of pages) {
    pageBox.append(page.el);
    page.show(model);
  }
  draw();
  current.enter?.(model);

  const el = h('div', { class: 'wizard' },
    h('div', { class: 'panel wizard-head' }, h('h1', null, 'Hand setup'), steps, notes),
    pageBox,
    h('div', { class: 'panel wizard-foot' }, error, h('div', { class: 'submit-row' }, back, next, finish, finishRun, h('span', { class: 'spacer' }), busy, busyCancel, cancel)));
  return { el };
}

export function registerWizard(operations) {
  registerView('wizard', { title: (params) => `Setup: ${params.name || 'New hand'}`, create: (tab) => createWizard(tab, operations) });
}
