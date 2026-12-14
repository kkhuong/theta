// The Hand menu's reports and exports: Show Bubble Factors with its copy and
// export formats, Export Range (HTML / CSV), Export Strategies (JSON archive
// or text), Export Selected Node to Pio, Generate Self-Play Histories.
// Files are written by the server; each dialog offers them as a download or
// writes them where the file dialog says.

import { run as callOp } from '../api.js';
import { equityDisplay } from '../detail.js';
import { h, clear, copyText, field, num, plain, uid } from '../dom.js';
import { seatsOf } from '../hand.js';
import { runJob } from '../jobs.js';
import { handPath, isMcLive, mcView } from '../mclive.js';
import { pickFile } from '../widgets/filepicker.js';
import { confirmDialog, openModal } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';
import {
  boardField, cardsNeeded, downloadText, ensureStyles, entryText, isComplete, isSolved, lineText, nodeArg, outputTarget, registerHandCommand, selectionOf,
  sourceOf, streetOf, textResult,
} from './hm-common.js';

const select = (options, attrs = {}) => h('select', attrs, options.map(([value, label]) => h('option', { value }, label)));
const busyLine = () => h('span', { class: 'hint', role: 'status' });

/** The hand as bubble_factors takes it: its file, or stacks and equity model. */
function handInput(hand) {
  // The settings are enough (and quicker than reading the file); a hand without them is read from its file.
  const path = sourceOf(hand);
  if (path && !(hand.args.stacks || []).length) return { path };
  const { stacks, big_blind, small_blind, ante, skip_sb, moving_button, equity } = hand.args;
  const input = { stacks, big_blind, small_blind, ante, skip_sb, moving_button, equity };
  for (const key of Object.keys(input)) if (input[key] === undefined) delete input[key];
  return input;
}

// ---- Bubble Factors ----

const BF_NOTE = [
  'This table displays the ICM bubble factors of the row player against the column player. The bubble factors are calculated based on an all-in between the two players, without any additional chips in the pot.',
  'bubble_factor = (equity_base - equity_lose) / (equity_win - equity_base)',
  'equity_base: equity at the start of the hand, before posting blinds and antes. equity_win: equity when winning the all-in. equity_lose: equity when losing the all-in.',
];

