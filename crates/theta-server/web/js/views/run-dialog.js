// "Run Nash Calculation": the dialog that collects the settings of a run and
// the commands that start and stop one. The run itself is jobs.js.

import { confirmBranch } from './hm-common.js';
import { registerCommand } from '../commands.js';
import { h, bytes, field, plain, uid } from '../dom.js';
import { handTree, seatsOf } from '../hand.js';
import { cancelRun, dealsOf, startRun } from '../jobs.js';
import { mcRun } from '../mclive.js';
import { handMemory, hrcEstimateLine, memoryFigures, memoryNeedLine, serverStatus, tablesTitle } from '../memory.js';
import { sessionOf, tagged, viewArgs } from '../detail.js';
import { bus, prefs, updateHand } from '../state.js';
import { openModal } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';

const number = (attrs) => h('input', { type: 'number', ...attrs });

function positive(input, label, { integer = false, min = 0 } = {}) {
  const value = Number(input.value);
  if (input.value.trim() === '' || !Number.isFinite(value) || value < min || (integer && !Number.isInteger(value))) {
    input.focus();
    throw new Error(`${label}: enter ${integer ? 'a whole number' : 'a number'}${min > 0 ? ` of at least ${min}` : ''}.`);
  }
  return value;
}

function monteCarloDialog(hand) {
  const last = hand.runOptions || {};
  const sampled = dealsOf(hand.result);
  const name = uid('mode');
  const samples = number({ min: 0.01, step: 'any', value: last.samplesMio ?? prefs.get('samples') });
  const target = number({ min: 0.01, step: 'any', value: last.targetCi ?? prefs.get('targetCi') });
  const maxSamples = number({ min: 0.01, step: 'any', value: last.maxSamplesMio ?? 1000 });
  const byCi = h('input', { type: 'radio', name, id: uid('m'), checked: last.mode === 'ci' });
  const bySamples = h('input', { type: 'radio', name, id: uid('m'), checked: last.mode !== 'ci' });
  const threads = number({ min: 0, step: 1, value: last.threads ?? prefs.get('threads') });
  const refresh = number({ min: 0, step: 1, value: last.refreshSeconds ?? prefs.get('refreshSeconds') });
  const sampling = h('select', null, h('option', { value: 'pruned' }, 'HRC 4.0 (default): pruned sampling'), h('option', { value: 'explore' }, 'Exploring sampling'), h('option', { value: 'plain' }, 'Plain sampling'));
  sampling.value = last.sampling || 'pruned';
  const reset = h('select', null, h('option', { value: 'none' }, 'Keep everything: add samples'),
    h('option', { value: 'sums' }, 'Reset Strategies: forget the average strategies, keep the EVs'),
    h('option', { value: 'all' }, 'Reset Regret: full reset'));
  reset.disabled = sampled === 0;
  const tree = handTree(hand);
  const selected = tree.byPath.get(hand.selection.path);
  const canBranch = !!hand.work && sampled > 0 && !!selected && selected !== tree.first && (selected.street ?? 0) === 0;
  const scope = h('select', null, h('option', { value: 'tree' }, 'Whole tree'),
    h('option', { value: 'branch', disabled: !canBranch }, selected && selected !== tree.first ? `Selected subtree: from ${seatsOf(hand)[selected.player]} at ${selected.path}` : 'Selected subtree (select a decision below the first one)'));

  const sync = () => {
    samples.disabled = byCi.checked;
    target.disabled = maxSamples.disabled = !byCi.checked;
  };
  for (const el of [byCi, bySamples, scope]) el.addEventListener('change', sync);
  sync();

  // What the run needs: this program's own bytes for the tree and the lookup tables it loads,
  // against what the server's machine has free. HRC's figure follows as a reference.
  const memoryBox = h('div', { class: 'run-memory' }, h('p', { class: 'hint' }, 'Memory needed: working it out...'));
  (async () => {
    const [memory, status] = await Promise.all([handMemory(hand), serverStatus()]);
    const f = memoryFigures(memory);
    if (!f || f.needed == null) {
      memoryBox.replaceChildren();
      return;
    }
    const available = status?.memory?.available;
    memoryBox.replaceChildren(
      h('p', { class: 'memory-need', title: tablesTitle(memory) }, h('strong', null, `Memory needed: ${memoryNeedLine(memory)}`),
        `, ${plain(memory.decisions, 0)} decisions${available != null ? `. Free on the server's machine: ${bytes(available)}` : ''}.`),
      h('p', { class: 'hint', title: 'HRC\'s own formula for the tree, modelled on its Java process. This program needs the figure above.' }, `${hrcEstimateLine(memory)}.`),
      available != null && f.needed > available
        ? h('p', { class: 'note warn', role: 'alert' }, `This run needs about ${bytes(f.needed)} of memory; the server's machine only has ${bytes(available)} available. It may become very slow or fail.`)
        : '');
  })();

  const body = h('div', { class: 'run-dialog' },
    h('p', { class: 'hint' }, sampled > 0 ? `The hand has ${plain(sampled / 1e6, 2)} mio. samples. More are added to them.` : 'Nothing has been sampled yet.'),
    memoryBox,
    h('fieldset', null, h('legend', null, 'How long'),
      h('div', { class: 'choice-row' }, h('div', { class: 'field check' }, bySamples, h('label', { for: bySamples.id }, 'A fixed number of samples')), field('Samples (mio.)', samples)),
      h('div', { class: 'choice-row' }, h('div', { class: 'field check' }, byCi, h('label', { for: byCi.id }, 'Until CI value is reached')), field('CI Target', target, 'HRC suggests 1 to 10; lower is more exact.'), field('At most (mio. samples)', maxSamples))),
    h('fieldset', null, h('legend', null, 'What'),
      field('Scope', scope, 'Selected subtree samples only deals that reach the selected preflop decision and updates the tree from there down.'),
      field('Before sampling', reset, 'For the whole tree, or with Selected subtree from the selected decision down.')),
    h('fieldset', null, h('legend', null, 'How'),
      h('div', { class: 'field-row' }, field('CFR algorithm', sampling), field('Worker threads', threads, '0 uses every core.'), field('Refresh views every (s)', refresh, '0: only at the end. A refresh reads the hand where the server keeps it, between two chunks of samples; the run is not interrupted.'))));

  return openModal({
    title: `Run Nash Calculation: ${hand.name}`, body, width: 640,
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Run', primary: true,
      onClick() {
        const options = {
          mode: byCi.checked ? 'ci' : 'samples', scope: scope.value, reset: reset.disabled ? 'none' : reset.value, sampling: sampling.value,
          threads: positive(threads, 'Worker threads', { integer: true }), refreshSeconds: positive(refresh, 'Refresh', {}),
        };
        if (options.mode === 'ci') {
          options.targetCi = positive(target, 'CI Target', { min: 0.01 });
          options.maxSamplesMio = positive(maxSamples, 'At most', { min: 0.01 });
          options.maxSamples = Math.round(options.maxSamplesMio * 1e6);
        } else {
          options.samplesMio = positive(samples, 'Samples', { min: 0.000001 });
          options.samples = Math.max(1, Math.round(options.samplesMio * 1e6));
          prefs.set('samples', options.samplesMio);
        }
        prefs.set('threads', options.threads);
        prefs.set('refreshSeconds', options.refreshSeconds);
        if (options.scope === 'branch') options.node = selected.path;
        return options;
      },
    }],
  }).result;
}

