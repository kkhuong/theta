// Cuts postflopPage (web/app/js/postflop.js) into its parts (docs/design/one_state_app_2027-01.md, commit 5a): moves and nothing else. It works on the syntax tree, so it
// can be run again on a later postflop.js; what it does not know (a new name on the page) stops it with the name. It goes away with the commit that makes the cut.
//
//   node scripts/cut-postflop-page.mjs            says what it would write and what crosses between the parts
//   node scripts/cut-postflop-page.mjs --write    writes postflop.js and postflop/*.js
//
// Beside the files: src/http.rs (each file served), tests/data/app_coverage.tsv, and payouts.mjs and postflop_form.mjs, which look into postflop.js by its text.
//
// A part is a function that gets `onScreen` (the open spot: what every part reads) and `pageParts` (the other parts, for what they do). What a part keeps to itself is not
// in what it returns. A variable that another part reads or sets is returned as a getter, or a getter and a setter.
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const acorn = createRequire(process.env.ACORN_FROM ?? '/opt/node-tools/')('acorn');
const JS = path.join(path.dirname(fileURLToPath(import.meta.url)), '../crates/theta-server/web/app/js');
const PAGE = path.join(JS, 'postflop.js');

/** The open spot, shared by all parts. */
const ON_SCREEN = ['handle', 'path', 'node', 'solveInfo', 'solveTick', 'view'];

