// Wrong values for every field of every operation, from the schemas a server gives: each has to be refused with the field's name, and none may end in a crash.
//   THETA_CACHE=off theta-website http --addr 127.0.0.1:PORT --root DIR
//   node wrong-input.mjs http://127.0.0.1:PORT [OPERATION ...]
// One line for each answer that is not so; exit 1 if there is one. Nothing is solved: a call that is taken would only lack what it needs.
const [, , SERVER, ...only] = process.argv;
const { operations } = await fetch(`${SERVER}/api/operations`).then(r => r.json());

const formsOf = schema => [schema, ...(schema.oneOf ?? []), ...(schema.anyOf ?? [])];

/** The fields of a schema with their place: inside objects, and as the one entry of a list. `names`: what the objects around it call themselves (`"model": "icm"`). */
function* fields(schema, place = [], around = []) {
  const all = Object.entries(schema.properties ?? {});
  const names = [...around, ...all.filter(([, field]) => 'const' in field).map(([name, field]) => [[...place, name], field.const])];
  for (const [name, field] of all) {
    if ('const' in field) continue;
    const at = [...place, name];
    yield { at, schema: field, names };
    for (const form of formsOf(field)) {
      yield* fields(form, at, names);
      for (const entry of form.items ? formsOf(form.items) : []) yield* fields(entry, [...at, 0], names);
    }
  }
}

const types = schema => [schema.type ?? [], ...[...(schema.oneOf ?? []), ...(schema.anyOf ?? [])].map(types)].flat(9);

/** Values the schema does not allow. */
function wrong(schema) {
  const kinds = types(schema), out = [];
  if (!kinds.length && !schema.enum) return out;
  if (kinds.length && !kinds.includes('string')) out.push('NaN');
  if (kinds.length && !kinds.includes('boolean')) out.push(true);
  if (schema.enum) out.push('no such word');
  if (kinds.join() === 'number' || kinds.join() === 'integer') {
    for (const low of [schema.minimum, schema.exclusiveMinimum]) if (low !== undefined) out.push(low - 1);
    for (const high of [schema.maximum, schema.exclusiveMaximum]) if (high !== undefined) out.push(high + 1);
  }
  if (kinds.join() === 'integer') out.push(1.5);
  return out;
}

/** An object with each value at its place, and nothing else. */
function put(...places) {
  const whole = {};
  for (const [at, value] of places) {
    let inside = whole;
    at.forEach((key, i) => { inside = inside[key] ??= i === at.length - 1 ? value : at[i + 1] === 0 ? [] : {}; });
  }
  return whole;
}

let asked = 0, bad = 0;
for (const { name, input_schema } of operations) {
  if (only.length && !only.includes(name)) continue;
  for (const { at, schema, names } of fields(input_schema)) {
    for (const value of wrong(schema)) {
      const args = put(...names, [at, value]), reply = await fetch(`${SERVER}/api/${name}`, { method: 'POST', body: JSON.stringify(args) }), { error = '' } = await reply.json();
      asked++;
      const named = at.some(key => key !== 0 && error.includes(key));
      if (reply.status !== 400 || !named) {
        bad++;
        console.log(JSON.stringify({ operation: name, args, status: reply.status, error: error.slice(0, 200) }));
      }
    }
  }
}
console.log(`${asked} wrong values, ${bad} not refused by name`);
process.exit(bad ? 1 : 0);