function enumeratedDialog(hand) {
  const last = hand.runOptions || {};
  const algorithm = h('select', null, h('option', { value: 'fictitious_play' }, 'Fictitious Play'), h('option', { value: 'cfr_plus' }, 'CFR+'));
  algorithm.value = last.algorithm || 'fictitious_play';
  const iterations = number({ min: 1, step: 1, value: last.iterations ?? 300 });
  const seed = number({ step: 1, value: last.seed ?? 1 });
  const session = sessionOf(hand);
  const ran = session.iterations > 0 || session.steps.length > 0;
  const how = h('select', null,
    h('option', { value: 'continue' }, 'Continue: keep iterating from the ranges there'),
    h('option', { value: 'reset' }, 'Reset: continue, taking large steps again'),
    h('option', { value: 'restart' }, 'Start over: uniform ranges, locks and edits forgotten'));
  how.value = ran ? (last.how && last.how !== 'restart' ? last.how : 'continue') : 'restart';
  how.disabled = !ran;
  const refresh = number({ min: 0, step: 1, value: last.refreshSeconds ?? prefs.get('refreshSeconds') });
  const sync = () => { seed.disabled = algorithm.value !== 'cfr_plus'; };
  algorithm.addEventListener('change', sync);
  sync();
  const body = h('div', { class: 'run-dialog' },
    h('p', { class: 'hint' }, ran
      ? `The hand has ${hand.result?.iterations ?? session.iterations} iterations. Without "Reset" the algorithm goes on from where it is, as in HRC; locked ranges stay as they are.`
      : 'Nothing has been calculated yet.'),
    h('div', { class: 'field-row' }, field('Algorithm', algorithm), field('Iterations', iterations), field('Random seed (CFR+)', seed)),
    field('This run', how, 'Another algorithm starts anew by itself.'),
    field('Refresh views every (s)', refresh, '0: only at the end. A refresh reads the hand from the running calculation between two iterations; nothing is repeated.'));
  return openModal({
    title: `Run Nash Calculation: ${hand.name}`, body, width: 560,
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Run', primary: true,
      onClick() {
        const options = {
          algorithm: algorithm.value, iterations: positive(iterations, 'Iterations', { integer: true, min: 1 }), seed: positive(seed, 'Random seed', { integer: true }),
          how: how.disabled ? 'restart' : how.value, refreshSeconds: positive(refresh, 'Refresh', {}),
        };
        prefs.set('refreshSeconds', options.refreshSeconds);
        return options;
      },
    }],
  }).result;
}

