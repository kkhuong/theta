// Form fields generated from the JSON Schema of an operation's arguments, so an
// argument added to the API gets an input without a change here. Only wording
// lives in this file: labels for the names the API uses today, with a fallback
// that turns any other name into words.
//
// A field is { el, get(), set(value), focus() }. get() returns the JSON value,
// or undefined when the field is left empty (the argument is then omitted and
// the API applies its default). It throws FieldError for input that is not usable.

import { h } from '../dom.js';

const LABELS = {
  big_blind: 'Big blind',
  small_blind: 'Small blind',
  ante: 'Ante',
  ante_type: 'Ante paid by',
  skip_sb: 'Dead small blind',
  moving_button: 'Moving button',
  equity: 'Equity model',
  iterations: 'Iterations',
  algorithm: 'Algorithm',
  seed: 'Random seed',
  max_active: 'Players per pot',
  payouts: 'Payouts',
  rake: 'Rake',
  fraction: 'Fraction of the pot',
  cap: 'Cap',
  type: 'Raked pots',
  stacks: 'Stacks',
  by_hand: 'By hand',
  bounty: 'Bounties',
  amount: 'Bounty per player',
  bounties: 'Bounty on each player',
  factor: 'Share paid out',
  other_stacks: 'Stacks at the other tables',
  other_bounty: 'Average bounty at the other tables',
  depth: 'Hands simulated',
  depth_3way: 'Follow three-way pots below depth',
  next_level: 'Blinds go up',
  at_depth: 'From depth',
  straddle: 'Straddle',
  tree: 'Tree',
  locks: 'Locked ranges',
  lock_after: 'Iterations before locking',
  preflop_sizes: 'Sizes for opens, 3-bets, 4-bets, 5-bets',
  preflop_allin_threshold: 'All-in threshold (% of stack)',
  preflop_add_allin_spr: 'Add all-in up to stack-to-pot ratio',
  allowed_flats_per_raise: 'Calls allowed vs limp, open, 3-bet, 4-bet, 5-bet',
  allow_sb_complete: 'Blinds may always complete',
  allow_cold_calls: 'Cold calls of 3-bets and more',
  allow_flats_closing_action: 'A call that closes the action is always allowed',
  sizes_open_others: 'Open: early and middle seats',
  sizes_open_bu: 'Open: button',
  sizes_open_sb: 'Open: small blind',
  sizes_open_bb: 'Raise over limps: big blind',
  sizes_open_bb_vs_sb: 'Big blind vs small blind limp',
  sizes_3bet_ip: '3-bet in position',
  sizes_3bet_oop: '3-bet out of position',
  sizes_3bet_bb_vs_sb: '3-bet: big blind vs small blind',
  sizes_3bet_bb_vs_other: '3-bet: big blind vs others',
  sizes_3bet_sb_vs_bb: '3-bet: small blind vs big blind',
  sizes_3bet_sb_vs_other: '3-bet: small blind vs others',
  sizes_4bet_ip: '4-bet in position',
  sizes_4bet_oop: '4-bet out of position',
  sizes_5bet_ip: '5-bet in position',
  sizes_5bet_oop: '5-bet out of position',
};

const CHOICES = {
  regular: 'Every player',
  bb_ante_first: 'Big blind, ante posted first',
  bb_blind_first: 'Big blind, blind posted first',
  chip_ev: 'Chip EV',
  icm: 'ICM',
  fictitious_play: 'Fictitious play',
  cfr_plus: 'CFR+',
  no_flop_no_drop: 'Pots with a showdown',
  gg_network: 'Showdowns and re-raised pots',
  full: 'Every pot',
  mtt_icm: 'MTT ICM (other tables)',
  fgs: 'FGS (future game simulation)',
  knockout: 'Knockout',
  progressive: 'Progressive knockout',
  push_fold: 'Push or fold',
  simple: 'Raises and calls: simple',
  general: 'Raises and calls: by position',
  off: 'Off',
  single: 'First seat',
  double: 'First two seats',
  button: 'Button',
};

export class FieldError extends Error {
  constructor(message, field) {
    super(message);
    this.field = field;
  }
}

function words(name) {
  const text = String(name).replace(/_/g, ' ');
  return text.charAt(0).toUpperCase() + text.slice(1);
}

export const labelFor = (name) => LABELS[name] ?? words(name);
export const choiceLabel = (value) => CHOICES[value] ?? words(value);

let counter = 0;

/** The property that tells the variants of a oneOf apart: one with a `const` in each. */
function discriminator(schema) {
  const variants = schema.oneOf;
  if (!Array.isArray(variants) || variants.length === 0) return null;
  const candidates = Object.keys(variants[0].properties || {});
  return candidates.find((key) => variants.every((v) => v.properties?.[key] && 'const' in v.properties[key])) ?? null;
}

