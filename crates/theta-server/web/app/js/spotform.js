// theta app: the preflop spot form (tournament or cash): presets, the table and its stacks,
// antes, payouts / ICM / FGS / satellite, bounties, the tree; and the spot it stands for (the nash
// arguments through spot.js / cash.js). The preflop page owns solving and the browser.
//
//   const form = createSpotForm({ onChange })   onChange() after every edit (saved already)
//   form.kindSeg            the Tournament / Cash switch (the page puts it above the form)
//   form.el                 the form's body; form.draw(extra) redraws it, extra() returns nodes appended
//   form.kind, form.tForm, form.cForm, form.current()  the forms (current() = the one shown)
//   form.labels()           seat labels of the current form
//   await form.memoryArgs() nash arguments for preflop_memory (engine monte_carlo for full trees)
//   await form.spot()       the spot to solve { kind, name, form, args, engine, iterations, seats, bb, model }
//   form.summaryOf(spot)    one line: players, stacks, ante, model, tree
//   form.openSpot(kind, f)  fill the form from a file's setup

import { PRESETS, defaultForm, applyPreset, spotOf, seatLabels, bubbleOf, capSettings } from './spot.js';
import { CASH_PRESETS, defaultCashForm, argsOf as cashArgsOf } from './cash.js';
import { h, clear, fmt, field, num, text, select, segmented, store } from './ui.js';

const MODELS = [['chip', 'Chip EV'], ['icm', 'ICM'], ['fgs', 'FGS'], ['satellite', 'Satellite']];

