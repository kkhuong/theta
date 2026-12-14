// Wizard page "Betting Setup": engine, the preflop tree (push or fold, simple,
// advanced, scripted), betting after the flop, the abstraction, and the
// preview of the tree with its statistics. Labels, defaults and explanations
// of the settings come from the schema of the nash operation.

import { fs, run } from '../api.js';
import { h, clear, debounce, field, plain, bytes } from '../dom.js';
import { serverStatus, memoryFigures, tablesTitle } from '../memory.js';
import { pickFile } from '../widgets/filepicker.js';
import { confirmDialog } from '../widgets/modal.js';
import { createTabs } from '../widgets/tabs.js';
import { toast } from '../widgets/toast.js';
import { createTree } from '../widgets/tree.js';
import { createScriptSettings, settingsFromText, settingsText } from './wizard-settings.js';

const select = (options, attrs) => h('select', attrs, options.map(([value, label]) => h('option', { value }, label)));
const variantOf = (schema, type) => (schema?.oneOf || []).find((v) => v.properties?.type?.const === type) || { properties: {} };

const SYNTAX = {
  preflop: 'Preflop sizes, comma separated: "2.5bb" raise to 2.5 big blinds; "3.0x" three times the last bet or raise; "100%" a pot-sized raise; "all-in". "2.5bb + 1bb" adds 1 bb per limper or caller. Empty means no such raise except all-in where the tree needs one.',
  postflop: 'Postflop sizes, comma separated: "75%" of the pot; "75g" the geometric size closest to 75% pot; "2e" the geometric size that gets all-in with 2 bets; "3.0x" times the last bet or raise; "5bb" bet or raise to 5 big blinds; "all-in"; "-" for none.',
};

/**
 * A text input for a sizing, checked by the server as it is typed: it shows the notation HRC
 * keeps for the text, or that it is not a sizing. get() returns the text (null when empty).
 */
function sizingInput(kind, { label, placeholder = '', invalid }) {
  const input = h('input', { type: 'text', spellcheck: false, autocomplete: 'off', placeholder, 'aria-label': label, title: SYNTAX[kind] });
  const note = h('span', { class: 'sizing-note', 'aria-live': 'polite' });
  let state = 'ok';
  let seq = 0;
  const check = debounce(async () => {
    const text = input.value.trim();
    const mine = ++seq;
    if (text === '') {
      state = 'ok';
      note.textContent = '';
      input.removeAttribute('aria-invalid');
      return;
    }
    try {
      const [answer] = (await run('sizing_notation', { [kind]: [text] }))[kind];
      if (mine !== seq) return;
      state = answer.valid ? 'ok' : 'bad';
      input.setAttribute('aria-invalid', String(!answer.valid));
      note.textContent = answer.valid ? (answer.notation !== text ? `= ${answer.notation}` : '') : 'not a sizing';
      note.classList.toggle('bad', !answer.valid);
      if (answer.valid) input.dataset.notation = answer.notation;
    } catch {
      state = 'ok';
    }
    invalid?.();
  }, 220);
  input.addEventListener('input', () => { state = 'pending'; check(); });
  input.addEventListener('change', () => {
    // Leaving the field puts HRC's notation in, as its page does.
    setTimeout(() => {
      if (state === 'ok' && input.dataset.notation && input.value.trim() !== '') {
        input.value = input.dataset.notation;
        note.textContent = '';
      }
    }, 300);
  });
  return {
    el: h('span', { class: 'sizing' }, input, note), input,
    get: () => (input.value.trim() === '' ? null : input.value.trim()),
    set(value) {
      input.value = value ?? '';
      delete input.dataset.notation;
      note.textContent = '';
      input.removeAttribute('aria-invalid');
      state = 'ok';
    },
    bad: () => state === 'bad',
    label,
  };
}

const smallNumber = (label, attrs = {}) => h('input', { type: 'number', step: 'any', 'aria-label': label, ...attrs });