function hintFor(schema, label, id) {
  const text = schema.description;
  // A description that only repeats the label adds nothing.
  if (!text || text.replace(/\W/g, '').toLowerCase() === label.replace(/\W/g, '').toLowerCase()) return null;
  return h('p', { class: 'hint', id: id + '-hint' }, text);
}

function wrap(name, label, control, hint, id) {
  if (hint) control.setAttribute('aria-describedby', hint.id);
  return h('div', { class: 'field', 'data-name': name }, h('label', { for: id }, label), control, hint);
}

export function buildField(name, schema, { label = labelFor(name), required = false } = {}) {
  const id = `field-${name}-${++counter}`;
  // A description of choices that all have their own wording here would only repeat them in API terms.
  const worded = Array.isArray(schema.enum) && schema.enum.every((value) => value in CHOICES);
  const hint = worded ? null : hintFor(schema, label, id);

  if (discriminator(schema)) return variantField(name, schema, label, id, hint, required);

  // A text that may also be null ("string" | "null"): empty keeps the default, "none" sends null.
  if (Array.isArray(schema.type) && schema.type.includes('string')) {
    const nullable = schema.type.includes('null');
    const input = h('input', { type: 'text', id, spellcheck: false, autocomplete: 'off' });
    if (typeof schema.default === 'string') input.placeholder = schema.default;
    else if (nullable) input.placeholder = 'none';
    return {
      el: wrap(name, label, input, hint, id),
      get() {
        const text = input.value.trim();
        if (text === '') return undefined;
        return nullable && /^(none|null|-)$/i.test(text) ? null : input.value;
      },
      set: (value) => { input.value = value === null ? 'none' : value ?? ''; },
      focus: () => input.focus(),
    };
  }

  if (Array.isArray(schema.enum)) {
    const select = h('select', { id }, schema.enum.map((value) => h('option', { value: String(value) }, choiceLabel(value))));
    const byText = new Map(schema.enum.map((value) => [String(value), value]));
    if (schema.default !== undefined) select.value = String(schema.default);
    return {
      el: wrap(name, label, select, hint, id),
      get: () => byText.get(select.value),
      set: (value) => { if (byText.has(String(value))) select.value = String(value); },
      focus: () => select.focus(),
    };
  }

  switch (schema.type) {
    case 'boolean': {
      const box = h('input', { type: 'checkbox', id, checked: schema.default === true });
      if (hint) box.setAttribute('aria-describedby', hint.id);
      return {
        el: h('div', { class: 'field check', 'data-name': name }, box, h('label', { for: id }, label), hint),
        get: () => box.checked,
        set: (value) => { box.checked = value === true; },
        focus: () => box.focus(),
      };
    }
    case 'number':
    case 'integer': {
      const integer = schema.type === 'integer';
      const input = h('input', { type: 'number', id, step: integer ? '1' : 'any', inputMode: integer ? 'numeric' : 'decimal' });
      if (schema.minimum !== undefined) input.min = schema.minimum;
      if (schema.maximum !== undefined) input.max = schema.maximum;
      if (schema.default !== undefined) input.value = schema.default;
      const field = {
        el: wrap(name, label, input, hint, id),
        get() {
          if (input.validity.badInput) throw new FieldError(`${label} is not a number.`, field);
          if (input.value.trim() === '') return undefined;
          const value = Number(input.value);
          if (!Number.isFinite(value)) throw new FieldError(`${label} is not a number.`, field);
          if (integer && !Number.isInteger(value)) throw new FieldError(`${label} must be a whole number.`, field);
          return value;
        },
        set: (value) => { input.value = value ?? ''; },
        focus: () => input.focus(),
      };
      return field;
    }
    case 'string': {
      const input = h('input', { type: 'text', id, spellcheck: false, autocomplete: 'off' });
      return {
        el: wrap(name, label, input, hint, id),
        get: () => (input.value.trim() === '' ? undefined : input.value),
        set: (value) => { input.value = value ?? ''; },
        focus: () => input.focus(),
      };
    }
    case 'array':
      if (schema.items?.type === 'number' || schema.items?.type === 'integer') return numberListField(name, label, id, hint, schema);
      if (Array.isArray(schema.items?.type) && schema.items.type.includes('string')) return textListField(name, label, id, hint, schema);
      break;
    case 'object':
      if (schema.properties) return objectField(name, schema, label, id, hint);
      break;
  }
  return jsonField(name, label, id, hint);
}

/** Parses "50, 30 20" into numbers. Throws an Error naming the first bad entry. */
export function parseNumberList(text) {
  return text.split(/[\s,;]+/).filter(Boolean).map((token) => {
    const value = Number(token);
    if (!Number.isFinite(value)) throw new Error(`"${token}" is not a number`);
    return value;
  });
}

