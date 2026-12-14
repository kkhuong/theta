// API console: every operation the server lists, called with JSON arguments.
// Nothing here knows the operations; they are read from /api/operations.

import { call } from '../api.js';
import { h, clear, showError } from '../dom.js';
import { registerKeys } from '../commands.js';

registerKeys('API Console', [['Ctrl+Enter', 'run the operation, from the arguments field']], 85);

const SHOWN_CHARACTERS = 200_000;

/** A starting point for the arguments: the required properties with empty values. */
function skeleton(schema) {
  const value = {};
  for (const name of schema.required || []) {
    const property = schema.properties?.[name] || {};
    if (property.default !== undefined) value[name] = property.default;
    else if (property.type === 'string') value[name] = '';
    else if (property.type === 'number' || property.type === 'integer') value[name] = 0;
    else if (property.type === 'boolean') value[name] = false;
    else if (property.type === 'array') value[name] = [];
    else value[name] = null;
  }
  return value;
}

export function initConsole(operations, root) {
  const drafts = new Map(operations.map((op) => [op.name, JSON.stringify(skeleton(op.input_schema), null, 2)]));
  let current = operations[0];

  const select = h('select', { id: 'api-operation' }, operations.map((op) => h('option', { value: op.name }, op.name)));
  const description = h('p', { class: 'hint' });
  const schema = h('pre', { class: 'mono' });
  const args = h('textarea', { id: 'api-arguments', rows: 10, spellcheck: false, class: 'mono' });
  const button = h('button', { type: 'submit', class: 'primary' }, 'Run');
  const status = h('span', { class: 'status', role: 'status' });
  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const output = h('div', { class: 'results' });

  function pick(name) {
    if (current) drafts.set(current.name, args.value);
    current = operations.find((op) => op.name === name);
    description.textContent = current.description;
    schema.textContent = JSON.stringify(current.input_schema, null, 2);
    args.value = drafts.get(current.name);
  }

  async function run() {
    showError(error, null);
    let parsed;
    try {
      parsed = JSON.parse(args.value.trim() === '' ? '{}' : args.value);
    } catch (e) {
      showError(error, `The arguments are not valid JSON: ${e.message}`);
      args.focus();
      return;
    }
    button.disabled = true;
    status.textContent = 'Running…';
    const started = performance.now();
    try {
      const { result, text } = await call(current.name, parsed);
      status.textContent = `${((performance.now() - started) / 1000).toFixed(2)} s`;
      let json = JSON.stringify(result, null, 2);
      const note = json.length > SHOWN_CHARACTERS
        ? h('p', { class: 'hint' }, `Showing the first ${SHOWN_CHARACTERS.toLocaleString('en-US')} of ${json.length.toLocaleString('en-US')} characters.`)
        : null;
      json = json.slice(0, SHOWN_CHARACTERS);
      clear(output).append(
        h('section', { class: 'panel' }, h('h2', null, 'Text'), h('pre', { class: 'mono output' }, text)),
        h('section', { class: 'panel' }, h('h2', null, 'JSON'), note, h('pre', { class: 'mono output' }, json)));
    } catch (e) {
      status.textContent = '';
      showError(error, e.message);
    } finally {
      button.disabled = false;
    }
  }

  const form = h('form', { class: 'panel form', novalidate: true },
    h('h2', null, 'API console'),
    h('p', { class: 'hint' }, 'Every calculation is an operation: POST /api/<name> with JSON arguments. ',
      'The command line (theta call) and the MCP server run the same operations.'),
    h('div', { class: 'field' }, h('label', { for: select.id }, 'Operation'), select, description),
    h('div', { class: 'field' }, h('label', { for: args.id }, 'Arguments (JSON)'), args),
    h('details', { class: 'more' }, h('summary', null, 'Argument schema'), schema),
    h('div', { class: 'form-footer' }, error, h('div', { class: 'submit-row' }, button, status)));

  select.addEventListener('change', () => pick(select.value));
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    run();
  });
  args.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      run();
    }
  });

  if (!current) {
    root.append(h('div', { class: 'error' }, 'This server lists no operations.'));
    return;
  }
  current = null;
  pick(operations[0].name);
  root.append(h('div', { class: 'split' }, form, output));
}