export function createBettingPage(ctx) {
  const treeSchema = ctx.schema?.properties?.tree;
  const postSchema = ctx.schema?.properties?.postflop;
  const sizings = [];
  const track = (s, group) => { s.group = group; sizings.push(s); return s; };

  // ---- engine ----
  const engine = select([['monte_carlo', 'Monte Carlo'], ['enumerated', 'Enumerated']]);
  const maxActive = h('input', { type: 'number', min: 2, max: 10, step: 1, placeholder: 'all' });
  const checkNodes = select([['auto', 'Auto (HRC\'s choice)'], ['plain', 'No fold'], ['check_down', 'Fold, then checked down'], ['fold_tree', 'Fold with play after it, once'], ['fold', 'Fold wherever it arises']]);

  // ---- preflop ----
  const treeType = select([['push_fold', 'Push or fold'], ['simple', 'Simple'], ['general', 'Advanced'], ['script', 'Scripted']], { 'aria-label': 'Preflop betting' });
  const simpleDef = variantOf(treeSchema, 'simple').properties;
  const generalDef = variantOf(treeSchema, 'general').properties;
  const RAISES = ['Open', '3-bet', '4-bet', '5-bet'];
  const FLATS = ['Limps', 'Open', '3-bet', '4-bet', '5-bet'];
  const simple = {
    sizes: RAISES.map((r) => track(sizingInput('preflop', { label: `${r} sizing`, placeholder: 'all-in' }), 'simple')),
    flats: FLATS.map((f) => smallNumber(`Flats allowed against ${f}`, { min: 0, max: 9, step: 1 })),
    threshold: smallNumber('All-in Threshold %', { min: 0, max: 100 }),
    sbComplete: h('input', { type: 'checkbox' }),
  };
  const GENERAL_SIZES = [
    ['Opening sizes', [['sizes_open_others', 'General'], ['sizes_open_bu', 'BU'], ['sizes_open_sb', 'SB'], ['sizes_open_bb', 'BB'], ['sizes_open_bb_vs_sb', 'BB vs SB']]],
    ['3-bets', [['sizes_3bet_ip', 'IP'], ['sizes_3bet_bb_vs_sb', 'BB vs SB'], ['sizes_3bet_bb_vs_other', 'BB vs others'], ['sizes_3bet_sb_vs_bb', 'SB vs BB'], ['sizes_3bet_sb_vs_other', 'SB vs others'], ['sizes_3bet_oop', 'Other OOP']]],
    ['4-bets', [['sizes_4bet_ip', 'IP'], ['sizes_4bet_oop', 'OOP']]],
    ['5-bets', [['sizes_5bet_ip', 'IP'], ['sizes_5bet_oop', 'OOP']]],
  ];
  const general = {
    sizes: Object.fromEntries(GENERAL_SIZES.flatMap(([group, list]) => list.map(([key, name]) => [key, track(sizingInput('preflop', { label: `${group}: ${name}`, placeholder: 'none' }), 'general')]))),
    flats: FLATS.map((f) => smallNumber(`Flats allowed against ${f}`, { min: 0, max: 9, step: 1 })),
    threshold: smallNumber('All-in Threshold %', { min: 0, max: 100 }),
    spr: smallNumber('Add all-in SPR'),
    sbComplete: h('input', { type: 'checkbox' }),
    coldCalls: h('input', { type: 'checkbox' }),
    closingFlats: h('input', { type: 'checkbox' }),
  };
  const scriptSource = h('textarea', { rows: 14, spellcheck: false, class: 'script-source', placeholder: 'function getSizingsPreflop(ctx) { ... }' });
  const scriptSettings = createScriptSettings();
  scriptSource.addEventListener('input', () => scriptSettings.setSource(scriptSource.value));
  const scriptFile = h('span', { class: 'hint' });
  let scriptPath = null;

  const sizingRow = (name, s) => h('div', { class: 'sizing-row' }, h('span', { class: 'sizing-name' }, name), s.el);
  const flatsRow = (inputs) => h('div', { class: 'flats-row' }, FLATS.map((f, i) => h('label', null, f, inputs[i])));
  const describe = (def, key) => def[key]?.description || '';

  const simpleBox = h('div', { class: 'tree-config' },
    h('fieldset', null, h('legend', null, 'Sizing'), RAISES.map((r, i) => sizingRow(r, simple.sizes[i])), h('p', { class: 'hint' }, 'Empty is all-in.')),
    h('fieldset', null, h('legend', null, 'Flats allowed per raise'), flatsRow(simple.flats), h('p', { class: 'hint' }, describe(simpleDef, 'allowed_flats_per_raise'))),
    h('div', { class: 'field-row two' }, field('All-in Threshold %', simple.threshold, describe(simpleDef, 'preflop_allin_threshold')), field('Add SB complete', simple.sbComplete, describe(simpleDef, 'allow_sb_complete'))));
  const generalBox = h('div', { class: 'tree-config' },
    h('div', { class: 'sizing-groups' }, GENERAL_SIZES.map(([group, list]) => h('fieldset', null, h('legend', null, group), list.map(([key, name]) => sizingRow(name, general.sizes[key]))))),
    h('fieldset', null, h('legend', null, 'Allowed flats per raise'), flatsRow(general.flats), h('p', { class: 'hint' }, describe(generalDef, 'allowed_flats_per_raise'))),
    h('div', { class: 'field-row two' }, field('All-in Threshold %', general.threshold, describe(generalDef, 'preflop_allin_threshold')), field('Add all-in SPR', general.spr, describe(generalDef, 'preflop_add_allin_spr'))),
    h('div', { class: 'field-row' }, field('Add SB complete', general.sbComplete, describe(generalDef, 'allow_sb_complete')), field('Cold calls', general.coldCalls, describe(generalDef, 'allow_cold_calls')), field('Closing flats', general.closingFlats, describe(generalDef, 'allow_flats_closing_action'))));

  async function loadScript(path) {
    scriptSource.value = await fs.readText(path);
    scriptSettings.setSource(scriptSource.value);
    scriptPath = path;
    scriptFile.textContent = path;
  }
  const scriptBox = h('div', { class: 'tree-config' },
    h('p', { class: 'hint' }, 'A tree building script as HRC loads them (JavaScript): it decides the preflop and the postflop betting. See "Tree scripts" in the README.'),
    h('div', { class: 'tool-row' },
      h('button', { type: 'button', class: 'small', onclick: async () => { const path = await pickFile({ title: 'Load a tree building script', filters: [{ label: 'Scripts', ext: ['js'] }] }); if (path) loadScript(path).catch((e) => ctx.showError(e.message)); } }, 'Load script...'),
      h('button', { type: 'button', class: 'small', onclick: () => (scriptPath ? loadScript(scriptPath).then(() => toast('Script read again'), (e) => ctx.showError(e.message)) : toast('No script file has been loaded')) }, 'Reload script'),
      h('button', { type: 'button', class: 'small', onclick: () => { scriptSource.value = ''; scriptSettings.set({}, ''); scriptPath = null; scriptFile.textContent = ''; } }, 'Clear script'),
      scriptFile),
    field('Script', scriptSource), h('h3', null, 'Script settings'), scriptSettings.el);
  const pushBox = h('p', { class: 'hint' }, 'Every player folds or moves all-in.');
  const preflopHelp = h('details', { class: 'more' }, h('summary', null, 'Sizing syntax'), h('p', { class: 'hint' }, SYNTAX.preflop));

  // ---- postflop ----
  const postType = select([['off', 'Off - Postflop is checked down'], ['basic', 'Simple - Basic settings to control Postflop betting'], ['general', 'Advanced - Detailed settings']], { 'aria-label': 'Postflop betting' });
  const STREET_CHOICES = [['0', 'Preflop'], ['1', 'Flop'], ['2', 'Turn'], ['3', 'River']];

  /** Builds the Heads-Up / Multiway table of one postflop variant from its schema. */
  function postflopTable(type) {
    const def = variantOf(postSchema, type).properties;
    const controls = {};
    const rows = [];
    for (const [key, spec] of Object.entries(def)) {
      if (key === 'type' || key === 'postflop_allow_donk_prev_aggression') continue;
      const d = spec.default;
      const title = spec.title || key;
      if (key === 'postflop_allow_donk') {
        const pair = [0, 1].map((i) => select([['always', 'Always'], ['limited', 'Limited'], ['never', 'Never']], { 'aria-label': `Donk Bets, ${i ? 'multiway' : 'heads-up'}` }));
        controls[key] = {
          get: () => ({ postflop_allow_donk: pair.map((s) => s.value === 'always'), postflop_allow_donk_prev_aggression: pair.map((s) => s.value !== 'never') }),
          set(values) {
            const always = values.postflop_allow_donk ?? d;
            const limited = values.postflop_allow_donk_prev_aggression ?? def.postflop_allow_donk_prev_aggression?.default ?? [true, true];
            pair.forEach((s, i) => { s.value = always[i] ? 'always' : limited[i] ? 'limited' : 'never'; });
          },
        };
        rows.push(h('tr', { title: spec.description }, h('th', { scope: 'row' }, 'Donk Bets'), pair.map((s) => h('td', null, s))));
        continue;
      }
      if (key === 'postflop_force_checkdown_after') {
        const picks = d.map((_, i) => select(STREET_CHOICES, { 'aria-label': `Final betting round in ${i + 2}-way pots` }));
        controls[key] = { get: () => ({ [key]: picks.map((s) => Number(s.value)) }), set: (values) => picks.forEach((s, i) => { s.value = String((values[key] ?? d)[i] ?? 0); }), picks };
        rows.push(h('tr', { title: spec.description }, h('th', { scope: 'row' }, title), h('td', { colSpan: 2 }, h('div', { class: 'checkdown-row' }, picks.map((s, i) => h('label', null, `${i + 2}-way`, s))))));
        continue;
      }
      if (!Array.isArray(d) || d.length !== 2) continue;
      const names = ['heads-up', 'multiway'];
      let pair;
      if (Array.isArray(d[0])) {
        pair = [0, 1].map((i) => h('input', { type: 'text', spellcheck: false, 'aria-label': `${title}, ${names[i]}`, placeholder: 'e.g. 33, 66' }));
        controls[key] = {
          get: () => ({ [key]: pair.map((input, i) => input.value.split(/[\s,;]+/).filter(Boolean).map((t) => { const v = Number(t); if (!Number.isFinite(v)) { input.focus(); throw new Error(`${title} (${names[i]}): "${t}" is not a number.`); } return v; })) }),
          set: (values) => pair.forEach((input, i) => { input.value = ((values[key] ?? d)[i] || []).join(', '); }),
        };
      } else if (typeof d[0] === 'number') {
        pair = [0, 1].map((i) => smallNumber(`${title}, ${names[i]}`));
        controls[key] = {
          get: () => ({ [key]: pair.map((input, i) => { const v = input.value.trim() === '' ? d[i] : Number(input.value); if (!Number.isFinite(v)) { input.focus(); throw new Error(`${title} (${names[i]}) is not a number.`); } return v; }) }),
          set: (values) => pair.forEach((input, i) => { const v = (values[key] ?? d)[i]; input.value = key === 'postflop_max_bets_per_street' && v === -1 ? '' : v; }),
        };
        if (key === 'postflop_max_bets_per_street') {
          pair.forEach((input) => { input.placeholder = 'no limit'; input.min = 1; input.step = 1; });
          controls[key].get = () => ({ [key]: pair.map((input) => (input.value.trim() === '' ? -1 : Number(input.value))) });
        }
      } else {
        const inputs = [0, 1].map((i) => track(sizingInput('postflop', { label: `${title}, ${names[i]}`, placeholder: d[i] == null ? 'default' : '' }), `post-${type}`));
        pair = inputs.map((s) => s.el);
        controls[key] = { get: () => ({ [key]: inputs.map((s) => s.get()) }), set: (values) => inputs.forEach((s, i) => s.set((values[key] ?? d)[i])) };
      }
      rows.push(h('tr', { title: spec.description }, h('th', { scope: 'row' }, title), pair.map((c) => h('td', null, c))));
    }
    const el = h('div', { class: 'table-wrap' }, h('table', { class: 'data postflop-table' },
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Setting'), h('th', { scope: 'col' }, 'Heads-Up'), h('th', { scope: 'col' }, 'Multiway'))), h('tbody', null, rows)),
    h('p', { class: 'hint' }, 'Hover a row for its explanation.'));
    return {
      el, controls,
      get: () => Object.assign({ type }, ...Object.values(controls).map((c) => c.get())),
      set: (values = {}) => Object.values(controls).forEach((c) => c.set(values)),
    };
  }
  const post = { basic: postflopTable('basic'), general: postflopTable('general') };
  const postHelp = h('details', { class: 'more' }, h('summary', null, 'Sizing syntax'), h('p', { class: 'hint' }, SYNTAX.postflop));
  const postNote = h('p', { class: 'hint' });

  // ---- abstraction ----
  const BUCKETS = [64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384];
  const DEFAULT_BUCKETS = [1024, 256, 256];
  const buckets = ['Flop', 'Turn', 'River'].map((street, i) => select(BUCKETS.map((b) => [String(b), `${b}${b === DEFAULT_BUCKETS[i] ? ' (default)' : ''}`]), { 'aria-label': `${street} buckets` }));
  const byClass = h('input', { type: 'checkbox' });
  const abstractionBox = h('fieldset', { class: 'betting-abstraction' }, h('legend', null, 'Abstractions'),
    h('div', { class: 'field-row' }, ['Flop', 'Turn', 'River'].map((street, i) => field(`${street} buckets`, buckets[i]))),
    h('p', { class: 'hint' }, 'Hands that share a bucket share a strategy after the flop. More buckets need more memory and more samples to converge, and give finer strategies. These use HRC\'s abstraction files.'),
    field('Group hands by preflop class instead', byClass, 'Crude, but needs no abstraction files.'));

  // ---- preview ----
  const stats = h('div', { class: 'tree-stats' });
  const previewNote = h('p', { class: 'hint' });
  let previewData = null;
  const previewTree = createTree({
    label: 'Preview of the tree',
    emptyText: 'Press "Build preview".',
    key: (row) => `${row.d}#${row.a}`,
    children(row) {
      const child = previewData.childOf.get(`${row.d}#${row.a}`);
      return child == null ? [] : previewData.decisions[child].actions.map((_, a) => ({ d: child, a }));
    },
    columns: [
      { title: 'Action', render: (row) => { const action = previewData.decisions[row.d].actions[row.a]; return `${action.label.trim()}${action.all_in ? ' (all-in)' : ''}`; } },
      { title: 'Amt [BB]', class: 'numeric', render: (row) => { const action = previewData.decisions[row.d].actions[row.a]; return action.kind === 'fold' || action.kind === 'check' ? '' : action.amount_text.trim(); } },
      { title: 'Player', render: (row) => previewData.decisions[row.d].position },
      { title: 'Street', render: (row) => previewData.decisions[row.d].street_name },
    ],
  });

  async function buildPreview() {
    ctx.showError('');
    let args;
    try {
      args = read();
    } catch (e) {
      ctx.showError(e.message);
      return;
    }
    previewNote.textContent = 'Building the tree...';
    clear(stats);
    const started = performance.now();
    try {
      const nash = { ...ctx.model.args, ...args };
      const preview = await run('tree_preview', { nash });
      const ms = performance.now() - started;
      previewData = { decisions: preview.decisions, childOf: new Map(preview.decisions.filter((d) => d.parent).map((d) => [`${d.parent[0]}#${d.parent[1]}`, d.index])) };
      previewTree.collapseAll();
      previewTree.setRoots(preview.decisions.length ? preview.decisions[0].actions.map((_, a) => ({ d: 0, a })) : []);
      previewNote.textContent = `Built in ${plain(ms, 0)} ms.`;
      const c = preview.counts;
      const rows = [['Preflop decisions', c.preflop], ['Flop decisions', c.flop], ['Turn decisions', c.turn], ['River decisions', c.river], ['Decisions in total', c.decisions], ['Ends', c.ends], ['Total nodes', c.nodes]];
      const table = h('table', { class: 'data settings' }, h('caption', null, 'Tree statistics'), h('tbody', null, rows.map(([k, v]) => h('tr', null, h('th', { scope: 'row' }, k), h('td', { class: 'numeric' }, plain(v, 0))))));
      stats.append(table);
      if (!c.decisions) stats.append(h('p', { class: 'note warn' }, 'The tree is empty: nobody has a decision.'));
      if (nash.engine === 'monte_carlo') {
        const memory = (await run('nash', { ...nash, estimate_only: true })).memory;
        // The headline is what this program will use: its own bytes for the tree and the lookup
        // tables the run loads. HRC's figure for the tree follows, labelled as HRC's.
        const f = memoryFigures(memory);
        const need = bytes(f.needed);
        table.tBodies[0].append(
          h('tr', { class: 'memory-need' }, h('th', { scope: 'row' }, 'Memory needed'), h('td', { class: 'numeric' }, h('strong', null, need))),
          h('tr', null, h('th', { scope: 'row' }, '  Tree'), h('td', { class: 'numeric' }, bytes(f.tree))),
          ...Object.entries(memory.own?.streets || {}).map(([street, s]) => h('tr', null, h('th', { scope: 'row' }, `    ${street}`), h('td', { class: 'numeric' }, bytes(s.bytes)))),
          memory.own?.ends ? h('tr', null, h('th', { scope: 'row' }, '    ends'), h('td', { class: 'numeric' }, bytes(memory.own.ends.bytes))) : '',
          h('tr', { title: tablesTitle(memory) }, h('th', { scope: 'row' }, '  Lookup tables (shared by all runs)'), h('td', { class: 'numeric' }, bytes(f.tables))),
          ...f.parts.map((p) => h('tr', null, h('th', { scope: 'row' }, `    ${p.name}`), h('td', { class: 'numeric' }, bytes(p.bytes)))),
          h('tr', { class: 'secondary', title: 'HRC\'s own formula for the tree, modelled on its Java process. It contains no lookup tables. This program needs the figures above.' },
            h('th', { scope: 'row' }, 'HRC\'s estimate of the tree'), h('td', { class: 'numeric' }, `${memory.size} (${bytes(memory.bytes)})`)));
        // HRC compares the tree with the memory it has; here that is what the server's machine has free.
        const available = (await serverStatus())?.memory?.available;
        if (available != null) {
          table.tBodies[0].append(h('tr', null, h('th', { scope: 'row' }, 'Memory available on the server\'s machine'), h('td', { class: 'numeric' }, bytes(available))));
          if (f.needed > available) stats.append(h('p', { class: 'note warn' }, `This tree needs about ${need} of memory (tree ${bytes(f.tree)} and lookup tables ${bytes(f.tables)}); the server's machine only has ${bytes(available)} available. Reduce the sizes, the flats or the buckets, or the calculation may become very slow or fail.`));
        } else if (f.needed > 8 * 2 ** 30) {
          stats.append(h('p', { class: 'note warn' }, `This tree needs about ${need} of memory. Make sure the machine has that much, or reduce the sizes, the flats or the buckets.`));
        }
      }
    } catch (e) {
      previewNote.textContent = '';
      previewData = null;
      previewTree.setRoots([]);
      ctx.showError(e.message);
    }
  }

  const previewBox = h('div', null,
    h('div', { class: 'tool-row' }, h('button', { type: 'button', class: 'primary', onclick: buildPreview }, 'Build preview'),
      h('button', { type: 'button', class: 'small', onclick: () => previewTree.expandAll(500) }, 'Expand all'), h('button', { type: 'button', class: 'small', onclick: () => previewTree.collapseAll() }, 'Collapse'), previewNote),
    h('div', { class: 'preview-layout' }, h('div', { class: 'tree-scroll' }, previewTree.el), stats));

  /** HRC's load, save and reset of one tab: its "*.preflop.js" and "*.postflop.js" settings files. */
  function tabTools(kind) {
    const name = kind === 'preflop' ? 'Preflop' : 'Postflop';
    const filters = [{ label: `${name} settings`, ext: ['js'] }];
    return h('div', { class: 'tool-row' },
      h('button', {
        type: 'button', class: 'small', title: `Load ${name} configuration settings from a file HRC or this page saved (*.${kind}.js)`,
        async onclick() {
          const path = await pickFile({ title: `Load ${name} configuration settings`, filters });
          if (!path) return;
          try {
            const loaded = await settingsFromText(kind, await fs.readText(path));
            if (kind === 'preflop') showTree(loaded.tree);
            else showPostflop(loaded.postflop, byClass.checked ? 'classes' : buckets.map((b) => b.value).join(','));
            sync();
            toast(`${name} settings loaded`);
          } catch (e) {
            ctx.showError(`${path}: ${e.message}`);
          }
        },
      }, `Load ${name} settings...`),
      h('button', {
        type: 'button', class: 'small', title: `Save ${name} configuration settings as HRC does (*.${kind}.js)`,
        async onclick() {
          try {
            const text = await settingsText(kind, read());
            const path = await pickFile({ mode: 'save', title: `Save ${name} configuration settings`, filters, name: `unnamed.${kind}.js` });
            if (!path) return;
            await fs.write(path, text, true);
            toast(`Saved ${path}`);
          } catch (e) {
            ctx.showError(e.message);
          }
        },
      }, `Save ${name} settings...`),
      h('button', {
        type: 'button', class: 'small',
        async onclick() {
          if (!(await confirmDialog(`Put the ${name} settings back to their defaults?`, { title: 'Reset settings', okLabel: 'Reset' }))) return;
          if (kind === 'preflop') showTree({ type: treeType.value });
          else showPostflop({ type: postType.value }, 'default');
          sync();
        },
      }, `Reset ${name}`));
  }

  // ---- layout ----
  const preflopBody = h('div', null, pushBox, simpleBox, generalBox, scriptBox);
  const postBody = h('div', null, post.basic.el, post.general.el);
  const tabs = createTabs({
    label: 'Betting setup',
    tabs: [
      { id: 'preflop', title: 'Preflop', create: () => h('div', null, tabTools('preflop'), field('Preflop betting', treeType), preflopBody, preflopHelp, field('When a player may check or raise before the flop', checkNodes, ctx.schema?.properties?.check_nodes?.description)) },
      { id: 'postflop', title: 'Postflop', create: () => h('div', null, tabTools('postflop'), field('Postflop betting', postType), postNote, postBody, postHelp, abstractionBox) },
      { id: 'preview', title: 'Preview', create: () => previewBox, onShow: () => { if (!previewData) buildPreview(); } },
    ],
  });

  function sync() {
    const mc = engine.value === 'monte_carlo';
    const type = treeType.value;
    pushBox.hidden = type !== 'push_fold';
    simpleBox.hidden = type !== 'simple';
    generalBox.hidden = type !== 'general';
    scriptBox.hidden = type !== 'script';
    preflopHelp.hidden = type === 'push_fold' || type === 'script';
    const scripted = type === 'script';
    postType.disabled = !mc || scripted;
    const shown = mc && !scripted ? postType.value : 'off';
    post.basic.el.hidden = shown !== 'basic';
    post.general.el.hidden = shown !== 'general';
    postHelp.hidden = shown !== 'general';
    abstractionBox.hidden = !mc || (shown === 'off' && !scripted);
    for (const s of buckets) s.disabled = byClass.checked;
    postNote.textContent = !mc ? 'Betting after the flop needs the Monte Carlo engine; the enumerated engine stops at the flop.' : scripted ? 'The script decides the betting after the flop.' : '';
    maxActive.placeholder = mc ? 'all' : '3';
    maxActive.max = mc ? 10 : 3;
    // The entries HRC offers: pots up to the smaller of max players and the players of the hand.
    const players = Math.min(Number(maxActive.value) || 10, (ctx.model.args.stacks || []).length || 10);
    for (const table of Object.values(post)) table.controls.postflop_force_checkdown_after?.picks.forEach((pick, i) => { pick.parentElement.hidden = i + 2 > Math.max(2, players); });
    previewData = null;
  }
  for (const input of [engine, treeType, postType, byClass, maxActive]) input.addEventListener('change', sync);

  function defaultsOf(def) {
    return Object.fromEntries(Object.entries(def).filter(([k, v]) => k !== 'type' && 'default' in v).map(([k, v]) => [k, structuredClone(v.default)]));
  }

  function showTree(tree = { type: 'push_fold' }) {
    treeType.value = tree.type || 'push_fold';
    const s = { ...defaultsOf(simpleDef), ...(tree.type === 'simple' ? tree : {}) };
    simple.sizes.forEach((input, i) => input.set(s.preflop_sizes?.[i] === 'all-in' ? null : s.preflop_sizes?.[i]));
    simple.flats.forEach((input, i) => { input.value = s.allowed_flats_per_raise?.[i] ?? 0; });
    simple.threshold.value = s.preflop_allin_threshold ?? 40;
    simple.sbComplete.checked = !!s.allow_sb_complete;
    const g = { ...defaultsOf(generalDef), ...(tree.type === 'general' ? tree : {}) };
    for (const [key, input] of Object.entries(general.sizes)) input.set(g[key]);
    general.flats.forEach((input, i) => { input.value = g.allowed_flats_per_raise?.[i] ?? 0; });
    general.threshold.value = g.preflop_allin_threshold ?? 40;
    general.spr.value = g.preflop_add_allin_spr ?? 7;
    general.sbComplete.checked = !!g.allow_sb_complete;
    general.coldCalls.checked = !!g.allow_cold_calls;
    general.closingFlats.checked = !!g.allow_flats_closing_action;
    scriptSource.value = tree.type === 'script' ? tree.source || '' : '';
    scriptSettings.set(tree.type === 'script' ? tree.settings : {}, scriptSource.value);
  }

  function showPostflop(postflop = { type: 'off' }, abstraction) {
    postType.value = postflop.type || 'off';
    post.basic.set(postflop.type === 'basic' ? postflop : {});
    post.general.set(postflop.type === 'general' ? postflop : {});
    const text = String(abstraction ?? 'default');
    byClass.checked = text === 'classes';
    const parts = /^\d+(,\s*\d+){0,2}$/.test(text) ? text.split(',').map((t) => Number(t)) : DEFAULT_BUCKETS;
    buckets.forEach((s, i) => { s.value = String(BUCKETS.includes(parts[i] ?? parts[0]) ? parts[i] ?? parts[0] : DEFAULT_BUCKETS[i]); });
  }

  const flatsOf = (inputs) => inputs.map((input, i) => {
    const v = input.value.trim() === '' ? 0 : Number(input.value);
    if (!Number.isInteger(v) || v < 0 || v > 9) {
      input.focus();
      throw new Error(`Flats against ${FLATS[i]}: enter a whole number from 0 to 9.`);
    }
    return v;
  });
  const numberIn = (input, label, fallback) => {
    if (input.value.trim() === '') return fallback;
    const v = Number(input.value);
    if (!Number.isFinite(v)) {
      input.focus();
      throw new Error(`${label} is not a number.`);
    }
    return v;
  };

  /** The page's inputs as nash arguments: engine, max_active, check_nodes, tree, postflop, abstraction. */
  function read() {
    const mc = engine.value === 'monte_carlo';
    const inUse = new Set([treeType.value, mc && treeType.value !== 'script' ? `post-${postType.value}` : '']);
    const bad = sizings.find((s) => s.bad() && inUse.has(s.group));
    if (bad) {
      bad.input.focus();
      throw new Error(`${bad.label}: "${bad.input.value}" is not a sizing.`);
    }
    const out = { engine: engine.value, check_nodes: checkNodes.value };
    const limit = numberIn(maxActive, 'Max players', undefined);
    out.max_active = limit;
    if (limit != null && (!Number.isInteger(limit) || limit < 2 || (!mc && limit > 3))) {
      maxActive.focus();
      throw new Error(mc ? 'Max players: enter a whole number of at least 2.' : 'Max players: the enumerated engine allows 2 or 3 players in a pot.');
    }
    const type = treeType.value;
    if (type === 'push_fold') out.tree = { type };
    else if (type === 'simple') {
      out.tree = { type, preflop_sizes: simple.sizes.map((s) => s.get() ?? 'all-in'), allowed_flats_per_raise: flatsOf(simple.flats), preflop_allin_threshold: numberIn(simple.threshold, 'All-in Threshold %', 40), allow_sb_complete: simple.sbComplete.checked };
    } else if (type === 'general') {
      out.tree = {
        type, ...Object.fromEntries(Object.entries(general.sizes).map(([key, s]) => [key, s.get()])), allowed_flats_per_raise: flatsOf(general.flats),
        preflop_allin_threshold: numberIn(general.threshold, 'All-in Threshold %', 40), preflop_add_allin_spr: numberIn(general.spr, 'Add all-in SPR', 7),
        allow_sb_complete: general.sbComplete.checked, allow_cold_calls: general.coldCalls.checked, allow_flats_closing_action: general.closingFlats.checked,
      };
    } else {
      if (scriptSource.value.trim() === '') {
        scriptSource.focus();
        throw new Error('Load or enter a tree building script.');
      }
      out.tree = { type: 'script', source: scriptSource.value, settings: scriptSettings.get() };
    }
    const postflop = mc && type !== 'script' ? postType.value : 'off';
    out.postflop = postflop === 'off' ? (type === 'script' ? undefined : { type: 'off' }) : post[postflop].get();
    out.abstraction = mc && (postflop !== 'off' || type === 'script') ? (byClass.checked ? 'classes' : buckets.map((s) => s.value).join(',')) : undefined;
    return out;
  }

  function show({ args }) {
    engine.value = args.engine || 'monte_carlo';
    maxActive.value = args.max_active ?? '';
    checkNodes.value = args.check_nodes || 'auto';
    showTree(args.tree);
    showPostflop(args.postflop, args.abstraction);
    sync();
  }

  const settingsTools = h('div', { class: 'tool-row' },
    h('button', {
      type: 'button', class: 'small', title: 'Read the betting settings from a file written by "Save settings"',
      async onclick() {
        const path = await pickFile({ title: 'Load betting settings', filters: [{ label: 'Betting settings', ext: ['json'] }] });
        if (!path) return;
        try {
          const saved = JSON.parse(await fs.readText(path));
          const from = saved.nash || saved;
          if (!from.tree && !from.postflop) throw new Error('the file has neither "tree" nor "postflop"');
          show({ args: { ...ctx.model.args, engine: engine.value, max_active: from.max_active, check_nodes: from.check_nodes, tree: from.tree, postflop: from.postflop, abstraction: from.abstraction } });
          toast('Betting settings loaded');
        } catch (e) {
          ctx.showError(`${path}: ${e.message}`);
        }
      },
    }, 'Load all settings...'),
    h('button', {
      type: 'button', class: 'small',
      async onclick() {
        try {
          const { engine: _engine, ...settings } = read();
          const path = await pickFile({ mode: 'save', title: 'Save betting settings', filters: [{ label: 'Betting settings', ext: ['json'] }], name: 'betting.json' });
          if (!path) return;
          await fs.write(path, JSON.stringify(settings, null, 2), true);
          toast(`Saved ${path}`);
        } catch (e) {
          ctx.showError(e.message);
        }
      },
    }, 'Save all settings...'),
    h('button', {
      type: 'button', class: 'small',
      async onclick() {
        if (!(await confirmDialog('Put every betting setting back to its default?', { title: 'Reset settings', okLabel: 'Reset' }))) return;
        const type = treeType.value;
        showTree({ type });
        showPostflop({ type: postType.value }, 'default');
        sync();
      },
    }, 'Reset all to defaults'));

  const el = h('div', { class: 'wizard-betting', hidden: true },
    h('div', { class: 'panel' }, h('h2', null, 'Engine'),
      h('div', { class: 'field-row' }, field('Engine', engine, 'Enumerated: exact, preflop only, at most three players per pot. Monte Carlo: any tree, sampled.', 'betting-engine-field'), field('Max players per pot', maxActive, 'Empty: every player (Monte Carlo) or three (enumerated).'), h('div', null)),
      settingsTools),
    h('div', { class: 'panel' }, tabs.el));

  return {
    id: 'betting', title: 'Betting Setup', el, show,
    enter: sync,
    leave({ args }) {
      const settings = read();
      for (const key of ['tree', 'postflop', 'abstraction', 'max_active', 'check_nodes']) delete args[key];
      for (const [key, value] of Object.entries(settings)) if (value !== undefined) args[key] = value;
    },
  };
}