export async function showBubbleFactors(hand) {
  ensureStyles();
  const input = handInput(hand);
  // HRC refuses chip EV hands; so does the server, with HRC's message.
  const [factors, extra] = await Promise.all([callOp('bubble_factors', input), callOp('bubble_export', { ...input, format: 'json' })]);
  const seats = factors.seats;
  const bf = factors.bubble_factors;
  const rp = extra.risk_premiums;
  const bb = extra.stacks_bb;
  const mode = select([['bf', 'Bubble factors'], ['rp', 'Risk premiums (%)']], { 'aria-label': 'What the grid shows' });
  const readout = h('pre', { class: 'hm-bf-readout', 'aria-live': 'polite' }, 'Point at a cell, or move to it with Tab, for both players\' values.');
  const gridBox = h('div', { class: 'table-wrap' });
  const max = Math.max(...bf.flat().filter((v) => v > 0));
  const signed = (v) => `${v >= 0 ? '+' : '−'}${Math.abs(v).toFixed(1)}%`;

  function describe(r, c) {
    return `${seats[r]} [${bb[r].toFixed(1)}BB] vs ${seats[c]} [${bb[c].toFixed(1)}BB]\n\n${seats[r]}:\n  Bubble Factor:  ${bf[r][c].toFixed(2)}\n  Risk Premium:  ${signed(rp[r][c])}\n\n${seats[c]}:\n  Bubble Factor:  ${bf[c][r].toFixed(2)}\n  Risk Premium:  ${signed(rp[c][r])}`;
  }

  function draw() {
    const cell = (r, c) => {
      if (r === c) return h('td', { class: 'numeric dim' }, '-');
      const td = h('td', { class: 'numeric hm-bf-cell', tabIndex: 0, title: describe(r, c) }, mode.value === 'bf' ? bf[r][c].toFixed(2) : rp[r][c].toFixed(1));
      // The shade says how far the factor is above 1 (no ICM pressure).
      td.style.setProperty('--heat', String(Math.max(0, Math.min(1, (bf[r][c] - 1) / Math.max(0.01, max - 1)))));
      const show = () => { readout.textContent = describe(r, c); };
      td.addEventListener('mouseenter', show);
      td.addEventListener('focus', show);
      return td;
    };
    clear(gridBox).append(h('table', { class: 'data hm-bf' },
      h('caption', null, mode.value === 'bf' ? 'Bubble factor of the row player against the column player' : 'Risk premium of the row player against the column player, in percent'),
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Player'), h('th', { scope: 'col', class: 'numeric' }, 'Stack [BB]'), seats.map((s) => h('th', { scope: 'col', class: 'numeric' }, s)))),
      h('tbody', null, seats.map((s, r) => h('tr', null, h('th', { scope: 'row' }, s), h('td', { class: 'numeric' }, bb[r].toFixed(1)), seats.map((_, c) => cell(r, c)))))));
  }
  mode.addEventListener('change', draw);
  draw();

  const copy = (format, label) => h('button', {
    type: 'button',
    async onclick() {
      try {
        const { text } = await callOp('bubble_export', { ...input, format });
        toast((await copyText(text)) ? `${label}: copied` : 'The browser refused access to the clipboard');
      } catch (e) {
        modal.showError(e.message);
      }
    },
  }, label);
  const exportFormat = select([['bf_csv', 'Bubble factors (.csv)'], ['rp_csv', 'Risk premiums (.csv)'], ['json', 'Stacks and factors (.json)']], { 'aria-label': 'Format of Export Grid' });
  const extOf = () => (exportFormat.value === 'json' ? 'json' : 'csv');
  const body = h('div', { class: 'hm-bubble' },
    h('div', { class: 'tool-row' }, mode, h('span', { class: 'spacer' }), copy('bf_csv', 'Copy BF as CSV'), copy('rp_csv', 'Copy RP as CSV'), copy('json', 'Copy as JSON')),
    gridBox, readout,
    h('div', { class: 'tool-row' }, h('strong', null, 'Export Grid'), exportFormat,
      h('button', {
        type: 'button',
        async onclick() {
          try {
            const { text } = await callOp('bubble_export', { ...input, format: exportFormat.value });
            downloadText(`${hand.name} bubble factors.${extOf()}`, text, extOf() === 'json' ? 'application/json' : 'text/csv');
          } catch (e) {
            modal.showError(e.message);
          }
        },
      }, 'Download'),
      h('button', {
        type: 'button',
        async onclick() {
          const file = await pickFile({ mode: 'save', title: 'Export Grid', filters: [{ label: extOf().toUpperCase(), ext: [extOf()] }], name: `${hand.name} bubble factors.${extOf()}` });
          if (!file) return;
          try {
            await callOp('bubble_export', { ...input, format: exportFormat.value, file });
            toast(`Saved ${file}`);
          } catch (e) {
            modal.showError(e.message);
          }
        },
      }, 'Save on the server...')),
    h('details', { open: true }, h('summary', null, 'How the factors are calculated'), BF_NOTE.map((line, i) => h('p', { class: i === 1 ? 'mono' : 'hint' }, line))),
    (hand.args.equity?.model === 'fgs') ? h('p', { class: 'note' }, 'This hand uses Future Game Simulation; its bubble factors are those of plain ICM (with its bounties), as in HRC.') : null);
  const modal = openModal({ title: `Bubble Factors: ${hand.name}`, body, width: Math.min(1100, 420 + seats.length * 74), buttons: [{ label: 'Close', primary: true, value: null }] });
  return modal.result;
}

// ---- Export Range (HRC's "Export Grid" of the range view) ----

