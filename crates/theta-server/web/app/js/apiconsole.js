// theta app: the API console. Every operation the server lists (GET /api/operations), but those of a paused feature (paused.js), called with
// JSON arguments; the reply's text and JSON. A draft per operation starts as a skeleton of its
// required arguments. ⌘/Ctrl+Enter runs. The command line (theta call) and MCP run the same.
//
//   consoleTool()  the Tools page tab: { el, run }

import { getOperations, call } from './api.js';
import { h, clear, field, button, store, copyText, showProblem } from './ui.js';
import { isOperationPaused } from './paused.js';

const SHOWN = 200_000;

/** A starting point for the arguments: the required properties with empty values. */
export function skeleton(schema) {
  const value = {};
  for (const name of schema?.required || []) {
    const p = schema.properties?.[name] || {};
    if (p.default !== undefined) value[name] = p.default;
    else if (p.type === 'string') value[name] = '';
    else if (p.type === 'number' || p.type === 'integer') value[name] = 0;
    else if (p.type === 'boolean') value[name] = false;
    else if (p.type === 'array') value[name] = [];
    else value[name] = null;
  }
  return value;
}

export function consoleTool() {
  let ops = [];
  let current = null;
  const drafts = new Map(Object.entries(store.get('tools.console.drafts', {})));
  const search = h('input', { type: 'search', placeholder: 'Filter operations', 'aria-label': 'Filter operations' });
  const sel = h('select', { 'aria-label': 'Operation', size: 12, class: 'tl-ops' });
  const desc = h('p', { class: 'small muted tl-desc' });
  const schemaEl = h('pre', { class: 'mono small tl-pre' });
  const args = h('textarea', { class: 'mono', rows: 10, spellcheck: 'false', 'aria-label': 'Arguments (JSON)' });
  const status = h('span', { class: 'small muted', role: 'status' });
  const errEl = h('p', { class: 'err', role: 'alert', hidden: true });
  const out = h('div', { class: 'tl-out' });
  const runBtn = button('Run', () => runIt(), { kind: 'primary', keys: '⌘↵' });

  function drawList() {
    const t = search.value.trim().toLowerCase();
    const shown = ops.filter((o) => !t || o.name.includes(t) || String(o.description || '').toLowerCase().includes(t));
    clear(sel, shown.map((o) => h('option', { value: o.name, selected: o.name === current?.name }, o.name)));
  }
  function pick(name) {
    if (current) drafts.set(current.name, args.value);
    current = ops.find((o) => o.name === name) || null;
    if (!current) return;
    store.set('tools.console.op', current.name);
    desc.textContent = current.description || '';
    schemaEl.textContent = JSON.stringify(current.input_schema, null, 2);
    args.value = drafts.get(current.name) ?? JSON.stringify(skeleton(current.input_schema), null, 2);
  }
  async function runIt() {
    if (!current) return;
    errEl.hidden = true;
    let parsed;
    try { parsed = JSON.parse(args.value.trim() === '' ? '{}' : args.value); } catch (e) { errEl.textContent = `The arguments are not valid JSON: ${e.message}`; errEl.hidden = false; args.focus(); return; }
    drafts.set(current.name, args.value);
    store.set('tools.console.drafts', Object.fromEntries([...drafts.entries()].slice(-40)));
    runBtn.disabled = true;
    status.textContent = 'Running…';
    const t0 = performance.now();
    try {
      const { result, text } = await call(current.name, parsed);
      status.textContent = `${current.name}: ${((performance.now() - t0) / 1000).toFixed(2)} s`;
      const json = JSON.stringify(result, null, 2);
      clear(out,
        h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Text', button('Copy', () => copyText(text || ''), { kind: 'ghost sm' })), h('pre', { class: 'mono small tl-pre tl-text' }, text || '')),
        h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'JSON', button('Copy', () => copyText(json), { kind: 'ghost sm' })),
          json.length > SHOWN ? h('p', { class: 'small faint' }, `The first ${SHOWN.toLocaleString('en-US')} of ${json.length.toLocaleString('en-US')} characters.`) : null,
          h('pre', { class: 'mono small tl-pre tl-json' }, json.slice(0, SHOWN))));
    } catch (e) {
      status.textContent = '';
      showProblem(errEl, e);
    } finally { runBtn.disabled = false; }
  }
  sel.addEventListener('change', () => pick(sel.value));
  search.addEventListener('input', drawList);
  search.addEventListener('keydown', (e) => { if (e.key === 'ArrowDown') { e.preventDefault(); sel.focus(); } });
  args.addEventListener('keydown', (e) => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) { e.preventDefault(); e.stopPropagation(); runIt(); } });
  const left = h('div', { class: 'tl-left' }, field('Operation', h('div', { class: 'tl-opsbox' }, search, sel)),
    h('p', { class: 'small faint' }, 'Every calculation is an operation: POST /api/<name> with JSON arguments. theta call and the MCP server run the same ones.'));
  const right = h('div', { class: 'tl-right' }, desc, field('Arguments (JSON)', args), h('details', null, h('summary', { class: 'small' }, 'Argument schema'), schemaEl),
    h('div', { class: 'row' }, runBtn, status), errEl, out);
  (async () => {
    try {
      const list = await getOperations();
      ops = (Array.isArray(list) ? list : list.operations || []).filter((o) => !isOperationPaused(o.name)).sort((a, b) => a.name.localeCompare(b.name));
      const want = store.get('tools.console.op', null);
      current = null;
      drawList();
      pick(ops.find((o) => o.name === want)?.name || ops[0]?.name);
      drawList();
    } catch (e) { showProblem(errEl, e); }
  })();
  return { el: h('div', { class: 'tl-cols' }, left, right), run: runIt };
}