/** HRC's "Selected Subtree" sampling: one run below the selected decision, on the hand the server keeps. */
async function runBranch(hand, options) {
  const control = {};
  hand.run = { state: 'running', control, startedAt: Date.now(), status: 'Sampling the selected subtree...', fraction: null, options };
  bus.emit('run', hand);
  bus.emit('hand', hand);
  try {
    const byCi = options.mode === 'ci';
    const total = byCi ? options.maxSamples : options.samples;
    const refresh = options.refreshSeconds ?? 0;
    const started = Date.now();
    let shown = 0;
    const show = (result) => updateHand(hand, { result: tagged(result), dirty: true });
    const answer = await mcRun(hand, {
      iterations: 0, threads: options.threads, sampling: options.sampling, ...viewArgs(), ...(byCi ? { target_ci: options.targetCi } : {}),
      solve_branch: { node: options.node.slice(1, -1), iterations: total, reset: options.reset || 'none' },
    }, {
      control,
      onProgress(p) {
        if (p.building) return;
        shown = byCi ? Math.max(shown, p.fraction ?? 0) : p.deals / total;
        hand.run = {
          ...hand.run, state: control.cancelled ? 'cancelling' : 'running', fraction: shown, ci: p.ci, elapsedMs: Date.now() - started,
          timeLeftMs: byCi ? p.time_left_ms : null,
          status: byCi && p.status ? p.status : `${plain(p.deals / 1e6, 2)}${byCi ? '' : ` / ${plain(total / 1e6, 2)}`} mio. samples below the selected decision`,
        };
        bus.emit('run', hand);
      },
      look: refresh > 0 ? { seconds: refresh, view: viewArgs, onResult: show } : null,
    });
    if (answer.result.ci != null) hand.ci = answer.result.ci;
    show(answer.result);
  } finally {
    hand.run = null;
    bus.emit('run', hand);
    bus.emit('hand', hand);
  }
}

export async function runHand(hand) {
  const options = hand.engine === 'monte_carlo' ? await monteCarloDialog(hand) : await enumeratedDialog(hand);
  if (!options) return;
  hand.runOptions = options;
  if (options.scope === 'branch') {
    // HRC asks first when the line is rarely reached, and refuses one that is never reached.
    if (!(await confirmBranch(hand, options.node.slice(1, -1)))) return;
    await runBranch(hand, options);
  } else {
    await startRun(hand, options);
  }
}

export function registerRunCommands() {
  registerCommand({
    id: 'hand.run', title: 'Run Nash Calculation...', toolbarTitle: 'Run', menu: 'Hand', group: 3, order: 10, keys: 'Alt+R',
    description: 'Calculate the hand: iterations of the enumerated engine, or samples of the Monte Carlo engine',
    enabled: (ctx) => !!ctx.hand && !ctx.hand.run && !ctx.hand.viewer && !!ctx.hand.result,
    run: (ctx) => runHand(ctx.hand),
  });
  registerCommand({
    id: 'hand.cancel', title: 'Cancel Calculation', menu: 'Hand', group: 3, order: 20,
    description: 'Stop the running calculation; what was sampled is kept',
    enabled: (ctx) => !!ctx.hand?.run, run: (ctx) => cancelRun(ctx.hand),
  });
}
