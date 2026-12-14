// Wizard page "Basic Hand Data": stacks, blinds and antes, and the equity
// model with its options (structure, bounties, rake, FGS depth).

import { fs, joinPath, run } from '../api.js';
import { h, clear, debounce, field, plain, uid } from '../dom.js';
import { seatNames } from '../hand.js';
import { prefs } from '../state.js';
import { pickFile } from '../widgets/filepicker.js';
import { popupMenu } from '../widgets/menu.js';
import { confirmDialog, messageDialog, openModal, promptDialog } from '../widgets/modal.js';
import { parseNumberList } from '../widgets/schema-form.js';
import { toast } from '../widgets/toast.js';
import { createTree } from '../widgets/tree.js';
import { fgsPrefs } from './preferences.js';

const num = (attrs) => h('input', { type: 'number', step: 'any', min: 0, ...attrs });
const select = (options, attrs) => h('select', attrs, options.map(([value, label]) => h('option', { value }, label)));
const numberOf = (input, label, { min = 0, optional = false } = {}) => {
  if (input.value.trim() === '') {
    if (optional) return undefined;
    input.focus();
    throw new Error(`${label} is missing.`);
  }
  const value = Number(input.value);
  if (!Number.isFinite(value) || value < min) {
    input.focus();
    throw new Error(`${label} must be a number${min > 0 ? ` of at least ${min}` : ' that is not negative'}.`);
  }
  return value;
};

/** Where custom structures are kept: a library file in HRC's format (Preferences > Directories names another). */
export async function structureLibraryPath() {
  const chosen = prefs.get('structureLibrary');
  if (chosen) return chosen;
  const info = await fs.info();
  return joinPath(info.workspace, 'theta-structures.json', info.separator);
}

/** The structure menu: built-in and custom structures as a tree with a filter. Resolves to one or null. */
export async function pickStructure() {
  const library = await structureLibraryPath();
  const [builtin, custom] = await Promise.all([
    run('structures', { library: 'builtin' }),
    fs.stat(library).then((s) => (s.exists ? run('structures', { library }) : { structures: [] })).catch(() => ({ structures: [] })),
  ]);
  const all = [...builtin.structures, ...custom.structures.map((s) => ({ ...s, path: `Custom/${s.path}` }))];
  const filter = h('input', { type: 'search', placeholder: 'Type to filter', 'aria-label': 'Filter structures' });
  let chosen = null;
  const detail = h('p', { class: 'hint structure-detail' }, 'Select a structure.');

  function roots() {
    const text = filter.value.trim().toLowerCase();
    const top = { name: '', kids: new Map(), items: [] };
    for (const s of all) {
      if (text && !s.path.toLowerCase().includes(text)) continue;
      // Names may contain slashes ("50/30/20"): the folders are what precedes the name.
      const folders = s.path.endsWith(`/${s.name}`) ? s.path.slice(0, -s.name.length - 1).split('/') : [];
      let at = top;
      for (const folder of folders) {
        if (!at.kids.has(folder)) at.kids.set(folder, { name: folder, kids: new Map(), items: [], path: `${at.path ?? ''}/${folder}` });
        at = at.kids.get(folder);
      }
      at.items.push(s);
    }
    return top;
  }
  const kids = (node) => (node.kids ? [...node.kids.values(), ...node.items] : []);
  const bountyText = (s) => ({ ko: 'KO', pko: 'PKO' }[s.bounty_type] || '');
  const tree = createTree({
    label: 'Structures',
    key: (node) => (node.kids ? `dir:${node.path}` : `s:${node.path}`),
    children: kids,
    columns: [
      { title: 'Name', render: (node) => node.name },
      { title: 'Paid', class: 'numeric', render: (node) => (node.kids ? '' : String(node.paid_places)) },
      { title: 'Bounty', render: (node) => (node.kids ? '' : bountyText(node)) },
    ],
    onSelect(node) {
      chosen = node.kids ? null : node;
      detail.textContent = chosen ? `${chosen.path}: ${chosen.payouts.map((p) => plain(p, 2)).join(' / ')}${chosen.problem ? ` (${chosen.problem})` : ''}` : 'Select a structure.';
    },
    onActivate(node) {
      if (!node.kids) modal.close(node);
      else {
        tree.expand(`dir:${node.path}`, !tree.isExpanded(`dir:${node.path}`));
        tree.refresh();
      }
    },
  });
  const redraw = () => {
    tree.setRoots(kids(roots()));
    if (filter.value.trim()) tree.expandAll();
  };
  filter.addEventListener('input', debounce(redraw, 120));
  redraw();
  const modal = openModal({
    title: 'Pick a structure', width: 620,
    body: h('div', { class: 'structure-picker' }, filter, h('div', { class: 'tree-scroll short' }, tree.el), detail,
      h('p', { class: 'hint' }, `${builtin.structures.length} built-in structures${custom.structures.length ? `, ${custom.structures.length} custom ones from ${library}` : `; custom ones are saved to ${library}`}.`)),
    buttons: [{ label: 'Cancel', value: null }, { label: 'Use this structure', primary: true, onClick: (m) => { if (!chosen) { m.showError('Select a structure, not a folder.'); return false; } return chosen; } }],
  });
  return (await modal.result) ?? null;
}