export async function exportRangeDialog(hand) {
  ensureStyles();
  const sel = selectionOf(hand);
  if (!sel) throw new Error('Select an action in the decision tree first.');
  const { decision, tree } = sel;
  if (hand.viewer && !(decision.actions || []).some((a) => a.frequency != null)) {
    throw new Error('The viewer save holds the tree here, but not the strategies: there is no range to export. Load the complete save (.hrcz) for this decision.');
  }
  const postflop = (decision.street ?? 0) > 0;
  const fixed = hand.args.subtree?.board || '';
  const format = select([['html', 'HTML Chart (HRC\'s page with the 13x13 table)'], ['csv', 'CSV']]);
  const actions = decision.actions.map((_, i) => [String(i), entryText(hand, tree.entryOf(decision.path, i))]);
  const action = select([['', 'Every action but the first (HTML only)'], ...actions.slice(1)]);
  action.value = sel.action > 0 ? String(sel.action) : '';
  const title = h('input', { type: 'text', value: `${hand.name}: ${lineText(hand, decision.path, sel.action > 0 ? sel.action : null)}`, spellcheck: false });
  const display = select([['table_equity', '% of the table\'s equity (HRC\'s default)'], ['regular_prizes', '% of the regular prizes']]);
  // Starts with the Equity Display preference, as the hand views do.
  display.value = equityDisplay();
  const detail = select([['combo', 'A line per combo on the board (Hand, Class, Reach, Strategy, Played, EV)'], ['class', 'A line per hand class (Hand, Played, EV)']]);
  const board = boardField({ value: hand.board || fixed, fixed, max: 5 });
  const chipEv = (hand.args.equity?.model || 'chip_ev') === 'chip_ev';
  const out = h('div', { class: 'hm-export-out' });
  const status = busyLine();
  const fields = {
    display: field('Display unit of the EVs', display, chipEv ? 'Chip EV is always in big blinds.' : null),
    detail: field('CSV lines', detail),
    board: h('div', { class: 'field' }, h('label', { for: board.input.id }, 'Board'), board.el,
      h('p', { class: 'hint' }, fixed ? 'The board of the postflop calculation; later cards can be added.' : `The decision is on the ${streetOf(decision).toLowerCase()}: it is exported for the hands on a board of at least ${cardsNeeded(decision)} cards.`)),
  };
  display.disabled = chipEv;
  const sync = () => {
    fields.detail.hidden = !(postflop && format.value === 'csv');
    fields.board.hidden = !postflop;
    title.disabled = action.value === '';
  };
  format.addEventListener('change', sync);
  action.addEventListener('change', sync);
  sync();

  async function produce(modal) {
    const spec = { format: format.value, node: decision.path };
    if (action.value !== '') {
      spec.action = Number(action.value);
      if (title.value.trim()) spec.title = title.value.trim();
    } else if (format.value === 'csv') {
      modal.showError('CSV holds one action: choose it. (The first action, the fold, has no EVs against folding.)');
      return false;
    }
    if (!chipEv) spec.display = display.value;
    if (postflop) {
      const cards = board.get();
      if (cards.length / 2 < cardsNeeded(decision)) {
        modal.showError(`Choose a board of at least ${cardsNeeded(decision)} cards.`);
        return false;
      }
      if (cards && cards !== fixed) spec.board = cards;
      if (format.value === 'csv') spec.detail = detail.value;
    }
    modal.showError('');
    status.textContent = 'Exporting...';
    try {
      const result = isMcLive(hand) ? await mcView(hand, { export: spec }) : await callOp('load', { path: sourceOf(hand), export: spec });
      const content = result.export.content;
      const ext = format.value;
      const name = `${(spec.title || hand.name).replace(/[\\/:*?"<>|]+/g, ' ').trim() || 'range'}.${ext}`;
      const shown = textResult(content, { name, filter: { label: ext.toUpperCase(), ext: [ext] }, rows: 10, type: ext === 'html' ? 'text/html' : 'text/csv' });
      clear(out);
      if (ext === 'html') {
        // The page is HRC's template with the hand's numbers; it is shown without scripts or access to this page.
        out.append(h('iframe', { class: 'hm-preview', sandbox: '', srcdoc: content, title: 'Preview of the exported page' }));
      }
      out.append(shown.el);
    } catch (e) {
      modal.showError(e.message);
    } finally {
      status.textContent = '';
    }
    return false;
  }

  const body = h('div', null,
    h('p', { class: 'hint' }, `Decision: ${lineText(hand, decision.path)} · ${seatsOf(hand)[decision.player]} to act · ${streetOf(decision)}`),
    h('div', { class: 'field-row two' }, field('Format', format), field('Action', action)),
    field('Range name (heading of the page)', title),
    fields.display, fields.board, fields.detail, status, out);
  return openModal({
    title: 'Export Range', body, width: 860,
    buttons: [{ label: 'Close', value: null }, { label: 'Export', primary: true, onClick: produce }],
  }).result;
}