/** A list of texts, one per line; a line reading "none" is sent as null. */
function textListField(name, label, id, hint, schema) {
  const input = h('textarea', { id, rows: 4, spellcheck: false, placeholder: 'one per line' });
  if (Array.isArray(schema.default)) input.placeholder = schema.default.join('\n');
  return {
    el: wrap(name, label, input, hint, id),
    get() {
      if (input.value.trim() === '') return undefined;
      return input.value.split('\n').map((line) => line.trim()).filter((line) => line !== '')
        .map((line) => (/^(none|null|-)$/i.test(line) ? null : line));
    },
    set: (value) => { input.value = Array.isArray(value) ? value.map((v) => v ?? 'none').join('\n') : ''; },
    focus: () => input.focus(),
  };
}

function numberListField(name, label, id, hint, schema = {}) {
  const input = h('input', { type: 'text', id, spellcheck: false, autocomplete: 'off', placeholder: 'numbers separated by commas' });
  if (Array.isArray(schema.default)) input.placeholder = schema.default.join(', ');
  const field = {
    el: wrap(name, label, input, hint, id),
    get() {
      if (input.value.trim() === '') return undefined;
      try {
        return parseNumberList(input.value);
      } catch (e) {
        throw new FieldError(`${label}: ${e.message}.`, field);
      }
    },
    set: (value) => { input.value = Array.isArray(value) ? value.join(', ') : ''; },
    focus: () => input.focus(),
  };
  return field;
}

/** Anything the form has no dedicated input for is entered as JSON. */
function jsonField(name, label, id, hint) {
  const input = h('textarea', { id, rows: 2, spellcheck: false, placeholder: 'JSON' });
  const field = {
    el: wrap(name, label, input, hint, id),
    get() {
      if (input.value.trim() === '') return undefined;
      try {
        return JSON.parse(input.value);
      } catch (e) {
        throw new FieldError(`${label} is not valid JSON: ${e.message}.`, field);
      }
    },
    set: (value) => { input.value = value === undefined ? '' : JSON.stringify(value); },
    focus: () => input.focus(),
  };
  return field;
}

/**
 * The inputs for the properties of an object schema, minus `skip`.
 * Returns { fields: {name: field}, get(), set(object) }.
 */
export function buildProperties(schema, skip = []) {
  const fields = {};
  const required = schema.required || [];
  for (const [name, property] of Object.entries(schema.properties || {})) {
    if (!skip.includes(name)) fields[name] = buildField(name, property, { required: required.includes(name) });
  }
  return {
    fields,
    get() {
      const value = {};
      for (const [name, field] of Object.entries(fields)) {
        const v = field.get();
        if (v !== undefined) value[name] = v;
        else if (required.includes(name)) throw new FieldError(`${labelFor(name)} is required.`, field);
      }
      return value;
    },
    set(value) {
      for (const [name, field] of Object.entries(fields)) {
        if (value && name in value) field.set(value[name]);
      }
    },
  };
}

/** A nested object: a checkbox that switches its inputs on. Off means the argument is omitted. */
function objectField(name, schema, label, id, hint) {
  const group = buildProperties(schema);
  const box = h('input', { type: 'checkbox', id });
  const body = h('div', { class: 'subfields', hidden: true }, Object.values(group.fields).map((f) => f.el));
  box.addEventListener('change', () => { body.hidden = !box.checked; });
  return {
    el: h('div', { class: 'field group', 'data-name': name },
      h('div', { class: 'field check' }, box, h('label', { for: id }, label), hint), body),
    get: () => (box.checked ? group.get() : undefined),
    set(value) {
      box.checked = value != null;
      body.hidden = !box.checked;
      group.set(value);
    },
    focus: () => box.focus(),
  };
}

/**
 * A oneOf with a discriminating constant: a select for the variant, then that variant's inputs.
 * An optional one without a default starts at "None", which omits the argument.
 */
function variantField(name, schema, label, id, hint, required) {
  const key = discriminator(schema);
  const variants = schema.oneOf.map((variant) => ({
    value: variant.properties[key].const,
    group: buildProperties(variant, [key]),
  }));
  const initial = variants.findIndex((v) => v.value === schema.default?.[key]);
  const none = !required && initial < 0;
  const select = h('select', { id },
    none ? h('option', { value: '' }, 'None') : null,
    variants.map((v, i) => h('option', { value: String(i) }, choiceLabel(v.value))));
  if (initial >= 0) select.value = String(initial);
  const body = h('div', { class: 'subfields' });
  const show = () => {
    const fields = select.value === '' ? [] : Object.values(variants[Number(select.value)].group.fields);
    body.replaceChildren(...fields.map((f) => f.el));
    body.hidden = fields.length === 0;
  };
  select.addEventListener('change', show);
  show();
  return {
    el: h('div', { class: 'field group', 'data-name': name }, wrap(name, label, select, hint, id), body),
    get() {
      if (select.value === '') return undefined;
      const variant = variants[Number(select.value)];
      return { [key]: variant.value, ...variant.group.get() };
    },
    set(value) {
      const i = variants.findIndex((v) => v.value === value?.[key]);
      if (i < 0) return;
      select.value = String(i);
      variants[i].group.set(value);
      show();
    },
    focus: () => select.focus(),
  };
}