export function createSpotForm({ onChange = () => {} } = {}) {
  let kind = store.get('preflop.kind', 'tournament');
  let tForm = { ...defaultForm(), ...store.get('preflop.tForm', {}) };
  let cForm = { ...defaultCashForm(), ...store.get('preflop.cForm', {}) };
  let extraFn = () => [];
  const saveForms = () => { store.set('preflop.kind', kind); store.set('preflop.tForm', tForm); store.set('preflop.cForm', cForm); onChange(); };
  const formBody = h('div', { class: 'pane-body' });
  const kindSeg = segmented([['tournament', 'Tournament'], ['cash', 'Cash']], kind, (v) => { kind = v; saveForms(); drawForm(); }, { label: 'Game' });

  function drawForm(extra) {
    if (extra) extraFn = extra;
    if (kind === 'cash') drawCash();
    else drawTournament();
    formBody.append(...[].concat(extraFn() || []).filter(Boolean));
  }

  function seatsTable(form, { bounties = false, unit = 'bb' } = {}) {
    const labels = seatLabels(form.players);
    const rows = [h('span', { class: 'hdr' }, 'Seat'), h('span', { class: 'hdr' }, `Stack (${unit})`)];
    if (bounties) rows.push(h('span', { class: 'hdr' }, 'Bounty'));
    labels.forEach((l, i) => {
      rows.push(h('span', { class: 'seat-n' }, l));
      rows.push(num(form.stacks[i], { min: 0, step: 0.5, label: `${l} stack`, onInput: (v) => { form.stacks[i] = v; saveForms(); } }));
      if (bounties) rows.push(num(form.bounties?.[i] ?? '', { min: 0, label: `${l} bounty`, onInput: (v) => { form.bounties = form.bounties || []; form.bounties[i] = v; saveForms(); } }));
    });
    return h('div', { class: `seats${bounties ? '' : ' no-bounty'}` }, rows);
  }

  function setPlayers(form, n, fill) {
    form.players = n;
    form.stacks = Array.from({ length: n }, (_, i) => form.stacks[i] ?? fill);
    if (form.bounties) form.bounties = Array.from({ length: n }, (_, i) => form.bounties[i] ?? form.bounties[0] ?? 0);
  }

  function drawTournament() {
    const f = tForm;
    const presets = h('div', { class: 'presets' }, Object.entries(PRESETS).map(([id, p]) => {
      const b = h('button', { type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text }, p.title);
      b.addEventListener('click', () => { tForm = applyPreset(tForm, id); saveForms(); drawForm(); });
      return b;
    }));
    const players = select([2, 3, 4, 5, 6, 7, 8, 9].map((n) => [n, `${n} players`]), f.players, (v) => { setPlayers(f, Number(v), 20); f.preset = null; saveForms(); drawForm(); }, { label: 'Players at the table' });
    const anteSeg = segmented([['bb', 'BB ante'], ['all', 'Everyone'], ['none', 'None']], f.anteMode, (v) => { f.anteMode = v; saveForms(); drawForm(); }, { small: true, label: 'Ante' });
    const model = segmented(MODELS, f.model, (v) => { f.model = v; saveForms(); drawForm(); }, { label: 'Payout model' });
    const bubble = bubbleOf(f);
    const modelFields = [];
    if (f.model === 'icm' || f.model === 'fgs') {
      modelFields.push(
        h('div', { class: 'grid2' },
          field('Players left', num(f.left, { min: 2, step: 1, onInput: (v) => { f.left = v; saveForms(); } })),
          f.model === 'icm' ? field('Field avg stack (bb)', num(f.avgStack, { min: 1, onInput: (v) => { f.avgStack = v; saveForms(); } }), 'when more are left than seated') : h('span')),
        field('Payouts, 1st place first', text(f.payouts, { mono: true, onInput: (v) => { f.payouts = v; saveForms(); } }), 'Comma separated, any currency'));
    } else if (f.model === 'satellite') {
      modelFields.push(h('div', { class: 'grid3' },
        field('Players left', num(f.left, { min: 2, step: 1, onInput: (v) => { f.left = v; saveForms(); } })),
        field('Seats', num(f.satSeats, { min: 1, step: 1, onInput: (v) => { f.satSeats = v; saveForms(); } })),
        field('Seat value', num(f.satValue, { min: 0, onInput: (v) => { f.satValue = v; saveForms(); } }))),
      field('Field avg stack (bb)', num(f.avgStack, { min: 1, onInput: (v) => { f.avgStack = v; saveForms(); } })));
    }
    const bountySel = select([['none', 'No bounties'], ['pko', 'Progressive KO'], ['ko', 'Knockout'], ['mystery', 'Mystery']], f.bountyMode, (v) => { f.bountyMode = v; saveForms(); drawForm(); }, { label: 'Bounties' });
    const bountyFields = [];
    if (f.bountyMode === 'ko') bountyFields.push(field('Bounty per knockout', num(f.koAmount, { min: 0, onInput: (v) => { f.koAmount = v; saveForms(); } })));
    if (f.bountyMode === 'mystery') bountyFields.push(h('div', { class: 'grid2' }, field('Money in envelopes', num(f.mysteryPool, { onInput: (v) => { f.mysteryPool = v; saveForms(); } })), field('Envelopes left', num(f.mysteryEnvelopes, { step: 1, onInput: (v) => { f.mysteryEnvelopes = v; saveForms(); } }))));
    if (f.bountyMode === 'pko') bountyFields.push(field('Avg bounty of the field', num(f.otherBounty, { onInput: (v) => { f.otherBounty = v; saveForms(); } })));
    const tree = segmented([['pushfold', 'Push / fold'], ['full', 'Full tree']], f.engine, (v) => { f.engine = v; saveForms(); drawForm(); }, { label: 'Tree' });
    const treeFields = f.engine === 'full' ? [h('div', { class: 'grid2' },
      field('Open (bb)', num(f.openSize, { min: 1.5, step: 0.1, onInput: (v) => { f.openSize = v; saveForms(); } })),
      field('3-bet (x)', num(f.threeBet, { min: 2, step: 0.1, onInput: (v) => { f.threeBet = v; saveForms(); } }))),
    h('p', { class: 'note' }, 'Full trees are solved by Monte Carlo sampling: slower, with sampling noise. Push/fold is exact.')] : [];

    clear(formBody,
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Preset'), presets),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Table', players), seatsTable(f, { bounties: f.bountyMode === 'pko' }),
        h('div', { class: 'grid2' }, field('Small blind (bb)', num(f.sb, { min: 0, step: 0.1, onInput: (v) => { f.sb = v; saveForms(); } })),
          field('Ante (bb)', num(f.ante, { min: 0, step: 0.05, onInput: (v) => { f.ante = v; saveForms(); } }))),
        h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, h('span', { class: 'fld-l' }, 'Who posts the ante'), anteSeg),
        h('p', { class: 'small faint' }, f.anteMode === 'bb' ? `Big blind ante: the BB posts ${fmt.num(f.ante, 2)} bb for the table, from their stack, before the blind.` : f.anteMode === 'all' ? `Every player posts ${fmt.num(f.ante, 2)} bb, from their stack.` : 'No ante.')),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Payouts'), model, ...modelFields, bubble.text ? h('p', { class: 'small muted' }, bubble.text) : null,
        f.model !== 'chip' ? h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, h('span', { class: 'fld-l' }, 'Bounties'), bountySel) : null, ...bountyFields),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Tree'), tree, ...treeFields));
  }

  let caps = null;
  function drawCash() {
    const f = cForm;
    const presets = h('div', { class: 'presets' }, Object.entries(CASH_PRESETS).map(([id, p]) => {
      const b = h('button', { type: 'button', class: 'preset', 'aria-pressed': String(f.preset === id), title: p.text }, p.title);
      b.addEventListener('click', () => { cForm = { ...defaultCashForm(), ...p.form, preset: id, stacks: Array(p.form.players).fill(p.form.stack), name: p.title }; saveForms(); drawForm(); });
      return b;
    }));
    const players = select([2, 3, 4, 5, 6, 7, 8, 9].map((n) => [n, `${n} players`]), f.players, (v) => { setPlayers(f, Number(v), f.stack || 100 * f.bb); saveForms(); drawForm(); }, { label: 'Players' });
    clear(formBody,
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Preset'), presets),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Table', players), seatsTable(f, { unit: '$' }),
        h('div', { class: 'grid2' }, field('Small blind ($)', num(f.sb, { min: 0, onInput: (v) => { f.sb = v; saveForms(); } })), field('Big blind ($)', num(f.bb, { min: 0, onInput: (v) => { f.bb = v; saveForms(); } }))),
        h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: !!f.straddle, onchange: (e) => { f.straddle = e.target.checked; saveForms(); } }), f.thirdBlind ? 'Straddle on top of the third blind' : 'Straddle (2 bb)')),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Rake and caps'),
        h('div', { class: 'grid2' }, field('Rake (%)', num(f.rake, { min: 0, onInput: (v) => { f.rake = v; saveForms(); } })), field('Rake cap ($)', num(f.rakeCap, { min: 0, onInput: (v) => { f.rakeCap = v; saveForms(); } }))),
        field('Rake rule', select([['no_flop_no_drop', 'No flop, no drop'], ['full', 'Every pot'], ['gg_network', 'GG network']], f.rakeType, (v) => { f.rakeType = v; saveForms(); })),
        h('div', { class: 'grid2' }, field('Max bet ($)', num(f.maxBet, { min: 0, onInput: (v) => { f.maxBet = v; saveForms(); } })), field('Raises per street', num(f.maxRaises, { min: 0, step: 1, onInput: (v) => { f.maxRaises = v; saveForms(); } })))),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Sizes'),
        h('div', { class: 'grid2' }, field('Open (bb, + 1 bb a limper)', num(f.openSize, { min: 1.5, step: 0.5, onInput: (v) => { f.openSize = v; saveForms(); } })), field('3-bet (x)', num(f.threeBet, { min: 2, step: 0.1, onInput: (v) => { f.threeBet = v; saveForms(); } })))));
  }

  async function memoryArgs() {
    if (kind === 'cash') {
      caps ??= await capSettings().catch(() => ({}));
      const args = await cashArgsOf(cForm, caps || {});
      return cForm.engine === 'full' ? { ...args, engine: 'monte_carlo' } : args;
    }
    const sp = await spotOf(tForm);
    return sp.engine === 'monte_carlo' ? { ...sp.args, engine: 'monte_carlo' } : sp.args;
  }

  async function spot() {
    let s;
    if (kind === 'cash') {
      caps ??= await capSettings().catch(() => ({}));
      const args = await cashArgsOf(cForm, caps || {});
      s = {
        kind: 'cash', name: cForm.name || 'Cash game', form: structuredClone(cForm), args,
        engine: cForm.engine === 'full' ? 'monte_carlo' : 'enumerated', iterations: cForm.engine === 'full' ? cForm.samples : cForm.iterations || 150,
        seats: seatLabels(cForm.players), bb: Number(cForm.bb), increment: cForm.increment, model: 'chip',
      };
    } else {
      s = await spotOf(tForm);
    }
    s.summary = summaryOf(s);
    return s;
  }

  function summaryOf(spot) {
    const a = spot.args;
    const bb = a.big_blind;
    const stacks = a.stacks.map((s) => fmt.num(s / bb, 1)).join(' / ');
    const ante = a.ante ? `, ante ${fmt.num(a.ante / bb, 2)} bb (${a.ante_type === 'bb_ante_first' ? 'BB ante' : 'everyone'})` : '';
    const model = { chip_ev: 'Chip EV', icm: 'ICM', mtt_icm: 'MTT ICM', fgs: 'FGS' }[a.equity?.model] || a.equity?.model;
    return `${a.stacks.length}-handed, ${stacks} bb${ante}, ${model}${a.equity?.rake ? ', raked' : ''}${spot.engine === 'monte_carlo' ? ', full tree' : ', push/fold'}`;
  }

  return {
    el: formBody, kindSeg, draw: drawForm, memoryArgs, spot, summaryOf,
    get kind() { return kind; }, get tForm() { return tForm; }, get cForm() { return cForm; },
    current: () => (kind === 'cash' ? cForm : tForm),
    labels: () => seatLabels((kind === 'cash' ? cForm : tForm).players),
    openSpot(k, form) { kind = k; if (k === 'cash') cForm = { ...cForm, ...form }; else tForm = { ...tForm, ...form }; saveForms(); kindSeg.setValue(k); drawForm(); },
  };
}