// ---- Export Strategies (JSON) ----

export async function exportStrategiesDialog(hand) {
  ensureStyles();
  const sel = selectionOf(hand);
  const fixed = hand.args.subtree?.board || '';
  const pathText = sel ? lineText(hand, sel.decision.path) : '';
  const scope = select([
    ['all', 'Everything: every decision the filter lets through'],
    ['depth', 'Up to a depth: decisions at most N actions deep'],
    ['through', `Lines through the selected decision${sel ? ` (${pathText})` : ''}`],
    ['selected', `Only the selected decision${sel ? ` (${pathText})` : ''}, unfiltered`],
  ]);
  const depth = h('input', { type: 'number', min: 0, step: 1, value: 0 });
  const threshold = h('input', { type: 'number', min: 0, max: 100, step: 'any', value: 0.1 });
  const pretty = h('input', { type: 'checkbox' });
  const format = select([['json', '*.zip Archived Json'], ['text', '*.txt Plain Text']]);
  const board = boardField({ value: fixed ? (hand.board || fixed) : '', fixed, max: 5 });
  const target = outputTarget('Result');
  const status = busyLine();
  const summary = h('div', { class: 'hm-export-out' });
  const depthField = field('Depth', depth, '0 is no limit. Folds before the flop do not count.');
  const boardBox = h('div', { class: 'field' }, h('label', { for: board.input.id }, 'Board'), board.el,
    h('p', { class: 'hint' }, fixed ? 'A postflop calculation is exported down to the last street of its board; add the turn or river here to go further.'
      : 'Only needed to export a selected decision after the flop: its hands are then the combos on this board.'));
  const sync = () => {
    depthField.hidden = !['depth', 'through'].includes(scope.value);
    threshold.disabled = scope.value === 'selected';
    pretty.disabled = format.value === 'text';
  };
  scope.addEventListener('change', sync);
  format.addEventListener('change', sync);
  sync();

  async function produce(modal) {
    const args = { path: await handPath(hand), scope: scope.value, format: format.value, pretty: pretty.checked };
    const t = Number(threshold.value);
    if (!Number.isFinite(t) || t < 0 || t > 100) { modal.showError('Node Filter Threshold %: enter a number from 0 to 100.'); return false; }
    args.threshold = t;
    if (!depthField.hidden) {
      const d = Number(depth.value);
      if (!Number.isInteger(d) || d < 0) { modal.showError('Depth: enter a whole number, 0 for no limit.'); return false; }
      args.depth = d;
    }
    if (scope.value === 'through' || scope.value === 'selected') {
      if (!sel) { modal.showError('Select a decision in the tree first.'); return false; }
      if (scope.value === 'through') args.node = nodeArg(sel.decision.path);
      else args.nodes = [nodeArg(sel.decision.path)];
    }
    const cards = board.get();
    if (cards && cards !== fixed) args.board = cards;
    const ext = format.value === 'json' ? 'zip' : 'txt';
    const resolved = await target.resolve(`${hand.name}.${ext}`, { label: ext === 'zip' ? 'Archived Json' : 'Plain Text', ext: [ext] });
    if (!resolved) return false;
    modal.showError('');
    status.textContent = `Exporting to ${resolved.name}...`;
    try {
      const result = await runJob('json_export', { ...args, output: resolved.path });
      target.deliver(resolved);
      const count = result.nodes?.length;
      clear(summary).append(h('p', { class: 'note' }, format.value === 'json'
        ? `Exported ${plain(count ?? 0, 0)} decision${count === 1 ? '' : 's'} (settings.json${(hand.args.equity?.model || 'chip_ev') === 'chip_ev' ? '' : ', equity.json'}, nodes/N.json).`
        : 'Exported the ranges of every action before the flop as text.'));
    } catch (e) {
      modal.showError(e.message);
    } finally {
      status.textContent = '';
    }
    return false;
  }

  const body = h('div', null,
    h('p', { class: 'hint' }, 'Select scope of export and press Export to save the results to a file.'),
    hand.viewer ? h('p', { class: 'note' }, 'This hand is open for viewing: the export holds the strategies of its first street; decisions at which the file ends are written without actions.') : null,
    field('Scope', scope), depthField,
    h('div', { class: 'field-row two' },
      field('Node Filter Threshold %', threshold, 'Lines where a player enters with fewer hand combinations than this percentage are left out. 0 keeps everything.'),
      field('Format', format)),
    field('PrettyPrint JSON', pretty, 'Readable JSON with line breaks; off gives the compact form.'),
    boardBox, target.el, status, summary);
  return openModal({ title: `Export Strategies: ${hand.name}`, body, width: 640, buttons: [{ label: 'Close', value: null }, { label: 'Export', primary: true, onClick: produce }] }).result;
}