/** "Paste from clipboard": reads a hand history and returns the nash arguments of the hand chosen. */
async function pasteHistory() {
  const area = h('textarea', { rows: 12, spellcheck: false, placeholder: 'Paste one or more hands of a hand history here', 'aria-label': 'Hand history text' });
  // The clipboard is read while the dialog is already open: the browser may ask the user first, or
  // keep the clipboard to itself, and then the text is pasted by hand.
  Promise.resolve().then(() => navigator.clipboard.readText()).then((text) => {
    if (text && /\n/.test(text) && area.isConnected && area.value === '') area.value = text;
  }, () => {});
  const list = h('div', { class: 'import-list' });
  let hands = [];
  let chosen = 0;
  const modal = openModal({
    title: 'Fill stacks and blinds from a hand history', width: 680,
    body: h('div', null, area, list),
    buttons: [
      { label: 'Cancel', value: null },
      {
        label: 'Read', primary: true,
        async onClick(m) {
          if (hands.length) return hands[chosen];
          const result = await run('import_hands', { text: area.value, include_text: true });
          hands = result.hands || [];
          if (!hands.length) {
            m.showError('No hand was recognised. Supported are tournament hand histories of PokerStars, Full Tilt, PartyPoker, iPoker, Ongame, Cake, Merge, 888, Winamax, Bovada, Winning, PKR, GG and CoinPoker.');
            return false;
          }
          if (hands.length === 1) return hands[0];
          m.showError('');
          const name = uid('hh');
          clear(list).append(h('p', { class: 'hint' }, `${hands.length} hands were read. Choose one and press Use.`),
            h('div', { class: 'import-scroll' }, hands.map((hand, i) => {
              const id = uid('hh');
              const a = hand.nash || {};
              return h('div', { class: 'field check' }, h('input', { type: 'radio', name, id, checked: i === 0, onchange: () => { chosen = i; } }),
                h('label', { for: id }, `${hand.id ?? `Hand ${i + 1}`}: ${(a.stacks || []).length} players, blinds ${a.small_blind}/${a.big_blind}${a.ante ? `, ante ${a.ante}` : ''}${hand.hero_cards ? `, hero ${hand.hero_cards}` : ''}`));
            })));
          m.buttons.Read.textContent = 'Use';
          return false;
        },
      },
    ],
  });
  area.addEventListener('input', () => { hands = []; clear(list); modal.buttons.Read.textContent = 'Read'; });
  return (await modal.result) ?? null;
}