/** Which part each name of the page belongs to, and what the part is for; in the order they are made: a part may use what an earlier one has while it is made. */
const PARTS = {
  solving: { says: 'Solve, Solve further, Exact and the packs; the progress; how exact the answer is', names: `pb solveBtn stopBtn accEl solve startSolve followSolve showSolved nodelockAgain keepSolve keptSolve showAccuracy letGo
    solvedAgain solvedFromHere stopBadge bunchingBadge unstableBadge unsettledBadge deviceBadge averagingBadge exactSolve openPacks runPack openPackSpot first_gain_pct drawSolve drawProgress resolveAgain` },
  nodelocks: { says: 'nodelocks, trust the read and player models on the open spot', names: `locks lockCompare lockSays lockOpts trustState trustDrop toggleTrustDrop strategiesAlone noLock runModel asModel readLocks runTrust
    lockSection sharesNote heedWarnings doLock openPanel responses lockPaint frequencyFields askFrequencies lockFrequencies lockHand` },
  setup: { says: 'the spot form: board, ranges, sizes, accuracy, and the memory its tree needs', names: `savedForm f fromPreflop accuracyOf maxItersOf ruleTyped again accIn itersIn save formBody formErr memEl estEl estBtn
    staleEl stale formNow spotPane sizesSection take movePos putStacks bunchEl drawBunching formError foldsKnown advanced sprEl showSpr drawForm argsOf argsNow byTheForm memTimer memAsked memInfo
    memoryCheck estimateTime` },
  values: { says: 'EV, equity and EQR of the two players, in the unit on screen', names: 'unitOf evUnitsOf EQR_HELP nodeHasEqr eqrExtras withEq' },
  bestresponse: { says: 'best response and WHY over the grid', names: 'viewCache whyPin whyPreview whyTarget setView viewKey altView' },
  ladder: { says: 'the exploit ladder: its steps and their trees', names: 'ladder ladderSetup ladderLoad ladderView runLadder pickStep ladderBack switchHandle closeSteps ladderReset exportLadder solvedOn' },
  decision: { says: 'one decision: the line to it, its actions, the grid and the table of hands', names: `lineEl nodeHead actsEl rv study pair studied studyNode centerBody center history emptyState go decoOf draw goLine drawChance
    stepCard sortKey sortDir tableFilter comboTable nameOf sideNames exportCsv` },
  side: { says: 'the pane on the right: game value, both ranges, nodelocks; the trainer', names: 'sideBody side drawSide rangeValuesText publishRanges quiz' },
  sims: { says: 'the Sims screen of the solved spot, and the flop reports', names: `el simHost rpHost sims reports simsHandle simOn simSpot showSims reportsFor showSetup back reportSpot flopReport reportPage noteReports lastReport
    showReport` },
  files: { says: 'open, save and autosave a tree', names: 'treeFile treeAuto markTree autosaveTree saveTree openSaved fileSays openTree shownAgain shownNow saveInPlace fileActions' },
};
/** What stays in postflopPage: it puts the parts on the page and starts them. */
const STAYS = 'page onKey saved asked goOn showSaved onPending pageKey'.split(' ');
/** Statements without a name, by how they begin: where they go. */
const UNNAMED = [
  [/^if \(savedForm|^if \(\(savedForm|^f\.bets|^handoff\.postflop|^if \(fromPreflop/, 'setup'], [/^estBtn\./, 'setup'],
  [/^pb\.el\.hidden|^stopBtn\.hidden/, 'solving'], [/^drawForm\(\)|^memoryCheck\(\)|^if \(asked\)|^window\.add|^return/, null],
];

const source = fs.readFileSync(PAGE, 'utf8');
const tree = acorn.parse(source, { ecmaVersion: 'latest', sourceType: 'module' });
const page = tree.body.map((node) => node.declaration ?? node).find((node) => node.type === 'FunctionDeclaration' && node.id.name === 'postflopPage');

// ---------- names and scopes ----------
const isNode = (value) => !!value && typeof value === 'object' && typeof value.type === 'string';
const children = (node) => Object.values(node).flatMap((value) => (Array.isArray(value) ? value.filter(isNode) : isNode(value) ? [value] : []));
function bound(pattern) {
  if (!pattern) return [];
  if (pattern.type === 'Identifier') return [pattern.name];
  if (pattern.type === 'ObjectPattern') return pattern.properties.flatMap((property) => bound(property.value ?? property.argument));
  if (pattern.type === 'ArrayPattern') return pattern.elements.flatMap(bound);
  if (pattern.type === 'AssignmentPattern') return bound(pattern.left);
  if (pattern.type === 'RestElement') return bound(pattern.argument);
  return [];
}
const isFunction = (node) => /Function/.test(node.type);
/** What a block declares itself. */
const declared = (body) => body.flatMap((node) => (node.type === 'VariableDeclaration' ? node.declarations.flatMap(({ id }) => bound(id)) : node.type === 'FunctionDeclaration' ? [node.id.name] : []));
/** Every use of a name that `root` does not declare: { name, start, end, writes, isShort (a shorthand property), isLater (inside a function: not when the part is made) }. */
function uses(root, own = []) {
  const found = [];
  const walk = (node, scopes, { writes = false, isLater = false } = {}) => {
    if (!node) return;
    const inside = (body, names, later = isLater) => walk(body, [...scopes, new Set(names)], { isLater: later });
    if (node.type === 'Identifier') { if (!scopes.some((scope) => scope.has(node.name))) found.push({ name: node.name, start: node.start, end: node.end, writes, isShort: false, isLater }); return; }
    if (isFunction(node)) {
      const names = [...node.params.flatMap(bound), ...(node.type === 'FunctionExpression' && node.id ? [node.id.name] : [])];
      for (const parameter of node.params) defaults(parameter, [...scopes, new Set(names)], true);
      inside(node.body, names, true);
      return;
    }
    if (node.type === 'BlockStatement' || node.type === 'Program') { for (const child of node.body) walk(child, [...scopes, new Set(declared(node.body))], { isLater }); return; }
    if (node.type === 'CatchClause') { inside(node.body, bound(node.param)); return; }
    if (/^For/.test(node.type)) {
      const head = node.init ?? node.left;
      const names = head?.type === 'VariableDeclaration' ? declared([head]) : [];
      for (const child of children(node)) walk(child, [...scopes, new Set(names)], { isLater });
      return;
    }
    if (node.type === 'SwitchStatement') { walk(node.discriminant, scopes, { isLater }); const names = declared(node.cases.flatMap((one) => one.consequent)); for (const one of node.cases) for (const child of children(one)) walk(child, [...scopes, new Set(names)], { isLater }); return; }
    if (node.type === 'MemberExpression') { walk(node.object, scopes, { isLater }); if (node.computed) walk(node.property, scopes, { isLater }); return; }
    if (node.type === 'Property') {
      if (node.computed) walk(node.key, scopes, { isLater });
      const before = found.length;
      walk(node.value, scopes, { writes, isLater });
      if (node.shorthand && found.length > before) found.at(-1).isShort = true;
      return;
    }
    if (node.type === 'VariableDeclarator') { defaults(node.id, scopes, isLater); walk(node.init, scopes, { isLater }); return; }
    if (node.type === 'AssignmentExpression') { walk(node.left, scopes, { writes: true, isLater }); walk(node.right, scopes, { isLater }); return; }
    if (node.type === 'UpdateExpression') { walk(node.argument, scopes, { writes: true, isLater }); return; }
    for (const child of children(node)) walk(child, scopes, { writes: writes && /Pattern$|RestElement/.test(node.type), isLater });
  };
  /** The values that stand in a pattern: `{ a = b }`. */
  const defaults = (pattern, scopes, isLater) => {
    if (!pattern || pattern.type === 'Identifier') return;
    if (pattern.type === 'AssignmentPattern') { walk(pattern.right, scopes, { isLater }); defaults(pattern.left, scopes, isLater); return; }
    if (pattern.type === 'Property') { if (pattern.computed) walk(pattern.key, scopes, { isLater }); defaults(pattern.value, scopes, isLater); return; }
    for (const child of children(pattern)) defaults(child, scopes, isLater);
  };
  walk(root, [new Set(own)]);
  return found;
}

// ---------- which statement goes where ----------
const partOf = new Map(Object.entries(PARTS).flatMap(([part, { names }]) => names.split(/\s+/).map((name) => [name, part])));
for (const name of STAYS) partOf.set(name, null);
const wrong = [];
let end = page.body.start + 1;
const statements = page.body.body.map((node) => {
  // (With the comment before it.)
  const start = end;
  end = node.end;
  const rest = /^[ \t]*\/\/[^\n]*/.exec(source.slice(end));
  if (rest) end += rest[0].length;
  const names = node.type === 'FunctionDeclaration' ? [node.id.name] : node.type === 'VariableDeclaration' ? declared([node]) : [];
  const text = source.slice(node.start, node.end);
  let part;
  if (names.length && names.every((name) => ON_SCREEN.includes(name))) part = 'onScreen';
  else if (names.length) {
    const places = new Set(names.map((name) => (partOf.has(name) ? partOf.get(name) : undefined)));
    if (places.size !== 1 || places.has(undefined)) wrong.push(`no part for ${names.join(', ')}`);
    [part] = places;
  } else {
    const rule = UNNAMED.find(([begins]) => begins.test(text));
    if (!rule) wrong.push(`no part for the statement: ${text.slice(0, 80)}`);
    part = rule?.[1];
  }
  return { node, names, part, start, end, kind: node.kind };
});
for (const name of partOf.keys()) if (!statements.some(({ names }) => names.includes(name))) wrong.push(`${name} is not on the page any more`);
if (wrong.length) { console.error([...new Set(wrong)].join('\n')); process.exit(1); }
const kindOf = new Map(statements.flatMap(({ names, kind, node }) => names.map((name) => [name, kind ?? node.type])));
const pageNames = new Set(kindOf.keys());

// ---------- the text of each part ----------
/** For each part: the names of it that others read, and those that they set. */
const asked = new Map(Object.keys(PARTS).map((part) => [part, new Map()]));
function rewritten({ node, part, start, end: until }) {
  const edits = [];
  for (const use of uses(node, [])) {
    if (!pageNames.has(use.name)) continue;
    const owner = ON_SCREEN.includes(use.name) ? 'onScreen' : partOf.get(use.name);
    if (owner === part) continue;
    if (owner === null) { wrong.push(`${part} uses ${use.name}, which stays in the page`); continue; }
    if (!use.isLater && owner !== 'onScreen' && part !== null && Object.keys(PARTS).indexOf(owner) > Object.keys(PARTS).indexOf(part)) wrong.push(`${part} uses ${use.name} of ${owner} while it is made, before that is there`);
    if (owner !== 'onScreen') { const known = asked.get(owner); known.set(use.name, known.get(use.name) || use.writes); }
    const name = owner === 'onScreen' ? `onScreen.${use.name}` : `pageParts.${owner}.${use.name}`;
    edits.push([use.start, use.end, use.isShort ? `${use.name}: ${name}` : name]);
  }
  let text = source.slice(start, until);
  for (const [from, to, by] of edits.sort((one, other) => other[0] - one[0])) text = text.slice(0, from - start) + by + text.slice(to - start);
  // (A line that only names the old section.)
  return text.replace(/\n  \/\/ ---------- [^\n]*\n/g, '\n');
}
const body = (part) => statements.filter((statement) => statement.part === part).map(rewritten).join('').replace(/^\n+/, '').trimEnd();
const bodies = Object.fromEntries([...Object.keys(PARTS), null].map((part) => [part, body(part)]));
const screen = statements.filter(({ part }) => part === 'onScreen').map(({ node, start, end: until }) => {
  const [declaration] = node.declarations;
  const comment = source.slice(start, until).replace(source.slice(node.start, node.end), '').replace(/^\n+/, '').trim();
  return `    ${comment ? `/** ${comment.replace(/^\/\/ ?/gm, '').replace(/\n\s*/g, ' ')} */\n    ` : ''}${declaration.id.name}: ${declaration.init ? source.slice(declaration.init.start, declaration.init.end) : 'null'},`;
});

// ---------- imports, and what stands beside the page ----------
const imports = tree.body.filter((node) => node.type === 'ImportDeclaration');
const beside = tree.body.filter((node) => node.type !== 'ImportDeclaration' && (node.declaration ?? node) !== page);
const besideNames = new Map(beside.flatMap((node) => declared([node.declaration ?? node]).map((name) => [name, node])));
/** The names of a text that it does not declare. */
const wants = (text, own) => new Set(uses(acorn.parse(text, { ecmaVersion: 'latest', sourceType: 'module', allowReturnOutsideFunction: true }), own).map(({ name }) => name));
function importsOf(wanted, isInside) {
  const from = (where) => (isInside ? where.replace(/^\.\//, '../') : where);
  return imports.flatMap((node) => {
    const names = node.specifiers.filter(({ local }) => wanted.has(local.name));
    if (!names.length) return [];
    const list = names.map((one) => (one.type === 'ImportNamespaceSpecifier' ? `* as ${one.local.name}` : one.imported.name === one.local.name ? one.local.name : `${one.imported.name} as ${one.local.name}`));
    return [`import ${list[0].startsWith('*') ? list[0] : `{ ${list.join(', ')} }`} from '${from(node.source.value)}';`];
  });
}
/** What stands beside the page, by who uses it: one part has it, more than one share `postflop/common.js`. `treeMemory` is asked for by other pages too. */
const users = new Map([...besideNames.keys()].map((name) => [name, new Set()]));
for (const part of Object.keys(bodies)) for (const name of wants(`{${bodies[part]}}`, [])) users.get(name)?.add(part);
let grew = true;
const homeOf = new Map();
while (grew) {
  grew = false;
  for (const [name, node] of besideNames) {
    const by = users.get(name);
    const home = by.size === 1 && !node.type.startsWith('Export') ? [...by][0] : by.size ? 'common' : undefined;
    if (homeOf.get(name) !== home) { homeOf.set(name, home); grew = true; }
    for (const used of uses(node.declaration ?? node, declared([node.declaration ?? node])).map((use) => use.name)) if (users.has(used) && home !== undefined && !users.get(used).has(home)) { users.get(used).add(home); grew = true; }
  }
}
const besideText = (home) => beside.filter((node) => declared([node.declaration ?? node]).some((name) => homeOf.get(name) === home)).map((node) => {
  const before = source.slice(0, node.start);
  const comment = /(?:\/\*\*(?:(?!\*\/)[\s\S])*\*\/\n)$/.exec(before)?.[0] ?? '';
  const text = source.slice(node.start, node.end);
  return `${comment}${home === 'common' && !text.startsWith('export') ? 'export ' : ''}${text}`;
}).join('\n\n');

const files = {};
const capital = (word) => word[0].toUpperCase() + word.slice(1);
function file(head, text, { isInside, own = [], after = '' }) {
  const wanted = wants(text, own);
  const common = [...homeOf].filter(([name, home]) => home === 'common' && wanted.has(name) && own !== 'common').map(([name]) => name);
  return `${head}\n${[...importsOf(wanted, isInside), ...(common.length && after !== 'common' ? [`import { ${common.join(', ')} } from '${isInside ? './common.js' : './postflop/common.js'}';`] : [])].join('\n')}\n\n${text}\n`;
}
for (const [part, { says }] of Object.entries(PARTS)) {
  const given = [...asked.get(part)].map(([name, isSet]) => (/^(const|FunctionDeclaration)$/.test(kindOf.get(name)) ? `    ${name},` : `    get ${name}() { return ${name}; },${isSet ? `\n    set ${name}(next) { ${name} = next; },` : ''}`));
  const usesScreen = /\bonScreen\./.test(bodies[part]);
  const usesParts = /\bpageParts\./.test(bodies[part]);
  const own = besideText(part);
  const text = `${own ? `${own}\n\n` : ''}export function create${capital(part)}(${[usesScreen || usesParts ? 'onScreen' : '', usesParts ? 'pageParts' : ''].filter(Boolean).join(', ')}) {\n${bodies[part]}\n\n  return {\n${given.sort().join('\n')}\n  };\n}`;
  files[`postflop/${part}.js`] = file(`// theta app, the Postflop page: ${says}. (postflop.js puts the parts on the page.)`, text, { isInside: true });
}
if ([...homeOf.values()].includes('common')) files['postflop/common.js'] = file('// theta app, the Postflop page: what more than one of its parts uses, and nothing of the page.', besideText('common'), { isInside: true, after: 'common' });
const head = source.slice(0, imports[0].start).trimEnd();
const makes = Object.keys(PARTS).map((part) => `  pageParts.${part} = create${capital(part)}(${/export function create\w+\(([^)]*)\)/.exec(files[`postflop/${part}.js`])[1]});`);
const own = besideText(null);
files['postflop.js'] = file(head, `${Object.keys(PARTS).map((part) => `import { create${capital(part)} } from './postflop/${part}.js';`).join('\n')}\n${[...homeOf].some(([name, home]) => home === 'common' && /^Export/.test(besideNames.get(name).type)) ? `\nexport { ${[...homeOf].filter(([name, home]) => home === 'common' && /^Export/.test(besideNames.get(name).type)).map(([name]) => name).join(', ')} } from './postflop/common.js';\n` : ''}\n${own ? `${own}\n\n` : ''}export function postflopPage() {\n  /** The open spot: what every part of the page shows something of. */\n  const onScreen = {\n${screen.join('\n')}\n  };\n  /** The parts of the page, for what they do for one another. Each keeps its own things to itself. */\n  const pageParts = {};\n${makes.join('\n')}\n\n${bodies.null}\n}`, { isInside: false });
files['postflop.js'] = files['postflop.js'].replace(/\n\n(import \{ createSetup)/, '\n$1');

// ---------- what it says ----------
for (const name of ['onScreen', 'pageParts']) if (new RegExp(`(?<![.\\w])${name}\\b`).test(source)) wrong.push(`postflop.js has a name ${name} already`);
if (wrong.length) { console.error([...new Set(wrong)].join('\n')); process.exitCode = 1; }
for (const [name, text] of Object.entries(files)) console.log(`${name}: ${text.split('\n').length} lines`);
for (const [part, names] of asked) console.log(`${part} gives ${names.size}: ${[...names].map(([name, isSet]) => (isSet ? `${name}!` : name)).join(', ')}`);
if (process.argv.includes('--write') && !wrong.length) {
  fs.mkdirSync(path.join(JS, 'postflop'), { recursive: true });
  for (const [name, text] of Object.entries(files)) fs.writeFileSync(path.join(JS, name), text);
}