// ---- Export Selected Node to Pio ----

export async function pioExportDialog(hand) {
  ensureStyles();
  const sel = selectionOf(hand);
  if (!sel) throw new Error('Select an action in the decision tree first.');
  const path = await handPath(hand);
  const info = h('div');
  const out = h('div', { class: 'hm-export-out' });
  const listBox = h('div');
  let modal;
  let replaceAgreed = false;

  async function exportNode(node, label) {
    clear(out).append(h('p', { class: 'hint' }, 'Exporting...'));
    clear(info);
    try {
      const result = await callOp('pio_export', { path, node });
      clear(out);
      // HRC's question before it exports with another equity model than the hand's.
      if (result.replaced_model && !replaceAgreed) {
        const question = hand.args.equity?.model === 'fgs'
          ? 'This export currently does not support the FGS equity model. Would you like to export ICM equities instead?'
          : 'Export of raked hands is not supported. Would you like to export unraked instead?';
        if (!(await confirmDialog(question, { title: 'Pio Export', okLabel: 'Export' }))) {
          info.append(h('p', { class: 'hint' }, 'Not exported.'));
          return;
        }
        replaceAgreed = true;
      }
      info.append(h('p', { class: 'hint' }, `Selected: ${label}. Exported spot: the flop after ${nodeArg(result.export_path)}.`));
      if (result.replaced_model) info.append(h('p', { class: 'note warn' }, typeof result.replaced_model === 'string' ? `The equity model was replaced for the export: ${result.replaced_model}.` : 'The hand\'s equity model is not supported by the export; HRC asks and then exports ICM (for FGS) or unraked values (for a raked hand), which is what was done.'));
      out.append(textResult(result.text, { name: 'pioexport.json', filter: { label: 'Pio Export', ext: ['json'] }, rows: 16, type: 'application/json' }).el);
    } catch (e) {
      clear(out);
      modal.showError(e.message);
    }
  }

  const listButton = h('button', {
    type: 'button',
    async onclick() {
      listButton.disabled = true;
      clear(listBox).append(h('p', { class: 'hint' }, 'Looking at every node...'));
      try {
        const all = await callOp('pio_export', { path, all: true });
        const good = all.nodes.filter((n) => !n.error);
        const spots = new Map();
        for (const n of good) if (!spots.has(n.export_path ?? n.path)) spots.set(n.export_path ?? n.path, n);
        clear(listBox).append(h('p', { class: 'hint' }, `${spots.size} spot${spots.size === 1 ? '' : 's'} can be exported (${good.length} of ${all.nodes.length} nodes lead to one).`),
          h('div', { class: 'table-wrap hm-scroll' }, h('table', { class: 'data' },
            h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Actions before the flop'), h('th', { scope: 'col' }))),
            h('tbody', null, [...spots.entries()].map(([spot, n]) => h('tr', null, h('th', { scope: 'row', class: 'mono' }, nodeArg(spot)),
              h('td', null, h('button', { type: 'button', class: 'small', onclick: () => { modal.showError(''); exportNode(nodeArg(n.path), nodeArg(n.path)); } }, 'Export'))))))));
      } catch (e) {
        clear(listBox);
        modal.showError(e.message);
      } finally {
        listButton.disabled = false;
      }
    },
  }, 'List every spot that can be exported');

  const body = h('div', null,
    h('p', { class: 'hint' }, 'HRC Spot Export for a postflop solver: the pot when the flop is dealt, both players with stacks and ranges, and the value of final stacks under the hand\'s equity model. For spots with exactly two players in the pot when the flop is dealt.'),
    info, out, h('div', { class: 'tool-row' }, listButton), listBox);
  modal = openModal({ title: 'Export Selected Node to Pio', body, width: 760, buttons: [{ label: 'Close', primary: true, value: null }] });
  // HRC exports the node below the selected action.
  exportNode(nodeArg(sel.entry.childPath), lineText(hand, sel.decision.path, sel.action));
  return modal.result;
}