export function createBasicPage(ctx) {
  // ---- name ----
  const nameInput = h('input', { type: 'text', spellcheck: false, autocomplete: 'off', maxLength: 100 });
  nameInput.addEventListener('input', () => { ctx.model.name = nameInput.value; ctx.rename?.(); });

  // ---- stacks ----
  /** [{ stack: text, bounty: text }] in action order, ending with the blinds. */
  let rows = [];
  const count = select([['auto', 'Auto'], ...[2, 3, 4, 5, 6, 7, 8, 9, 10].map((n) => [String(n), `${n}-max`])], { 'aria-label': 'Number of players' });
  const stackBody = h('tbody');
  const bountyHead = h('th', { scope: 'col', class: 'numeric', title: 'Total bounty for this player.' }, 'KO-T$');
  const paidHead = h('th', { scope: 'col', class: 'numeric', title: 'Part of the bounty that is paid out directly for eliminating this player: KO-T$ times the share paid out. Typing it sets KO-T$.' }, 'KO-P$');
  const totals = h('p', { class: 'hint', 'aria-live': 'polite' });
  const skipSb = h('input', { type: 'checkbox' });
  const bigBlind = num({ min: 0 });
  const smallBlind = num();
  const ante = num();
  const anteType = select([['regular', 'Regular antes'], ['bb_ante_first', 'BB Ante AF (ante first)'], ['bb_blind_first', 'BB Ante BF (blinds first)']]);
  const straddle = select([['off', 'Off'], ['single', 'Single (UTG 2bb)'], ['double', 'Double (UTG 2bb, UTG+1 4bb)'], ['button', 'Button (BU 2bb)']]);
  const movingBu = h('input', { type: 'checkbox' });
  const pko = () => model.value !== 'chip_ev' && bountyType.value === 'pko';

  function drawStacks() {
    const names = seatNames(rows.length, skipSb.checked);
    const bb = Number(bigBlind.value) || 0;
    bountyHead.hidden = paidHead.hidden = !pko();
    clear(stackBody);
    rows.forEach((row, i) => {
      const stack = num({ value: row.stack, 'aria-label': `Stack of ${names[i]}`, class: 'stack-input' });
      const inBb = h('td', { class: 'numeric stack-bb' });
      const showBb = () => { inBb.textContent = bb > 0 && row.stack !== '' && Number.isFinite(Number(row.stack)) ? `${plain(Number(row.stack) / bb, 1)} BB` : ''; };
      stack.addEventListener('input', () => { row.stack = stack.value; showBb(); drawTotals(); });
      showBb();
      const bounty = num({ value: row.bounty, 'aria-label': `Bounty on ${names[i]}` });
      // KO-P$ is the total bounty times the share paid out, as in HRC: one share for the whole
      // structure, and a value typed here sets the total bounty (typed / share). With a share of
      // 0 nothing is paid out directly and the column cannot be typed.
      const share = pkoFactor.value.trim() === '' ? NaN : Number(pkoFactor.value) / 100;
      const paidInput = num({ min: 0, 'aria-label': `Part of the bounty on ${names[i]} that is paid out directly`, disabled: !(share > 0 && share <= 1) });
      const paid = h('td', { class: 'numeric', hidden: !pko() }, paidInput);
      const tidy = (v) => String(Number(v.toPrecision(12)));
      const showPaid = () => {
        const total = Number(row.bounty);
        paidInput.value = row.bounty.trim() !== '' && Number.isFinite(total) && Number.isFinite(share) ? tidy(total * share) : '';
      };
      bounty.addEventListener('input', () => { row.bounty = bounty.value; showPaid(); });
      paidInput.addEventListener('input', () => {
        const typed = Number(paidInput.value);
        if (paidInput.value.trim() === '' || !Number.isFinite(typed) || typed < 0) return;
        row.bounty = tidy(typed / share);
        bounty.value = row.bounty;
      });
      // An entry HRC's table would refuse (empty, negative) leaves the bounty as it was.
      paidInput.addEventListener('change', showPaid);
      showPaid();
      const menu = h('button', {
        type: 'button', class: 'small', 'aria-label': `Row tools for ${names[i]}`, 'aria-haspopup': 'menu',
        onclick: () => popupMenu([
          { label: 'Duplicate', disabled: rows.length >= 10, onSelect: () => { rows.splice(i + 1, 0, { ...row }); syncCount(); drawStacks(); } },
          { label: 'Delete', disabled: rows.length <= 2, onSelect: () => { rows.splice(i, 1); syncCount(); drawStacks(); } },
          'separator',
          { label: 'Move up', disabled: i === 0, onSelect: () => { rows.splice(i - 1, 0, rows.splice(i, 1)[0]); drawStacks(); } },
          { label: 'Move down', disabled: i === rows.length - 1, onSelect: () => { rows.splice(i + 1, 0, rows.splice(i, 1)[0]); drawStacks(); } },
          ...rows.map((_, j) => (j === i ? null : { label: `Move to ${names[j]}`, onSelect: () => { rows.splice(j, 0, rows.splice(i, 1)[0]); drawStacks(); } })).filter(Boolean),
        ], { anchor: menu, label: 'Row tools' }),
      }, '⋯');
      stackBody.append(h('tr', null, h('th', { scope: 'row' }, names[i]), h('td', null, stack), inBb, h('td', { class: 'numeric', hidden: !pko() }, bounty), paid, h('td', null, menu)));
    });
    drawTotals();
  }

  function drawTotals() {
    const values = rows.map((r) => Number(r.stack)).filter((v) => r_ok(v));
    const bb = Number(bigBlind.value) || 0;
    const total = values.reduce((a, b) => a + b, 0);
    totals.textContent = values.length
      ? `Total ${plain(total, 2)} chips${bb > 0 ? ` (${plain(total / bb, 1)} BB)` : ''}, average ${plain(total / values.length, 2)}${bb > 0 ? ` (${plain(total / values.length / bb, 1)} BB)` : ''}. Stacks are in action order: the first row acts first before the flop, the blinds come last.`
      : 'Enter the stacks in chips, in action order, ending with the blinds.';
  }
  const r_ok = (v) => Number.isFinite(v) && v > 0;

  function syncCount() {
    if (count.value !== 'auto') count.value = String(rows.length);
  }
  count.addEventListener('change', () => {
    if (count.value === 'auto') return;
    const wanted = Number(count.value);
    while (rows.length > wanted) rows.shift();
    while (rows.length < wanted) rows.unshift({ stack: rows[0]?.stack ?? '', bounty: rows[0]?.bounty ?? '' });
    drawStacks();
  });
  for (const input of [bigBlind, skipSb]) input.addEventListener('input', drawStacks);

  const rotate = (by) => {
    // Moving the button forward makes every player act one seat earlier.
    if (by > 0) rows.push(rows.shift());
    else rows.unshift(rows.pop());
    drawStacks();
  };
  const stackTools = h('div', { class: 'tool-row' },
    h('button', { type: 'button', class: 'small', onclick: () => { if (rows.length < 10) { rows.unshift({ stack: '', bounty: '' }); syncCount(); drawStacks(); } } }, 'Add player'),
    h('button', { type: 'button', class: 'small', title: 'Rotate the stacks: the button moves one seat back', onclick: () => rotate(-1) }, 'Button ←'),
    h('button', { type: 'button', class: 'small', title: 'Rotate the stacks: the button moves one seat forward', onclick: () => rotate(1) }, 'Button →'),
    h('button', { type: 'button', class: 'small', onclick: () => { for (const r of rows) r.stack = ''; drawStacks(); } }, 'Clear all stacks'),
    h('button', {
      type: 'button', class: 'small', title: 'Fill stacks and blinds from a hand history',
      async onclick() {
        try {
          const hand = await pasteHistory();
          if (!hand?.nash) return;
          // The hand keeps the text it was set up from (its "Hand History" page).
          if (hand.text) ctx.model.history = { text: hand.text, name: hand.name || hand.id || '', players: hand.players || [] };
          const a = hand.nash;
          rows = (a.stacks || []).map((s, i) => ({ stack: String(s), bounty: hand.bounties?.[i] != null ? String(hand.bounties[i]) : '' }));
          bigBlind.value = a.big_blind ?? '';
          smallBlind.value = a.small_blind ?? '';
          ante.value = a.ante ?? 0;
          anteType.value = a.ante_type || 'regular';
          skipSb.checked = !!a.skip_sb;
          straddle.value = a.straddle || 'off';
          count.value = 'auto';
          drawStacks();
          toast('Stacks and blinds filled from the hand history');
        } catch (e) {
          ctx.showError(e.message);
        }
      },
    }, 'Paste hand history...'));

  // ---- equity model ----
  const model = select([['chip_ev', 'ChipEV in Big Blinds'], ['icm', 'Malmuth-Harville ICM'], ['fgs', 'Future Game Simulation (FGS)'], ['mtt_icm', 'Multi Table (MTSNG/MTT) ICM']]);
  const raked = select([['regular', 'Regular'], ['raked', 'Raked']]);
  const rakePercent = num({ max: 100 });
  const rakeCap = num();
  const rakeType = select([['no_flop_no_drop', 'No Flop No Drop'], ['gg_network', 'GG Network'], ['full', 'Full']]);
  const prizes = h('textarea', { rows: 4, spellcheck: false, placeholder: 'One prize per place: 50, 30, 20' });
  const structureLabel = h('span', { class: 'structure-label' });
  const bountyType = select([['none', 'No bounties'], ['ko', 'Knockout (KO)'], ['pko', 'Progressive knockout (PKO)']]);
  const koAmount = num();
  const pkoFactor = num({ max: 100, value: 50 });
  const otherBounty = num();
  const autoDepth = h('input', { type: 'checkbox' });
  // HRC's wizard takes 1 to 19 here (FgsOptionsPanel); its depth rules give 0 to 20.
  const depth = h('input', { type: 'number', min: 1, max: 19, step: 1, value: 1 });
  const depth3 = h('input', { type: 'number', min: 0, step: 1, value: 1 });
  const depthLabel = h('span', { class: 'hint' });
  const nextLevel = h('input', { type: 'checkbox' });
  const nextAt = h('input', { type: 'number', min: 1, step: 1, value: 1 });
  const nextSb = num();
  const nextBb = num();
  const nextAnte = num({ value: 0 });
  let chips = null;

  const rakeBox = h('div', { class: 'subfields' }, h('div', { class: 'field-row' }, field('Rake %', rakePercent), field('Cap (chips)', rakeCap), field('Preflop rake', rakeType)));
  const chipBox = h('div', null, field('ChipEV mode', raked), rakeBox);
  const koBox = field('Bounty per player (KO)', koAmount, 'In the unit of the prizes; paid in full to whoever busts the player.');
  const pkoBox = h('div', null, field('Share paid out directly (%)', pkoFactor, 'The part of a bounty that is paid out; the rest goes onto the winner\'s bounty. Enter each player\'s bounty in the stacks table: the total in KO-T$, or the part paid out for eliminating him in KO-P$ (either sets the other).'));
  const otherBountyBox = field('Average bounty at the other tables', otherBounty, 'Empty: the average of this table.');
  const fgsMore = h('div', { class: 'subfields' }, h('div', { class: 'field-row four' }, field('At depth', nextAt), field('New SB', nextSb), field('New BB', nextBb), field('New antes', nextAnte)));
  const fgsBox = h('div', null,
    field('Auto Depth', autoDepth, 'Take the depth from HRC\'s depth rules and the number of players.'), depthLabel,
    h('div', { class: 'field-row' }, field('Depth', depth, 'Future hands simulated, 1 to 19. Each level adds work: deep depths with many players take long (the run can be stopped).'), field('Results from 3-way pots starting at depth', depth3)),
    field('More options: increase blinds', nextLevel), fgsMore);

  async function describeStructure() {
    let list;
    try {
      list = parseNumberList(prizes.value);
    } catch {
      structureLabel.textContent = 'The prizes are not all numbers.';
      return;
    }
    const kind = { none: '', ko: ', KO', pko: ', PKO' }[bountyType.value];
    structureLabel.textContent = list.length ? `${list.length} place${list.length === 1 ? '' : 's'} paid, ${plain(list.reduce((a, b) => a + b, 0), 2)} in prizes${kind}` : 'No structure: enter prizes or pick one.';
  }

  function setStructure(s) {
    prizes.value = (s.payouts || []).join('\n');
    bountyType.value = s.bounty_type && s.bounty_type !== 'none' ? s.bounty_type : 'none';
    if (s.bounty != null) koAmount.value = s.bounty;
    if (s.progressive_factor != null) pkoFactor.value = s.progressive_factor * 100;
    chips = s.chips ?? null;
    syncModel();
  }

  function structureArgs() {
    const list = parseNumberList(prizes.value);
    const args = { structure: list.join(','), bounty_type: bountyType.value };
    if (bountyType.value === 'ko' && koAmount.value !== '') args.bounty = Number(koAmount.value);
    if (bountyType.value === 'pko' && pkoFactor.value !== '') args.progressive_factor = Number(pkoFactor.value) / 100;
    if (chips != null) args.chips = chips;
    return args;
  }

  const structureTools = h('div', { class: 'tool-row' },
    h('button', { type: 'button', class: 'small', onclick: async () => { try { const s = await pickStructure(); if (s) setStructure(s); } catch (e) { ctx.showError(e.message); } } }, 'Pick a structure...'),
    h('button', {
      type: 'button', class: 'small', title: 'A structure in HRC\'s JSON form or a SharkScope "CompletedTournament"',
      async onclick() {
        const path = await pickFile({ title: 'Load structure from file', filters: [{ label: 'Structures', ext: ['json'] }] });
        if (!path) return;
        try {
          const s = await run('structure', { structure: await fs.readText(path) });
          if (s.problem) await messageDialog(s.problem, { title: 'Structure' });
          setStructure(s);
        } catch (e) {
          ctx.showError(`${path} is not a structure: ${e.message}`);
        }
      },
    }, 'Load from file...'),
    h('button', {
      type: 'button', class: 'small',
      async onclick() {
        try {
          const args = structureArgs();
          const library = await structureLibraryPath();
          const name = await promptDialog({
            title: 'Save current structure as', label: 'Name', okLabel: 'Save', hint: `Saved under Custom in ${library}. A name like "MTT/Sunday/180 Man" makes folders.`,
            validate: (t) => (t.trim().length < 3 ? 'The name needs at least 3 characters.' : /[\\'"<>]/.test(t) ? 'The name contains invalid characters.' : null),
          });
          if (!name) return;
          const saved = await run('structure', { ...args, name: name.trim(), save_to: library });
          toast(`Saved "${saved.name}" to ${library}`);
        } catch (e) {
          ctx.showError(e.message);
        }
      },
    }, 'Save structure as...'),
    h('button', {
      type: 'button', class: 'small',
      async onclick() {
        if (prizes.value.trim() && !(await confirmDialog('Remove the prizes and the bounty settings?', { title: 'Clear structure', okLabel: 'Clear' }))) return;
        prizes.value = '';
        bountyType.value = 'none';
        koAmount.value = '';
        chips = null;
        syncModel();
      },
    }, 'Clear'));

  const tournamentBox = h('div', null,
    h('div', { class: 'field' }, h('label', { for: (prizes.id = uid('prizes')) }, 'Prizes, from first place down'), prizes, h('p', { class: 'hint' }, structureLabel)),
    structureTools,
    field('Bounties', bountyType), koBox, pkoBox, otherBountyBox);

  const refreshDepth = debounce(async () => {
    if (model.value !== 'fgs' || !autoDepth.checked) {
      depthLabel.textContent = '';
      return;
    }
    try {
      const f = fgsPrefs();
      const d = await run('fgs_depth', { players: Math.max(2, Math.min(10, rows.length)), rules: f.rules, enabled: f.enabled, depth: f.depth });
      depthLabel.textContent = `Depth for ${rows.length} players: ${d.label}. ${f.enabled ? `Rules: ${d.rules.map((r) => r.text).join('; ')}` : 'The depth rules are switched off'} (Preferences > Future Game Sim.).`;
    } catch (e) {
      depthLabel.textContent = e.message;
    }
  }, 150);

  function syncModel() {
    const m = model.value;
    chipBox.hidden = m !== 'chip_ev';
    rakeBox.hidden = raked.value !== 'raked';
    tournamentBox.hidden = m === 'chip_ev';
    fgsBox.hidden = m !== 'fgs';
    koBox.hidden = bountyType.value !== 'ko';
    pkoBox.hidden = bountyType.value !== 'pko';
    otherBountyBox.hidden = !(m === 'mtt_icm' && bountyType.value === 'pko');
    depth.disabled = autoDepth.checked;
    fgsMore.hidden = !nextLevel.checked;
    movingBuField.hidden = m === 'chip_ev';
    describeStructure();
    drawStacks();
    refreshDepth();
    ctx.model.args.equity = { ...(ctx.model.args.equity || {}), model: m };
    ctx.refreshSteps?.();
  }
  for (const input of [model, raked, bountyType, autoDepth, nextLevel]) input.addEventListener('change', syncModel);
  prizes.addEventListener('input', describeStructure);
  pkoFactor.addEventListener('input', () => { if (pko()) drawStacks(); });

  const movingBuField = field('Moving BU', movingBu, 'How the blinds move after a bust-out: moving button instead of the dead button rule.');

  const el = h('div', { class: 'wizard-basic' },
    h('div', { class: 'panel' }, h('h2', null, 'Hand'), field('Name', nameInput),
      h('div', { class: 'panel-head' }, h('h3', null, 'Stacks'), h('span', { class: 'spacer' }), h('label', { class: 'inline-label' }, 'Players ', count)),
      h('div', { class: 'table-wrap' }, h('table', { class: 'data stacks-table' },
        h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Pos.'), h('th', { scope: 'col' }, 'Stack (chips)'), h('th', { scope: 'col', class: 'numeric' }, 'Big blinds'), bountyHead, paidHead, h('th', { scope: 'col' }, h('span', { class: 'offscreen' }, 'Row tools')))),
        stackBody)),
      stackTools, totals),
    h('div', { class: 'panel' }, h('h2', null, 'Blinds and antes'),
      h('div', { class: 'field-row' }, field('Small blind', smallBlind), field('Big blind', bigBlind), field('Ante', ante)),
      h('div', { class: 'field-row two' }, field('Ante type', anteType), field('Straddle', straddle)),
      field('SkipSB', skipSb, 'Dead small blind for this hand.'), movingBuField),
    h('div', { class: 'panel' }, h('h2', null, 'Calculation mode'), field('Equity model', model), chipBox, tournamentBox, fgsBox));

  return {
    id: 'basic', title: 'Basic Hand Data', el,
    show({ name, args }) {
      nameInput.value = name;
      const bounties = args.equity?.bounty?.bounties || [];
      rows = (args.stacks || []).map((s, i) => ({ stack: String(s), bounty: bounties[i] != null ? String(bounties[i]) : '' }));
      while (rows.length < 2) rows.push({ stack: '', bounty: '' });
      count.value = 'auto';
      bigBlind.value = args.big_blind ?? '';
      smallBlind.value = args.small_blind ?? '';
      ante.value = args.ante ?? 0;
      anteType.value = args.ante_type || 'regular';
      straddle.value = args.straddle || 'off';
      skipSb.checked = !!args.skip_sb;
      movingBu.checked = !!args.moving_button;
      const e = args.equity || { model: 'chip_ev' };
      model.value = e.model || 'chip_ev';
      raked.value = e.rake ? 'raked' : 'regular';
      rakePercent.value = e.rake ? (e.rake.fraction ?? 0) * 100 : 5;
      rakeCap.value = e.rake?.cap ?? '';
      rakeType.value = e.rake?.type || 'no_flop_no_drop';
      prizes.value = (e.payouts || (model.value === 'chip_ev' ? [] : [50, 30, 20])).join('\n');
      bountyType.value = e.bounty ? (e.bounty.type === 'knockout' ? 'ko' : 'pko') : 'none';
      koAmount.value = e.bounty?.amount ?? '';
      pkoFactor.value = (e.bounty?.factor ?? 0.5) * 100;
      otherBounty.value = e.other_bounty || '';
      autoDepth.checked = !!e.depth_rules;
      depth.value = e.depth ?? 1;
      depth3.value = e.depth_3way ?? fgsPrefs().depth3way;
      nextLevel.checked = !!e.next_level;
      nextAt.value = e.next_level?.at_depth ?? 1;
      nextSb.value = e.next_level?.small_blind ?? '';
      nextBb.value = e.next_level?.big_blind ?? '';
      nextAnte.value = e.next_level?.ante ?? 0;
      syncModel();
    },
    leave({ args }) {
      // The checks of HRC's page, in its words.
      const filled = rows.filter((r) => r.stack.trim() !== '');
      if (filled.length < 2) throw new Error('Enter two or more stacks.');
      rows = filled;
      drawStacks();
      const stacks = rows.map((r, i) => {
        const v = Number(r.stack);
        if (!Number.isFinite(v) || v <= 0) throw new Error(`The stack of ${seatNames(rows.length, skipSb.checked)[i]} must be a positive number.`);
        return v;
      });
      const bb = numberOf(bigBlind, 'The big blind');
      const sb = numberOf(smallBlind, 'The small blind');
      const a = numberOf(ante, 'The ante', { optional: true }) ?? 0;
      if (bb <= 0) throw new Error('Blinds/Antes were not specified correctly.');
      if (sb > bb) throw new Error("The small blind can't be larger than the big blind.");
      Object.assign(args, { stacks, big_blind: bb, small_blind: sb, ante: a, ante_type: anteType.value, straddle: straddle.value, skip_sb: skipSb.checked, moving_button: movingBu.checked });

      const m = model.value;
      const previous = args.equity || {};
      const equity = { model: m };
      if (m === 'chip_ev') {
        if (raked.value === 'raked') {
          equity.rake = { fraction: numberOf(rakePercent, 'Rake %') / 100, type: rakeType.value };
          const cap = numberOf(rakeCap, 'The rake cap', { optional: true });
          if (cap != null) equity.rake.cap = cap;
        }
      } else {
        let list;
        try {
          list = parseNumberList(prizes.value);
        } catch (e) {
          prizes.focus();
          throw new Error(`Prizes: ${e.message}.`);
        }
        if (!list.length) {
          prizes.focus();
          throw new Error('Enter the prizes, or pick a structure.');
        }
        equity.payouts = list;
        if (bountyType.value === 'ko') equity.bounty = { type: 'knockout', amount: numberOf(koAmount, 'The bounty per player') };
        if (bountyType.value === 'pko') {
          equity.bounty = {
            type: 'progressive', factor: numberOf(pkoFactor, 'The share paid out') / 100,
            bounties: rows.map((r, i) => {
              const v = Number(r.bounty);
              if (r.bounty.trim() === '' || !Number.isFinite(v) || v < 0) throw new Error(`Enter the bounty on ${seatNames(rows.length, skipSb.checked)[i]} (column KO-T$).`);
              return v;
            }),
          };
        }
        if (m === 'fgs') {
          const f = fgsPrefs();
          // Auto Depth follows the depth rules of the preferences; with the rules off it is their fixed depth.
          if (autoDepth.checked && f.enabled) equity.depth_rules = f.rules;
          else if (autoDepth.checked) equity.depth = Math.max(1, Math.min(20, f.depth));
          else {
            equity.depth = numberOf(depth, 'Depth', { min: 1 });
            if (!Number.isInteger(equity.depth) || equity.depth > 19) {
              depth.focus();
              throw new Error('Depth must be a whole number from 1 to 19.');
            }
          }
          equity.depth_3way = numberOf(depth3, 'The 3-way depth');
          if (nextLevel.checked) equity.next_level = { at_depth: numberOf(nextAt, 'At depth', { min: 1 }), small_blind: numberOf(nextSb, 'New SB'), big_blind: numberOf(nextBb, 'New BB'), ante: numberOf(nextAnte, 'New antes', { optional: true }) ?? 0 };
        }
        if (m === 'mtt_icm') {
          equity.other_stacks = previous.other_stacks || [];
          if (bountyType.value === 'pko' && otherBounty.value.trim() !== '') equity.other_bounty = numberOf(otherBounty, 'The average bounty at the other tables');
        }
      }
      args.equity = equity;
      ctx.model.structureChips = chips;
    },
  };
}