// ---- Generate Self-Play Histories ----

export async function handHistoriesDialog(hand) {
  ensureStyles();
  const sel = selectionOf(hand);
  const seats = seatsOf(hand);
  const fixed = hand.args.subtree?.board || '';
  const raked = (hand.args.equity?.model || 'chip_ev') === 'chip_ev' && !!hand.args.equity?.rake;
  const filterName = uid('hh');
  const filters = [
    ['full', 'Full Hand', 'Generate hand histories covering the entire calculation.'],
    ['before', 'Before Selected Sequence', sel ? `Only hands that get to the decision of the selected action (${lineText(hand, sel.decision.path)}).` : 'Select an action first.'],
    ['after', 'After Selected Sequence', sel?.entry.next ? `Only hands that get to the decision after the selected action (${lineText(hand, sel.decision.path, sel.action)}).` : 'The selected action leads to no decision.'],
  ].map(([value, label, hint], i) => {
    const input = h('input', { type: 'radio', name: filterName, id: uid('hhf'), value, checked: i === 0, disabled: (value === 'before' && !sel) || (value === 'after' && !sel?.entry.next) });
    return { input, el: h('div', { class: 'field check' }, input, h('label', { for: input.id }, label), h('p', { class: 'hint' }, hint)) };
  });
  const board = boardField({ value: fixed, fixed, max: 5 });
  const total = h('input', { type: 'number', min: 1, step: 1, value: 100000 });
  const batch = h('input', { type: 'number', min: 500, max: 50000, step: 1, value: 5000 });
  const format = select([['tournament', 'Tournament'], ['cash', 'Cash Game']]);
  format.value = raked ? 'cash' : 'tournament';
  const prefix = h('input', { type: 'text', value: 'HRC|', spellcheck: false });
  const postfix = h('input', { type: 'text', value: '', spellcheck: false });
  const preview = h('p', { class: 'hint mono' });
  const drawPreview = () => { preview.textContent = `Preview: ${seats.map((s) => `${prefix.value}${s}${postfix.value}`).join(', ')}`; };
  prefix.addEventListener('input', drawPreview);
  postfix.addEventListener('input', drawPreview);
  drawPreview();
  const target = outputTarget('Result (*.zip Zipped Text)');
  const status = busyLine();
  const summary = h('div', { class: 'hm-export-out' });

  async function produce(modal) {
    const hands = Number(total.value);
    const size = Number(batch.value);
    if (!Number.isInteger(hands) || hands < 1) { modal.showError('Total Hands: enter a whole number of at least 1.'); return false; }
    if (!Number.isInteger(size) || size < 500 || size > 50000) { modal.showError('Batch size: split output into files of no more than x hands each [min=500, max=50000].'); return false; }
    if (/[\t\n\v\f\r]/.test(prefix.value + postfix.value)) { modal.showError('Prefix and postfix must not contain tabs or line breaks.'); return false; }
    const args = { path: await handPath(hand), hands, batch_size: size, format: format.value, prefix: prefix.value, postfix: postfix.value };
    const which = filters.find((f) => f.input.checked).input.value;
    if (which === 'before') args.from = nodeArg(sel.decision.path);
    if (which === 'after') args.from = nodeArg(sel.entry.childPath);
    const cards = board.get();
    if (cards && cards !== fixed) args.board = cards;
    const resolved = await target.resolve(`${hand.name} selfplay.zip`, { label: 'Zipped Text', ext: ['zip'] });
    if (!resolved) return false;
    modal.showError('');
    status.textContent = `${hand.name}: Self-Play Generation...`;
    const started = Date.now();
    try {
      const result = await runJob('hand_histories', { ...args, output: resolved.path });
      target.deliver(resolved);
      clear(summary).append(h('p', { class: 'note' }, `Wrote ${plain(result.hands, 0)} hands in ${result.files.length} file${result.files.length === 1 ? '' : 's'} (${result.files[0]?.name} .. ${result.files[result.files.length - 1]?.name}) in ${num((Date.now() - started) / 1000, 1)} s.`));
    } catch (e) {
      modal.showError(e.message);
    } finally {
      status.textContent = '';
    }
    return false;
  }

  const sample = h('button', {
    type: 'button', title: 'Play three hands and show their text',
    async onclick() {
      try {
        const args = { path: await handPath(hand), hands: 3, format: format.value, prefix: prefix.value, postfix: postfix.value };
        const which = filters.find((f) => f.input.checked).input.value;
        if (which === 'before') args.from = nodeArg(sel.decision.path);
        if (which === 'after') args.from = nodeArg(sel.entry.childPath);
        const cards = board.get();
        if (cards && cards !== fixed) args.board = cards;
        const result = await callOp('hand_histories', args);
        clear(summary).append(textResult(result.text, { name: 'sample.txt', rows: 12 }).el);
      } catch (e) {
        modal.showError(e.message);
      }
    },
  }, 'Show three sample hands');

  const body = h('div', null,
    h('p', { class: 'hint' }, 'Hands are dealt and every player follows the solved strategy for his cards; the hands are written as PokerStars hand histories, in text files inside a zip archive.'),
    h('fieldset', { class: 'choices' }, h('legend', null, 'Filter'), filters.map((f) => f.el)),
    h('div', { class: 'field' }, h('label', { for: board.input.id }, 'Board'), board.el,
      h('p', { class: 'hint' }, fixed ? 'A postflop calculation is played on its own board; the turn or river can be added.' : 'Optional: every hand gets these cards, the rest is dealt.')),
    h('div', { class: 'field-row' }, field('Total Hands', total, 'The number of hands to generate.'), field('Batch size', batch, 'Hands per text file, 500 to 50000.'), field('History Format', format)),
    h('div', { class: 'field-row two' }, field('Player Prefix', prefix, 'Prefix for position names.'), field('Player Postfix', postfix, 'Postfix for position names.')),
    preview, target.el, h('div', { class: 'tool-row' }, sample, status), summary);
  const modal = openModal({ title: `Generate Self-Play: ${hand.name}`, body, width: 700, buttons: [{ label: 'Close', value: null }, { label: 'Generate', primary: true, onClick: produce }] });
  return modal.result;
}

// ---- commands ----

export function registerHandExports() {
  const idle = (c) => !!c.hand && !c.hand.run;
  registerHandCommand({
    id: 'hand.bubbleFactors', title: 'Show Bubble Factors', group: 6, order: 20, keys: 'Ctrl+H B',
    description: 'ICM bubble factors and risk premiums of every player against every other',
    enabled: (c) => !!c.hand && (c.hand.args.stacks || []).length > 1,
    run: ({ hand }) => showBubbleFactors(hand),
  });
  registerHandCommand({
    id: 'hand.exportRange', title: 'Export Range...', group: 7, order: 10,
    description: 'The range of the selected decision as HRC\'s HTML chart or as CSV; decisions after the flop on a board',
    // Also on a hand opened for viewing: HRC's viewer has the same range views (a viewer save: for its first street).
    enabled: (c) => idle(c) && isSolved(c.hand),
    run: ({ hand }) => exportRangeDialog(hand),
  }, { group: 3, order: 10 });
  registerHandCommand({
    id: 'hand.exportStrategies', title: 'Export Strategies...', group: 7, order: 20, keys: 'Ctrl+H E',
    description: 'HRC\'s "Export to JSON": the strategies of the tree as a zip of JSON files, or the preflop ranges as text',
    enabled: (c) => idle(c) && isSolved(c.hand),
    run: ({ hand }) => exportStrategiesDialog(hand),
  });
  registerHandCommand({
    id: 'hand.pioExport', title: 'Export Selected Node to Pio...', group: 7, order: 30,
    description: 'A two-player pot at the flop as the JSON spot a postflop solver starts from',
    enabled: (c) => idle(c) && isSolved(c.hand) && !c.hand.args.subtree,
    run: ({ hand }) => pioExportDialog(hand),
  }, { group: 3, order: 20, title: 'Export Node to Pio...' });
  registerHandCommand({
    id: 'hand.histories', title: 'Generate Self-Play Histories...', group: 7, order: 40,
    description: 'Hand histories of hands played by the solved strategies, as a zip of text files',
    enabled: (c) => idle(c) && isComplete(c.hand),
    run: ({ hand }) => handHistoriesDialog(hand),
  });
}
